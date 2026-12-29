//! Cross-platform macOS & Linux capture, audio enumeration, screenshot, and recording backend.
//!
//! Preserves the exact same public API as the Windows D3D11/WGC/WASAPI modules so the
//! Pure Rust `egui`/`eframe` Dark Graphite Studio UI runs identically across all 6 targets
//! (Windows x64/ARM64, macOS Intel/Apple Silicon, Linux x64/ARM64).

pub mod audio {
    pub mod wasapi {
        use serde::Serialize;

        /// Descriptor for an active OS audio device.
        #[derive(Debug, Clone, Serialize)]
        #[serde(rename_all = "camelCase")]
        pub struct AudioDeviceInfo {
            pub id: String,
            pub name: String,
            pub is_default: bool,
        }

        /// Enumerates active audio output (`is_mic = false`) or microphone (`is_mic = true`) devices.
        pub fn enumerate_audio_devices(is_mic: bool) -> Vec<AudioDeviceInfo> {
            #[cfg(target_os = "macos")]
            {
                let mut list = vec![AudioDeviceInfo {
                    id: "default".into(),
                    name: if is_mic {
                        "macOS Default Microphone".into()
                    } else {
                        "macOS System Audio".into()
                    },
                    is_default: true,
                }];
                if let Ok(out) = std::process::Command::new("system_profiler")
                    .args(["SPAudioDataType"])
                    .output()
                {
                    let txt = String::from_utf8_lossy(&out.stdout);
                    for line in txt.lines() {
                        let t = line.trim();
                        if t.ends_with(':')
                            && !t.starts_with("Audio:")
                            && !t.starts_with("Devices:")
                            && !t.contains("Properties")
                        {
                            let name = t.trim_end_matches(':').trim();
                            if !name.is_empty() && name.len() < 80 {
                                list.push(AudioDeviceInfo {
                                    id: name.to_string(),
                                    name: name.to_string(),
                                    is_default: false,
                                });
                            }
                        }
                    }
                }
                list
            }
            #[cfg(not(target_os = "macos"))]
            {
                let mut list = vec![AudioDeviceInfo {
                    id: "default".into(),
                    name: if is_mic {
                        "Default Microphone (PulseAudio / PipeWire)".into()
                    } else {
                        "Default Desktop Audio (PulseAudio / PipeWire)".into()
                    },
                    is_default: true,
                }];
                let query = if is_mic { "sources" } else { "sinks" };
                if let Ok(out) = std::process::Command::new("pactl")
                    .args(["list", "short", query])
                    .output()
                    && out.status.success()
                {
                    let txt = String::from_utf8_lossy(&out.stdout);
                    for line in txt.lines() {
                        let cols: Vec<&str> = line.split('\t').collect();
                        if cols.len() >= 2 {
                            let id = cols[1].trim();
                            if !id.is_empty() {
                                list.push(AudioDeviceInfo {
                                    id: id.to_string(),
                                    name: id.to_string(),
                                    is_default: false,
                                });
                            }
                        }
                    }
                }
                list
            }
        }
    }
}

pub mod capture {
    use serde::{Deserialize, Serialize};

    use crate::error::Result;

    /// Information about a display monitor.
    #[derive(Debug, Clone, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct MonitorInfo {
        pub index: usize,
        pub hmonitor: isize,
        pub width: u32,
        pub height: u32,
        pub is_primary: bool,
    }

    /// Information about a capturable top-level desktop window.
    #[derive(Debug, Clone, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct WindowInfo {
        pub hwnd: isize,
        pub title: String,
        pub width: u32,
        pub height: u32,
    }

    /// Combined list of available capture targets (monitors + windows).
    #[derive(Debug, Clone, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct CaptureSources {
        pub monitors: Vec<MonitorInfo>,
        pub windows: Vec<WindowInfo>,
    }

    pub fn enumerate_monitors() -> Result<Vec<MonitorInfo>> {
        let mut monitors = Vec::new();

        #[cfg(target_os = "macos")]
        {
            if let Ok(out) = std::process::Command::new("system_profiler")
                .args(["SPDisplaysDataType"])
                .output()
            {
                let txt = String::from_utf8_lossy(&out.stdout);
                for line in txt.lines() {
                    let t = line.trim();
                    if let Some(rest) = t.strip_prefix("Resolution:") {
                        let nums: Vec<u32> = rest
                            .split(|c: char| !c.is_ascii_digit())
                            .filter(|s| !s.is_empty())
                            .filter_map(|s| s.parse().ok())
                            .collect();
                        if nums.len() >= 2 && nums[0] >= 640 && nums[1] >= 360 {
                            let idx = monitors.len();
                            monitors.push(MonitorInfo {
                                index: idx,
                                hmonitor: idx as isize,
                                width: nums[0],
                                height: nums[1],
                                is_primary: idx == 0,
                            });
                        }
                    }
                }
            }
        }

        #[cfg(not(target_os = "macos"))]
        {
            if let Ok(out) = std::process::Command::new("xrandr")
                .args(["--query"])
                .output()
                && out.status.success()
            {
                let txt = String::from_utf8_lossy(&out.stdout);
                for line in txt.lines() {
                    if line.contains(" connected") {
                        let is_primary = line.contains(" primary");
                        let dims = line.split_whitespace().find_map(|tok| {
                            let base = tok.split('+').next()?;
                            let (w_s, h_s) = base.split_once('x')?;
                            let w: u32 = w_s.parse().ok()?;
                            let h: u32 = h_s.parse().ok()?;
                            (w >= 320 && h >= 240).then_some((w, h))
                        });
                        if let Some((w, h)) = dims {
                            let idx = monitors.len();
                            monitors.push(MonitorInfo {
                                index: idx,
                                hmonitor: idx as isize,
                                width: w,
                                height: h,
                                is_primary: is_primary || idx == 0,
                            });
                        }
                    }
                }
            }
        }

        if monitors.is_empty() {
            monitors.push(MonitorInfo {
                index: 0,
                hmonitor: 0,
                width: 1920,
                height: 1080,
                is_primary: true,
            });
        }

        Ok(monitors)
    }

    pub fn enumerate_windows() -> Result<Vec<WindowInfo>> {
        let mut list = Vec::new();
        #[cfg(not(target_os = "macos"))]
        {
            if let Ok(out) = std::process::Command::new("wmctrl").args(["-lG"]).output()
                && out.status.success()
            {
                let txt = String::from_utf8_lossy(&out.stdout);
                for line in txt.lines() {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    if parts.len() >= 8 {
                        let hwnd = isize::from_str_radix(parts[0].trim_start_matches("0x"), 16)
                            .unwrap_or(0);
                        let width: u32 = parts[4].parse().unwrap_or(1280);
                        let height: u32 = parts[5].parse().unwrap_or(720);
                        let title = parts[7..].join(" ");
                        if !title.is_empty() && !title.starts_with("Pulse Capture") {
                            list.push(WindowInfo {
                                hwnd,
                                title,
                                width,
                                height,
                            });
                        }
                    }
                }
            }
        }
        Ok(list)
    }

    pub fn enumerate_sources() -> Result<CaptureSources> {
        Ok(CaptureSources {
            monitors: enumerate_monitors()?,
            windows: enumerate_windows()?,
        })
    }
}

pub mod d3d11 {
    /// Computes an even target `(width, height)` preserving aspect ratio for `"Native"`, `"1080p"`, or `"720p"`.
    pub fn resolve_target_dimensions(src_w: u32, src_h: u32, preset: &str) -> (u32, u32) {
        let max_h = match preset {
            "1080p" => 1080,
            "720p" => 720,
            _ => return ((src_w & !1).max(2), (src_h & !1).max(2)),
        };
        if src_h <= max_h || src_h == 0 {
            return ((src_w & !1).max(2), (src_h & !1).max(2));
        }
        let scale = max_h as f64 / src_h as f64;
        let dst_w = ((src_w as f64 * scale).round() as u32 & !1).max(2);
        let dst_h = (max_h & !1).max(2);
        (dst_w, dst_h)
    }
}

pub mod engine {
    use std::fs;
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use serde::Serialize;

    use crate::error::{CaptureError, Result};
    use crate::settings::AppSettings;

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

    /// Shared live counters readable by the UI telemetry poller.
    pub struct LiveCounters {
        pub fps_tenths: AtomicU64,
        pub host_bytes: AtomicU64,
        pub unique_frames: AtomicU64,
        pub duplicated_frames: AtomicU64,
        pub dropped_frames: AtomicU64,
        pub replay_active: AtomicBool,
        pub replay_buffered_tenths: AtomicU64,
        pub paused: AtomicBool,
        pub audio_level_permille: AtomicU64,
        pub audio_meter_available: AtomicBool,
    }

    impl Default for LiveCounters {
        fn default() -> Self {
            Self {
                fps_tenths: AtomicU64::new(0),
                host_bytes: AtomicU64::new(0),
                unique_frames: AtomicU64::new(0),
                duplicated_frames: AtomicU64::new(0),
                dropped_frames: AtomicU64::new(0),
                replay_active: AtomicBool::new(false),
                replay_buffered_tenths: AtomicU64::new(0),
                paused: AtomicBool::new(false),
                audio_level_permille: AtomicU64::new(0),
                audio_meter_available: AtomicBool::new(false),
            }
        }
    }

    struct ActiveUnixSession {
        child: Child,
        /// True when backed by `gst-launch-1.0 -e` (Wayland PipeWire portal — stop via SIGINT);
        /// false when backed by `ffmpeg` (X11 x11grab / macOS avfoundation — stop via `q\n`).
        stop_with_sigint: bool,
        /// Keeps the XDG Desktop Portal ScreenCast session alive while Wayland recording runs.
        _portal_stop: Option<Arc<AtomicBool>>,
        _portal_thread: Option<JoinHandle<()>>,
        meter_stop: Arc<AtomicBool>,
        meter_thread: Option<JoinHandle<()>>,
        output_path: PathBuf,
        started_at: Instant,
        paused_accum: Duration,
        pause_started: Option<Instant>,
        fps: u32,
    }

    struct ActiveUnixReplay {
        stop_flag: Arc<AtomicBool>,
        seg_dir: PathBuf,
        started_at: Instant,
        max_seconds: u32,
        handle: JoinHandle<()>,
    }

    /// High-level cross-platform recording engine for macOS & Linux.
    pub struct RecordingEngine {
        active: Mutex<Option<ActiveUnixSession>>,
        replay: Mutex<Option<ActiveUnixReplay>>,
        resume_replay_after_rec: Mutex<Option<AppSettings>>,
        pub counters: Arc<LiveCounters>,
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

        pub fn toggle_pause(&self) -> Result<bool> {
            let mut guard = self
                .active
                .lock()
                .map_err(|_| CaptureError::Pipeline("engine mutex poisoned".into()))?;
            let Some(session) = guard.as_mut() else {
                return Err(CaptureError::Pipeline(
                    "No active recording to pause".into(),
                ));
            };
            let next = !self.counters.paused.load(Ordering::Relaxed);
            let sig = if next { "-STOP" } else { "-CONT" };
            let pid = session.child.id().to_string();
            let _ = Command::new("kill").args([sig, &pid]).status();
            if next {
                session.pause_started = Some(Instant::now());
                self.counters.fps_tenths.store(0, Ordering::Relaxed);
                self.counters
                    .audio_level_permille
                    .store(0, Ordering::Relaxed);
            } else if let Some(ps) = session.pause_started.take() {
                session.paused_accum += ps.elapsed();
                self.counters
                    .fps_tenths
                    .store((session.fps as u64) * 10, Ordering::Relaxed);
            }
            self.counters.paused.store(next, Ordering::Relaxed);
            Ok(next)
        }

        pub fn is_replay_active(&self) -> bool {
            self.counters.replay_active.load(Ordering::Relaxed)
        }

        pub fn add_bookmark(&self) -> Result<f64> {
            if self.is_recording() {
                Ok(self.elapsed_sec())
            } else if self.is_replay_active() {
                Ok(self.replay_buffered_sec())
            } else {
                Err(CaptureError::Pipeline(
                    "Start a recording or arm Instant Replay before adding a bookmark".into(),
                ))
            }
        }

        pub fn replay_buffered_sec(&self) -> f64 {
            self.counters.replay_buffered_tenths.load(Ordering::Relaxed) as f64 / 10.0
        }

        pub fn live_fps(&self) -> f32 {
            self.counters.fps_tenths.load(Ordering::Relaxed) as f32 / 10.0
        }

        /// Returns true only when real OS audio level metering is active (never synthetic).
        pub fn audio_meter_available(&self) -> bool {
            self.counters.audio_meter_available.load(Ordering::Relaxed)
        }

        pub fn audio_level(&self) -> f32 {
            if !self.audio_meter_available() || self.is_paused() {
                return 0.0;
            }
            (self.counters.audio_level_permille.load(Ordering::Relaxed) as f32 / 1000.0)
                .clamp(0.0, 1.0)
        }

        pub fn elapsed_sec(&self) -> f64 {
            self.active
                .lock()
                .ok()
                .and_then(|g| {
                    g.as_ref().map(|s| {
                        let extra = s.pause_started.map(|p| p.elapsed()).unwrap_or_default();
                        s.started_at
                            .elapsed()
                            .saturating_sub(s.paused_accum + extra)
                            .as_secs_f64()
                    })
                })
                .unwrap_or(0.0)
        }

        pub fn start_replay(&self, settings: &AppSettings) -> Result<()> {
            if self.is_recording() {
                return Err(CaptureError::Pipeline(
                    "Cannot start Instant Replay while manual recording is active".into(),
                ));
            }
            let mut guard = self
                .replay
                .lock()
                .map_err(|_| CaptureError::Pipeline("replay mutex poisoned".into()))?;
            if guard.is_some() {
                return Ok(());
            }

            ensure_ffmpeg_installed()?;
            let ts = unix_ts();
            let seg_dir = std::env::temp_dir().join(format!("pulse_replay_{ts}"));
            fs::create_dir_all(&seg_dir)?;

            let stop_flag = Arc::new(AtomicBool::new(false));
            let stop_c = Arc::clone(&stop_flag);
            let counters = Arc::clone(&self.counters);
            let cfg = settings.clone().sanitized();
            let seg_dir_c = seg_dir.clone();

            self.counters.replay_active.store(true, Ordering::Relaxed);
            self.counters
                .replay_buffered_tenths
                .store(0, Ordering::Relaxed);

            let handle = thread::Builder::new()
                .name("pulse-unix-replay".into())
                .spawn(move || {
                    let pattern = seg_dir_c.join("seg_%05d.ts");
                    let mut cmd = build_unix_ffmpeg_command(&cfg, &pattern, true);
                    if let Ok(mut child) = cmd.spawn() {
                        let started = Instant::now();
                        let max_sec = cfg.replay_seconds as f64;
                        while !stop_c.load(Ordering::Relaxed) {
                            let elapsed = started.elapsed().as_secs_f64().min(max_sec);
                            counters
                                .replay_buffered_tenths
                                .store((elapsed * 10.0) as u64, Ordering::Relaxed);
                            prune_old_segments(
                                &seg_dir_c,
                                (cfg.replay_seconds / 2).max(2) as usize,
                            );
                            if let Ok(Some(_)) = child.try_wait() {
                                break;
                            }
                            thread::sleep(Duration::from_millis(250));
                        }
                        if let Some(mut stdin) = child.stdin.take() {
                            let _ = stdin.write_all(b"q\n");
                            let _ = stdin.flush();
                        }
                        let _ = child.wait();
                    }
                    counters.replay_active.store(false, Ordering::Relaxed);
                    counters.replay_buffered_tenths.store(0, Ordering::Relaxed);
                })
                .map_err(|e| CaptureError::Pipeline(format!("spawn replay thread: {e}")))?;

            *guard = Some(ActiveUnixReplay {
                stop_flag,
                seg_dir,
                started_at: Instant::now(),
                max_seconds: settings.replay_seconds,
                handle,
            });
            Ok(())
        }

        pub fn stop_replay(&self) {
            if let Ok(mut guard) = self.replay.lock()
                && let Some(rep) = guard.take()
            {
                rep.stop_flag.store(true, Ordering::Relaxed);
                let _ = rep.handle.join();
                let _ = fs::remove_dir_all(&rep.seg_dir);
            }
            self.counters.replay_active.store(false, Ordering::Relaxed);
            self.counters
                .replay_buffered_tenths
                .store(0, Ordering::Relaxed);
        }

        pub fn save_replay(&self, settings: &AppSettings) -> Result<ReplaySaveInfo> {
            let (seg_dir, dur_sec) = {
                let guard = self
                    .replay
                    .lock()
                    .map_err(|_| CaptureError::Pipeline("replay mutex poisoned".into()))?;
                let Some(rep) = guard.as_ref() else {
                    return Err(CaptureError::Pipeline(
                        "Instant Replay is not active".into(),
                    ));
                };
                (
                    rep.seg_dir.clone(),
                    rep.started_at
                        .elapsed()
                        .as_secs_f64()
                        .min(rep.max_seconds as f64),
                )
            };

            let out_dir = settings.ensure_replay_dir()?;
            let mut segs: Vec<PathBuf> = fs::read_dir(&seg_dir)?
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("ts"))
                .collect();
            segs.sort();
            if segs.is_empty() {
                return Err(CaptureError::Pipeline(
                    "Replay buffer is still warming up — wait 2 seconds".into(),
                ));
            }

            let list_file = seg_dir.join("concat.txt");
            let mut list_txt = String::new();
            for s in &segs {
                let escaped = s.to_string_lossy().replace('\'', "'\\''");
                list_txt.push_str(&format!("file '{escaped}'\n"));
            }
            fs::write(&list_file, list_txt)?;

            let out_path = out_dir.join(format!("PulseReplay_{}.mp4", unix_ts()));
            let status = Command::new("ffmpeg")
                .args([
                    "-y",
                    "-f",
                    "concat",
                    "-safe",
                    "0",
                    "-i",
                    &list_file.to_string_lossy(),
                    "-c",
                    "copy",
                    "-movflags",
                    "+faststart",
                    &out_path.to_string_lossy(),
                ])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map_err(|e| CaptureError::Pipeline(format!("ffmpeg concat failed: {e}")))?;

            if !status.success() {
                return Err(CaptureError::Pipeline(
                    "Failed to assemble Instant Replay clip".into(),
                ));
            }

            Ok(ReplaySaveInfo {
                output_path: out_path.to_string_lossy().into_owned(),
                duration_sec: dur_sec.max(1.0),
            })
        }

        pub fn start_recording(&self, settings: &AppSettings) -> Result<String> {
            let had_replay = self.is_replay_active();
            if had_replay {
                self.stop_replay();
                if let Ok(mut r) = self.resume_replay_after_rec.lock() {
                    *r = Some(settings.clone());
                }
            }

            let mut guard = self
                .active
                .lock()
                .map_err(|_| CaptureError::Pipeline("engine mutex poisoned".into()))?;
            if guard.is_some() {
                return Err(CaptureError::Pipeline(
                    "A recording is already in progress".into(),
                ));
            }

            let clean = settings.clone().sanitized();
            let out_dir = clean.ensure_output_dir()?;
            let output_path = out_dir.join(format!("PulseCapture_{}.mp4", unix_ts()));

            let (child, stop_with_sigint, portal_stop, portal_thread) = {
                #[cfg(target_os = "linux")]
                {
                    if is_wayland_session() {
                        let (gst_child, p_stop, p_thread) =
                            start_wayland_pipewire_recording(&clean, &output_path)?;
                        (gst_child, true, Some(p_stop), Some(p_thread))
                    } else {
                        ensure_ffmpeg_installed()?;
                        let child = build_unix_ffmpeg_command(&clean, &output_path, false)
                            .spawn()
                            .map_err(|e| {
                                CaptureError::Pipeline(format!("Failed to start ffmpeg: {e}"))
                            })?;
                        (child, false, None, None)
                    }
                }
                #[cfg(not(target_os = "linux"))]
                {
                    ensure_ffmpeg_installed()?;
                    let child = build_unix_ffmpeg_command(&clean, &output_path, false)
                        .spawn()
                        .map_err(|e| {
                            CaptureError::Pipeline(format!("Failed to start ffmpeg: {e}"))
                        })?;
                    (child, false, None, None)
                }
            };

            self.counters
                .fps_tenths
                .store((clean.fps as u64) * 10, Ordering::Relaxed);
            self.counters.host_bytes.store(0, Ordering::Relaxed);
            self.counters.paused.store(false, Ordering::Relaxed);
            self.counters
                .audio_level_permille
                .store(0, Ordering::Relaxed);
            self.counters
                .audio_meter_available
                .store(false, Ordering::Relaxed);

            let meter_stop = Arc::new(AtomicBool::new(false));
            let meter_thread = if clean.audio_loopback || clean.audio_mic {
                spawn_real_unix_audio_meter(
                    Arc::clone(&self.counters),
                    Arc::clone(&meter_stop),
                    clean.audio_loopback,
                )
            } else {
                None
            };

            let path_str = output_path.to_string_lossy().into_owned();
            *guard = Some(ActiveUnixSession {
                child,
                stop_with_sigint,
                _portal_stop: portal_stop,
                _portal_thread: portal_thread,
                meter_stop,
                meter_thread,
                output_path,
                started_at: Instant::now(),
                paused_accum: Duration::ZERO,
                pause_started: None,
                fps: clean.fps,
            });
            Ok(path_str)
        }

        pub fn stop_recording(&self) -> Result<RecordingFinishInfo> {
            let session_opt = {
                let mut guard = self
                    .active
                    .lock()
                    .map_err(|_| CaptureError::Pipeline("engine mutex poisoned".into()))?;
                guard.take()
            };
            let Some(mut session) = session_opt else {
                return Err(CaptureError::Pipeline("No active recording to stop".into()));
            };

            session.meter_stop.store(true, Ordering::Relaxed);
            if let Some(mh) = session.meter_thread.take() {
                let _ = mh.join();
            }
            self.counters
                .audio_meter_available
                .store(false, Ordering::Relaxed);

            if self.counters.paused.swap(false, Ordering::Relaxed) {
                let pid = session.child.id().to_string();
                let _ = Command::new("kill").args(["-CONT", &pid]).status();
            }

            if session.stop_with_sigint {
                let pid = session.child.id().to_string();
                let _ = Command::new("kill").args(["-INT", &pid]).status();
            } else if let Some(mut stdin) = session.child.stdin.take() {
                let _ = stdin.write_all(b"q\n");
                let _ = stdin.flush();
            }
            let _ = session.child.wait();

            if let Some(p_stop) = session._portal_stop.take() {
                p_stop.store(true, Ordering::Relaxed);
            }
            if let Some(p_thread) = session._portal_thread.take() {
                let _ = p_thread.join();
            }

            let extra = session
                .pause_started
                .map(|p| p.elapsed())
                .unwrap_or_default();
            let dur = session
                .started_at
                .elapsed()
                .saturating_sub(session.paused_accum + extra)
                .as_secs_f64()
                .max(0.1);

            self.counters.fps_tenths.store(0, Ordering::Relaxed);
            self.counters
                .audio_level_permille
                .store(0, Ordering::Relaxed);

            if let Some(prev_cfg) = self
                .resume_replay_after_rec
                .lock()
                .ok()
                .and_then(|mut g| g.take())
                && prev_cfg.replay_enabled
            {
                let _ = self.start_replay(&prev_cfg);
            }

            let est_frames = (dur * session.fps as f64) as u64;
            let est_audio = (dur * 48_000.0 / 1024.0) as u64;

            Ok(RecordingFinishInfo {
                output_path: session.output_path.to_string_lossy().into_owned(),
                duration_sec: dur,
                video_frames: est_frames,
                unique_frames: 0,
                duplicated_frames: 0,
                dropped_frames: 0,
                audio_frames: est_audio,
                av_end_delta_ms: 0.0,
                nvenc_host_bytes: 0,
            })
        }

        pub fn take_screenshot(&self, settings: &AppSettings) -> Result<String> {
            let out_dir = settings.ensure_output_dir()?;
            let out_path = out_dir.join(format!("PulseScreenshot_{}.png", unix_ts()));
            let out_str = out_path.to_string_lossy().into_owned();

            #[cfg(target_os = "macos")]
            {
                let st = Command::new("screencapture")
                    .args(["-x", &out_str])
                    .status()
                    .map_err(|e| {
                        CaptureError::Pipeline(format!("macOS screencapture failed: {e}"))
                    })?;
                if st.success() {
                    return Ok(out_str);
                }
                return Err(CaptureError::Pipeline(
                    "macOS screencapture returned error (check Screen Recording permission)".into(),
                ));
            }

            #[cfg(not(target_os = "macos"))]
            {
                // Try Wayland `grim`, then X11 `scrot`, then `import` (ImageMagick), then `ffmpeg`.
                for (prog, args) in [
                    ("grim", vec![out_str.as_str()]),
                    ("scrot", vec![out_str.as_str()]),
                    ("gnome-screenshot", vec!["-f", out_str.as_str()]),
                ] {
                    if let Ok(st) = Command::new(prog).args(&args).status()
                        && st.success()
                        && out_path.exists()
                    {
                        return Ok(out_str.clone());
                    }
                }
                let display = std::env::var("DISPLAY").unwrap_or_else(|_| ":0.0".into());
                let st = Command::new("ffmpeg")
                    .args([
                        "-y",
                        "-f",
                        "x11grab",
                        "-i",
                        &display,
                        "-frames:v",
                        "1",
                        &out_str,
                    ])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .map_err(|e| {
                        CaptureError::Pipeline(format!(
                            "Install grim, scrot, or ffmpeg for Linux screenshots: {e}"
                        ))
                    })?;
                if st.success() && out_path.exists() {
                    Ok(out_str)
                } else {
                    Err(CaptureError::Pipeline(
                        "Screenshot failed — ensure grim (Wayland) or scrot/ffmpeg (X11) is installed"
                            .into(),
                    ))
                }
            }
        }
    }

    impl Default for RecordingEngine {
        fn default() -> Self {
            Self::new()
        }
    }

    /// Spawns a real PulseAudio/PipeWire PCM level reader (`parec`) on Linux.
    /// If `parec` is unavailable (or on macOS), leaves `audio_meter_available = false` so the UI
    /// displays "AUDIO METER UNAVAILABLE" instead of a synthetic wave.
    fn spawn_real_unix_audio_meter(
        counters: Arc<LiveCounters>,
        stop: Arc<AtomicBool>,
        monitor_output: bool,
    ) -> Option<JoinHandle<()>> {
        #[cfg(target_os = "macos")]
        {
            let _ = (counters, stop, monitor_output);
            None
        }
        #[cfg(not(target_os = "macos"))]
        {
            use std::io::Read;

            let mut cmd = Command::new("parec");
            cmd.args([
                "--raw",
                "--format=s16le",
                "--channels=1",
                "--rate=8000",
                "--latency-msec=40",
            ]);
            if monitor_output
                && let Ok(out) = Command::new("pactl").args(["get-default-sink"]).output()
                && out.status.success()
            {
                let sink = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !sink.is_empty() {
                    cmd.args(["-d", &format!("{sink}.monitor")]);
                }
            }
            let Ok(mut child) = cmd
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            else {
                return None;
            };
            let Some(mut stdout) = child.stdout.take() else {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            };
            counters
                .audio_meter_available
                .store(true, Ordering::Relaxed);
            thread::Builder::new()
                .name("pulse-unix-audio-meter".into())
                .spawn(move || {
                    let mut buf = [0u8; 640]; // ~40 ms @ 8 kHz s16le mono
                    while !stop.load(Ordering::Relaxed) {
                        match stdout.read(&mut buf) {
                            Ok(n) if n >= 2 => {
                                let samples = n / 2;
                                let mut sum_sq = 0.0f32;
                                for chunk in buf[..samples * 2].chunks_exact(2) {
                                    let s = i16::from_le_bytes([chunk[0], chunk[1]]) as f32
                                        / i16::MAX as f32;
                                    sum_sq += s * s;
                                }
                                let rms = (sum_sq / samples as f32).sqrt();
                                let permille =
                                    ((rms * 3.2).sqrt().clamp(0.0, 1.0) * 1000.0).round() as u64;
                                counters
                                    .audio_level_permille
                                    .store(permille, Ordering::Relaxed);
                            }
                            _ => break,
                        }
                    }
                    let _ = child.kill();
                    let _ = child.wait();
                    counters.audio_level_permille.store(0, Ordering::Relaxed);
                    counters
                        .audio_meter_available
                        .store(false, Ordering::Relaxed);
                })
                .ok()
        }
    }

    fn unix_ts() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    fn ensure_ffmpeg_installed() -> Result<()> {
        let ok = Command::new("ffmpeg")
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            Ok(())
        } else {
            #[cfg(target_os = "macos")]
            let hint =
                "ffmpeg not found — install with `brew install ffmpeg` to enable macOS recording";
            #[cfg(not(target_os = "macos"))]
            let hint = "ffmpeg not found — install with `sudo apt install ffmpeg` (or your distro package manager)";
            Err(CaptureError::Pipeline(hint.into()))
        }
    }

    fn build_unix_ffmpeg_command(
        settings: &AppSettings,
        output: &Path,
        segmented: bool,
    ) -> Command {
        let mut cmd = Command::new("ffmpeg");
        cmd.arg("-y")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        let fps_str = settings.fps.clamp(15, 120).to_string();
        let bitrate_str = format!("{}M", settings.bitrate_mbps.clamp(2, 60));

        #[cfg(target_os = "macos")]
        {
            let audio_idx = if settings.audio_mic { "0" } else { "none" };
            let screen_spec = format!("{}:{audio_idx}", settings.monitor_index);
            cmd.args([
                "-f",
                "avfoundation",
                "-framerate",
                &fps_str,
                "-capture_cursor",
                "1",
                "-i",
                &screen_spec,
            ]);
            if settings.resolution == "1080p" {
                cmd.args(["-vf", "scale=-2:1080"]);
            } else if settings.resolution == "720p" {
                cmd.args(["-vf", "scale=-2:720"]);
            }
            cmd.args([
                "-c:v",
                "h264_videotoolbox",
                "-b:v",
                &bitrate_str,
                "-pix_fmt",
                "yuv420p",
            ]);
            if settings.audio_mic {
                cmd.args(["-c:a", "aac", "-b:a", "192k", "-ar", "48000"]);
            }
        }

        #[cfg(not(target_os = "macos"))]
        {
            let display = std::env::var("DISPLAY").unwrap_or_else(|_| ":0.0".into());
            cmd.args(["-f", "x11grab", "-framerate", &fps_str, "-i", &display]);
            if settings.audio_loopback || settings.audio_mic {
                let src = settings
                    .mic_audio_device_id
                    .as_deref()
                    .or(settings.output_audio_device_id.as_deref())
                    .unwrap_or("default");
                cmd.args(["-f", "pulse", "-i", src]);
            }
            if settings.resolution == "1080p" {
                cmd.args(["-vf", "scale=-2:1080"]);
            } else if settings.resolution == "720p" {
                cmd.args(["-vf", "scale=-2:720"]);
            }
            cmd.args([
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-tune",
                "zerolatency",
                "-b:v",
                &bitrate_str,
                "-pix_fmt",
                "yuv420p",
            ]);
            if settings.audio_loopback || settings.audio_mic {
                cmd.args(["-c:a", "aac", "-b:a", "192k", "-ar", "48000"]);
            }
        }

        if segmented {
            cmd.args([
                "-f",
                "segment",
                "-segment_time",
                "2",
                "-reset_timestamps",
                "1",
            ]);
        } else {
            cmd.args(["-movflags", "+faststart"]);
        }
        cmd.arg(output.to_string_lossy().as_ref());
        cmd
    }

    fn prune_old_segments(dir: &Path, keep: usize) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut segs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("ts"))
            .collect();
        segs.sort();
        if segs.len() > keep {
            for old in &segs[..segs.len() - keep] {
                let _ = fs::remove_file(old);
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn is_wayland_session() -> bool {
        let session_type = std::env::var("XDG_SESSION_TYPE").ok();
        let wayland_disp = std::env::var("WAYLAND_DISPLAY").ok();
        is_wayland_session_from_env(session_type.as_deref(), wayland_disp.as_deref())
    }

    #[cfg(target_os = "linux")]
    fn is_wayland_session_from_env(
        xdg_session_type: Option<&str>,
        wayland_display: Option<&str>,
    ) -> bool {
        if let Some(st) = xdg_session_type
            && st.eq_ignore_ascii_case("wayland")
        {
            return true;
        }
        wayland_display.is_some_and(|w| !w.trim().is_empty())
    }

    /// Starts a Linux Wayland screen recording via `org.freedesktop.portal.ScreenCast` (`ashpd`)
    /// + PipeWire (`gst-launch-1.0 -e pipewiresrc fd=<fd> path=<node_id>`).
    ///
    /// Keeps the XDG Desktop Portal session alive on a background thread until `portal_stop` is set.
    #[cfg(target_os = "linux")]
    fn start_wayland_pipewire_recording(
        settings: &AppSettings,
        output: &Path,
    ) -> Result<(Child, Arc<AtomicBool>, JoinHandle<()>)> {
        use std::os::fd::{AsRawFd, IntoRawFd};
        use std::os::unix::process::CommandExt;

        let has_gst = Command::new("gst-launch-1.0")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !has_gst {
            return Err(CaptureError::Pipeline(
                "Wayland PipeWire recording requires GStreamer (`gst-launch-1.0` + `gstreamer1-plugin-pipewire`)"
                    .into(),
            ));
        }

        let portal_stop = Arc::new(AtomicBool::new(false));
        let portal_stop_bg = Arc::clone(&portal_stop);
        let (tx, rx) = crossbeam_channel::bounded::<
            std::result::Result<(u32, std::os::fd::OwnedFd), String>,
        >(1);
        let capture_window = settings.capture_mode == "window";

        let portal_thread = thread::Builder::new()
            .name("pulse-wayland-portal".into())
            .spawn(move || {
                futures_lite::future::block_on(async move {
                    use ashpd::desktop::PersistMode;
                    use ashpd::desktop::screencast::{
                        CursorMode, Screencast, SelectSourcesOptions, SourceType,
                    };

                    let setup = async {
                        let proxy = Screencast::new().await.map_err(|e| e.to_string())?;
                        let session = proxy
                            .create_session(Default::default())
                            .await
                            .map_err(|e| e.to_string())?;
                        let sources = if capture_window {
                            SourceType::Window | SourceType::Monitor
                        } else {
                            SourceType::Monitor | SourceType::Window
                        };
                        proxy
                            .select_sources(
                                &session,
                                SelectSourcesOptions::default()
                                    .set_cursor_mode(CursorMode::Embedded)
                                    .set_sources(sources)
                                    .set_multiple(false)
                                    .set_persist_mode(PersistMode::DoNot),
                            )
                            .await
                            .map_err(|e| e.to_string())?;
                        let response = proxy
                            .start(&session, None, Default::default())
                            .await
                            .map_err(|e| e.to_string())?
                            .response()
                            .map_err(|e| e.to_string())?;
                        let node_id = response
                            .streams()
                            .first()
                            .map(|s| s.pipe_wire_node_id())
                            .ok_or_else(|| {
                                "XDG Desktop Portal returned no PipeWire streams".to_string()
                            })?;
                        let fd = proxy
                            .open_pipe_wire_remote(&session, Default::default())
                            .await
                            .map_err(|e| e.to_string())?;
                        Ok::<_, String>((session, node_id, fd))
                    }
                    .await;

                    match setup {
                        Ok((_session, node_id, fd)) => {
                            let _ = tx.send(Ok((node_id, fd)));
                            // Keep `_session` alive until recording stops so PipeWire keeps streaming.
                            while !portal_stop_bg.load(Ordering::Relaxed) {
                                thread::sleep(Duration::from_millis(100));
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(Err(e));
                        }
                    }
                });
            })
            .map_err(|e| CaptureError::Pipeline(format!("spawn portal thread: {e}")))?;

        let (node_id, owned_fd) = rx
            .recv_timeout(Duration::from_secs(60))
            .map_err(|_| {
                CaptureError::Pipeline("Timed out waiting for XDG ScreenCast portal".into())
            })?
            .map_err(|e| CaptureError::Pipeline(format!("XDG ScreenCast portal failed: {e}")))?;

        let raw_fd = owned_fd.as_raw_fd();
        let fps = settings.fps.clamp(15, 120);
        let kbps = settings.bitrate_mbps.clamp(2, 60) * 1000;

        let mut args: Vec<String> = vec![
            "-e".into(),
            "pipewiresrc".into(),
            format!("fd={raw_fd}"),
            format!("path={node_id}"),
            "do-timestamp=true".into(),
            "keepalive-time=1000".into(),
            "!".into(),
            "videoconvert".into(),
            "!".into(),
            "videorate".into(),
            "!".into(),
        ];
        if settings.resolution == "1080p" {
            args.extend([
                "videoscale".into(),
                "!".into(),
                format!("video/x-raw,height=1080,framerate={fps}/1"),
                "!".into(),
            ]);
        } else if settings.resolution == "720p" {
            args.extend([
                "videoscale".into(),
                "!".into(),
                format!("video/x-raw,height=720,framerate={fps}/1"),
                "!".into(),
            ]);
        } else {
            args.extend([format!("video/x-raw,framerate={fps}/1"), "!".into()]);
        }
        args.extend([
            "x264enc".into(),
            "tune=zerolatency".into(),
            "speed-preset=veryfast".into(),
            format!("bitrate={kbps}"),
            format!("key-int-max={}", fps * 2),
            "!".into(),
            "video/x-h264,profile=high".into(),
            "!".into(),
            "h264parse".into(),
            "!".into(),
            "mp4mux".into(),
            "name=mux".into(),
            "faststart=true".into(),
            "!".into(),
            "filesink".into(),
            format!("location={}", output.to_string_lossy()),
        ]);

        if settings.audio_loopback || settings.audio_mic {
            let src = settings
                .mic_audio_device_id
                .as_deref()
                .or(settings.output_audio_device_id.as_deref())
                .unwrap_or("default");
            args.extend([
                "pulsesrc".into(),
                format!("device={src}"),
                "!".into(),
                "audioconvert".into(),
                "!".into(),
                "audioresample".into(),
                "!".into(),
                "audio/x-raw,rate=48000,channels=2".into(),
                "!".into(),
                "voaacenc".into(),
                "bitrate=192000".into(),
                "!".into(),
                "aacparse".into(),
                "!".into(),
                "mux.".into(),
            ]);
        }

        let mut cmd = Command::new("gst-launch-1.0");
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // Clear FD_CLOEXEC on the PipeWire portal FD in the child process so `pipewiresrc` inherits it.
        let fd_to_inherit = raw_fd;
        unsafe {
            cmd.pre_exec(move || {
                let flags = libc::fcntl(fd_to_inherit, libc::F_GETFD);
                if flags >= 0 {
                    libc::fcntl(fd_to_inherit, libc::F_SETFD, flags & !libc::FD_CLOEXEC);
                }
                Ok(())
            });
        }

        let child = cmd.spawn().map_err(|e| {
            portal_stop.store(true, Ordering::Relaxed);
            CaptureError::Pipeline(format!(
                "Failed to start gst-launch-1.0 PipeWire pipeline: {e}"
            ))
        })?;
        // Parent can now close its duplicate of the FD once the child has inherited it.
        let _ = owned_fd.into_raw_fd();
        unsafe {
            libc::close(raw_fd);
        }

        Ok((child, portal_stop, portal_thread))
    }
}
