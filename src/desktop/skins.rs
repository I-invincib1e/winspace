//! Fixed local paths only. The worker owns file I/O and sends whole snapshots.
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::sync::{
    Arc,
    mpsc::{self, Receiver, Sender},
};
use std::thread::{self, JoinHandle};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL, WM_APP};
use windows_sys::core::w;

use crate::skin::{Preset, Skin};

pub const CHANGED: u32 = WM_APP + 4;
const DEBOUNCE_MS: u32 = 140;
const MAX_BYTES: u64 = 64 * 1024;

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub preset: Preset,
    pub skin: Skin,
    pub error: Option<String>,
}

pub enum Request {
    Select(Preset),
    Restore,
    Stop,
}

fn location() -> io::Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| io::Error::other("LOCALAPPDATA is unavailable"))?;
    Ok(base.join("INVIsland").join("skins"))
}

fn path(root: &Path, preset: Preset) -> PathBuf {
    root.join(preset.folder()).join("skin.toml")
}

fn seed(root: &Path) -> io::Result<()> {
    for preset in Preset::ALL {
        let file = path(root, preset);
        fs::create_dir_all(file.parent().unwrap())?;
        match File::create_new(&file) {
            Ok(mut output) => output.write_all(preset.source().as_bytes())?,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn read(path: &Path) -> io::Result<String> {
    let mut text = String::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > MAX_BYTES {
        return Err(io::Error::other("file exceeds 64 KiB"));
    }
    Ok(text)
}

fn replace(path: &Path, text: &str) -> io::Result<()> {
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = File::create_new(&temp)?;
    let result = file.write_all(text.as_bytes());
    drop(file);
    if let Err(e) = result.and_then(|_| fs::rename(&temp, path)) {
        let _ = fs::remove_file(temp);
        return Err(e);
    }
    Ok(())
}

fn restore(root: &Path) -> io::Result<()> {
    let preset = Preset::Obsidian;
    let file = path(root, preset);
    fs::create_dir_all(root.join(preset.folder()))?;
    if file.try_exists()? && read(&file).as_deref().ok() != Some(preset.source()) {
        // Never overwrite an earlier recovery copy. Preserve even non-UTF8 input.
        let mut input = File::open(&file)?;
        for n in 1.. {
            let backup = file.with_extension(format!("toml.bak.{n}"));
            match File::create_new(backup) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                output => {
                    io::copy(&mut input, &mut output?)?;
                    break;
                }
            }
        }
    }
    replace(&file, preset.source())?;
    replace(&root.join("active.txt"), preset.folder())
}

impl Snapshot {
    fn load(&mut self, root: &Path) -> Result<(), String> {
        let selected = match read(&root.join("active.txt")) {
            Ok(s) => Preset::ALL
                .into_iter()
                .find(|p| p.folder() == s.trim())
                .ok_or("active.txt must contain Obsidian or Monochrome")?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Preset::Obsidian,
            Err(e) => return Err(format!("active.txt — {e}")),
        };
        self.preset = selected;
        let text = read(&path(root, selected)).map_err(|e| format!("skin.toml — {e}"))?;
        self.skin = Skin::parse(&text)?;
        Ok(())
    }

    fn reload(&mut self, root: &Path) {
        self.error = self.load(root).err();
    }
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

pub fn open_folder(hwnd: HWND) -> io::Result<()> {
    let folder = wide(&location()?);
    // SAFETY: only the fixed application directory is passed to the shell.
    let result = unsafe {
        ShellExecuteW(
            hwnd,
            w!("open"),
            folder.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize <= 32 {
        return Err(io::Error::other("Unable to open skin folder"));
    }
    Ok(())
}

struct Changes(HANDLE);

impl Drop for Changes {
    fn drop(&mut self) {
        unsafe { FindCloseChangeNotification(self.0) };
    }
}

fn watch(
    root: &Path,
    signal: &OwnedHandle,
    requests: Receiver<Request>,
    publish: impl Fn(Snapshot),
) -> io::Result<()> {
    seed(root)?;
    // SAFETY: the two handles outlive every wait. Re-arm before reading so a
    // rename or new save during parsing triggers another complete snapshot.
    let change = unsafe {
        FindFirstChangeNotificationW(
            wide(root).as_ptr(),
            1,
            FILE_NOTIFY_CHANGE_LAST_WRITE
                | FILE_NOTIFY_CHANGE_FILE_NAME
                | FILE_NOTIFY_CHANGE_DIR_NAME
                | FILE_NOTIFY_CHANGE_SIZE,
        )
    };
    if change == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let changes = Changes(change);
    let handles = [signal.as_raw_handle(), changes.0];
    let mut snapshot = Snapshot::default();
    snapshot.reload(root);
    publish(snapshot.clone());
    let mut delay = INFINITE;
    loop {
        let status = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, delay) };
        match status {
            WAIT_OBJECT_0 => {
                for request in requests.try_iter() {
                    let result = match request {
                        Request::Stop => return Ok(()),
                        Request::Select(preset) => {
                            replace(&root.join("active.txt"), preset.folder())
                        }
                        Request::Restore => restore(root),
                    };
                    if let Err(error) = result {
                        snapshot.error = Some(format!("Skin folder — {error}"));
                    } else {
                        snapshot.reload(root);
                    }
                    publish(snapshot.clone());
                }
            }
            WAIT_TIMEOUT => {
                let previous = snapshot.clone();
                snapshot.reload(root);
                if snapshot != previous {
                    publish(snapshot.clone());
                }
                delay = INFINITE;
            }
            n if n == WAIT_OBJECT_0 + 1 => {
                if unsafe { FindNextChangeNotification(changes.0) } == 0 {
                    return Err(io::Error::last_os_error());
                }
                delay = DEBOUNCE_MS;
            }
            _ => return Err(io::Error::last_os_error()),
        }
    }
}

pub struct Loader {
    pub updates: Receiver<Snapshot>,
    requests: Sender<Request>,
    signal: Arc<OwnedHandle>,
    thread: Option<JoinHandle<()>>,
}

impl Loader {
    pub fn start(hwnd: HWND) -> io::Result<Self> {
        Self::at(hwnd, location()?)
    }

    fn at(hwnd: HWND, root: PathBuf) -> io::Result<Self> {
        let event = unsafe { CreateEventW(null(), 0, 0, null()) };
        if event.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a successful CreateEvent returns a new, owned kernel handle.
        let signal = Arc::new(unsafe { OwnedHandle::from_raw_handle(event) });
        let wake = signal.clone();
        let (requests, rx) = mpsc::channel();
        let (tx, updates) = mpsc::channel();
        let handle = hwnd as isize;
        let thread = thread::Builder::new().name("skins".into()).spawn(move || {
            let publish = |value| {
                if tx.send(value).is_ok() && handle != 0 {
                    unsafe { PostMessageW(handle as HWND, CHANGED, 0, 0) };
                }
            };
            if let Err(e) = watch(&root, &wake, rx, publish) {
                publish(Snapshot {
                    error: Some(format!("Skin folder — {e}")),
                    ..Snapshot::default()
                });
            }
        })?;
        Ok(Self {
            updates,
            requests,
            signal,
            thread: Some(thread),
        })
    }

    pub fn request(&self, request: Request) {
        let _ = self.requests.send(request);
        unsafe { SetEvent(self.signal.as_raw_handle()) };
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        // No posts can outlive the HWND.
        self.request(Request::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;
    use std::time::{Duration, Instant};

    #[test]
    #[ignore = "requires target/m4-local.mp4, temporarily publishes a silent Windows media session"]
    fn local_playback_timer_and_reload() -> windows::core::Result<()> {
        local_session(true)
    }

    #[test]
    #[ignore = "requires target/m4-local.mp4, works without a shared Windows desktop"]
    fn isolated_local_playback() -> windows::core::Result<()> {
        local_session(false)
    }

    fn local_session(shared_desktop: bool) -> windows::core::Result<()> {
        use super::super::{
            Uptime,
            controller::Controller,
            media::{Adapter, Update},
        };
        use inv_island::{Event, TimerAction, View};
        use windows::{
            Media::{
                Core::MediaSource, MediaPlaybackStatus, MediaPlaybackType, Playback::MediaPlayer,
            },
            Storage::StorageFile,
            Win32::System::WinRT::*,
            core::HSTRING,
        };
        struct Apartment;
        impl Drop for Apartment {
            fn drop(&mut self) {
                unsafe { RoUninitialize() }
            }
        }
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        let _apartment = Apartment;
        let file = std::env::current_dir()
            .unwrap()
            .join("target")
            .join("m4-local.mp4");
        let source = StorageFile::GetFileFromPathAsync(&HSTRING::from(file.as_os_str()))?.join()?;
        let root = std::env::temp_dir().join(format!(
            "inv-local-test-{}-{shared_desktop}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        let loader = Loader::at(null_mut(), root.clone()).unwrap();
        let mut ui = Controller::new();
        ui.appearance = loader.updates.recv_timeout(Duration::from_secs(2)).unwrap();
        let adapter = shared_desktop.then(|| Adapter::start(null_mut()).unwrap());
        let player = MediaPlayer::new()?;
        player.SetIsMuted(true)?;
        player.CommandManager()?.SetIsEnabled(false)?;
        player.SetSource(&MediaSource::CreateFromStorageFile(&source)?)?;
        let controls = player.SystemMediaTransportControls()?;
        let display = controls.DisplayUpdater()?;
        display.SetType(MediaPlaybackType::Music)?;
        display
            .MusicProperties()?
            .SetTitle(&"INV local test".into())?;
        display.Update()?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        player.Play()?;
        controls.SetIsEnabled(shared_desktop)?;
        controls.SetPlaybackStatus(MediaPlaybackStatus::Playing)?;
        if let Some(adapter) = &adapter {
            let deadline = Instant::now() + Duration::from_secs(6);
            while let Ok(update) = adapter
                .updates
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                if matches!(&update, Update::Snapshot(_,Some(m)) if m.title=="INV local test") {
                    ui.receive(&Uptime, update);
                    break;
                }
            }
            assert!(
                matches!(ui.model.view(), View::Music(_)),
                "Windows did not select the test session"
            );
        } else {
            // On a private desktop the global session broker may be absent.
            // Exercise local playback and the UI with the player's own metadata.
            let title = display.MusicProperties()?.Title()?.to_string_lossy();
            ui.receive(
                &Uptime,
                Update::Snapshot(
                    super::super::media::Key::default(),
                    Some(inv_island::Media {
                        title,
                        artist: None,
                        playback: inv_island::Playback::Playing,
                        supported: vec![],
                    }),
                ),
            );
        }
        ui.model.dispatch(&Uptime, Event::Timer(TimerAction::Start));
        replace(&path(&root, Preset::Obsidian), Preset::Monochrome.source()).unwrap();
        ui.appearance = loader.updates.recv_timeout(Duration::from_secs(1)).unwrap();
        thread::sleep(Duration::from_millis(1200));
        ui.model.dispatch(&Uptime, Event::Tick);
        ui.refresh("");
        let elapsed = player.PlaybackSession()?.Position()?.Duration / 10000;
        assert!(elapsed > 0);
        assert_eq!(ui.appearance.skin.name, "Monochrome");
        assert!(
            matches!(ui.model.view(),View::MusicAndFocus(m,t) if m.title=="INV local test" && t.seconds<1500)
        );
        println!("Local playback {elapsed} ms, countdown advanced, Monochrome applied");
        controls.SetIsEnabled(false)?;
        player.Close()?;
        drop(adapter);
        drop(loader);
        fs::remove_dir_all(root).unwrap();
        Ok(())
    }

    #[test]
    fn replacement_saves_live_errors_restart_and_recovery() {
        let root = std::env::temp_dir().join(format!("inv-skin-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let active = path(&root, Preset::Obsidian);
        let get = |loader: &Loader| loader.updates.recv_timeout(Duration::from_secs(2)).unwrap();
        let loader = Loader::at(null_mut(), root.clone()).unwrap();
        let initial = get(&loader);
        assert!(initial.error.is_none());
        assert_eq!(initial.skin, Skin::default());
        let start = Instant::now();
        for i in 1..=4 {
            replace(
                &active,
                &Preset::Obsidian
                    .source()
                    .replace("offset_x = 0", &format!("offset_x = {i}")),
            )
            .unwrap();
        }
        let current = get(&loader);
        println!("Four replacement saves applied in {:?}", start.elapsed());
        assert!(start.elapsed() < Duration::from_secs(1));
        assert_eq!(current.skin.offset_x, 4);
        fs::write(&active, "broken = [").unwrap();
        let invalid = get(&loader);
        assert_eq!(invalid.skin, current.skin);
        assert!(invalid.error.unwrap().contains("Line"));
        drop(loader);
        let loader = Loader::at(null_mut(), root.clone()).unwrap();
        let fallback = get(&loader);
        assert_eq!(fallback.skin, Skin::default());
        assert!(fallback.error.is_some());
        assert_eq!(read(&active).unwrap(), "broken = [");
        loader.request(Request::Select(Preset::Monochrome));
        assert_eq!(get(&loader).skin.name, "Monochrome");
        loader.request(Request::Restore);
        let restored = get(&loader);
        assert_eq!(restored.skin, Skin::default());
        assert!(restored.error.is_none());
        assert_eq!(
            read(&active.with_extension("toml.bak.1")).unwrap(),
            "broken = ["
        );
        fs::write(&active, "invalid").unwrap();
        assert!(get(&loader).error.is_some());
        fs::write(&active, Preset::Obsidian.source()).unwrap();
        assert!(get(&loader).error.is_none());
        drop(loader);
        fs::remove_dir_all(root).unwrap();
    }
}
