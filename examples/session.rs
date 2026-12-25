//! Silent Windows SMTC test source. Pass a cover and two absolute paths to
//! local test videos for the M5 loop. Without videos only metadata is published.
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    use windows::Win32::System::WinRT::*;
    // SAFETY: this sample owns the apartment for the duration of run().
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let result = run();
    unsafe { RoUninitialize() };
    result
}

#[cfg(windows)]
fn run() -> windows::core::Result<()> {
    use windows::Foundation::TypedEventHandler;
    use windows::Media::{
        Core::MediaSource, MediaPlaybackStatus as Status, MediaPlaybackType, Playback::MediaPlayer,
        SystemMediaTransportControls as Controls, SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs as Args,
    };
    use windows::Storage::{StorageFile, Streams::RandomAccessStreamReference};
    use windows::core::{HSTRING, Result};

    fn track(controls: &Controls, name: &str, artwork: Option<&str>) -> Result<()> {
        let display = controls.DisplayUpdater()?;
        display.ClearAll()?;
        display.SetType(MediaPlaybackType::Music)?;
        let props = display.MusicProperties()?;
        props.SetTitle(&name.into())?;
        props.SetArtist(&"INV test".into())?;
        if let Some(path) = artwork {
            let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
            display.SetThumbnail(&RandomAccessStreamReference::CreateFromFile(&file)?)?;
        }
        display.Update()
    }

    fn video(player: &MediaPlayer, path: &str) -> Result<()> {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
        player.SetSource(&MediaSource::CreateFromStorageFile(&file)?)?;
        player.Play()
    }

    let player = MediaPlayer::new()?;
    let manager =
        windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?
            .join()?;
    player.CommandManager()?.SetIsEnabled(false)?;
    let clips: Vec<_> = std::env::args().skip(2).collect();
    let local = clips.len() == 2;
    if local {
        player.SetIsMuted(true)?;
        player.SetIsLoopingEnabled(true)?;
        video(&player, &clips[0])?;
    }
    let controls = player.SystemMediaTransportControls()?;
    controls.SetIsPlayEnabled(true)?;
    controls.SetIsPauseEnabled(true)?;
    controls.SetIsNextEnabled(true)?;
    controls.SetIsPreviousEnabled(false)?;
    let playback = player.clone();
    let handler = controls.ButtonPressed(&TypedEventHandler::<Controls, Args>::new(
        move |source, args| {
            let source = source.ok()?;
            match args.ok()?.Button()? {
                Button::Play => {
                    if local {
                        playback.Play()?;
                    }
                    source.SetPlaybackStatus(Status::Playing)?;
                    println!("play");
                }
                Button::Pause => {
                    if local {
                        playback.Pause()?;
                    }
                    source.SetPlaybackStatus(Status::Paused)?;
                    println!("pause");
                }
                Button::Next => {
                    if local {
                        video(&playback, &clips[1])?;
                        source.SetIsPreviousEnabled(true)?;
                    }
                    track(source, "Desktop B", None)?;
                    println!("next");
                }
                Button::Previous if local => {
                    video(&playback, &clips[0])?;
                    source.SetIsPreviousEnabled(false)?;
                    track(source, "Desktop A", None)?;
                    println!("previous");
                }
                _ => println!("unexpected button"),
            }
            Ok(())
        },
    ))?;
    let cover = std::env::args().nth(1);
    track(&controls, "Desktop A", cover.as_deref())?;
    controls.SetIsEnabled(true)?;
    controls.SetPlaybackStatus(Status::Playing)?;
    println!("ready");
    for line in std::io::stdin().lines().map_while(std::result::Result::ok) {
        match line.as_str() {
            "play" => {
                if local {
                    player.Play()?;
                }
                controls.SetPlaybackStatus(Status::Playing)?;
            }
            "pause" => {
                if local {
                    player.Pause()?;
                }
                controls.SetPlaybackStatus(Status::Paused)?;
            }
            "sample" if local => {
                let session = player.PlaybackSession()?;
                let playing = session.PlaybackState()?
                    == windows::Media::Playback::MediaPlaybackState::Playing;
                println!(
                    "sample {} {}",
                    playing,
                    session.Position()?.Duration / 10000
                );
            }
            "blank" => track(&controls, "", None)?,
            "cover" => track(&controls, "Desktop A", cover.as_deref())?,
            "report" => {
                if let Ok(s) = manager.GetCurrentSession() {
                    let props = s.TryGetMediaPropertiesAsync()?.join()?;
                    let name = props.Title()?.to_string_lossy();
                    println!(
                        "selected {}",
                        match name.as_str() {
                            "Desktop A" | "Desktop B" | "Browser Test" => name.as_str(),
                            _ => "other",
                        }
                    );
                } else {
                    println!("no selection");
                }
            }
            "quit" => break,
            _ => println!("play | pause | blank | cover | report | quit"),
        }
    }
    controls.RemoveButtonPressed(handler)?;
    controls.SetIsEnabled(false)?;
    player.Close()
}
