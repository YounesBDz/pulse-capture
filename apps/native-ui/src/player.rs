//! In-app MP4 thumbnail extractor & video player.
//! - Windows: 100% Native Media Foundation (`IMFSourceReader`) + WASAPI audio (zero `ffmpeg`).
//! - macOS / Linux: Real-time `ffmpeg` raw RGBA frame stream + thumbnail extraction.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use egui::{ColorImage, TextureHandle, TextureOptions};
#[cfg(windows)]
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator,
    MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
};
#[cfg(windows)]
use windows::Win32::Media::MediaFoundation::{
    IMFMediaType, IMFSourceReader, MF_API_VERSION, MF_MT_AUDIO_BITS_PER_SAMPLE,
    MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_DEFAULT_STRIDE,
    MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_SOURCE_READER_ALL_STREAMS,
    MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM, MFAudioFormat_Float,
    MFCreateAttributes, MFCreateMediaType, MFCreateSourceReaderFromURL, MFMediaType_Audio,
    MFMediaType_Video, MFSTARTUP_NOSOCKET, MFShutdown, MFStartup, MFVideoFormat_RGB32,
};
#[cfg(windows)]
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
#[cfg(windows)]
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
#[cfg(windows)]
use windows::core::{GUID, PCWSTR};

struct VideoFrameMsg {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
    pts_sec: f64,
}

/// Real-time native Windows Media Foundation video + WASAPI audio player for `.mp4` clips.
pub struct InAppVideoPlayer {
    pub clip_path: String,
    pub duration_sec: f64,
    pub current_sec: f64,
    pub playing: bool,
    pub muted: bool,
    texture: Option<TextureHandle>,
    frame_rx: Option<Receiver<VideoFrameMsg>>,
    egui_ctx: Option<egui::Context>,
    stop_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
    mute_flag: Arc<AtomicBool>,
    eof_flag: Arc<AtomicBool>,
    error_msg: Arc<Mutex<Option<String>>>,
    video_worker: Option<JoinHandle<()>>,
    audio_worker: Option<JoinHandle<()>>,
}

impl InAppVideoPlayer {
    pub fn open(clip_path: String, duration_sec: f64, egui_ctx: egui::Context) -> Self {
        let mut player = Self {
            clip_path,
            duration_sec: duration_sec.max(0.1),
            current_sec: 0.0,
            playing: true,
            muted: false,
            texture: None,
            frame_rx: None,
            egui_ctx: Some(egui_ctx),
            stop_flag: Arc::new(AtomicBool::new(false)),
            pause_flag: Arc::new(AtomicBool::new(false)),
            mute_flag: Arc::new(AtomicBool::new(false)),
            eof_flag: Arc::new(AtomicBool::new(false)),
            error_msg: Arc::new(Mutex::new(None)),
            video_worker: None,
            audio_worker: None,
        };
        player.start_from(0.0);
        player
    }

    pub fn error_message(&self) -> Option<String> {
        self.error_msg.lock().ok().and_then(|g| g.clone())
    }

    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
        self.pause_flag.store(!self.playing, Ordering::Relaxed);
        if self.playing
            && (self.eof_flag.load(Ordering::Relaxed)
                || self.current_sec >= self.duration_sec - 0.15)
        {
            self.seek(0.0);
        }
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        self.mute_flag.store(self.muted, Ordering::Relaxed);
    }

    pub fn seek(&mut self, sec: f64) {
        let target = sec.clamp(0.0, self.duration_sec);
        self.current_sec = target;
        self.start_from(target);
    }

    /// Pulls the latest decoded frame into the GPU texture (non-blocking).
    pub fn update_texture(&mut self, ctx: &egui::Context) -> Option<&TextureHandle> {
        if self.eof_flag.swap(false, Ordering::Relaxed) {
            self.playing = false;
            self.pause_flag.store(true, Ordering::Relaxed);
        }
        let mut latest: Option<VideoFrameMsg> = None;
        if let Some(ref rx) = self.frame_rx {
            while let Ok(msg) = rx.try_recv() {
                latest = Some(msg);
            }
        }
        if let Some(msg) = latest {
            self.current_sec = msg.pts_sec.min(self.duration_sec);
            let img = ColorImage::from_rgba_unmultiplied([msg.width, msg.height], &msg.rgba);
            if let Some(ref mut tex) = self.texture {
                tex.set(img, TextureOptions::LINEAR);
            } else {
                self.texture =
                    Some(ctx.load_texture("in_app_video_frame", img, TextureOptions::LINEAR));
            }
        }
        self.texture.as_ref()
    }

    fn stop_workers(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(h) = self.video_worker.take() {
            let _ = h.join();
        }
        if let Some(h) = self.audio_worker.take() {
            let _ = h.join();
        }
        self.frame_rx = None;
    }

    fn start_from(&mut self, start_sec: f64) {
        self.stop_workers();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let pause_flag = Arc::new(AtomicBool::new(!self.playing));
        let mute_flag = Arc::new(AtomicBool::new(self.muted));
        let eof_flag = Arc::new(AtomicBool::new(false));
        let error_msg = Arc::new(Mutex::new(None));
        self.stop_flag = Arc::clone(&stop_flag);
        self.pause_flag = Arc::clone(&pause_flag);
        self.mute_flag = Arc::clone(&mute_flag);
        self.eof_flag = Arc::clone(&eof_flag);
        self.error_msg = Arc::clone(&error_msg);

        let (tx, rx): (Sender<VideoFrameMsg>, Receiver<VideoFrameMsg>) =
            crossbeam_channel::bounded(2);
        self.frame_rx = Some(rx);
        let repaint_ctx = self.egui_ctx.clone();

        #[cfg(windows)]
        {
            let v_path = self.clip_path.clone();
            let v_stop = Arc::clone(&stop_flag);
            let v_pause = Arc::clone(&pause_flag);
            let v_eof = Arc::clone(&eof_flag);
            let v_err = Arc::clone(&error_msg);
            self.video_worker = thread::Builder::new()
                .name("pulse-mf-video-player".into())
                .spawn(move || {
                    stream_mf_video(
                        &v_path,
                        start_sec,
                        v_stop,
                        v_pause,
                        v_eof,
                        v_err,
                        tx,
                        repaint_ctx,
                    );
                })
                .ok();

            let a_path = self.clip_path.clone();
            let a_stop = Arc::clone(&stop_flag);
            let a_pause = Arc::clone(&pause_flag);
            let a_mute = Arc::clone(&mute_flag);
            self.audio_worker = thread::Builder::new()
                .name("pulse-mf-audio-player".into())
                .spawn(move || {
                    stream_mf_wasapi_audio(&a_path, start_sec, a_stop, a_pause, a_mute);
                })
                .ok();
        }

        #[cfg(not(windows))]
        {
            let v_path = self.clip_path.clone();
            let v_stop = Arc::clone(&stop_flag);
            let v_pause = Arc::clone(&pause_flag);
            let v_eof = Arc::clone(&eof_flag);
            let v_err = Arc::clone(&error_msg);
            self.video_worker = thread::Builder::new()
                .name("pulse-unix-video-player".into())
                .spawn(move || {
                    stream_unix_video(
                        &v_path,
                        start_sec,
                        v_stop,
                        v_pause,
                        v_eof,
                        v_err,
                        tx,
                        repaint_ctx,
                    );
                })
                .ok();
        }
    }
}

impl Drop for InAppVideoPlayer {
    fn drop(&mut self) {
        self.stop_workers();
    }
}

/// Decodes a single thumbnail frame from an `.mp4` natively via Windows Media Foundation
/// (zero external `ffmpeg` required). Returns `(width, height, rgba_bytes)`.
#[cfg(windows)]
pub fn extract_mp4_thumbnail_native(path: &str, max_w: u32) -> Option<(usize, usize, Vec<u8>)> {
    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let mf_ok = unsafe { MFStartup(MF_API_VERSION, MFSTARTUP_NOSOCKET) }.is_ok();
    // Raise timer resolution to 1 ms while playing video so 60/120 FPS pacing doesn't quantize to 15.6 ms.
    struct PlayTimerGuard;
    impl Drop for PlayTimerGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = windows::Win32::Media::timeEndPeriod(1);
            }
        }
    }
    unsafe {
        let _ = windows::Win32::Media::timeBeginPeriod(1);
    }
    let _play_timer = PlayTimerGuard;

    let result = (|| -> Option<(usize, usize, Vec<u8>)> {
        let reader = open_video_source_reader(path)?;
        let (src_w, src_h, stride) = read_video_dimensions(&reader)?;
        if src_w == 0 || src_h == 0 {
            return None;
        }

        // Try 0.2s first for a richer thumbnail, then fall back to 0.0s for short/single-GOP clips.
        for seek_hns in [2_000_000i64, 0i64] {
            let _ = seek_reader_hns(&reader, seek_hns);

            for _ in 0..8 {
                let mut flags = 0u32;
                let mut ts = 0i64;
                let mut sample = None;
                let ok = unsafe {
                    reader.ReadSample(
                        MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut ts),
                        Some(&mut sample),
                    )
                }
                .is_ok();
                if !ok {
                    break;
                }
                if let Some(smp) = sample
                    && let Some(rgba) = sample_rgb32_to_rgba(&smp, src_w, src_h, stride)
                {
                    let img = image::RgbaImage::from_raw(src_w, src_h, rgba)?;
                    let target_h = ((src_h as f64 * max_w as f64) / src_w.max(1) as f64)
                        .round()
                        .max(1.0) as u32;
                    let thumb = image::imageops::resize(
                        &img,
                        max_w.min(src_w),
                        target_h.min(src_h),
                        image::imageops::FilterType::Triangle,
                    );
                    return Some((
                        thumb.width() as usize,
                        thumb.height() as usize,
                        thumb.into_raw(),
                    ));
                }
                if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                    break;
                }
            }
        }
        None
    })();

    if mf_ok {
        unsafe {
            let _ = MFShutdown();
        }
    }
    if com_ok {
        unsafe { CoUninitialize() };
    }
    result
}

#[cfg(windows)]
fn open_video_source_reader(path: &str) -> Option<IMFSourceReader> {
    let mut attrs = None;
    unsafe { MFCreateAttributes(&mut attrs, 1).ok()? };
    let attrs = attrs?;
    unsafe {
        attrs
            .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
            .ok()?;
    }

    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let reader = unsafe { MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), &attrs).ok()? };

    // Disable all streams except first video stream.
    unsafe {
        let _ = reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
        reader
            .SetStreamSelection(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, true)
            .ok()?;
    }

    let out_type: IMFMediaType = unsafe { MFCreateMediaType().ok()? };
    unsafe {
        out_type
            .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .ok()?;
        out_type
            .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
            .ok()?;
        reader
            .SetCurrentMediaType(
                MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                None,
                &out_type,
            )
            .ok()?;
    }
    Some(reader)
}

#[cfg(windows)]
fn read_video_dimensions(reader: &IMFSourceReader) -> Option<(u32, u32, i32)> {
    let mt = unsafe {
        reader
            .GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)
            .ok()?
    };
    let packed = unsafe { mt.GetUINT64(&MF_MT_FRAME_SIZE).ok()? };
    let w = (packed >> 32) as u32;
    let h = (packed & 0xFFFF_FFFF) as u32;
    let stride = unsafe { mt.GetUINT32(&MF_MT_DEFAULT_STRIDE) }
        .map(|u| u as i32)
        .unwrap_or((w * 4) as i32);
    Some((w, h, stride))
}

#[cfg(windows)]
fn seek_reader_hns(reader: &IMFSourceReader, pos_hns: i64) -> bool {
    let pv = PROPVARIANT::from(pos_hns);
    unsafe { reader.SetCurrentPosition(&GUID::zeroed(), &pv).is_ok() }
}

#[cfg(windows)]
fn sample_rgb32_to_rgba(
    sample: &windows::Win32::Media::MediaFoundation::IMFSample,
    width: u32,
    height: u32,
    stride: i32,
) -> Option<Vec<u8>> {
    let buf = unsafe { sample.ConvertToContiguousBuffer().ok()? };
    let mut ptr = std::ptr::null_mut::<u8>();
    let mut cur_len = 0u32;
    unsafe { buf.Lock(&mut ptr, None, Some(&mut cur_len)).ok()? };

    let res = if ptr.is_null() {
        None
    } else {
        let w = width as usize;
        let h = height as usize;
        let row_bytes = w * 4;
        let abs_stride = stride.unsigned_abs() as usize;
        let needed = abs_stride.saturating_mul(h);
        if (cur_len as usize) < needed || abs_stride < row_bytes {
            None
        } else {
            // SAFETY: `ptr` is valid for `cur_len` bytes while locked.
            let slice = unsafe { std::slice::from_raw_parts(ptr, cur_len as usize) };
            let mut rgba = vec![0u8; w * h * 4];
            let flip = stride < 0;
            for y in 0..h {
                let src_y = if flip { h - 1 - y } else { y };
                let src_row = &slice[src_y * abs_stride..src_y * abs_stride + row_bytes];
                let dst_row = &mut rgba[y * row_bytes..(y + 1) * row_bytes];
                for x in 0..w {
                    let i = x * 4;
                    dst_row[i] = src_row[i + 2]; // R
                    dst_row[i + 1] = src_row[i + 1]; // G
                    dst_row[i + 2] = src_row[i]; // B
                    dst_row[i + 3] = 255; // A
                }
            }
            Some(rgba)
        }
    };

    unsafe {
        let _ = buf.Unlock();
    }
    res
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn stream_mf_video(
    path: &str,
    start_sec: f64,
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    eof: Arc<AtomicBool>,
    error_msg: Arc<Mutex<Option<String>>>,
    tx: Sender<VideoFrameMsg>,
    repaint_ctx: Option<egui::Context>,
) {
    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let mf_ok = unsafe { MFStartup(MF_API_VERSION, MFSTARTUP_NOSOCKET) }.is_ok();
    // Raise timer resolution to 1 ms while playing video so 60/120 FPS pacing doesn't quantize to 15.6 ms.
    struct PlayTimerGuard;
    impl Drop for PlayTimerGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = windows::Win32::Media::timeEndPeriod(1);
            }
        }
    }
    unsafe {
        let _ = windows::Win32::Media::timeBeginPeriod(1);
    }
    let _play_timer = PlayTimerGuard;

    if let Some(reader) = open_video_source_reader(path)
        && let Some((src_w, src_h, stride)) = read_video_dimensions(&reader)
        && src_w > 0
        && src_h > 0
    {
        if start_sec > 0.01 {
            let _ = seek_reader_hns(&reader, (start_sec * 10_000_000.0) as i64);
        }

        // Downscale ultra-high-res clips cleanly for sharp 720p+ GPU texture uploads in Clip Editor.
        let max_w = 1280u32;
        let (out_w, out_h) = if src_w > max_w {
            let h = ((src_h as f64 * max_w as f64) / src_w as f64)
                .round()
                .max(1.0) as u32;
            (max_w, h)
        } else {
            (src_w, src_h)
        };

        let mut base_pts_sec: Option<f64> = None;
        let mut wall_origin = Instant::now();
        let mut paused_accum = Duration::ZERO;
        let mut pause_started: Option<Instant> = None;
        let mut last_sent_pts = -1.0f64;
        // Always decode & emit the first frame at `start_sec` even while paused (fixes paused seek / -1f / +1f!).
        let mut emitted_first_frame = false;

        while !stop.load(Ordering::Relaxed) {
            if emitted_first_frame && pause.load(Ordering::Relaxed) {
                if pause_started.is_none() {
                    pause_started = Some(Instant::now());
                }
                thread::sleep(Duration::from_millis(16));
                continue;
            } else if let Some(ps) = pause_started.take() {
                paused_accum += ps.elapsed();
            }

            let mut flags = 0u32;
            let mut ts_hns = 0i64;
            let mut sample = None;
            let ok = unsafe {
                reader.ReadSample(
                    MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut ts_hns),
                    Some(&mut sample),
                )
            }
            .is_ok();
            if !ok {
                break;
            }
            if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                eof.store(true, Ordering::Relaxed);
                if let Some(ref c) = repaint_ctx {
                    c.request_repaint();
                }
                break;
            }
            let Some(smp) = sample else {
                continue;
            };

            let pts_sec = (ts_hns.max(0) as f64) / 10_000_000.0;
            // Skip frames decoded earlier than the seek target (keyframe preroll).
            if start_sec > 0.05 && pts_sec + 0.05 < start_sec {
                continue;
            }
            // Allow up to 120 FPS smooth playback inside Clip Editor.
            if emitted_first_frame && last_sent_pts >= 0.0 && (pts_sec - last_sent_pts) < 0.0075 {
                continue;
            }

            let base = *base_pts_sec.get_or_insert_with(|| {
                wall_origin = Instant::now();
                pts_sec
            });
            if emitted_first_frame {
                let target_rel = (pts_sec - base).max(0.0);
                loop {
                    if stop.load(Ordering::Relaxed) || pause.load(Ordering::Relaxed) {
                        break;
                    }
                    let elapsed = wall_origin
                        .elapsed()
                        .saturating_sub(paused_accum)
                        .as_secs_f64();
                    if elapsed >= target_rel {
                        break;
                    }
                    let sleep_ms = ((target_rel - elapsed) * 1000.0).min(15.0) as u64;
                    thread::sleep(Duration::from_millis(sleep_ms.max(1)));
                }
            }
            if stop.load(Ordering::Relaxed) {
                break;
            }

            if let Some(rgba) = sample_rgb32_to_rgba(&smp, src_w, src_h, stride) {
                let (w, h, final_rgba) = if out_w != src_w {
                    if let Some(img) = image::RgbaImage::from_raw(src_w, src_h, rgba) {
                        let resized = image::imageops::resize(
                            &img,
                            out_w,
                            out_h,
                            image::imageops::FilterType::Triangle,
                        );
                        (
                            resized.width() as usize,
                            resized.height() as usize,
                            resized.into_raw(),
                        )
                    } else {
                        continue;
                    }
                } else {
                    (src_w as usize, src_h as usize, rgba)
                };

                last_sent_pts = pts_sec;
                emitted_first_frame = true;
                let _ = tx.try_send(VideoFrameMsg {
                    width: w,
                    height: h,
                    rgba: final_rgba,
                    pts_sec,
                });
                if let Some(ref c) = repaint_ctx {
                    c.request_repaint();
                }
            }
        }
    } else {
        if let Ok(mut g) = error_msg.lock() {
            *g = Some(
                "Could not decode video stream natively (HEVC clips require the Windows HEVC Video Extension, or click OS Player)."
                    .into(),
            );
        }
        if let Some(ref c) = repaint_ctx {
            c.request_repaint();
        }
    }

    if mf_ok {
        unsafe {
            let _ = MFShutdown();
        }
    }
    if com_ok {
        unsafe { CoUninitialize() };
    }
}

/// Plays the MP4's AAC audio track natively via Windows Media Foundation + WASAPI shared-mode render.
#[cfg(windows)]
fn stream_mf_wasapi_audio(
    path: &str,
    start_sec: f64,
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    mute: Arc<AtomicBool>,
) {
    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let mf_ok = unsafe { MFStartup(MF_API_VERSION, MFSTARTUP_NOSOCKET) }.is_ok();
    // Raise timer resolution to 1 ms while playing video so 60/120 FPS pacing doesn't quantize to 15.6 ms.
    struct PlayTimerGuard;
    impl Drop for PlayTimerGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = windows::Win32::Media::timeEndPeriod(1);
            }
        }
    }
    unsafe {
        let _ = windows::Win32::Media::timeBeginPeriod(1);
    }
    let _play_timer = PlayTimerGuard;

    let _ = (|| -> Option<()> {
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()? };
        let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()? };
        let audio_client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None).ok()? };

        let mix_ptr = unsafe { audio_client.GetMixFormat().ok()? };
        if mix_ptr.is_null() {
            return None;
        }
        let (mix_rate, mix_ch, mix_bits) = unsafe {
            let wf: &WAVEFORMATEX = &*mix_ptr;
            (wf.nSamplesPerSec, wf.nChannels as u32, wf.wBitsPerSample)
        };

        // 100 ms shared-mode WASAPI render buffer.
        let init_ok = unsafe {
            audio_client
                .Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, mix_ptr, None)
                .is_ok()
        };
        unsafe { CoTaskMemFree(Some(mix_ptr as *const _)) };
        if !init_ok || mix_bits != 32 {
            return None;
        }

        let buf_frames = unsafe { audio_client.GetBufferSize().ok()? };
        let render: IAudioRenderClient = unsafe { audio_client.GetService().ok()? };

        // Open Media Foundation SourceReader for audio matching WASAPI mix format (Float32).
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let reader = unsafe { MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), None).ok()? };
        unsafe {
            let _ = reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
            reader
                .SetStreamSelection(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32, true)
                .ok()?;
        }

        let a_type: IMFMediaType = unsafe { MFCreateMediaType().ok()? };
        unsafe {
            a_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).ok()?;
            a_type.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float).ok()?;
            a_type
                .SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, mix_rate)
                .ok()?;
            a_type.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, mix_ch).ok()?;
            a_type.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 32).ok()?;
            reader
                .SetCurrentMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32, None, &a_type)
                .ok()?;
        }

        if start_sec > 0.01 {
            let _ = seek_reader_hns(&reader, (start_sec * 10_000_000.0) as i64);
        }

        let _ = unsafe { audio_client.Start() };
        let bytes_per_frame = (mix_ch as usize) * 4;
        let mut was_paused = false;

        while !stop.load(Ordering::Relaxed) {
            let is_paused = pause.load(Ordering::Relaxed);
            if is_paused {
                if !was_paused {
                    let _ = unsafe { audio_client.Stop() };
                    was_paused = true;
                }
                thread::sleep(Duration::from_millis(16));
                continue;
            } else if was_paused {
                let _ = unsafe { audio_client.Start() };
                was_paused = false;
            }

            let mut flags = 0u32;
            let mut ts_hns = 0i64;
            let mut sample = None;
            let ok = unsafe {
                reader.ReadSample(
                    MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut ts_hns),
                    Some(&mut sample),
                )
            }
            .is_ok();
            if !ok || (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                break;
            }
            let Some(smp) = sample else {
                continue;
            };
            let pts_sec = (ts_hns.max(0) as f64) / 10_000_000.0;
            if start_sec > 0.05 && pts_sec + 0.05 < start_sec {
                continue;
            }

            let Ok(buf) = (unsafe { smp.ConvertToContiguousBuffer() }) else {
                continue;
            };
            let mut ptr = std::ptr::null_mut::<u8>();
            let mut cur_len = 0u32;
            if unsafe { buf.Lock(&mut ptr, None, Some(&mut cur_len)) }.is_err() || ptr.is_null() {
                continue;
            }

            let pcm_bytes = unsafe { std::slice::from_raw_parts(ptr, cur_len as usize) }.to_vec();
            unsafe {
                let _ = buf.Unlock();
            }

            let total_frames = pcm_bytes.len() / bytes_per_frame.max(1);
            let mut offset = 0usize;
            while offset < total_frames && !stop.load(Ordering::Relaxed) {
                if pause.load(Ordering::Relaxed) {
                    break;
                }
                let padding = unsafe { audio_client.GetCurrentPadding().unwrap_or(buf_frames) };
                let avail = buf_frames.saturating_sub(padding) as usize;
                if avail == 0 {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                }
                let to_write = avail.min(total_frames - offset);
                if let Ok(dst) = unsafe { render.GetBuffer(to_write as u32) } {
                    let byte_len = to_write * bytes_per_frame;
                    if mute.load(Ordering::Relaxed) {
                        unsafe {
                            std::ptr::write_bytes(dst, 0, byte_len);
                        }
                    } else {
                        let src_off = offset * bytes_per_frame;
                        unsafe {
                            std::ptr::copy_nonoverlapping(
                                pcm_bytes.as_ptr().add(src_off),
                                dst,
                                byte_len,
                            );
                        }
                    }
                    let _ = unsafe { render.ReleaseBuffer(to_write as u32, 0) };
                }
                offset += to_write;
            }
        }

        let _ = unsafe { audio_client.Stop() };
        Some(())
    })();

    if mf_ok {
        unsafe {
            let _ = MFShutdown();
        }
    }
    if com_ok {
        unsafe { CoUninitialize() };
    }
}

/// Decodes a single thumbnail frame from an `.mp4` on macOS/Linux via `ffmpeg`.
#[cfg(not(windows))]
pub fn extract_mp4_thumbnail_native(path: &str, max_w: u32) -> Option<(usize, usize, Vec<u8>)> {
    use std::process::{Command, Stdio};
    let out = Command::new("ffmpeg")
        .args([
            "-ss",
            "0.2",
            "-i",
            path,
            "-frames:v",
            "1",
            "-vf",
            &format!("scale='min({max_w},iw)':-2"),
            "-f",
            "image2pipe",
            "-vcodec",
            "png",
            "-",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() || out.stdout.is_empty() {
        return None;
    }
    let img = image::load_from_memory(&out.stdout).ok()?.into_rgba8();
    Some((img.width() as usize, img.height() as usize, img.into_raw()))
}

#[cfg(not(windows))]
#[allow(clippy::too_many_arguments)]
fn stream_unix_video(
    path: &str,
    start_sec: f64,
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    eof: Arc<AtomicBool>,
    error_msg: Arc<Mutex<Option<String>>>,
    tx: Sender<VideoFrameMsg>,
    repaint_ctx: Option<egui::Context>,
) {
    use std::io::Read;
    use std::process::{Command, Stdio};

    let width: usize = 640;
    let height: usize = 360;
    let frame_bytes = width * height * 4;
    let fps: f64 = 24.0;
    let frame_dur = Duration::from_secs_f64(1.0 / fps);

    let Ok(mut child) = Command::new("ffmpeg")
        .args([
            "-ss",
            &format!("{start_sec:.3}"),
            "-i",
            path,
            "-vf",
            &format!("scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2"),
            "-r",
            "24",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        if let Ok(mut g) = error_msg.lock() {
            *g = Some("ffmpeg not found for in-app preview (install ffmpeg or click OS Player).".into());
        }
        return;
    };

    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        return;
    };

    let mut buf = vec![0u8; frame_bytes];
    let mut frame_idx = 0u64;
    let mut emitted_first = false;
    while !stop.load(Ordering::Relaxed) {
        if emitted_first && pause.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(16));
            continue;
        }
        let t0 = Instant::now();
        if stdout.read_exact(&mut buf).is_err() {
            eof.store(true, Ordering::Relaxed);
            break;
        }
        let pts_sec = start_sec + (frame_idx as f64) / fps;
        frame_idx += 1;
        emitted_first = true;
        let _ = tx.try_send(VideoFrameMsg {
            width,
            height,
            rgba: buf.clone(),
            pts_sec,
        });
        if let Some(ref c) = repaint_ctx {
            c.request_repaint();
        }
        let spent = t0.elapsed();
        if spent < frame_dur {
            thread::sleep(frame_dur - spent);
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_thumbnail_extractor_handles_missing_file_gracefully() {
        assert!(extract_mp4_thumbnail_native("nonexistent_pulse_video.mp4", 480).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn native_thumbnail_extractor_decodes_real_recorded_mp4() {
        let dir = std::env::temp_dir().join("pulse_thumb_e2e");
        let _ = std::fs::create_dir_all(&dir);
        let settings = pulse_capture_core::settings::AppSettings {
            output_dir: dir.to_string_lossy().into_owned(),
            fps: 30,
            audio_loopback: false,
            audio_mic: false,
            ..Default::default()
        };

        let engine = pulse_capture_core::engine::RecordingEngine::new();
        let mp4_path = engine
            .start_recording(&settings)
            .expect("start short recording for MF thumbnail test");
        std::thread::sleep(Duration::from_millis(1000));
        let _ = engine.stop_recording().expect("stop short recording");

        let thumb = extract_mp4_thumbnail_native(&mp4_path, 320)
            .expect("Media Foundation must decode thumbnail with zero ffmpeg");
        assert!(thumb.0 > 0 && thumb.1 > 0);
        assert_eq!(thumb.2.len(), thumb.0 * thumb.1 * 4);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
