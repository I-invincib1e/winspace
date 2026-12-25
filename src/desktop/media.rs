//! Only the adapter thread owns Windows subscriptions. Callbacks enqueue
//! values, never touch the HWND, and can safely finish after unsubscription.
mod artwork;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, Sender},
};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use inv_island::{Media, Playback, Transport};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::Result;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const CHANGED: u32 = WM_APP + 2;
pub const EDGE: usize = 96;
pub type Pixels = Arc<[u8]>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Key {
    pub generation: u64,
    pub revision: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Intent {
    pub generation: u64,
    pub command: Transport,
}

pub enum Update {
    Snapshot(Key, Option<Media>),
    Cover(Key, Pixels),
}

enum Message {
    Select,
    Refresh,
    Playback(u64),
    Track(u64),
    Metadata(Key, Option<Properties>),
    Cover(Key, Pixels),
    Control(Intent),
    Stop,
}

pub struct Adapter {
    tx: Sender<Message>,
    pub updates: Receiver<Update>,
    stopping: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Adapter {
    pub fn start(hwnd: HWND) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let (out, updates) = mpsc::channel();
        let events = tx.clone();
        let stopping = Arc::new(AtomicBool::new(false));
        let stop = stopping.clone();
        let handle = hwnd as isize;
        let thread = thread::Builder::new().name("media".into()).spawn(move || {
            let Ok(_apartment) = Apartment::new() else {
                return;
            };
            let artwork = artwork::worker(events.clone(), artwork::read);
            loop {
                if stop.load(Ordering::Acquire) {
                    return;
                }
                if let Ok(manager) = Watch::new(&events) {
                    let mut state = State {
                        key: Key::default(),
                        active: None,
                        watch: manager,
                        events: &events,
                        hwnd: handle as HWND,
                        out: &out,
                        artwork: &artwork,
                    };
                    state.select(true);
                    for msg in &rx {
                        if stop.load(Ordering::Acquire) || matches!(msg, Message::Stop) {
                            return;
                        }
                        state.process(msg);
                    }
                    return;
                }
                // Windows may still be starting its media service at logon.
                if matches!(
                    rx.recv_timeout(Duration::from_secs(5)),
                    Ok(Message::Stop) | Err(mpsc::RecvTimeoutError::Disconnected)
                ) {
                    return;
                }
            }
        })?;
        Ok(Self {
            tx,
            updates,
            stopping,
            thread: Some(thread),
        })
    }

    pub fn control(&self, intent: Intent) {
        let _ = self.tx.send(Message::Control(intent));
    }

    pub fn refresh(&self) {
        let _ = self.tx.send(Message::Refresh);
    }
}

impl Drop for Adapter {
    fn drop(&mut self) {
        // WM_DESTROY joins the only thread that can PostMessage to this HWND.
        // Async metadata and decoding can only send to its now-closed channel.
        self.stopping.store(true, Ordering::Release);
        let _ = self.tx.send(Message::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Apartment;

impl Apartment {
    fn new() -> Result<Self> {
        // SAFETY: fresh worker thread, balanced by Drop on the same thread
        // after the WinRT objects local to this worker have been released.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

struct Watch {
    manager: Manager,
    current: i64,
    sessions: Option<i64>,
}

impl Watch {
    fn new(events: &Sender<Message>) -> Result<Self> {
        let manager = Manager::RequestAsync()?.join()?;
        let tx = events.clone();
        let current = manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send(Message::Select);
            Ok(())
        }))?;
        let tx = events.clone();
        let mut watch = Self {
            manager,
            current,
            sessions: None,
        };
        watch.sessions = Some(watch.manager.SessionsChanged(&TypedEventHandler::new(
            move |_, _| {
                let _ = tx.send(Message::Select);
                Ok(())
            },
        ))?);
        Ok(watch)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.manager.RemoveCurrentSessionChanged(self.current);
        if let Some(token) = self.sessions {
            let _ = self.manager.RemoveSessionsChanged(token);
        }
    }
}

struct Active {
    session: Session,
    track: i64,
    playback: Option<i64>,
    media: Media,
}

impl Active {
    fn new(session: Session, generation: u64, events: &Sender<Message>) -> Result<Self> {
        let tx = events.clone();
        let track = session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send(Message::Track(generation));
            Ok(())
        }))?;
        let tx = events.clone();
        let mut active = Self {
            session,
            track,
            playback: None,
            media: Media {
                title: title(""),
                artist: None,
                playback: Playback::Paused,
                supported: vec![],
            },
        };
        active.playback = Some(active.session.PlaybackInfoChanged(&TypedEventHandler::new(
            move |_, _| {
                let _ = tx.send(Message::Playback(generation));
                Ok(())
            },
        ))?);
        Ok(active)
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.track);
        if let Some(token) = self.playback {
            let _ = self.session.RemovePlaybackInfoChanged(token);
        }
    }
}

fn title(text: &str) -> String {
    if text.trim().is_empty() {
        "Unknown title".into()
    } else {
        text.trim().into()
    }
}

#[derive(Default)]
struct Controls {
    playing: bool,
    previous: bool,
    play: bool,
    pause: bool,
    toggle: bool,
    next: bool,
}

impl Controls {
    fn read(session: &Session) -> Result<Self> {
        let info = session.GetPlaybackInfo()?;
        let c = info.Controls()?;
        Ok(Self {
            playing: info.PlaybackStatus()? == Status::Playing,
            previous: c.IsPreviousEnabled().unwrap_or(false),
            play: c.IsPlayEnabled().unwrap_or(false),
            pause: c.IsPauseEnabled().unwrap_or(false),
            toggle: c.IsPlayPauseToggleEnabled().unwrap_or(false),
            next: c.IsNextEnabled().unwrap_or(false),
        })
    }

    fn allows(&self, command: Transport) -> bool {
        match command {
            Transport::Previous => self.previous,
            Transport::Next => self.next,
            Transport::Play => !self.playing && (self.play || self.toggle),
            Transport::Pause => self.playing && (self.pause || self.toggle),
        }
    }

    fn apply(&self, media: &mut Media) {
        use Transport::*;
        media.playback = if self.playing {
            Playback::Playing
        } else {
            Playback::Paused
        };
        media.supported = [Previous, Play, Pause, Next]
            .into_iter()
            .filter(|&c| self.allows(c))
            .collect();
    }

    fn send(&self, session: &Session, command: Transport) -> Result<()> {
        match command {
            Transport::Previous => session.TrySkipPreviousAsync(),
            Transport::Next => session.TrySkipNextAsync(),
            Transport::Play if self.play => session.TryPlayAsync(),
            Transport::Pause if self.pause => session.TryPauseAsync(),
            _ => session.TryTogglePlayPauseAsync(),
        }?
        .when(|_| {}) // PlaybackInfoChanged remains authoritative, even on failure.
    }
}

fn permitted(
    intent: Intent,
    generation: u64,
    controls: &Controls,
    still_selected: impl FnOnce() -> bool,
) -> bool {
    intent.generation == generation && controls.allows(intent.command) && still_selected()
}

struct State<'a> {
    key: Key,
    active: Option<Active>,
    watch: Watch,
    events: &'a Sender<Message>,
    hwnd: HWND,
    out: &'a Sender<Update>,
    artwork: &'a Sender<(Key, Properties)>,
}

impl State<'_> {
    fn publish(&self, update: Update) {
        if self.out.send(update).is_ok() {
            // SAFETY: the HWND outlives the adapter. No pointer or payload
            // crosses the Windows queue. The UI owns the receiving end.
            unsafe { PostMessageW(self.hwnd, CHANGED, 0, 0) };
        }
    }

    fn snapshot(&self) {
        self.publish(Update::Snapshot(
            self.key,
            self.active.as_ref().map(|a| a.media.clone()),
        ));
    }

    fn select(&mut self, force: bool) {
        let current = self.watch.manager.GetCurrentSession().ok();
        if self.active.as_ref().map(|a| &a.session) != current.as_ref() {
            self.key.generation += 1;
            self.key.revision = 0;
            self.active = None;
            self.active =
                current.and_then(|s| Active::new(s, self.key.generation, self.events).ok());
        } else if !force {
            return;
        }
        if let Some(active) = &mut self.active {
            Controls::read(&active.session)
                .unwrap_or_default()
                .apply(&mut active.media);
            self.track();
        } else {
            self.snapshot();
        }
    }

    fn track(&mut self) {
        let Some(active) = &mut self.active else {
            return;
        };
        self.key.revision += 1;
        let key = self.key;
        let tx = self.events.clone();
        active.media.title = title("");
        active.media.artist = None;
        let _ = active.session.TryGetMediaPropertiesAsync().and_then(|op| {
            op.when(move |result| {
                let _ = tx.send(Message::Metadata(key, result.ok()));
            })
        });
        // Invalidate the previous cover immediately even if a provider stalls.
        self.snapshot();
    }

    fn process(&mut self, message: Message) {
        match message {
            Message::Select => self.select(false),
            Message::Refresh => self.select(true),
            Message::Track(g) if g == self.key.generation => self.track(),
            Message::Playback(g) if g == self.key.generation => {
                if let Some(active) = &mut self.active {
                    Controls::read(&active.session)
                        .unwrap_or_default()
                        .apply(&mut active.media);
                    self.snapshot();
                }
            }
            Message::Metadata(key, Some(props)) if key == self.key => {
                if let Some(active) = &mut self.active {
                    active.media.title =
                        title(&props.Title().unwrap_or_default().to_string_lossy());
                    let artist = props.Artist().unwrap_or_default().to_string_lossy();
                    active.media.artist = (!artist.trim().is_empty()).then(|| artist.trim().into());
                    self.snapshot();
                    let _ = self.artwork.send((key, props));
                }
            }
            Message::Cover(key, pixels) if key == self.key => {
                self.publish(Update::Cover(key, pixels))
            }
            Message::Control(intent) => {
                if let Some(active) = &self.active
                    && let Ok(controls) = Controls::read(&active.session)
                    // Session Eq uses COM identity. Two browser tabs can share an app ID.
                    && permitted(intent, self.key.generation, &controls, || {
                        self.watch.manager.GetCurrentSession().as_ref().ok() == Some(&active.session)
                    })
                {
                    let _ = controls.send(&active.session, intent.command);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_intent_cannot_target_either_player() {
        let previous = Intent {
            generation: 1,
            command: Transport::Play,
        };
        let current = Intent {
            generation: 2,
            ..previous
        };
        let controls = Controls {
            toggle: true,
            ..Default::default()
        };
        assert!(!permitted(previous, 1, &controls, || false));
        assert!(!permitted(previous, 2, &controls, || true));
        assert!(permitted(current, 2, &controls, || true));
        assert!(!controls.allows(Transport::Pause));
        assert!(!controls.allows(Transport::Next));
        assert!(
            !Controls {
                playing: true,
                ..controls
            }
            .allows(Transport::Play)
        );
    }

    #[test]
    fn fallback_title_covers_blank_and_missing_properties() {
        assert_eq!(title("   "), "Unknown title");
        assert_eq!(title(""), "Unknown title");
        assert_eq!(title("  Session  "), "Session");
    }
}
