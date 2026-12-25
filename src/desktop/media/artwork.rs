use windows::Graphics::Imaging::*;
use windows::Storage::Streams::IRandomAccessStream;
use windows::core::{Interface, Result};

use super::{Apartment, EDGE, Key, Message, Pixels, Properties, Sender, mpsc, thread};

// WinRT marks the properties object agile. Only owned BGRA bytes reach the UI.
// This worker owns no HWND or subscriptions. On shutdown a blocked stream can
// finish independently, and sending to the dropped receiver simply fails.
pub(super) fn worker<T: Send + 'static>(
    events: Sender<Message>,
    read: impl Fn(&T) -> Result<Option<Pixels>> + Send + 'static,
) -> Sender<(Key, T)> {
    let (tx, rx) = mpsc::channel::<(Key, T)>();
    let _ = thread::Builder::new()
        .name("artwork".into())
        .spawn(move || {
            let Ok(_apartment) = Apartment::new() else {
                return;
            };
            while let Ok(first) = rx.recv() {
                let (key, props) = rx.try_iter().last().unwrap_or(first);
                if let Ok(Some(pixels)) = read(&props)
                    && events.send(Message::Cover(key, pixels)).is_err()
                {
                    break;
                }
            }
        });
    tx
}

pub(super) fn read(properties: &Properties) -> Result<Option<Pixels>> {
    let stream = properties.Thumbnail()?.OpenReadAsync()?.join()?;
    decode(&stream.cast()?)
}

fn decode(stream: &IRandomAccessStream) -> Result<Option<Pixels>> {
    if stream.Size()? > 16 * 1024 * 1024 {
        return Ok(None);
    }
    let decoder = BitmapDecoder::CreateAsync(stream)?.join()?;
    let (w, h) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
    if w.min(h) == 0 || w.max(h) > 8192 || w * h > 24_000_000 {
        return Ok(None);
    }
    let edge = EDGE as u32;
    let width = w * edge / w.min(h);
    let height = h * edge / w.min(h);
    if width.max(height) > 4096 {
        return Ok(None);
    }
    let transform = BitmapTransform::new()?;
    transform.SetScaledWidth(width)?;
    transform.SetScaledHeight(height)?;
    transform.SetBounds(BitmapBounds {
        X: (width - edge) / 2,
        Y: (height - edge) / 2,
        Width: edge,
        Height: edge,
    })?;
    let data = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )?
        .join()?
        .DetachPixelData()?;
    Ok((data.len() == EDGE * EDGE * 4).then(|| Pixels::from(&data[..])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Storage::Streams::InMemoryRandomAccessStream;

    #[test]
    fn exit_during_pending_artwork_read() {
        use std::time::{Duration, Instant};
        const CHILD: &str = "INV_TEST_ARTWORK_CHILD";
        if std::env::var_os(CHILD).is_some() {
            // Same worker and notification channel as production. The stand-in
            // stream never returns, so the test process must exit without it.
            let adapter = super::super::Adapter::start(std::ptr::null_mut()).unwrap();
            let (started, waiting) = mpsc::sync_channel(0);
            let jobs = worker(adapter.tx.clone(), move |_: &()| {
                started.send(()).unwrap();
                loop {
                    thread::park();
                }
            });
            jobs.send((Key::default(), ())).unwrap();
            waiting.recv_timeout(Duration::from_secs(3)).unwrap();
            drop(jobs);
            drop(adapter);
            return;
        }
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("exit_during_pending_artwork_read")
            .env(CHILD, "1")
            .spawn()
            .unwrap();
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            if start.elapsed() > Duration::from_secs(5) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("shutdown blocked on a thumbnail read");
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn invalid_image_fails_without_publishing_pixels() -> Result<()> {
        let _apartment = Apartment::new()?;
        let stream = InMemoryRandomAccessStream::new()?;
        stream.SetSize(128)?;
        assert!(decode(&stream.cast()?).unwrap_or(None).is_none());
        Ok(())
    }
}
