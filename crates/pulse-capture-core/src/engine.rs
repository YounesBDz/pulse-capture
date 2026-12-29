//! Thread-safe RecordingEngine driving live WGC + NVENC + WASAPI/AAC capture and screenshots.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Serialize;
use tracing::{error, info, warn};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_STAGING, ID3D11Resource, ID3D11Texture2D,
};
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows_core::Interface;

use crate::audio::DriftLockedAudioMixer;
use crate::audio::aac::{AAC_BITRATE_BPS, MfAacEncoder};
use crate::audio::wasapi::{
    TARGET_CHANNELS, TARGET_SAMPLE_RATE, WasapiCapture, WasapiSource, find_voice_chat_pid,
};
use crate::capture::{CapturedFrame, WgcCaptureSession};
use crate::clock::MasterClock;
use crate::d3d11::{D3d11Context, GpuTextureScaler, resolve_target_dimensions};
use crate::encoder::{
    EncoderPreference, EncoderPreset, UniversalVideoEncoder, VideoCodec, VideoEncoderConfig,
};
use crate::error::{CaptureError, Result};
use crate::fmp4::FragmentedMp4Muxer;
use crate::gallery::{build_clip_output_path, enforce_storage_cap, save_markers};
use crate::muxer::PulseMp4Muxer;
use crate::replay::{ReplayRingBuffer, write_replay_snapshot};
use crate::settings::AppSettings;
use crate::sync::{AvSyncMonitor, SyncReport};

enum ActiveMuxer {
    Standard(Box<PulseMp4Muxer>),
    Fragmented(Box<FragmentedMp4Muxer>),
}

impl ActiveMuxer {
    fn write_video(&mut self, pkt: crate::encoder::EncodedVideoPacket) -> Result<()> {
        match self {
            Self::Standard(m) => m.write_video(pkt),
            Self::Fragmented(m) => m.write_video(pkt),
        }
    }
    fn write_audio_track(
        &mut self,
        idx: usize,
        pkt: &crate::audio::aac::EncodedAudioPacket,
    ) -> Result<()> {
        match self {
            Self::Standard(m) => m.write_audio_track(idx, pkt),
            Self::Fragmented(m) => m.write_audio_track(idx, pkt),
        }
    }
    fn finish(self, end_pts_90k: u64) -> Result<(u64, u64)> {
        match self {
            Self::Standard(m) => m.finish(end_pts_90k),
            Self::Fragmented(m) => m.finish(end_pts_90k),
        }
    }
}

enum MuxCmd {
    Video(crate::encoder::EncodedVideoPacket),
    Audio(usize, crate::audio::aac::EncodedAudioPacket),
    Finish(u64),
}

/// Asynchronous disk-writer wrapper around `ActiveMuxer` so MP4 / fragmented fMP4 disk flushes
/// NEVER stall the 8.33 ms 120 FPS capture & GPU encode thread.
struct AsyncMuxer {
    tx: crossbeam_channel::Sender<MuxCmd>,
    handle: JoinHandle<Result<(u64, u64)>>,
}

impl AsyncMuxer {
    fn spawn(mut muxer: ActiveMuxer) -> Result<Self> {
        let (tx, rx) = crossbeam_channel::bounded::<MuxCmd>(384);
        let handle = thread::Builder::new()
            .name("pulse-muxer-writer".into())
            .spawn(move || {
                let mut end_pts = 0u64;
                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        MuxCmd::Video(pkt) => muxer.write_video(pkt)?,
                        MuxCmd::Audio(idx, pkt) => muxer.write_audio_track(idx, &pkt)?,
                        MuxCmd::Finish(pts) => {
                            end_pts = pts;
                            break;
                        }
                    }
                }
                muxer.finish(end_pts)
            })
            .map_err(|e| CaptureError::Pipeline(format!("failed to spawn muxer thread: {e}")))?;
        Ok(Self { tx, handle })
    }

    fn write_video(&mut self, pkt: crate::encoder::EncodedVideoPacket) -> Result<()> {
        self.tx.send(MuxCmd::Video(pkt)).map_err(|_| {
            CaptureError::Pipeline("Async muxer writer thread terminated early".into())
        })
    }

    fn write_audio_track(
        &mut self,
        idx: usize,
        pkt: &crate::audio::aac::EncodedAudioPacket,
    ) -> Result<()> {
        self.tx.send(MuxCmd::Audio(idx, pkt.clone())).map_err(|_| {
            CaptureError::Pipeline("Async muxer writer thread terminated early".into())
        })
    }

    fn finish(self, end_pts_90k: u64) -> Result<(u64, u64)> {
        let _ = self.tx.send(MuxCmd::Finish(end_pts_90k));
        drop(self.tx);
        self.handle
            .join()
            .map_err(|_| CaptureError::Pipeline("Async muxer writer thread panicked".into()))?
    }
}

/// Raises the current multimedia capture thread to `THREAD_PRIORITY_HIGHEST` so 99% GPU/CPU
/// games never starve 120 FPS capture pacing.
fn boost_capture_thread_priority() {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
}

/// Computes exact Constant Frame Rate (CFR) 90 kHz PTS for `frame_idx` at `fps`
/// (e.g. exact 750-tick / 8.333 ms cadence at 120 FPS with zero VFR jitter).
#[inline]
fn exact_cfr_pts_90k(frame_idx: u64, fps: u32) -> u64 {
    ((frame_idx as u128 * 90_000u128) / (fps.max(1) as u128)) as u64
}

/// Computes exact drift-free rational schedule time (100 ns units) for `frame_idx` at `fps`.
#[inline]
fn exact_frame_due_hns(frame_idx: u64, fps: u32) -> i64 {
    ((frame_idx as i128 * 10_000_000i128) / (fps.max(1) as i128)) as i64
}

/// Selects the best buffered WGC frame for `target_wgc_hns` using `system_relative_time_hns`
/// from our 2–3 frame jitter buffer.
///
/// Returns `(consumed_unique, skipped_older_frames)`.
fn select_frame_by_wgc_timestamp(
    queue: &mut VecDeque<CapturedFrame>,
    last_frame: &mut CapturedFrame,
    target_wgc_hns: i64,
    frame_interval_hns: i64,
) -> (bool, u64) {
    let mut skipped = 0u64;
    // Cap queue depth to 3 frames so latency stays bounded at <= 3 frames (~25 ms at 120 FPS).
    while queue.len() > 3 {
        let _ = queue.pop_front();
        skipped += 1;
    }

    // Advance past stale frames whenever a newer buffered frame is closer to `target_wgc_hns`
    // and not prematurely in the future.
    let tolerance = frame_interval_hns;
    while queue.len() >= 2 {
        let cur_err = (queue[0].system_relative_time_hns - target_wgc_hns).abs();
        let next_ts = queue[1].system_relative_time_hns;
        let next_err = (next_ts - target_wgc_hns).abs();
        if next_ts <= target_wgc_hns + tolerance && next_err <= cur_err {
            let _ = queue.pop_front();
            skipped += 1;
        } else {
            break;
        }
    }

    // Pop the front frame if its capture timestamp is due (within tolerance) OR if the 2–3 frame
    // jitter buffer already holds >= 2 waiting frames (prevents false starvation after startup
    // encoder warmup shifts `base_wgc_hns` behind wall time).
    let front_due = queue
        .front()
        .is_some_and(|f| f.system_relative_time_hns <= target_wgc_hns + tolerance);
    if (front_due || queue.len() >= 2)
        && let Some(chosen) = queue.pop_front()
    {
        *last_frame = chosen;
        return (true, skipped);
    }

    (false, skipped)
}

/// Starts either per-app WASAPI Process Loopback (if `game_audio_only` is enabled and a target
/// window HWND is captured) or standard system loopback, falling back seamlessly.
fn start_system_or_game_audio(settings: &AppSettings) -> Option<WasapiCapture> {
    if !settings.audio_loopback {
        return None;
    }
    if settings.game_audio_only
        && settings.capture_mode == "window"
        && let Some(hwnd_raw) = settings.window_hwnd
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
        let mut pid = 0u32;
        unsafe {
            let _ =
                GetWindowThreadProcessId(HWND(hwnd_raw as *mut std::ffi::c_void), Some(&mut pid));
        }
        if pid != 0 {
            match WasapiCapture::start(WasapiSource::ProcessLoopback(pid)) {
                Ok(cap) => {
                    info!(
                        pid,
                        "Per-app Game-Only WASAPI Process Loopback active (Discord/Spotify excluded)"
                    );
                    return Some(cap);
                }
                Err(e) => {
                    warn!(pid, error = %e, "Per-app Process Loopback unavailable; falling back to system loopback");
                }
            }
        }
    }
    match WasapiCapture::start_with_device(
        WasapiSource::SystemLoopback,
        settings.output_audio_device_id.clone(),
    ) {
        Ok(c) => Some(c),
        Err(e) => {
            warn!(error = %e, "WASAPI loopback unavailable");
            None
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaySaveInfo {
    pub output_path: String,
    pub duration_sec: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingFinishInfo {
    pub output_path: String,
    pub duration_sec: f64,
    pub video_frames: u64,
    pub unique_frames: u64,
    pub duplicated_frames: u64,
    pub dropped_frames: u64,
    pub audio_frames: u64,
    pub av_end_delta_ms: f64,
    pub nvenc_host_bytes: u64,
}

struct ActiveSession {
    stop_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
    bookmarks: Arc<Mutex<Vec<f64>>>,
    settings_snapshot: AppSettings,
    handle: JoinHandle<Result<(PathBuf, SyncReport)>>,
    started_at: Instant,
}

struct ActiveReplay {
    stop_flag: Arc<AtomicBool>,
    ring: Arc<Mutex<ReplayRingBuffer>>,
    handle: JoinHandle<()>,
}

/// Shared live counters readable by the UI telemetry poller without locking the capture loop.
pub struct LiveCounters {
    pub fps_tenths: AtomicU64,
    pub host_bytes: AtomicU64,
    pub elapsed_tenths: AtomicU64,
    pub unique_frames: AtomicU64,
    pub duplicated_frames: AtomicU64,
    pub dropped_frames: AtomicU64,
    pub replay_active: AtomicBool,
    pub replay_buffered_tenths: AtomicU64,
    pub paused: AtomicBool,
    /// Real-time WASAPI audio RMS/peak level scaled `0..=1000` (zero allocations).
    pub audio_level_permille: AtomicU64,
}

impl Default for LiveCounters {
    fn default() -> Self {
        Self {
            fps_tenths: AtomicU64::new(0),
            host_bytes: AtomicU64::new(0),
            elapsed_tenths: AtomicU64::new(0),
            unique_frames: AtomicU64::new(0),
            duplicated_frames: AtomicU64::new(0),
            dropped_frames: AtomicU64::new(0),
            replay_active: AtomicBool::new(false),
            replay_buffered_tenths: AtomicU64::new(0),
            paused: AtomicBool::new(false),
            audio_level_permille: AtomicU64::new(0),
        }
    }
}

/// High-level recording engine driving live WGC + GPU encoding + WASAPI/AAC capture.
pub struct RecordingEngine {
    active: Mutex<Option<ActiveSession>>,
    replay: Mutex<Option<ActiveReplay>>,
    resume_replay_after_rec: Mutex<Option<AppSettings>>,
    pub counters: Arc<LiveCounters>,
}

impl Drop for RecordingEngine {
    fn drop(&mut self) {
        if self.is_recording() {
            let _ = self.stop_recording();
        }
        if self.is_replay_active() {
            self.stop_replay();
        }
    }
}

impl RecordingEngine {
    pub fn new() -> Self {
        Self {
            active: Mutex::new(None),
            replay: Mutex::new(None),
            resume_replay_after_rec: Mutex::new(None),
            counters: Arc::new(LiveCounters::default()),
        }
    }

    pub fn is_recording(&self) -> bool {
        self.active.lock().map(|g| g.is_some()).unwrap_or(false)
    }

    pub fn is_paused(&self) -> bool {
        self.counters.paused.load(Ordering::Relaxed)
    }

    /// Toggles pause/resume on an active recording and returns the new paused state.
    pub fn toggle_pause(&self) -> Result<bool> {
        let guard = self
            .active
            .lock()
            .map_err(|_| CaptureError::Pipeline("engine mutex poisoned".into()))?;
        let Some(session) = guard.as_ref() else {
            return Err(CaptureError::Pipeline(
                "No active recording to pause".into(),
            ));
        };
        let next = !session.pause_flag.load(Ordering::Relaxed);
        session.pause_flag.store(next, Ordering::Relaxed);
        self.counters.paused.store(next, Ordering::Relaxed);
        Ok(next)
    }

    /// Drops a Steam-style highlight bookmark at the current recording or replay timestamp.
    pub fn add_bookmark(&self) -> Result<f64> {
        if let Ok(guard) = self.active.lock()
            && let Some(session) = guard.as_ref()
        {
            let tenths = self.counters.elapsed_tenths.load(Ordering::Relaxed);
            let t = if tenths > 0 || self.is_paused() {
                tenths as f64 / 10.0
            } else {
                session.started_at.elapsed().as_secs_f64()
            };
            if let Ok(mut bms) = session.bookmarks.lock() {
                bms.push(t);
            }
            return Ok(t);
        }
        if let Ok(guard) = self.replay.lock()
            && let Some(active) = guard.as_ref()
            && let Ok(mut ring) = active.ring.lock()
        {
            return Ok(ring.push_bookmark_now());
        }
        Err(CaptureError::Pipeline(
            "Start a recording or arm Instant Replay before adding a bookmark".into(),
        ))
    }

    pub fn elapsed_sec(&self) -> f64 {
        if !self.is_recording() {
            return 0.0;
        }
        let tenths = self.counters.elapsed_tenths.load(Ordering::Relaxed);
        if tenths > 0 || self.is_paused() {
            return tenths as f64 / 10.0;
        }
        self.active
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.started_at.elapsed().as_secs_f64()))
            .unwrap_or(0.0)
    }

    pub fn live_fps(&self) -> f32 {
        self.counters.fps_tenths.load(Ordering::Relaxed) as f32 / 10.0
    }

    /// Returns the latest live WASAPI audio level in `0.0..=1.0`.
    /// Returns true on Windows where real WASAPI PCM RMS audio metering is active.
    pub fn audio_meter_available(&self) -> bool {
        true
    }

    pub fn audio_level(&self) -> f32 {
        (self.counters.audio_level_permille.load(Ordering::Relaxed) as f32 / 1000.0).clamp(0.0, 1.0)
    }

    pub fn is_replay_active(&self) -> bool {
        self.counters.replay_active.load(Ordering::Relaxed)
    }

    pub fn replay_buffered_sec(&self) -> f64 {
        self.counters.replay_buffered_tenths.load(Ordering::Relaxed) as f64 / 10.0
    }

    /// Starts the real background Instant Replay rolling GOP buffer in RAM.
    pub fn start_replay(&self, settings: &AppSettings) -> Result<()> {
        let mut guard = self
            .replay
            .lock()
            .map_err(|_| CaptureError::Pipeline("replay mutex poisoned".into()))?;
        if guard.is_some() {
            return Ok(());
        }

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);
        let counters = Arc::clone(&self.counters);
        let cfg = settings.clone();

        let (ready_tx, ready_rx) =
            crossbeam_channel::bounded::<Result<Arc<Mutex<ReplayRingBuffer>>>>(1);

        let handle = thread::Builder::new()
            .name("pulse-instant-replay".into())
            .spawn(move || run_replay_thread(cfg, stop_clone, counters, ready_tx))
            .map_err(|e| CaptureError::Pipeline(format!("failed to spawn replay thread: {e}")))?;

        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(ring)) => {
                self.counters.replay_active.store(true, Ordering::Relaxed);
                *guard = Some(ActiveReplay {
                    stop_flag,
                    ring,
                    handle,
                });
                Ok(())
            }
            Ok(Err(e)) => {
                stop_flag.store(true, Ordering::Relaxed);
                let _ = handle.join();
                Err(e)
            }
            Err(_) => {
                stop_flag.store(true, Ordering::Relaxed);
                let _ = handle.join();
                Err(CaptureError::Pipeline(
                    "Timed out starting Instant Replay buffer".into(),
                ))
            }
        }
    }

    /// Stops the background Instant Replay buffer and frees its RAM.
    pub fn stop_replay(&self) {
        let active = self.replay.lock().ok().and_then(|mut g| g.take());
        self.counters.replay_active.store(false, Ordering::Relaxed);
        self.counters
            .replay_buffered_tenths
            .store(0, Ordering::Relaxed);
        if !self.is_recording() {
            self.counters.fps_tenths.store(0, Ordering::Relaxed);
            self.counters
                .audio_level_permille
                .store(0, Ordering::Relaxed);
        }
        if let Some(r) = active {
            r.stop_flag.store(true, Ordering::Relaxed);
            let _ = r.handle.join();
        }
    }

    /// Saves the currently buffered Instant Replay GOPs to an MP4 in `settings.replay_output_dir`
    /// without interrupting the rolling buffer.
    pub fn save_replay(&self, settings: &AppSettings) -> Result<ReplaySaveInfo> {
        let snapshot = {
            let guard = self
                .replay
                .lock()
                .map_err(|_| CaptureError::Pipeline("replay mutex poisoned".into()))?;
            let Some(active) = guard.as_ref() else {
                return Err(CaptureError::Pipeline(
                    "Instant Replay is not armed. Turn on Instant Replay first.".into(),
                ));
            };
            let ring_guard = active
                .ring
                .lock()
                .map_err(|_| CaptureError::Pipeline("replay ring poisoned".into()))?;
            ring_guard.snapshot()?
        };

        let out_dir = settings.ensure_replay_dir()?;
        let game_title = if settings.capture_mode == "window" {
            settings.window_title.as_deref()
        } else {
            None
        };
        let out_path = build_clip_output_path(
            &out_dir,
            game_title,
            settings.per_game_subfolders,
            "PulseReplay",
            "mp4",
        )?;
        let duration_sec = write_replay_snapshot(snapshot, &out_path)?;
        let main_dir = PathBuf::from(&settings.output_dir);
        let _ = enforce_storage_cap(
            &[main_dir.as_path(), out_dir.as_path()],
            settings.max_storage_gb,
            &settings.favorite_clips,
        );

        Ok(ReplaySaveInfo {
            output_path: out_path.to_string_lossy().into_owned(),
            duration_sec: (duration_sec * 10.0).round() / 10.0,
        })
    }

    /// Starts a live zero-copy NVENC recording into `settings.output_dir`.
    /// Automatically pauses Instant Replay during manual recording to prevent double encoder load
    /// and resumes Instant Replay cleanly when recording stops.
    pub fn start_recording(&self, settings: &AppSettings) -> Result<String> {
        // Hand off Instant Replay cleanly if armed so we never run duplicate WGC/NVENC sessions.
        if self.is_replay_active() {
            self.stop_replay();
            if let Ok(mut g) = self.resume_replay_after_rec.lock() {
                *g = Some(settings.clone());
            }
        }

        let mut guard = self
            .active
            .lock()
            .map_err(|_| CaptureError::Pipeline("engine mutex poisoned".into()))?;
        if guard.is_some() {
            return Err(CaptureError::Pipeline("Recording is already active".into()));
        }

        let out_dir = settings.ensure_output_dir()?;
        let game_title = if settings.capture_mode == "window" {
            settings.window_title.as_deref()
        } else {
            None
        };
        let output_path = build_clip_output_path(
            &out_dir,
            game_title,
            settings.per_game_subfolders,
            "PulseCapture",
            "mp4",
        )?;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let pause_flag = Arc::new(AtomicBool::new(false));
        let bookmarks = Arc::new(Mutex::new(Vec::<f64>::new()));
        let stop_clone = Arc::clone(&stop_flag);
        let pause_clone = Arc::clone(&pause_flag);
        let counters = Arc::clone(&self.counters);
        counters.paused.store(false, Ordering::Relaxed);
        counters.elapsed_tenths.store(0, Ordering::Relaxed);
        let cfg = settings.clone();
        let path_clone = output_path.clone();

        let (ready_tx, ready_rx) = crossbeam_channel::bounded::<Result<()>>(1);

        let handle = thread::Builder::new()
            .name("pulse-recording-engine".into())
            .spawn(move || {
                run_recording_thread(cfg, path_clone, stop_clone, pause_clone, counters, ready_tx)
            })
            .map_err(|e| {
                CaptureError::Pipeline(format!("failed to spawn recording thread: {e}"))
            })?;

        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => {
                let path_str = output_path.to_string_lossy().into_owned();
                *guard = Some(ActiveSession {
                    stop_flag,
                    pause_flag,
                    bookmarks,
                    settings_snapshot: settings.clone(),
                    handle,
                    started_at: Instant::now(),
                });
                Ok(path_str)
            }
            Ok(Err(e)) => {
                stop_flag.store(true, Ordering::Relaxed);
                let _ = handle.join();
                Err(e)
            }
            Err(_) => {
                stop_flag.store(true, Ordering::Relaxed);
                let _ = handle.join();
                Err(CaptureError::Pipeline(
                    "Timed out starting capture pipeline".into(),
                ))
            }
        }
    }

    /// Stops the active recording, flushes encoders, finalizes the MP4, and returns telemetry.
    pub fn stop_recording(&self) -> Result<RecordingFinishInfo> {
        let session = {
            let mut guard = self
                .active
                .lock()
                .map_err(|_| CaptureError::Pipeline("engine mutex poisoned".into()))?;
            guard
                .take()
                .ok_or_else(|| CaptureError::Pipeline("No active recording to stop".into()))?
        };

        session.stop_flag.store(true, Ordering::Relaxed);
        session.pause_flag.store(false, Ordering::Relaxed);
        let joined = session
            .handle
            .join()
            .map_err(|_| CaptureError::Pipeline("Recording thread panicked".into()))?;

        let unique_frames = self.counters.unique_frames.load(Ordering::Relaxed);
        let duplicated_frames = self.counters.duplicated_frames.load(Ordering::Relaxed);
        let dropped_frames = self.counters.dropped_frames.load(Ordering::Relaxed);

        self.counters.fps_tenths.store(0, Ordering::Relaxed);
        self.counters.elapsed_tenths.store(0, Ordering::Relaxed);
        self.counters.paused.store(false, Ordering::Relaxed);
        self.counters
            .audio_level_permille
            .store(0, Ordering::Relaxed);

        let (path, report) = joined?;

        if let Ok(bms) = session.bookmarks.lock()
            && !bms.is_empty()
        {
            let _ = save_markers(&path, &bms);
        }
        let main_dir = PathBuf::from(&session.settings_snapshot.output_dir);
        let rep_dir = PathBuf::from(&session.settings_snapshot.replay_output_dir);
        let _ = enforce_storage_cap(
            &[main_dir.as_path(), rep_dir.as_path()],
            session.settings_snapshot.max_storage_gb,
            &session.settings_snapshot.favorite_clips,
        );

        // Automatically re-arm Instant Replay if it was active before manual recording started.
        let replay_to_resume = self
            .resume_replay_after_rec
            .lock()
            .ok()
            .and_then(|mut g| g.take());
        if let Some(replay_cfg) = replay_to_resume {
            let _ = self.start_replay(&replay_cfg);
        }

        Ok(RecordingFinishInfo {
            output_path: path.to_string_lossy().into_owned(),
            duration_sec: report.duration_sec,
            video_frames: report.video_frames,
            unique_frames,
            duplicated_frames,
            dropped_frames,
            audio_frames: report.audio_frames,
            av_end_delta_ms: report.av_end_delta_ms,
            nvenc_host_bytes: report.nvenc_host_bytes,
        })
    }

    /// Captures a single lossless PNG screenshot of the configured capture target via WGC.
    pub fn take_screenshot(&self, settings: &AppSettings) -> Result<String> {
        let out_dir = settings.ensure_output_dir()?;
        let game_title = if settings.capture_mode == "window" {
            settings.window_title.as_deref()
        } else {
            None
        };
        let out_path = build_clip_output_path(
            &out_dir,
            game_title,
            settings.per_game_subfolders,
            "PulseScreenshot",
            "png",
        )?;

        let path_clone = out_path.clone();
        let cfg = settings.clone();
        let handle = thread::Builder::new()
            .name("pulse-screenshot".into())
            .spawn(move || capture_png_screenshot(&cfg, &path_clone))
            .map_err(|e| {
                CaptureError::Pipeline(format!("failed to spawn screenshot thread: {e}"))
            })?;

        handle
            .join()
            .map_err(|_| CaptureError::Pipeline("Screenshot thread panicked".into()))??;

        Ok(out_path.to_string_lossy().into_owned())
    }
}

impl Default for RecordingEngine {
    fn default() -> Self {
        Self::new()
    }
}

fn run_recording_thread(
    settings: AppSettings,
    output_path: PathBuf,
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    counters: Arc<LiveCounters>,
    ready_tx: crossbeam_channel::Sender<Result<()>>,
) -> Result<(PathBuf, SyncReport)> {
    // SAFETY: Initialize WinRT MTA for this thread.
    let ro_ok = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
    let res = run_recording_inner(settings, output_path, stop, pause, counters, ready_tx);
    if ro_ok {
        // SAFETY: Matches `RoInitialize`.
        unsafe { RoUninitialize() };
    }
    if let Err(ref e) = res {
        error!(error = %e, "Recording thread exited with error");
    }
    res
}

fn run_recording_inner(
    settings: AppSettings,
    output_path: PathBuf,
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    counters: Arc<LiveCounters>,
    ready_tx: crossbeam_channel::Sender<Result<()>>,
) -> Result<(PathBuf, SyncReport)> {
    let init = (|| -> Result<_> {
        let d3d = D3d11Context::create_best()?;
        let capture = start_capture_for_settings(&d3d, &settings)?;
        let fps = settings.fps.max(15);
        let (enc_w, enc_h) =
            resolve_target_dimensions(capture.width, capture.height, &settings.resolution);
        let scaler = if enc_w != capture.width || enc_h != capture.height {
            match GpuTextureScaler::new(&d3d, capture.width, capture.height, enc_w, enc_h, fps) {
                Ok(s) => {
                    info!(
                        src_w = capture.width,
                        src_h = capture.height,
                        dst_w = enc_w,
                        dst_h = enc_h,
                        "Enabled zero-copy D3D11 GPU resolution downscaler"
                    );
                    Some(s)
                }
                Err(e) => {
                    warn!(error = %e, "GPU scaler unavailable; encoding at native resolution");
                    None
                }
            }
        } else {
            None
        };
        let (out_w, out_h) = if scaler.is_some() {
            (enc_w, enc_h)
        } else {
            (capture.width, capture.height)
        };

        let enc_cfg = VideoEncoderConfig {
            width: out_w,
            height: out_h,
            fps,
            bitrate_bps: settings.bitrate_mbps.max(2) * 1_000_000,
            gop_seconds: 2,
            codec: VideoCodec::from_setting(&settings.video_codec),
            preference: EncoderPreference::from_setting(&settings.encoder_preference),
            preset: EncoderPreset::from_setting(&settings.encoder_preset),
        };
        let video_encoder = UniversalVideoEncoder::new(&d3d, &enc_cfg)?;
        let actual_codec = video_encoder.actual_codec();
        let sps_pps = video_encoder.parameter_sets()?;

        let enable_audio =
            settings.audio_loopback || settings.audio_mic || settings.discord_audio_track;
        let loopback = start_system_or_game_audio(&settings);
        let discord_cap = if settings.discord_audio_track {
            find_voice_chat_pid().and_then(|pid| {
                match WasapiCapture::start(WasapiSource::ProcessLoopback(pid)) {
                    Ok(c) => {
                        info!(pid, "Captured Discord/Voice Chat on separate audio track");
                        Some(c)
                    }
                    Err(e) => {
                        warn!(pid, error = %e, "Discord voice track unavailable");
                        None
                    }
                }
            })
        } else {
            None
        };
        let mic = if settings.audio_mic {
            match WasapiCapture::start_with_device(
                WasapiSource::Microphone,
                settings.mic_audio_device_id.clone(),
            ) {
                Ok(c) => Some(c),
                Err(e) => {
                    warn!(error = %e, "WASAPI mic unavailable");
                    None
                }
            }
        } else {
            None
        };
        let has_discord_track = discord_cap.is_some();
        let split_mic_track =
            settings.separate_audio_tracks && settings.audio_loopback && settings.audio_mic;
        let aac_encoder = if enable_audio {
            Some(MfAacEncoder::new(
                TARGET_SAMPLE_RATE,
                TARGET_CHANNELS as u32,
                AAC_BITRATE_BPS,
            )?)
        } else {
            None
        };
        let discord_aac_encoder = if has_discord_track && aac_encoder.is_some() {
            Some(MfAacEncoder::new(
                TARGET_SAMPLE_RATE,
                TARGET_CHANNELS as u32,
                AAC_BITRATE_BPS,
            )?)
        } else {
            None
        };
        let mic_aac_encoder = if split_mic_track && aac_encoder.is_some() {
            Some(MfAacEncoder::new(
                TARGET_SAMPLE_RATE,
                TARGET_CHANNELS as u32,
                AAC_BITRATE_BPS,
            )?)
        } else {
            None
        };
        let audio_track_count = (aac_encoder.is_some() as u8)
            + (discord_aac_encoder.is_some() as u8)
            + (mic_aac_encoder.is_some() as u8);

        let muxer = AsyncMuxer::spawn(
            if settings.crash_safe_fmp4 || actual_codec == VideoCodec::Hevc {
                ActiveMuxer::Fragmented(Box::new(FragmentedMp4Muxer::create(
                    &output_path,
                    out_w as u16,
                    out_h as u16,
                    fps,
                    actual_codec,
                    &sps_pps,
                    audio_track_count,
                )?))
            } else {
                ActiveMuxer::Standard(Box::new(PulseMp4Muxer::create_with_audio_tracks(
                    &output_path,
                    out_w as u16,
                    out_h as u16,
                    fps,
                    &sps_pps,
                    audio_track_count,
                )?))
            },
        )?;

        Ok((
            capture,
            scaler,
            video_encoder,
            loopback,
            discord_cap,
            mic,
            aac_encoder,
            discord_aac_encoder,
            mic_aac_encoder,
            muxer,
        ))
    })();

    let (
        capture,
        scaler,
        mut video_encoder,
        mut loopback,
        mut discord_cap,
        mut mic,
        mut aac_encoder,
        mut discord_aac_encoder,
        mut mic_aac_encoder,
        mut muxer,
    ) = match init {
        Ok(v) => {
            let _ = ready_tx.send(Ok(()));
            v
        }
        Err(e) => {
            let _ = ready_tx.send(Err(CaptureError::Pipeline(e.to_string())));
            return Err(e);
        }
    };

    let mut mixer = DriftLockedAudioMixer::new(mic.is_some());
    mixer.set_gains(
        settings.system_volume_pct as f32 / 100.0,
        settings.mic_volume_pct as f32 / 100.0,
    );
    mixer.set_discord(
        discord_cap.is_some(),
        settings.discord_volume_pct as f32 / 100.0,
    );
    mixer.set_mic_noise_gate(settings.mic_noise_gate);
    let mut sync_mon = AvSyncMonitor::default();

    let first_frame = capture
        .recv_timeout(Duration::from_secs(2))
        .ok_or_else(|| CaptureError::Pipeline("Timed out waiting for first WGC frame".into()))?;

    if let Some(ref lb) = loopback {
        while lb.chunks().try_recv().is_ok() {}
    }
    if let Some(ref dc) = discord_cap {
        while dc.chunks().try_recv().is_ok() {}
    }
    if let Some(ref m) = mic {
        while m.chunks().try_recv().is_ok() {}
    }

    boost_capture_thread_priority();
    let clock = MasterClock::start_now();
    let wall_start = Instant::now();
    let fps = settings.fps.max(15);
    let frame_interval_hns = 10_000_000i64 / (fps as i64);

    // Raise Windows timer resolution to 1 ms so high-FPS (60/120 FPS) pacing never stalls on
    // the default 15.6 ms OS scheduler tick.
    struct TimerPeriodGuard;
    impl Drop for TimerPeriodGuard {
        fn drop(&mut self) {
            // SAFETY: Matches `timeBeginPeriod(1)` below.
            unsafe {
                let _ = timeEndPeriod(1);
            }
        }
    }
    // SAFETY: Standard WinMM 1 ms timer resolution request for multimedia pacing.
    unsafe {
        let _ = timeBeginPeriod(1);
    }
    let _timer_guard = TimerPeriodGuard;

    let first_tex = match scaler {
        Some(ref s) => s.scale(&first_frame.texture)?,
        None => &first_frame.texture,
    };
    for pkt in video_encoder.encode_texture(first_tex, 0, true)? {
        sync_mon.record_video(pkt.pts_90k);
        muxer.write_video(pkt)?;
    }
    // Anchor WGC `system_relative_time_hns` timeline and keep a 2-frame jitter buffer (~16.7 ms
    // at 120 FPS) so DWM delivery jitter never drops or duplicates unique frames.
    let base_wgc_hns = first_frame.system_relative_time_hns;
    let buffer_delay_hns = frame_interval_hns * 2;
    let mut frame_queue: VecDeque<CapturedFrame> = VecDeque::with_capacity(6);
    let mut last_encoded_seq = first_frame.seq;
    let mut last_frame = first_frame;
    let mut unique_frames: u64 = 1;
    let mut duplicated_frames: u64 = 0;
    let mut skipped_schedule_frames: u64 = 0;
    counters.unique_frames.store(1, Ordering::Relaxed);
    counters.duplicated_frames.store(0, Ordering::Relaxed);
    counters.dropped_frames.store(0, Ordering::Relaxed);
    let mut frame_idx: u64 = 1;
    let mut next_frame_hns: i64 = exact_frame_due_hns(frame_idx, fps);

    let mut fps_window_start = Instant::now();
    let mut fps_window_frames = 1u64;
    let mut paused_total_hns: i64 = 0;
    let mut pause_started_hns: Option<i64> = None;

    info!(
        output = %output_path.display(),
        target_fps = fps,
        backend = video_encoder.backend_label(),
        "Engine recording loop started (system_relative_time_hns 2-frame buffer + CFR + async disk writer)"
    );

    while !stop.load(Ordering::Relaxed) {
        if pause.load(Ordering::Relaxed) {
            if pause_started_hns.is_none() {
                pause_started_hns = Some(clock.elapsed_hns());
            }
            // Drain incoming frames & audio while paused so buffers stay fresh.
            frame_queue.clear();
            let _ = capture.try_take_latest();
            if let Some(ref lb) = loopback {
                while lb.chunks().try_recv().is_ok() {}
            }
            if let Some(ref dc) = discord_cap {
                while dc.chunks().try_recv().is_ok() {}
            }
            if let Some(ref m) = mic {
                while m.chunks().try_recv().is_ok() {}
            }
            counters.fps_tenths.store(0, Ordering::Relaxed);
            counters.audio_level_permille.store(0, Ordering::Relaxed);
            thread::sleep(Duration::from_millis(10));
            continue;
        } else if let Some(p_start) = pause_started_hns.take() {
            paused_total_hns += (clock.elapsed_hns() - p_start).max(0);
        }

        // 1. Drain newly captured owned GPU frames into our 2–3 frame jitter buffer.
        capture.drain_into(&mut frame_queue);

        // 2. Drain WASAPI loopback, Discord voice, & mic chunks into the drift-locked mixer.
        let mut peak_permille = 0u64;
        if let Some(ref lb) = loopback {
            while let Ok(chunk) = lb.chunks().try_recv() {
                peak_permille = peak_permille.max(samples_level_permille(&chunk.samples));
                mixer.push_loopback(chunk);
            }
        }
        if let Some(ref dc) = discord_cap {
            while let Ok(chunk) = dc.chunks().try_recv() {
                peak_permille = peak_permille.max(samples_level_permille(&chunk.samples));
                mixer.push_discord(chunk);
            }
        }
        if let Some(ref m) = mic {
            while let Ok(chunk) = m.chunks().try_recv() {
                peak_permille = peak_permille.max(samples_level_permille(&chunk.samples));
                mixer.push_mic(chunk);
            }
        }
        if peak_permille > 0 {
            counters
                .audio_level_permille
                .store(peak_permille, Ordering::Relaxed);
        } else {
            let prev = counters.audio_level_permille.load(Ordering::Relaxed);
            if prev > 0 {
                counters
                    .audio_level_permille
                    .store(prev.saturating_mul(85) / 100, Ordering::Relaxed);
            }
        }

        // 3. Pace frames by WGC `system_relative_time_hns` with a 2-frame jitter buffer.
        let now_hns = (clock.elapsed_hns() - paused_total_hns).max(0);
        counters
            .elapsed_tenths
            .store((now_hns / 1_000_000) as u64, Ordering::Relaxed);
        let due_wall_hns = next_frame_hns + buffer_delay_hns;
        if now_hns >= due_wall_hns {
            let target_wgc_hns = base_wgc_hns + paused_total_hns + next_frame_hns;
            let (_picked_unique, skipped) = select_frame_by_wgc_timestamp(
                &mut frame_queue,
                &mut last_frame,
                target_wgc_hns,
                frame_interval_hns,
            );
            skipped_schedule_frames += skipped;

            let pts_90k = exact_cfr_pts_90k(frame_idx, fps);
            if last_frame.seq != last_encoded_seq {
                unique_frames += 1;
                last_encoded_seq = last_frame.seq;
            } else {
                duplicated_frames += 1;
            }
            let enc_tex = match scaler {
                Some(ref s) => s.scale(&last_frame.texture)?,
                None => &last_frame.texture,
            };
            for pkt in video_encoder.encode_texture(enc_tex, pts_90k, false)? {
                sync_mon.record_video(pkt.pts_90k);
                muxer.write_video(pkt)?;
                fps_window_frames += 1;
            }
            frame_idx += 1;
            next_frame_hns = exact_frame_due_hns(frame_idx, fps);
            // If encoder fell behind by >3 frames (e.g., OS stall), catch up frame_idx cleanly
            // so A/V stays locked without speeding up playback.
            if now_hns - (next_frame_hns + buffer_delay_hns) > frame_interval_hns * 3 {
                let target_idx = (((now_hns - buffer_delay_hns).max(0) as u128 * fps as u128)
                    / 10_000_000u128) as u64
                    + 1;
                skipped_schedule_frames += target_idx.saturating_sub(frame_idx);
                frame_idx = target_idx;
                next_frame_hns = exact_frame_due_hns(frame_idx, fps);
            }
        } else {
            let wait_us = ((due_wall_hns - now_hns) / 10).max(0) as u64;
            if wait_us > 1500 {
                // Sleep in 1 ms granularity (with `timeBeginPeriod(1)`), waking early on new WGC frame.
                capture.wait_and_drain(
                    Duration::from_micros((wait_us - 800).min(4000)),
                    &mut frame_queue,
                );
            } else if wait_us > 250 {
                thread::yield_now();
            } else {
                std::hint::spin_loop();
            }
        }

        // 4. Emit all due 1024-sample AAC frames anchored to the exact same video timeline
        // (subtracting `buffer_delay_hns` so audio and buffered video remain locked in sync).
        if let Some(ref mut aac) = aac_encoder {
            let elapsed_hns = (clock.elapsed_hns() - paused_total_hns - buffer_delay_hns).max(0);
            if discord_aac_encoder.is_some() || mic_aac_encoder.is_some() {
                for (pts_48k, sys_pcm, disc_pcm, mic_pcm) in
                    mixer.drain_due_triple_frames(elapsed_hns)
                {
                    let track0_pcm = if mic_aac_encoder.is_none() && mic.is_some() {
                        sys_pcm
                            .into_iter()
                            .zip(mic_pcm.iter().copied())
                            .map(|(a, b)| (a + b).clamp(-1.0, 1.0))
                            .collect()
                    } else {
                        sys_pcm
                    };
                    for pkt in aac.encode_f32(&track0_pcm, pts_48k)? {
                        sync_mon.record_audio(pkt.pts_48k + pkt.duration_48k as u64);
                        muxer.write_audio_track(0, &pkt)?;
                    }
                    let mut next_idx = 1usize;
                    if let Some(ref mut disc_aac) = discord_aac_encoder {
                        for pkt in disc_aac.encode_f32(&disc_pcm, pts_48k)? {
                            muxer.write_audio_track(next_idx, &pkt)?;
                        }
                        next_idx += 1;
                    }
                    if let Some(ref mut mic_aac) = mic_aac_encoder {
                        for pkt in mic_aac.encode_f32(&mic_pcm, pts_48k)? {
                            muxer.write_audio_track(next_idx, &pkt)?;
                        }
                    }
                }
            } else {
                for (pts_48k, pcm_f32) in mixer.drain_due_frames(elapsed_hns) {
                    for pkt in aac.encode_f32(&pcm_f32, pts_48k)? {
                        sync_mon.record_audio(pkt.pts_48k + pkt.duration_48k as u64);
                        muxer.write_audio_track(0, &pkt)?;
                    }
                }
            }
        }

        let dt = fps_window_start.elapsed().as_secs_f64();
        if dt >= 0.5 {
            let cur_fps = (fps_window_frames as f64 / dt) * 10.0;
            counters
                .fps_tenths
                .store(cur_fps.round() as u64, Ordering::Relaxed);
            counters
                .host_bytes
                .store(video_encoder.host_bytes(), Ordering::Relaxed);
            counters
                .unique_frames
                .store(unique_frames, Ordering::Relaxed);
            counters
                .duplicated_frames
                .store(duplicated_frames, Ordering::Relaxed);
            counters.dropped_frames.store(
                capture.dropped_frames() + skipped_schedule_frames,
                Ordering::Relaxed,
            );
            fps_window_start = Instant::now();
            fps_window_frames = 0;
        }
    }

    let total_dropped = capture.dropped_frames() + skipped_schedule_frames;
    counters
        .unique_frames
        .store(unique_frames, Ordering::Relaxed);
    counters
        .duplicated_frames
        .store(duplicated_frames, Ordering::Relaxed);
    counters
        .dropped_frames
        .store(total_dropped, Ordering::Relaxed);
    let wall_secs = wall_start.elapsed().as_secs_f64().max(0.001);
    info!(
        output = %output_path.display(),
        duration_sec = wall_secs,
        unique_frames,
        duplicated_frames,
        dropped_frames = total_dropped,
        unique_fps = unique_frames as f64 / wall_secs,
        "Recording frame summary"
    );

    if let Some(p_start) = pause_started_hns.take() {
        paused_total_hns += (clock.elapsed_hns() - p_start).max(0);
    }
    let end_hns = (clock.elapsed_hns() - paused_total_hns).max(0);
    capture.stop();
    if let Some(ref mut lb) = loopback {
        lb.stop();
    }
    if let Some(ref mut dc) = discord_cap {
        dc.stop();
    }
    if let Some(ref mut m) = mic {
        m.stop();
    }

    for pkt in video_encoder.finish(MasterClock::hns_to_90k(end_hns))? {
        sync_mon.record_video(pkt.pts_90k);
        muxer.write_video(pkt)?;
    }
    if let Some(ref mut aac) = aac_encoder {
        for pkt in aac.finish()? {
            sync_mon.record_audio(pkt.pts_48k + pkt.duration_48k as u64);
            muxer.write_audio_track(0, &pkt)?;
        }
    }
    let mut next_idx = 1usize;
    if let Some(ref mut disc_aac) = discord_aac_encoder {
        for pkt in disc_aac.finish()? {
            muxer.write_audio_track(next_idx, &pkt)?;
        }
        next_idx += 1;
    }
    if let Some(ref mut mic_aac) = mic_aac_encoder {
        for pkt in mic_aac.finish()? {
            muxer.write_audio_track(next_idx, &pkt)?;
        }
    }

    let host_bytes = video_encoder.host_bytes();
    let registrations = video_encoder.registrations();
    let (total_v_90k, total_a_48k) = muxer.finish(MasterClock::hns_to_90k(end_hns))?;
    let report = sync_mon.build_report(
        wall_start.elapsed().as_secs_f64(),
        total_v_90k,
        total_a_48k,
        mixer.drift_corrections,
        host_bytes,
        registrations,
    );
    Ok((output_path, report))
}

fn run_replay_thread(
    settings: AppSettings,
    stop: Arc<AtomicBool>,
    counters: Arc<LiveCounters>,
    ready_tx: crossbeam_channel::Sender<Result<Arc<Mutex<ReplayRingBuffer>>>>,
) {
    // SAFETY: Initialize WinRT MTA for this background Instant Replay thread.
    let ro_ok = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
    if let Err(e) = run_replay_inner(settings, stop, counters, ready_tx) {
        error!(error = %e, "Instant Replay thread exited with error");
    }
    if ro_ok {
        // SAFETY: Matches `RoInitialize`.
        unsafe { RoUninitialize() };
    }
}

fn run_replay_inner(
    settings: AppSettings,
    stop: Arc<AtomicBool>,
    counters: Arc<LiveCounters>,
    ready_tx: crossbeam_channel::Sender<Result<Arc<Mutex<ReplayRingBuffer>>>>,
) -> Result<()> {
    let init = (|| -> Result<_> {
        let d3d = D3d11Context::create_best()?;
        let capture = start_capture_for_settings(&d3d, &settings)?;
        let fps = settings.fps.max(15);
        let (enc_w, enc_h) =
            resolve_target_dimensions(capture.width, capture.height, &settings.resolution);
        let scaler = if enc_w != capture.width || enc_h != capture.height {
            GpuTextureScaler::new(&d3d, capture.width, capture.height, enc_w, enc_h, fps).ok()
        } else {
            None
        };
        let (out_w, out_h) = if scaler.is_some() {
            (enc_w, enc_h)
        } else {
            (capture.width, capture.height)
        };
        let enc_cfg = VideoEncoderConfig {
            width: out_w,
            height: out_h,
            fps,
            bitrate_bps: settings.bitrate_mbps.max(2) * 1_000_000,
            gop_seconds: 2,
            codec: VideoCodec::from_setting(&settings.video_codec),
            preference: EncoderPreference::from_setting(&settings.encoder_preference),
            preset: EncoderPreset::from_setting(&settings.encoder_preset),
        };
        let video_encoder = UniversalVideoEncoder::new(&d3d, &enc_cfg)?;
        let actual_codec = video_encoder.actual_codec();
        let sps_pps = video_encoder.parameter_sets()?;

        let enable_audio =
            settings.audio_loopback || settings.audio_mic || settings.discord_audio_track;
        let loopback = start_system_or_game_audio(&settings);
        let discord_cap = if settings.discord_audio_track {
            find_voice_chat_pid()
                .and_then(|pid| WasapiCapture::start(WasapiSource::ProcessLoopback(pid)).ok())
        } else {
            None
        };
        let mic = if settings.audio_mic {
            WasapiCapture::start_with_device(
                WasapiSource::Microphone,
                settings.mic_audio_device_id.clone(),
            )
            .ok()
        } else {
            None
        };
        let split_tracks =
            settings.separate_audio_tracks && settings.audio_loopback && settings.audio_mic;
        let aac_encoder = if enable_audio {
            MfAacEncoder::new(TARGET_SAMPLE_RATE, TARGET_CHANNELS as u32, AAC_BITRATE_BPS).ok()
        } else {
            None
        };
        let discord_aac_encoder = if discord_cap.is_some() && aac_encoder.is_some() {
            MfAacEncoder::new(TARGET_SAMPLE_RATE, TARGET_CHANNELS as u32, AAC_BITRATE_BPS).ok()
        } else {
            None
        };
        let mic_aac_encoder = if split_tracks && aac_encoder.is_some() {
            MfAacEncoder::new(TARGET_SAMPLE_RATE, TARGET_CHANNELS as u32, AAC_BITRATE_BPS).ok()
        } else {
            None
        };

        let ring = Arc::new(Mutex::new(ReplayRingBuffer::new_with_options(
            settings.replay_seconds,
            out_w as u16,
            out_h as u16,
            fps,
            actual_codec,
            sps_pps,
            aac_encoder.is_some(),
            discord_aac_encoder.is_some(),
            mic_aac_encoder.is_some(),
        )));

        Ok((
            capture,
            scaler,
            video_encoder,
            loopback,
            discord_cap,
            mic,
            aac_encoder,
            discord_aac_encoder,
            mic_aac_encoder,
            ring,
        ))
    })();

    let (
        capture,
        scaler,
        mut video_encoder,
        mut loopback,
        mut discord_cap,
        mut mic,
        mut aac_encoder,
        mut discord_aac_encoder,
        mut mic_aac_encoder,
        ring,
    ) = match init {
        Ok(v) => {
            let _ = ready_tx.send(Ok(Arc::clone(&v.9)));
            v
        }
        Err(e) => {
            let _ = ready_tx.send(Err(CaptureError::Pipeline(e.to_string())));
            return Err(e);
        }
    };

    let mut mixer = DriftLockedAudioMixer::new(mic.is_some());
    mixer.set_gains(
        settings.system_volume_pct as f32 / 100.0,
        settings.mic_volume_pct as f32 / 100.0,
    );
    mixer.set_discord(
        discord_cap.is_some(),
        settings.discord_volume_pct as f32 / 100.0,
    );
    mixer.set_mic_noise_gate(settings.mic_noise_gate);
    let first_frame = capture
        .recv_timeout(Duration::from_secs(2))
        .ok_or_else(|| CaptureError::Pipeline("Timed out waiting for first replay frame".into()))?;

    if let Some(ref lb) = loopback {
        while lb.chunks().try_recv().is_ok() {}
    }
    if let Some(ref dc) = discord_cap {
        while dc.chunks().try_recv().is_ok() {}
    }
    if let Some(ref m) = mic {
        while m.chunks().try_recv().is_ok() {}
    }

    boost_capture_thread_priority();
    let clock = MasterClock::start_now();
    let fps = settings.fps.max(15);
    let frame_interval_hns = 10_000_000i64 / (fps as i64);

    struct TimerGuard;
    impl Drop for TimerGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = timeEndPeriod(1);
            }
        }
    }
    unsafe {
        let _ = timeBeginPeriod(1);
    }
    let _tg = TimerGuard;

    let first_tex = match scaler {
        Some(ref s) => s
            .scale(&first_frame.texture)
            .unwrap_or(&first_frame.texture),
        None => &first_frame.texture,
    };
    if let Ok(pkts) = video_encoder.encode_texture(first_tex, 0, true)
        && let Ok(mut rg) = ring.lock()
    {
        for p in pkts {
            rg.push_video(p);
        }
    }
    let base_wgc_hns = first_frame.system_relative_time_hns;
    let buffer_delay_hns = frame_interval_hns * 2;
    let mut frame_queue: VecDeque<CapturedFrame> = VecDeque::with_capacity(6);
    let mut last_encoded_seq = first_frame.seq;
    let mut last_frame = first_frame;
    let mut unique_frames: u64 = 1;
    let mut duplicated_frames: u64 = 0;
    let mut skipped_schedule_frames: u64 = 0;
    let mut frame_idx: u64 = 1;
    let mut next_frame_hns = exact_frame_due_hns(frame_idx, fps);
    let mut last_stat_update = Instant::now();
    let mut replay_fps_frames = 1u64;

    info!(
        seconds = settings.replay_seconds,
        fps,
        backend = video_encoder.backend_label(),
        "Instant Replay background ring buffer armed (system_relative_time_hns 2-frame buffer + CFR)"
    );

    while !stop.load(Ordering::Relaxed) {
        capture.drain_into(&mut frame_queue);
        let mut peak_permille = 0u64;
        if let Some(ref lb) = loopback {
            while let Ok(chunk) = lb.chunks().try_recv() {
                peak_permille = peak_permille.max(samples_level_permille(&chunk.samples));
                mixer.push_loopback(chunk);
            }
        }
        if let Some(ref dc) = discord_cap {
            while let Ok(chunk) = dc.chunks().try_recv() {
                peak_permille = peak_permille.max(samples_level_permille(&chunk.samples));
                mixer.push_discord(chunk);
            }
        }
        if let Some(ref m) = mic {
            while let Ok(chunk) = m.chunks().try_recv() {
                peak_permille = peak_permille.max(samples_level_permille(&chunk.samples));
                mixer.push_mic(chunk);
            }
        }
        if peak_permille > 0 {
            counters
                .audio_level_permille
                .store(peak_permille, Ordering::Relaxed);
        } else {
            let prev = counters.audio_level_permille.load(Ordering::Relaxed);
            if prev > 0 {
                counters
                    .audio_level_permille
                    .store(prev.saturating_mul(85) / 100, Ordering::Relaxed);
            }
        }

        let now_hns = clock.elapsed_hns();
        let due_wall_hns = next_frame_hns + buffer_delay_hns;
        if now_hns >= due_wall_hns {
            let target_wgc_hns = base_wgc_hns + next_frame_hns;
            let (_picked_unique, skipped) = select_frame_by_wgc_timestamp(
                &mut frame_queue,
                &mut last_frame,
                target_wgc_hns,
                frame_interval_hns,
            );
            skipped_schedule_frames += skipped;

            let pts_90k = exact_cfr_pts_90k(frame_idx, fps);
            if last_frame.seq != last_encoded_seq {
                unique_frames += 1;
                last_encoded_seq = last_frame.seq;
            } else {
                duplicated_frames += 1;
            }
            let enc_tex = match scaler {
                Some(ref s) => s.scale(&last_frame.texture).unwrap_or(&last_frame.texture),
                None => &last_frame.texture,
            };
            if let Ok(pkts) = video_encoder.encode_texture(enc_tex, pts_90k, false)
                && let Ok(mut rg) = ring.lock()
            {
                for p in pkts {
                    rg.push_video(p);
                    replay_fps_frames += 1;
                }
            }
            frame_idx += 1;
            next_frame_hns = exact_frame_due_hns(frame_idx, fps);
            if now_hns - (next_frame_hns + buffer_delay_hns) > frame_interval_hns * 3 {
                let target_idx = (((now_hns - buffer_delay_hns).max(0) as u128 * fps as u128)
                    / 10_000_000u128) as u64
                    + 1;
                skipped_schedule_frames += target_idx.saturating_sub(frame_idx);
                frame_idx = target_idx;
                next_frame_hns = exact_frame_due_hns(frame_idx, fps);
            }
        } else {
            let wait_us = ((due_wall_hns - now_hns) / 10).max(0) as u64;
            if wait_us > 1500 {
                capture.wait_and_drain(
                    Duration::from_micros((wait_us - 800).min(4000)),
                    &mut frame_queue,
                );
            } else if wait_us > 250 {
                thread::yield_now();
            } else {
                std::hint::spin_loop();
            }
        }

        if let Some(ref mut aac) = aac_encoder {
            let elapsed_hns = (clock.elapsed_hns() - buffer_delay_hns).max(0);
            if discord_aac_encoder.is_some() || mic_aac_encoder.is_some() {
                for (pts_48k, sys_pcm, disc_pcm, mic_pcm) in
                    mixer.drain_due_triple_frames(elapsed_hns)
                {
                    let track0_pcm = if mic_aac_encoder.is_none() && mic.is_some() {
                        sys_pcm
                            .into_iter()
                            .zip(mic_pcm.iter().copied())
                            .map(|(a, b)| (a + b).clamp(-1.0, 1.0))
                            .collect()
                    } else {
                        sys_pcm
                    };
                    if let Ok(pkts) = aac.encode_f32(&track0_pcm, pts_48k)
                        && let Ok(mut rg) = ring.lock()
                    {
                        for p in pkts {
                            rg.push_audio(p);
                        }
                    }
                    if let Some(ref mut disc_aac) = discord_aac_encoder
                        && let Ok(pkts) = disc_aac.encode_f32(&disc_pcm, pts_48k)
                        && let Ok(mut rg) = ring.lock()
                    {
                        for p in pkts {
                            rg.push_voice_audio(p);
                        }
                    }
                    if let Some(ref mut mic_aac) = mic_aac_encoder
                        && let Ok(pkts) = mic_aac.encode_f32(&mic_pcm, pts_48k)
                        && let Ok(mut rg) = ring.lock()
                    {
                        for p in pkts {
                            rg.push_mic_audio(p);
                        }
                    }
                }
            } else {
                for (pts_48k, pcm_f32) in mixer.drain_due_frames(elapsed_hns) {
                    if let Ok(pkts) = aac.encode_f32(&pcm_f32, pts_48k)
                        && let Ok(mut rg) = ring.lock()
                    {
                        for p in pkts {
                            rg.push_audio(p);
                        }
                    }
                }
            }
        }

        let dt = last_stat_update.elapsed().as_secs_f64();
        if dt >= 0.5 {
            let cur_fps = (replay_fps_frames as f64 / dt) * 10.0;
            counters
                .fps_tenths
                .store(cur_fps.round() as u64, Ordering::Relaxed);
            counters
                .host_bytes
                .store(video_encoder.host_bytes(), Ordering::Relaxed);
            counters
                .unique_frames
                .store(unique_frames, Ordering::Relaxed);
            counters
                .duplicated_frames
                .store(duplicated_frames, Ordering::Relaxed);
            counters.dropped_frames.store(
                capture.dropped_frames() + skipped_schedule_frames,
                Ordering::Relaxed,
            );
            if let Ok(rg) = ring.lock() {
                let sec_tenths = (rg.buffered_seconds() * 10.0).round() as u64;
                counters
                    .replay_buffered_tenths
                    .store(sec_tenths, Ordering::Relaxed);
            }
            last_stat_update = Instant::now();
            replay_fps_frames = 0;
        }
    }

    info!(
        unique_frames,
        duplicated_frames,
        dropped_frames = capture.dropped_frames() + skipped_schedule_frames,
        "Instant Replay frame summary"
    );
    capture.stop();
    if let Some(ref mut lb) = loopback {
        lb.stop();
    }
    if let Some(ref mut dc) = discord_cap {
        dc.stop();
    }
    if let Some(ref mut m) = mic {
        m.stop();
    }
    Ok(())
}

fn start_capture_for_settings(
    d3d: &D3d11Context,
    settings: &AppSettings,
) -> Result<WgcCaptureSession> {
    match settings.capture_mode.as_str() {
        "window" => {
            if let Some(hwnd) = settings.window_hwnd {
                WgcCaptureSession::start_window(d3d, hwnd)
            } else {
                Err(CaptureError::InvalidConfig(
                    "No window selected for window capture".into(),
                ))
            }
        }
        "display" => WgcCaptureSession::start_monitor(d3d, settings.monitor_index),
        _ => WgcCaptureSession::start_monitor(d3d, 0),
    }
}

fn capture_png_screenshot(settings: &AppSettings, out_path: &PathBuf) -> Result<()> {
    // SAFETY: WinRT MTA for WGC screenshot thread.
    let ro_ok = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
    let res = (|| -> Result<()> {
        let d3d = D3d11Context::create_best()?;
        let capture = start_capture_for_settings(&d3d, settings)?;
        let frame = capture
            .recv_timeout(Duration::from_secs(2))
            .ok_or_else(|| {
                CaptureError::Pipeline("Timed out waiting for screenshot frame".into())
            })?;
        capture.stop();

        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: Valid `ID3D11Texture2D`.
        unsafe { frame.texture.GetDesc(&mut desc) };
        let w = desc.Width;
        let h = desc.Height;

        let staging_desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: desc.Format,
            SampleDesc: desc.SampleDesc,
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut staging: Option<ID3D11Texture2D> = None;
        // SAFETY: Standard staging texture creation for single screenshot readback.
        unsafe {
            d3d.device
                .CreateTexture2D(&staging_desc, None, Some(&mut staging))?;
        }
        let staging = staging.ok_or_else(|| {
            CaptureError::Pipeline("CreateTexture2D returned null staging".into())
        })?;

        let src_res: ID3D11Resource = frame.texture.cast()?;
        let dst_res: ID3D11Resource = staging.cast()?;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();

        // SAFETY: Copy GPU texture to staging and map for CPU read.
        let rgba = unsafe {
            d3d.context.CopyResource(&dst_res, &src_res);
            d3d.context
                .Map(&dst_res, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;

            let mut rgba = vec![0u8; (w * h * 4) as usize];
            let pitch = mapped.RowPitch as usize;
            let base = mapped.pData as *const u8;
            for y in 0..h as usize {
                let row = std::slice::from_raw_parts(base.add(y * pitch), (w as usize) * 4);
                let dst_row = &mut rgba[y * (w as usize) * 4..(y + 1) * (w as usize) * 4];
                for x in 0..w as usize {
                    let i = x * 4;
                    dst_row[i] = row[i + 2]; // R
                    dst_row[i + 1] = row[i + 1]; // G
                    dst_row[i + 2] = row[i]; // B
                    dst_row[i + 3] = 255; // A
                }
            }
            d3d.context.Unmap(&dst_res, 0);
            rgba
        };

        image::save_buffer(out_path, &rgba, w, h, image::ColorType::Rgba8)
            .map_err(|e| CaptureError::Pipeline(format!("PNG save failed: {e}")))?;
        Ok(())
    })();

    if ro_ok {
        // SAFETY: Matches `RoInitialize`.
        unsafe { RoUninitialize() };
    }
    res
}

/// Computes a fast perceptual audio level (`0..=1000`) from interleaved `f32` PCM samples
/// with zero heap allocation.
#[inline]
fn samples_level_permille(samples: &[f32]) -> u64 {
    if samples.is_empty() {
        return 0;
    }
    let mut sum_sq = 0.0f32;
    let step = (samples.len() / 64).max(1);
    let mut count = 0u32;
    let mut i = 0;
    while i < samples.len() {
        let s = samples[i];
        sum_sq += s * s;
        count += 1;
        i += step;
    }
    let rms = (sum_sq / count.max(1) as f32).sqrt();
    // Gentle perceptual curve so quiet speech & loud game explosions both animate cleanly.
    let boosted = (rms * 3.2).sqrt().clamp(0.0, 1.0);
    (boosted * 1000.0).round() as u64
}

#[cfg(test)]
mod cfr_120fps_tests {
    use super::*;

    #[test]
    fn exact_cfr_120fps_has_zero_timestamp_jitter() {
        for i in 1..=1000u64 {
            let prev = exact_cfr_pts_90k(i - 1, 120);
            let cur = exact_cfr_pts_90k(i, 120);
            assert_eq!(
                cur - prev,
                750,
                "120 FPS must be exact 750 ticks (8.333 ms) per frame"
            );
        }
        assert_eq!(exact_frame_due_hns(120, 120), 10_000_000);
    }

    /// Spawns a real visible 640×360 Win32 window presenting unique D3D11 frames at >= 120 Hz
    /// (`Present(0, 0)`, no VSync) so WGC receives a moving 120 Hz source.
    fn spawn_moving_120hz_test_window() -> (isize, Arc<AtomicBool>, JoinHandle<u64>) {
        use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, WPARAM};
        use windows::Win32::Graphics::Direct3D::{
            D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0,
        };
        use windows::Win32::Graphics::Direct3D11::{
            D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDeviceAndSwapChain,
            ID3D11Device, ID3D11DeviceContext, ID3D11RenderTargetView, ID3D11Texture2D,
        };
        use windows::Win32::Graphics::Dxgi::Common::{
            DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_DESC, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
        };
        use windows::Win32::Graphics::Dxgi::{
            DXGI_SWAP_CHAIN_DESC, DXGI_SWAP_EFFECT_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT,
            IDXGISwapChain,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE,
            PeekMessageW, RegisterClassW, SW_SHOWNOACTIVATE, ShowWindow, TranslateMessage,
            WNDCLASSW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
        };
        use windows_core::PCWSTR;

        unsafe extern "system" fn wnd_proc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }

        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let (tx, rx) = crossbeam_channel::bounded::<isize>(1);

        let handle = thread::spawn(move || -> u64 {
            let class_name: Vec<u16> = "Pulse120HzBenchWnd\0".encode_utf16().collect();
            let title: Vec<u16> = "Pulse 120Hz Moving Source\0".encode_utf16().collect();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            unsafe {
                let _ = RegisterClassW(&wc);
            }
            let hwnd = unsafe {
                CreateWindowExW(
                    Default::default(),
                    PCWSTR(class_name.as_ptr()),
                    PCWSTR(title.as_ptr()),
                    WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                    40,
                    40,
                    640,
                    360,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .expect("create 120 Hz benchmark window");
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }

            let sc_desc = DXGI_SWAP_CHAIN_DESC {
                BufferDesc: DXGI_MODE_DESC {
                    Width: 640,
                    Height: 360,
                    RefreshRate: DXGI_RATIONAL {
                        Numerator: 120,
                        Denominator: 1,
                    },
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    ..Default::default()
                },
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                OutputWindow: hwnd,
                Windowed: true.into(),
                SwapEffect: DXGI_SWAP_EFFECT_DISCARD,
                Flags: 0,
            };
            let fl = [D3D_FEATURE_LEVEL_11_0];
            let mut swap_chain: Option<IDXGISwapChain> = None;
            let mut dev: Option<ID3D11Device> = None;
            let mut ctx: Option<ID3D11DeviceContext> = None;
            unsafe {
                D3D11CreateDeviceAndSwapChain(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&fl),
                    D3D11_SDK_VERSION,
                    Some(&sc_desc),
                    Some(&mut swap_chain),
                    Some(&mut dev),
                    None,
                    Some(&mut ctx),
                )
                .expect("create D3D11 swap chain for 120 Hz source");
            }
            let swap_chain = swap_chain.unwrap();
            let dev = dev.unwrap();
            let ctx = ctx.unwrap();
            let backbuf: ID3D11Texture2D = unsafe { swap_chain.GetBuffer(0).unwrap() };
            let mut rtv: Option<ID3D11RenderTargetView> = None;
            unsafe {
                dev.CreateRenderTargetView(&backbuf, None, Some(&mut rtv))
                    .unwrap();
            }
            let rtv = rtv.unwrap();

            let _ = tx.send(hwnd.0 as isize);

            unsafe {
                let _ = timeBeginPeriod(1);
            }
            let start = Instant::now();
            let mut presented = 0u64;
            while !stop_bg.load(Ordering::Relaxed) {
                unsafe {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    let c = ((presented % 255) as f32) / 255.0;
                    let rgba = [c, 1.0 - c, ((presented * 3) % 255) as f32 / 255.0, 1.0];
                    ctx.ClearRenderTargetView(&rtv, &rgba);
                    let _ = swap_chain.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0));
                }
                presented += 1;
                // Pace source to ~125 Hz (8.0 ms per unique frame).
                let target_us = presented * 8_000;
                while (start.elapsed().as_micros() as u64) < target_us {
                    let rem = target_us.saturating_sub(start.elapsed().as_micros() as u64);
                    if rem > 1500 {
                        thread::sleep(Duration::from_millis(1));
                    } else {
                        std::hint::spin_loop();
                    }
                }
            }
            unsafe {
                let _ = timeEndPeriod(1);
                let _ = DestroyWindow(hwnd);
            }
            presented
        });

        let hwnd = rx.recv_timeout(Duration::from_secs(3)).expect("bench hwnd");
        (hwnd, stop, handle)
    }

    #[test]
    #[ignore = "requires live display and hardware GPU encoder"]
    fn live_120fps_cfr_pacing_benchmark() {
        let tmp_dir = std::env::temp_dir().join("pulse_120fps_bench");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let _ = std::fs::create_dir_all(&tmp_dir);

        let (bench_hwnd, stop_src, src_handle) = spawn_moving_120hz_test_window();
        std::thread::sleep(Duration::from_millis(150));

        let cfg = AppSettings {
            output_dir: tmp_dir.to_string_lossy().into_owned(),
            capture_mode: "window".into(),
            window_hwnd: Some(bench_hwnd),
            window_title: Some("Pulse 120Hz Moving Source".into()),
            fps: 120,
            bitrate_mbps: 36,
            resolution: "Native".into(),
            video_codec: "h264".into(),
            crash_safe_fmp4: true,
            audio_loopback: true,
            audio_mic: false,
            ..Default::default()
        };

        let engine = RecordingEngine::new();
        let path = engine
            .start_recording(&cfg)
            .expect("start 120 FPS recording");
        std::thread::sleep(Duration::from_millis(2500));
        let info = engine.stop_recording().expect("stop 120 FPS recording");
        stop_src.store(true, Ordering::Relaxed);
        let src_presented = src_handle.join().unwrap_or(0);

        let achieved_fps = info.video_frames as f64 / info.duration_sec.max(0.1);
        let unique_fps = info.unique_frames as f64 / info.duration_sec.max(0.1);
        println!(
            "120 FPS LIVE BENCHMARK: src_presented={}, encoded={}, unique={} ({:.1}/s), duplicated={}, dropped={}, duration={:.2}s, achieved_fps={:.1}, host_bytes={}, av_delta={:.1}ms",
            src_presented,
            info.video_frames,
            info.unique_frames,
            unique_fps,
            info.duplicated_frames,
            info.dropped_frames,
            info.duration_sec,
            achieved_fps,
            info.nvenc_host_bytes,
            info.av_end_delta_ms
        );

        if let Ok(out) = std::process::Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "packet=pts_time",
                "-of",
                "csv=p=0",
            ])
            .arg(&path)
            .output()
            && out.status.success()
        {
            let pts: Vec<f64> = String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter_map(|l| l.trim().parse::<f64>().ok())
                .collect();
            let mut max_jitter_ms = 0.0f64;
            for w in pts.windows(2) {
                let dt_ms = (w[1] - w[0]) * 1000.0;
                let jitter = (dt_ms - 8.333333).abs();
                if jitter > max_jitter_ms {
                    max_jitter_ms = jitter;
                }
            }
            println!(
                "ffprobe 120 FPS packet timing: {} packets, max_frame_jitter={:.3} ms",
                pts.len(),
                max_jitter_ms
            );
        }

        let _ = std::fs::remove_dir_all(&tmp_dir);

        assert!(
            unique_fps >= 115.0,
            "120 FPS benchmark requires >= 115.0 unique frames/s from moving 120 Hz source, got {:.1}/s (unique={}, duplicated={}, dropped={})",
            unique_fps,
            info.unique_frames,
            info.duplicated_frames,
            info.dropped_frames
        );
    }
}
