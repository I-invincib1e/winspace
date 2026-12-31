//! WASAPI push-to-talk capture and WAV/TTS output (Agent 1).

use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering},
    mpsc::{self, SyncSender},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Foundation::TypedEventHandler;
use windows::Media::Core::MediaSource;
use windows::Media::Playback::{MediaPlayer, MediaPlayerFailedEventArgs};
use windows::Media::SpeechSynthesis::{SpeechSynthesisStream, SpeechSynthesizer};
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::{E_POINTER, RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT};
use windows::Win32::System::Com::*;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::{Error, GUID, HSTRING, Ref, Result as WinResult};

use super::{AUDIO_SAMPLE_RATE, AudioClip, MAX_AUDIO_SECS};

/// Strict maximum mono 16 kHz PCM samples retained for a single recording (30 s).
pub const MAX_AUDIO_SAMPLES: usize = (AUDIO_SAMPLE_RATE as usize) * (MAX_AUDIO_SECS as usize);
const EXTENSIBLE_TAG: u16 = 0xFFFE;
const SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);

#[derive(Clone, Copy)]
struct AudioFmt {
    rate: u32,
    ch: u16,
    align: u16,
    is_float: bool,
}

struct ComGuard(bool);
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Matches S_OK/S_FALSE CoInitializeEx on this thread.
            unsafe { CoUninitialize() };
        }
    }
}
fn init_com_mta() -> Result<ComGuard, String> {
    // SAFETY: Initializes COM MTA on current thread; ComGuard balances S_OK/S_FALSE.
    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if hr == S_OK || hr == S_FALSE {
        Ok(ComGuard(true))
    } else if hr == RPC_E_CHANGED_MODE {
        Ok(ComGuard(false))
    } else {
        Err(format!("COM init: {}", Error::from_hresult(hr)))
    }
}

struct RoGuard;
impl Drop for RoGuard {
    fn drop(&mut self) {
        // SAFETY: Balances RoInitialize on the scoped TTS worker thread.
        unsafe { RoUninitialize() };
    }
}

struct CoMemFmt(*mut WAVEFORMATEX);
impl Drop for CoMemFmt {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Pointer allocated by IAudioClient::GetMixFormat via CoTaskMemAlloc.
            unsafe { CoTaskMemFree(Some(self.0.cast())) };
        }
    }
}

type CaptureThread = JoinHandle<Result<(Vec<i16>, f32), String>>;

/// Push-to-talk WASAPI capture session running on a dedicated COM worker thread.
pub struct MicRecorder {
    stop_flag: Arc<AtomicBool>,
    cancel_flag: Arc<AtomicBool>,
    rms_bits: Arc<AtomicU32>,
    thread: Option<CaptureThread>,
}

impl MicRecorder {
    /// Starts capturing from the default console input device in memory.
    pub fn start() -> Result<Self, String> {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let rms_bits = Arc::new(AtomicU32::new(0.0_f32.to_bits()));
        let (tx, rx) = mpsc::sync_channel::<Result<(), String>>(1);
        let (s, c, r) = (stop_flag.clone(), cancel_flag.clone(), rms_bits.clone());
        let handle = thread::Builder::new()
            .name("assistant-mic".into())
            .spawn(move || capture_worker(&s, &c, &r, &tx))
            .map_err(|e| format!("spawn mic thread: {e}"))?;
        match rx.recv() {
            Ok(Ok(())) => Ok(Self {
                stop_flag,
                cancel_flag,
                rms_bits,
                thread: Some(handle),
            }),
            Ok(Err(e)) => {
                let _ = handle.join();
                Err(e)
            }
            Err(_) => {
                let _ = handle.join();
                Err("capture thread exited during startup".into())
            }
        }
    }

    /// Aborts capture without returning an audio clip.
    pub fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::Release);
        self.stop_flag.store(true, Ordering::Release);
        self.rms_bits.store(0.0_f32.to_bits(), Ordering::Release);
    }

    /// Latest normalized root-mean-square amplitude (`0.0..=1.0`) for UI metering.
    pub fn rms(&self) -> f32 {
        f32::from_bits(self.rms_bits.load(Ordering::Acquire))
    }

    /// Stops capture cleanly and returns an in-memory 16 kHz mono WAV clip.
    pub fn stop(mut self) -> Result<AudioClip, String> {
        self.stop_flag.store(true, Ordering::Release);
        let h = self.thread.take().ok_or("recorder already stopped")?;
        let res = h.join().map_err(|_| "capture thread panicked")?;
        if self.cancel_flag.load(Ordering::Acquire) {
            return Err("recording cancelled".into());
        }
        let (samples, peak) = res?;
        Ok(build_audio_clip(samples, peak))
    }
}

impl Drop for MicRecorder {
    fn drop(&mut self) {
        if let Some(h) = self.thread.take() {
            self.cancel();
            let _ = h.join();
        }
    }
}

fn activate_client(flow: EDataFlow) -> WinResult<IAudioClient> {
    // SAFETY: Caller holds an active COM apartment on this thread.
    unsafe {
        let enum_: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        enum_
            .GetDefaultAudioEndpoint(flow, eConsole)?
            .Activate(CLSCTX_ALL, None)
    }
}

fn open_capture() -> Result<(IAudioClient, IAudioCaptureClient, AudioFmt), String> {
    let client = activate_client(eCapture).map_err(|e| format!("mic endpoint: {e}"))?;
    // SAFETY: Valid IAudioClient; mix format freed via CoMemFmt.
    let mix = CoMemFmt(unsafe { client.GetMixFormat() }.map_err(|e| format!("GetMixFormat: {e}"))?);
    if mix.0.is_null() {
        return Err("null mix format".into());
    }
    // SAFETY: Valid WAVEFORMATEX; cbSize >= 22 implies 40-byte WAVEFORMATEXTENSIBLE.
    let base = unsafe { std::ptr::read_unaligned(mix.0) };
    let n = if base.wFormatTag == EXTENSIBLE_TAG && base.cbSize >= 22 {
        40
    } else {
        16
    };
    let fmt = parse_wfx_bytes(unsafe { std::slice::from_raw_parts(mix.0.cast::<u8>(), n) })?;
    // SAFETY: `mix.0` is valid WAVEFORMATEX; client started after Init.
    let cap: IAudioCaptureClient = (|| -> windows_core::Result<IAudioCaptureClient> {
        unsafe {
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, mix.0, None)?;
            let svc: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            Ok(svc)
        }
    })()
    .map_err(|e| format!("WASAPI capture start: {e}"))?;
    Ok((client, cap, fmt))
}

fn capture_worker(
    stop: &AtomicBool,
    cancel: &AtomicBool,
    rms_bits: &AtomicU32,
    init_tx: &SyncSender<Result<(), String>>,
) -> Result<(Vec<i16>, f32), String> {
    let _com = init_com_mta().inspect_err(|e| {
        let _ = init_tx.send(Err(e.clone()));
    })?;
    let (client, cap, fmt) = match open_capture() {
        Ok(v) => {
            let _ = init_tx.send(Ok(()));
            v
        }
        Err(e) => {
            let _ = init_tx.send(Err(e.clone()));
            return Err(e);
        }
    };
    let step = f64::from(fmt.rate) / f64::from(AUDIO_SAMPLE_RATE);
    let mut buf = Vec::new();
    let mut out = Vec::with_capacity(AUDIO_SAMPLE_RATE as usize * 4);
    let (mut pos, mut peak, mut err) = (0.0_f64, 0.0_f32, None);
    while !stop.load(Ordering::Acquire)
        && !cancel.load(Ordering::Acquire)
        && out.len() < MAX_AUDIO_SAMPLES
    {
        let prev = out.len();
        if let Err(e) = drain_capture(&cap, fmt, &mut buf, &mut pos, step, &mut out) {
            err = Some(format!("WASAPI capture: {e}"));
            break;
        }
        if out.len() > prev {
            let rms = compute_rms_i16(&out[prev..]);
            rms_bits.store(rms.to_bits(), Ordering::Release);
            peak = peak.max(rms);
        }
        if out.len() < MAX_AUDIO_SAMPLES {
            thread::sleep(Duration::from_millis(10));
        }
    }
    let _ = unsafe { client.Stop() }; // SAFETY: Started on this COM apartment.
    rms_bits.store(0.0_f32.to_bits(), Ordering::Release);
    if let Some(e) = err {
        return Err(e);
    }
    if !cancel.load(Ordering::Acquire) {
        drain_mono(&mut buf, &mut pos, step, &mut out, MAX_AUDIO_SAMPLES, true);
    }
    Ok((out, peak))
}

fn drain_capture(
    cap: &IAudioCaptureClient,
    fmt: AudioFmt,
    buf: &mut Vec<f32>,
    pos: &mut f64,
    step: f64,
    out: &mut Vec<i16>,
) -> WinResult<()> {
    // SAFETY: Valid IAudioCaptureClient; GetBuffer paired with ReleaseBuffer.
    unsafe {
        while out.len() < MAX_AUDIO_SAMPLES && cap.GetNextPacketSize()? > 0 {
            let (mut ptr, mut frames, mut flags) = (std::ptr::null_mut(), 0_u32, 0_u32);
            cap.GetBuffer(&mut ptr, &mut frames, &mut flags, None, None)?;
            if frames > 0 {
                if (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || ptr.is_null() {
                    buf.resize(buf.len() + frames as usize, 0.0);
                } else {
                    let bytes = std::slice::from_raw_parts(
                        ptr,
                        (frames as usize).saturating_mul(usize::from(fmt.align)),
                    );
                    push_raw_mono(buf, bytes, fmt.ch, fmt.is_float);
                }
                drain_mono(buf, pos, step, out, MAX_AUDIO_SAMPLES, false);
            }
            cap.ReleaseBuffer(frames)?;
        }
    }
    Ok(())
}

/// Encodes mono 16-bit PCM samples as an in-memory 44-byte header RIFF/WAVE clip.
pub fn encode_wav_i16_mono(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let count = samples.len().min((u32::MAX / 2) as usize);
    let data_bytes = (count * 2) as u32;
    let mut wav = Vec::with_capacity(44 + count * 2);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&36_u32.saturating_add(data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    let hdr = [
        16_u32,
        0x0001_0001,
        sample_rate,
        sample_rate.saturating_mul(2),
        0x0010_0002,
    ];
    for v in hdr {
        wav.extend_from_slice(&v.to_le_bytes());
    }
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in &samples[..count] {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

/// Downmixes interleaved `f32` frames and resamples smoothly to 16 kHz mono `i16`.
pub fn resample_pcm_to_16k_mono(samples: &[f32], src_rate: u32, channels: u16) -> Vec<i16> {
    if src_rate == 0 || channels == 0 || samples.is_empty() {
        return Vec::new();
    }
    let ch = usize::from(channels);
    let mut buf = Vec::with_capacity(samples.len() / ch);
    for frame in samples.chunks_exact(ch) {
        let sum: f32 = frame
            .iter()
            .map(|&v| if v.is_finite() { v } else { 0.0 })
            .sum();
        buf.push(sum / f32::from(channels));
    }
    let (mut pos, mut out) = (0.0_f64, Vec::new());
    let step = f64::from(src_rate) / f64::from(AUDIO_SAMPLE_RATE);
    drain_mono(&mut buf, &mut pos, step, &mut out, usize::MAX, true);
    out
}

/// Computes normalized root-mean-square amplitude (`0.0..=1.0`) for mono `i16` PCM.
pub fn compute_rms_i16(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| (f64::from(s) / 32768.0).powi(2))
        .sum();
    (sum_sq / (samples.len() as f64)).sqrt() as f32
}

fn build_audio_clip(mut samples: Vec<i16>, peak_rms: f32) -> AudioClip {
    samples.truncate(MAX_AUDIO_SAMPLES);
    let duration_ms = ((samples.len() as u64 * 1000) / u64::from(AUDIO_SAMPLE_RATE)) as u32;
    let peak_rms = peak_rms.max(compute_rms_i16(&samples));
    let wav_bytes = encode_wav_i16_mono(&samples, AUDIO_SAMPLE_RATE);
    AudioClip {
        wav_bytes,
        duration_ms,
        peak_rms,
    }
}

fn push_raw_mono(buf: &mut Vec<f32>, bytes: &[u8], ch: u16, is_float: bool) {
    let stride = if is_float { 4 } else { 2 };
    let div = f32::from(ch);
    for frame in bytes.chunks_exact(usize::from(ch) * stride) {
        let mut sum = 0.0_f32;
        for c in frame.chunks_exact(stride) {
            sum += if is_float {
                let v = f32::from_le_bytes([c[0], c[1], c[2], c[3]]);
                if v.is_finite() { v } else { 0.0 }
            } else {
                f32::from(i16::from_le_bytes([c[0], c[1]])) / 32768.0
            };
        }
        buf.push(sum / div);
    }
}

fn drain_mono(
    buf: &mut Vec<f32>,
    pos: &mut f64,
    step: f64,
    out: &mut Vec<i16>,
    max: usize,
    tail: bool,
) {
    while out.len() < max && *pos < buf.len() as f64 {
        let i0 = pos.floor() as usize;
        if !tail && i0 + 1 >= buf.len() {
            break;
        }
        let i1 = (i0 + 1).min(buf.len() - 1);
        let s = buf[i0] + (buf[i1] - buf[i0]) * (*pos - i0 as f64) as f32;
        let c = if s.is_finite() {
            s.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        out.push((c * f32::from(i16::MAX)).round() as i16);
        *pos += step;
    }
    if tail {
        buf.clear();
        *pos = 0.0;
    } else {
        let used = (pos.floor() as usize).min(buf.len());
        if used > 0 {
            buf.drain(..used);
            *pos -= used as f64;
        }
    }
}

fn parse_wfx_bytes(b: &[u8]) -> Result<AudioFmt, String> {
    if b.len() < 16 {
        return Err("truncated PCM format".into());
    }
    let le16 = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    let le32 = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let (tag, ch, rate, align, bits) = (le16(0), le16(2), le32(4), le16(12), le16(14));
    if ch == 0 || rate == 0 {
        return Err("invalid audio format".into());
    }
    let sub = (tag == EXTENSIBLE_TAG && b.len() >= 40)
        .then(|| GUID::from_values(le32(24), le16(28), le16(30), b[32..40].try_into().unwrap()));
    let is_float = match (u32::from(tag), bits) {
        (WAVE_FORMAT_PCM, 16) => false,
        (WAVE_FORMAT_IEEE_FLOAT, 32) => true,
        (t, 16) if t == u32::from(EXTENSIBLE_TAG) && sub == Some(SUBTYPE_PCM) => false,
        (t, 32)
            if t == u32::from(EXTENSIBLE_TAG) && sub == Some(KSDATAFORMAT_SUBTYPE_IEEE_FLOAT) =>
        {
            true
        }
        _ => return Err(format!("unsupported PCM format tag={tag} bits={bits}")),
    };
    if usize::from(align) != usize::from(ch) * if is_float { 4 } else { 2 } {
        return Err("block alignment mismatch".into());
    }
    Ok(AudioFmt {
        rate,
        ch,
        align,
        is_float,
    })
}

fn parse_wav_pcm(wav: &[u8]) -> Result<(AudioFmt, &[u8]), String> {
    if wav.len() < 12 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err("invalid RIFF/WAVE header".into());
    }
    let (mut fmt, mut data, mut off) = (None, None, 12_usize);
    while off + 8 <= wav.len() {
        let size = u32::from_le_bytes(wav[off + 4..off + 8].try_into().unwrap()) as usize;
        let end = (off + 8)
            .checked_add(size)
            .filter(|&e| e <= wav.len())
            .ok_or("truncated WAV")?;
        if &wav[off..off + 4] == b"fmt " {
            fmt = Some(parse_wfx_bytes(&wav[off + 8..end])?);
        } else if &wav[off..off + 4] == b"data" {
            data = Some(&wav[off + 8..end]);
        }
        off = end.saturating_add(size & 1);
    }
    fmt.zip(data)
        .ok_or_else(|| "WAV missing fmt or data chunk".into())
}

/// Validates an in-memory RIFF/WAVE PCM clip and plays it via the default WASAPI render endpoint.
pub fn play_wav_bytes(wav: &[u8]) -> Result<(), String> {
    let (fmt, data) = parse_wav_pcm(wav)?;
    if data.len() < usize::from(fmt.align) {
        return Ok(());
    }
    let _com = init_com_mta()?;
    play_wasapi_pcm(fmt, data).map_err(|e| format!("WASAPI playback: {e}"))
}

fn play_wasapi_pcm(fmt: AudioFmt, data: &[u8]) -> WinResult<()> {
    let (align, total) = (usize::from(fmt.align), data.len() / usize::from(fmt.align));
    let wfx = WAVEFORMATEX {
        wFormatTag: if fmt.is_float {
            WAVE_FORMAT_IEEE_FLOAT as u16
        } else {
            WAVE_FORMAT_PCM as u16
        },
        nChannels: fmt.ch,
        nSamplesPerSec: fmt.rate,
        nBlockAlign: fmt.align,
        nAvgBytesPerSec: fmt.rate.saturating_mul(u32::from(fmt.align)),
        wBitsPerSample: if fmt.is_float { 32 } else { 16 },
        cbSize: 0,
    };
    let client = activate_client(eRender)?;
    let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    // SAFETY: `wfx` is a valid stack WAVEFORMATEX; client & render belong to this COM apartment.
    let (buf_frames, render): (u32, IAudioRenderClient) = unsafe {
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 1_000_000, 0, &wfx, None)?;
        (client.GetBufferSize()?, client.GetService()?)
    };
    let (mut written, mut started) = (0_usize, false);
    while written < total {
        let pad = if started {
            unsafe { client.GetCurrentPadding()? as usize }
        } else {
            0
        }; // SAFETY: Active client.
        let n = (buf_frames as usize)
            .saturating_sub(pad)
            .min(total - written);
        if n > 0 {
            // SAFETY: Valid render client; buffer released right after copying.
            unsafe {
                let dst = render.GetBuffer(n as u32)?;
                if !dst.is_null() {
                    std::ptr::copy_nonoverlapping(data[written * align..].as_ptr(), dst, n * align);
                }
                render.ReleaseBuffer(if dst.is_null() { 0 } else { n as u32 }, 0)?;
                if dst.is_null() {
                    return Err(Error::from_hresult(E_POINTER));
                }
                if !started {
                    client.Start()?;
                    started = true;
                }
            }
            written += n;
        } else {
            thread::sleep(Duration::from_millis(10));
        }
    }
    let wait_ms = (u64::from(buf_frames) * 1000) / u64::from(fmt.rate) + 2000;
    let deadline = Instant::now() + Duration::from_millis(wait_ms);
    // SAFETY: Valid IAudioClient.
    while Instant::now() < deadline && unsafe { client.GetCurrentPadding() }.unwrap_or(0) > 0 {
        thread::sleep(Duration::from_millis(10));
    }
    let _ = unsafe { client.Stop() }; // SAFETY: Valid client.
    Ok(())
}

/// Speaks `text` offline using Windows `SpeechSynthesizer` and WASAPI / `MediaPlayer` playback.
pub fn speak_text(text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Ok(());
    }
    thread::scope(|s| {
        s.spawn(|| speak_mta(text))
            .join()
            .map_err(|_| "TTS panicked".to_string())?
    })
}

fn speak_mta(text: &str) -> Result<(), String> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|e| format!("WinRT init: {e}"))?; // SAFETY: Scoped MTA thread.
    let _ro = RoGuard;
    let synth = SpeechSynthesizer::new().map_err(|e| format!("SpeechSynthesizer: {e}"))?;
    let stream = synth
        .SynthesizeTextToStreamAsync(&HSTRING::from(text))
        .and_then(|o| o.join())
        .map_err(|e| format!("TTS synthesis: {e}"))?;
    let res = match read_tts_bytes(&stream)
        .map_err(|e| format!("{e}"))
        .and_then(|w| play_wav_bytes(&w))
    {
        Ok(()) => Ok(()),
        Err(wasapi_err) => {
            let _ = stream.Seek(0);
            play_media_player(&stream).map_err(|mp| format!("{wasapi_err}; MediaPlayer: {mp}"))
        }
    };
    let _ = (stream.Close(), synth.Close());
    res
}

fn read_tts_bytes(stream: &SpeechSynthesisStream) -> WinResult<Vec<u8>> {
    let size = stream.Size()?;
    if size == 0 || size > 64 * 1024 * 1024 {
        return Ok(Vec::new());
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    let mut out = Vec::with_capacity(size as usize);
    while out.len() < size as usize {
        let n = reader
            .LoadAsync((size as usize - out.len()) as u32)?
            .join()? as usize;
        if n == 0 {
            break;
        }
        let off = out.len();
        out.resize(off + n, 0);
        reader.ReadBytes(&mut out[off..])?;
    }
    let _ = reader.Close();
    Ok(out)
}

fn play_media_player(stream: &SpeechSynthesisStream) -> Result<(), String> {
    let player = MediaPlayer::new().map_err(|e| format!("MediaPlayer: {e}"))?;
    let ct = stream
        .ContentType()
        .unwrap_or_else(|_| HSTRING::from("audio/wav"));
    let src = MediaSource::CreateFromStream(stream, &ct).map_err(|e| format!("{e}"))?;
    let (tx, rx) = mpsc::sync_channel::<Result<(), String>>(2);
    let tx_end = tx.clone();
    let t1 = player
        .MediaEnded(&TypedEventHandler::new(move |_, _| {
            let _ = tx_end.send(Ok(()));
            Ok(())
        }))
        .map_err(|e| format!("{e}"))?;
    let t2 = player
        .MediaFailed(&TypedEventHandler::new(
            move |_, a: Ref<'_, MediaPlayerFailedEventArgs>| {
                let m = a
                    .as_ref()
                    .and_then(|e| e.ErrorMessage().ok())
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                let _ = tx.send(Err(if m.is_empty() {
                    "MediaPlayer failed".into()
                } else {
                    m
                }));
                Ok(())
            },
        ))
        .map_err(|e| format!("{e}"))?;
    let res = player
        .SetSource(&src)
        .and_then(|()| player.Play())
        .map_err(|e| format!("{e}"))
        .and_then(|()| {
            rx.recv_timeout(Duration::from_secs(60))
                .map_err(|_| "MediaPlayer timed out".to_string())?
        });
    let _ = (
        player.RemoveMediaEnded(t1),
        player.RemoveMediaFailed(t2),
        src.Close(),
        player.Close(),
    );
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_layout_and_sizes_match_pcm_spec() {
        let wav = encode_wav_i16_mono(&[0_i16, 16384, -16384, i16::MAX], AUDIO_SAMPLE_RATE);
        assert_eq!(wav.len(), 52);
        assert_eq!(&wav[0..16], b"RIFF\x2c\x00\x00\x00WAVEfmt ");
        assert_eq!(&wav[16..24], [16, 0, 0, 0, 1, 0, 1, 0]);
        assert_eq!(&wav[24..36], [0x80, 0x3e, 0, 0, 0, 0x7d, 0, 0, 2, 0, 16, 0]);
        assert_eq!(&wav[36..44], b"data\x08\x00\x00\x00");
        let (fmt, data) = parse_wav_pcm(&wav).expect("valid WAV");
        assert_eq!((fmt.rate, fmt.ch, data.len()), (16_000, 1, 8));
        assert!(parse_wav_pcm(b"RIFF\x00\x00\x00\x00AVI ").is_err());
    }

    #[test]
    fn resample_48k_stereo_float_downmixes_and_clamps() {
        assert!(resample_pcm_to_16k_mono(&[], 48_000, 2).is_empty());
        assert!(resample_pcm_to_16k_mono(&[0.5], 0, 2).is_empty());
        let mut stereo = [0.5_f32; 960];
        stereo[0..2].copy_from_slice(&[2.0, 2.0]);
        stereo[6..8].copy_from_slice(&[-2.0, -2.0]);
        stereo[12..14].copy_from_slice(&[1.0, -1.0]);
        let mono = resample_pcm_to_16k_mono(&stereo, 48_000, 2);
        assert_eq!(mono.len(), 160);
        assert_eq!(mono[0], i16::MAX);
        assert_eq!(mono[1], -i16::MAX);
        assert_eq!(mono[2], 0);
        assert!((mono[3] - 16384).abs() <= 1);
    }

    #[test]
    fn rms_i16_handles_silence_empty_and_nonzero() {
        assert_eq!(compute_rms_i16(&[]), 0.0);
        assert_eq!(compute_rms_i16(&[0; 160]), 0.0);
        assert!((compute_rms_i16(&[16384; 160]) - 0.5).abs() < 1e-4);
        assert!(compute_rms_i16(&[i16::MIN; 8]) <= 1.0);
    }

    #[test]
    fn clip_enforces_strict_30s_sample_cap() {
        let clip = build_audio_clip(vec![1000_i16; MAX_AUDIO_SAMPLES + 8_000], 0.0);
        assert_eq!(clip.duration_ms, MAX_AUDIO_SECS * 1000);
        assert_eq!(clip.wav_bytes.len(), 44 + MAX_AUDIO_SAMPLES * 2);
        assert_eq!(
            u32::from_le_bytes(clip.wav_bytes[40..44].try_into().unwrap()) as usize,
            MAX_AUDIO_SAMPLES * 2
        );
        assert!(clip.peak_rms > 0.0);
    }
}
