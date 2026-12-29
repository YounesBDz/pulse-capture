//! Core application state, backend orchestration, floating overlay, and top-level `eframe::App`
//! loop for Pulse Capture.

pub mod navigation;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use eframe::egui;
use egui::{
    Color32, ColorImage, CornerRadius, Frame, Margin, Pos2, RichText, Stroke, TextureHandle,
    TextureOptions, Vec2, ViewportBuilder, ViewportCommand, ViewportId,
};
use pulse_capture_core::audio::wasapi::{AudioDeviceInfo, enumerate_audio_devices};
use pulse_capture_core::capture::{self, CaptureSources};
use pulse_capture_core::compress::compress_mp4_for_discord;
use pulse_capture_core::engine::RecordingEngine;
use pulse_capture_core::gallery::{self, ClipItem};
use pulse_capture_core::settings::{self, AppSettings, GameProfile};
use pulse_capture_core::telemetry::{GpuStatus, SystemTelemetry, TelemetryCollector};

use crate::app::navigation::{
    LibraryDateFilter, LibraryMediaFilter, LibraryViewMode, NavRoute, SettingsCategory,
};
use crate::autostart;
use crate::clipboard;
use crate::components::buttons::{primary_button, secondary_button};
use crate::components::notifications::{Toast, render_toast};
use crate::components::sidebar::render_sidebar;
use crate::components::topbar::render_topbar;
use crate::fps_etw;
use crate::game_detect;
use crate::hotkeys::{GlobalHotkeyManager, HotkeyAction};
use crate::live_preview::LiveScreenPreview;
use crate::player::{InAppVideoPlayer, extract_mp4_thumbnail_native};
use crate::screens;
use crate::sound;
use crate::startup;
use crate::theme::{
    DARK, Palette, RecordVisualState, THEME_PRESETS, apply_theme_visuals, load_logo_texture,
    setup_fonts, sora, spacing, with_alpha,
};
use crate::tray::{SystemTrayHandle, TrayAction};

#[cfg(windows)]
use pulse_capture_core::encoder::EncoderProbeReport;
#[cfg(not(windows))]
#[derive(Debug, Clone, Default)]
pub struct EncoderProbeReport {
    pub hw_h264_mft: bool,
    pub hw_hevc_mft: bool,
    pub hw_av1_mft: bool,
    pub sw_h264_mft: bool,
}

struct ThumbResult {
    clip_path: String,
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

enum StartupProbeMsg {
    Gpu(GpuStatus),
    Encoders(EncoderProbeReport),
    Sources(CaptureSources),
    Audio {
        outputs: Vec<AudioDeviceInfo>,
        mics: Vec<AudioDeviceInfo>,
    },
    Clips(Vec<ClipItem>),
}

pub struct PulseNativeApp {
    pub engine: RecordingEngine,
    pub settings: AppSettings,
    telemetry_collector: TelemetryCollector,
    pub gpu: GpuStatus,
    pub encoder_probe: EncoderProbeReport,
    pub telemetry: SystemTelemetry,
    pub live_preview: LiveScreenPreview,
    pub sources: CaptureSources,
    pub clips: Vec<ClipItem>,

    // Navigation & Layout
    pub nav: NavRoute,
    pub sidebar_collapsed: bool,
    pub settings_category: SettingsCategory,

    // Library filters
    pub gallery_filter: LibraryMediaFilter,
    pub gallery_view_mode: LibraryViewMode,
    pub gallery_date_filter: LibraryDateFilter,
    pub gallery_game_filter: Option<String>,
    pub gallery_favorites_only: bool,
    pub gallery_bookmarked_only: bool,
    pub gallery_search: String,

    // Clip Editor
    pub preview_clip: Option<ClipItem>,
    pub preview_markers: Vec<f64>,
    pub video_player: Option<InAppVideoPlayer>,
    pub trim_start: f64,
    pub trim_end: f64,
    pub discord_export_running: bool,
    discord_export_tx: Sender<Result<PathBuf, String>>,
    discord_export_rx: Receiver<Result<PathBuf, String>>,

    // Audio devices
    pub output_audio_devices: Vec<AudioDeviceInfo>,
    pub mic_audio_devices: Vec<AudioDeviceInfo>,

    // Library inline state & confirmations
    pub renaming_path: Option<String>,
    pub rename_buf: String,
    pub confirm_delete_path: Option<String>,
    pub confirm_reset_settings: bool,

    // Game Profiles editor inputs
    pub new_profile_name: String,
    pub new_profile_exe: String,
    last_auto_profile_exe: Option<String>,

    last_poll: Instant,
    toast: Option<Toast>,

    // Brand logo & clip thumbnails
    logo_tex: Option<TextureHandle>,
    pub thumbs: HashMap<String, TextureHandle>,
    thumb_requested: HashSet<String>,
    thumb_tx: Sender<ThumbResult>,
    thumb_rx: Receiver<ThumbResult>,

    // Non-blocking background startup probe
    startup_rx: Receiver<StartupProbeMsg>,
    pending_replay_auto_arm: bool,
    first_frame_logged: bool,
    start_minimized_pending: bool,

    // Floating Overlay
    pub overlay_pinned: bool,
    pub overlay_flash_until: Option<Instant>,
    overlay_banner: Option<(String, Instant)>,
    pub overlay_compact: bool,
    pub overlay_needs_reposition: bool,

    // Game-Only Privacy Mode & ETW FPS
    pub detected_game: Option<game_detect::ForegroundGame>,
    pub active_game_replay_hwnd: Option<isize>,
    last_game_scan: Instant,
    pub etw_fps: fps_etw::EtwFpsMonitor,

    // Global Hotkeys
    egui_ctx: egui::Context,
    hotkey_tx: Sender<HotkeyAction>,
    hotkey_rx: Receiver<HotkeyAction>,
    hotkey_mgr: Option<GlobalHotkeyManager>,

    // System Tray & Close-to-Tray
    _tray: Option<SystemTrayHandle>,
    tray_rx: Receiver<TrayAction>,
    allow_exit: bool,
    is_hidden_to_tray: bool,

    // Live audio waveform ring buffer (fixed stack array — zero allocations)
    pub audio_wave_bars: [f32; 32],
    last_wave_tick: Instant,

    // First-Run Setup Wizard Modal
    pub show_first_run: bool,
    pub test_rec_running: bool,
    pub test_rec_result: Option<Result<String, String>>,
    test_rec_tx: Sender<Result<String, String>>,
    test_rec_rx: Receiver<Result<String, String>>,
}

impl PulseNativeApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        renderer_label: &str,
        start_minimized: bool,
    ) -> Self {
        startup::set_renderer_probe_mode(false);
        startup::log_step(&format!(
            "Graphics window created with renderer: {renderer_label}"
        ));
        if let Some(ref rs) = cc.wgpu_render_state {
            let info = rs.adapter.get_info();
            startup::log_step(&format!(
                "Active WGPU adapter: {} | Backend: {:?} | Type: {:?} | Driver: {} ({})",
                info.name, info.backend, info.device_type, info.driver, info.driver_info
            ));
        }

        setup_fonts(&cc.egui_ctx);
        let logo_tex = load_logo_texture(&cc.egui_ctx);

        let mut settings = AppSettings::load();
        settings.start_with_windows = autostart::is_enabled();
        startup::log_step(&format!(
            "Settings loaded (theme={}, replay_enabled={}, auto_replay={}, desktop_capture={}, start_minimized={}, output_dir={})",
            settings.theme,
            settings.replay_enabled,
            settings.auto_start_replay,
            settings.desktop_capture_enabled,
            start_minimized,
            settings.output_dir
        ));
        let engine = RecordingEngine::new();
        let pending_replay_auto_arm = settings.replay_enabled || settings.auto_start_replay;
        let etw_fps = if settings.overlay_fps_mode == "game_etw" {
            fps_etw::EtwFpsMonitor::start()
        } else {
            fps_etw::EtwFpsMonitor::inactive()
        };

        let mut telemetry_collector = TelemetryCollector::new_fast();
        let gpu = telemetry_collector.gpu_status();
        let telemetry =
            telemetry_collector.sample(&settings.output_dir, 0.0, false, false, false, 0.0, 0.0, 0);

        let egui_ctx = cc.egui_ctx.clone();
        let (hotkey_tx, hotkey_rx) = crossbeam_channel::unbounded();
        let hotkey_mgr = Some(GlobalHotkeyManager::start(
            settings.hotkeys.clone(),
            hotkey_tx.clone(),
            egui_ctx.clone(),
        ));
        startup::log_step("Global hotkey manager started");

        let (tray_tx, tray_rx) = crossbeam_channel::unbounded();
        let tray = SystemTrayHandle::create(egui_ctx.clone(), tray_tx);
        startup::log_step(if tray.is_some() {
            "System tray icon initialized"
        } else {
            "System tray icon skipped/unavailable"
        });

        let (thumb_tx, thumb_rx) = crossbeam_channel::unbounded();
        let (test_rec_tx, test_rec_rx) = crossbeam_channel::unbounded();
        let (discord_export_tx, discord_export_rx) = crossbeam_channel::unbounded();
        let (startup_tx, startup_rx) = crossbeam_channel::unbounded();
        let show_first_run = !settings.first_run_complete;

        let probe_settings = settings.clone();
        let probe_ctx = egui_ctx.clone();
        let _ = std::thread::Builder::new()
            .name("pulse-startup-probe".into())
            .spawn(move || {
                startup::log_step("Background startup probe started");

                let gpu = std::panic::catch_unwind(pulse_capture_core::telemetry::detect_gpu)
                    .unwrap_or_else(|_| GpuStatus {
                        name: "Standard Graphics (Software H.264 Fallback)".into(),
                        vram_mb: 0,
                        nvenc_available: false,
                        zero_copy_ready: false,
                    });
                startup::log_step(&format!(
                    "Background probe: GPU='{}' (VRAM={} MB, NVENC={}, fallback=Software H.264)",
                    gpu.name, gpu.vram_mb, gpu.nvenc_available
                ));
                let _ = startup_tx.send(StartupProbeMsg::Gpu(gpu));
                probe_ctx.request_repaint();

                #[cfg(windows)]
                {
                    let enc_probe =
                        std::panic::catch_unwind(pulse_capture_core::encoder::probe_available_encoders)
                            .unwrap_or_default();
                    startup::log_step(&format!(
                        "Background probe: MF encoders (hw_h264={}, hw_hevc={}, hw_av1={}, sw_h264={})",
                        enc_probe.hw_h264_mft,
                        enc_probe.hw_hevc_mft,
                        enc_probe.hw_av1_mft,
                        enc_probe.sw_h264_mft
                    ));
                    let _ = startup_tx.send(StartupProbeMsg::Encoders(enc_probe));
                    probe_ctx.request_repaint();
                }

                let sources = std::panic::catch_unwind(capture::enumerate_sources)
                    .ok()
                    .and_then(|r| r.ok())
                    .unwrap_or(CaptureSources {
                        monitors: Vec::new(),
                        windows: Vec::new(),
                    });
                startup::log_step(&format!(
                    "Background probe: {} monitor(s), {} window(s)",
                    sources.monitors.len(),
                    sources.windows.len()
                ));
                let _ = startup_tx.send(StartupProbeMsg::Sources(sources));
                probe_ctx.request_repaint();

                let outputs =
                    std::panic::catch_unwind(|| enumerate_audio_devices(false)).unwrap_or_default();
                let mics =
                    std::panic::catch_unwind(|| enumerate_audio_devices(true)).unwrap_or_default();
                startup::log_step(&format!(
                    "Background probe: {} audio output(s), {} microphone(s)",
                    outputs.len(),
                    mics.len()
                ));
                let _ = startup_tx.send(StartupProbeMsg::Audio { outputs, mics });
                probe_ctx.request_repaint();

                let clips =
                    std::panic::catch_unwind(|| scan_clips(&probe_settings)).unwrap_or_default();
                startup::log_step(&format!(
                    "Background probe: {} clip(s) indexed",
                    clips.len()
                ));
                let _ = startup_tx.send(StartupProbeMsg::Clips(clips));
                probe_ctx.request_repaint();
            });

        startup::log_step("PulseNativeApp::new completed; entering main UI loop");

        Self {
            engine,
            settings,
            telemetry_collector,
            gpu,
            encoder_probe: EncoderProbeReport::default(),
            telemetry,
            live_preview: LiveScreenPreview::new(),
            sources: CaptureSources {
                monitors: Vec::new(),
                windows: Vec::new(),
            },
            clips: Vec::new(),
            nav: NavRoute::Overview,
            sidebar_collapsed: false,
            settings_category: SettingsCategory::Video,
            gallery_filter: LibraryMediaFilter::All,
            gallery_view_mode: LibraryViewMode::Grid,
            gallery_date_filter: LibraryDateFilter::AllTime,
            gallery_game_filter: None,
            gallery_favorites_only: false,
            gallery_bookmarked_only: false,
            gallery_search: String::new(),
            preview_clip: None,
            preview_markers: Vec::new(),
            video_player: None,
            trim_start: 0.0,
            trim_end: 0.0,
            discord_export_running: false,
            discord_export_tx,
            discord_export_rx,
            output_audio_devices: Vec::new(),
            mic_audio_devices: Vec::new(),
            renaming_path: None,
            rename_buf: String::new(),
            confirm_delete_path: None,
            confirm_reset_settings: false,
            new_profile_name: String::new(),
            new_profile_exe: String::new(),
            last_auto_profile_exe: None,
            last_poll: Instant::now(),
            toast: None,
            logo_tex,
            thumbs: HashMap::new(),
            thumb_requested: HashSet::new(),
            thumb_tx,
            thumb_rx,
            startup_rx,
            pending_replay_auto_arm,
            first_frame_logged: false,
            start_minimized_pending: start_minimized,
            overlay_pinned: false,
            overlay_flash_until: None,
            overlay_banner: None,
            overlay_compact: false,
            overlay_needs_reposition: true,
            detected_game: None,
            active_game_replay_hwnd: None,
            last_game_scan: Instant::now() - Duration::from_secs(5),
            etw_fps,
            egui_ctx,
            hotkey_tx,
            hotkey_rx,
            hotkey_mgr,
            _tray: tray,
            tray_rx,
            allow_exit: false,
            is_hidden_to_tray: start_minimized,
            audio_wave_bars: [0.0; 32],
            last_wave_tick: Instant::now(),
            show_first_run,
            test_rec_running: false,
            test_rec_result: None,
            test_rec_tx,
            test_rec_rx,
        }
    }

    pub fn restart_hotkeys(&mut self) {
        if let Some(old) = self.hotkey_mgr.take() {
            old.stop();
        }
        self.hotkey_mgr = Some(GlobalHotkeyManager::start(
            self.settings.hotkeys.clone(),
            self.hotkey_tx.clone(),
            self.egui_ctx.clone(),
        ));
    }

    pub fn restart_replay_if_active(&mut self, p: Palette) {
        if self.engine.is_replay_active() {
            self.engine.stop_replay();
            if let Err(e) = self.engine.start_replay(&self.settings) {
                self.push_toast("Replay restart failed", e.to_string(), p.recording);
            } else {
                self.push_toast(
                    "Instant Replay updated",
                    format!("{}s rolling buffer active", self.settings.replay_seconds),
                    p.accent,
                );
            }
        }
    }

    pub fn toggle_pause_now(&mut self, p: Palette) {
        if !self.engine.is_recording() {
            self.push_toast(
                "Not recording",
                "Start a recording before pausing",
                p.warning,
            );
            return;
        }
        match self.engine.toggle_pause() {
            Ok(paused) => {
                self.flash_overlay(2500);
                self.push_toast(
                    if paused {
                        "Recording Paused"
                    } else {
                        "Recording Resumed"
                    },
                    "",
                    p.warning,
                );
            }
            Err(e) => self.push_toast("Pause failed", e.to_string(), p.recording),
        }
    }

    pub fn toggle_replay_arm(&mut self, p: Palette) {
        if self.engine.is_replay_active() {
            self.engine.stop_replay();
            self.settings.replay_enabled = false;
            self.active_game_replay_hwnd = None;
            self.save_settings();
            self.push_toast(
                "Instant Replay disarmed",
                "Rolling RAM buffer stopped",
                p.muted,
            );
        } else {
            let eff = match self.effective_capture_settings_for_privacy() {
                Ok(s) => s,
                Err(msg) => {
                    self.push_toast("Game-Only Privacy Mode", msg, p.warning);
                    return;
                }
            };
            match self.engine.start_replay(&eff) {
                Ok(()) => {
                    self.settings.replay_enabled = true;
                    self.active_game_replay_hwnd = if !self.settings.desktop_capture_enabled {
                        eff.window_hwnd
                    } else {
                        None
                    };
                    self.save_settings();
                    self.flash_overlay(2500);
                    self.push_toast(
                        "Instant Replay armed",
                        format!(
                            "{}s rolling RAM buffer active",
                            self.settings.replay_seconds
                        ),
                        p.accent,
                    );
                }
                Err(e) => self.push_toast("Replay start failed", e.to_string(), p.recording),
            }
        }
    }

    pub fn open_in_clip_editor(&mut self, clip: ClipItem) {
        let dur = clip.duration_sec.unwrap_or(10.0).max(0.1);
        self.trim_start = 0.0;
        self.trim_end = dur;
        self.preview_markers = gallery::load_markers(&PathBuf::from(&clip.path));
        self.video_player = if clip.kind == "video" {
            Some(InAppVideoPlayer::open(
                clip.path.clone(),
                dur,
                self.egui_ctx.clone(),
            ))
        } else {
            None
        };
        self.request_thumbnail(&clip);
        self.preview_clip = Some(clip);
        self.nav = NavRoute::ClipEditor;
    }

    pub fn close_preview(&mut self) {
        self.preview_clip = None;
        self.preview_markers.clear();
        self.video_player = None;
    }

    pub fn is_clip_favorite(&self, path: &str) -> bool {
        self.settings
            .favorite_clips
            .iter()
            .any(|p| p.eq_ignore_ascii_case(path))
    }

    pub fn toggle_clip_favorite(&mut self, path: &str, p: Palette) {
        if let Some(pos) = self
            .settings
            .favorite_clips
            .iter()
            .position(|f| f.eq_ignore_ascii_case(path))
        {
            self.settings.favorite_clips.remove(pos);
            self.save_settings();
            self.push_toast("Removed from Favorites", file_name_only(path), p.muted);
        } else {
            self.settings.favorite_clips.push(path.to_string());
            self.save_settings();
            self.push_toast(
                "Saved to Favorites",
                format!("{} (protected from auto-cap)", file_name_only(path)),
                p.warning,
            );
        }
    }

    pub fn copy_clip_to_clipboard(&mut self, path: &str, p: Palette) {
        match clipboard::copy_file_to_clipboard(&PathBuf::from(path)) {
            Ok(()) => {
                sound::play_cue(
                    sound::SoundCue::Screenshot,
                    self.settings.notification_sounds,
                );
                self.push_toast(
                    "Copied to Clipboard",
                    format!(
                        "Press Ctrl+V in Discord or Explorer ({})",
                        file_name_only(path)
                    ),
                    p.success,
                );
            }
            Err(e) => self.push_toast("Clipboard copy failed", e, p.recording),
        }
    }

    pub fn start_discord_export(&mut self, path: String, p: Palette) {
        if self.discord_export_running {
            self.push_toast(
                "Compression already running",
                "Wait for the current Discord export to finish",
                p.warning,
            );
            return;
        }
        self.discord_export_running = true;
        self.push_toast(
            "Compressing for Discord (<10 MB)...",
            file_name_only(&path),
            p.accent,
        );
        let tx = self.discord_export_tx.clone();
        let ctx = self.egui_ctx.clone();
        let _ = std::thread::Builder::new()
            .name("pulse-discord-compress".into())
            .spawn(move || {
                let res =
                    compress_mp4_for_discord(&PathBuf::from(&path), 9.2).map_err(|e| e.to_string());
                let _ = tx.send(res);
                ctx.request_repaint();
            });
    }

    pub fn add_bookmark_now(&mut self, p: Palette) {
        match self.engine.add_bookmark() {
            Ok(t) => {
                sound::play_cue(
                    sound::SoundCue::Screenshot,
                    self.settings.notification_sounds,
                );
                let ts = format_duration(t);
                self.flash_overlay_banner(format!("Bookmark {ts}"), 2200);
                self.push_toast(
                    "Highlight Bookmark Added",
                    format!("Marked at {ts} (saved with this clip)"),
                    p.warning,
                );
            }
            Err(e) => {
                self.push_toast("Bookmark unavailable", e.to_string(), p.warning);
            }
        }
    }

    pub fn add_or_select_game_profile(&mut self, name: String, exe_name: String, p: Palette) {
        let exe_trimmed = exe_name.trim().to_string();
        if exe_trimmed.is_empty() {
            return;
        }
        if let Some(existing) = self
            .settings
            .game_profiles
            .iter()
            .find(|gp| gp.exe_name.eq_ignore_ascii_case(&exe_trimmed))
            .cloned()
        {
            self.push_toast(
                "Profile already exists",
                format!("{} ({})", existing.name, existing.exe_name),
                p.accent,
            );
            return;
        }
        let prof = GameProfile {
            name: if name.trim().is_empty() {
                exe_trimmed.clone()
            } else {
                name.trim().to_string()
            },
            exe_name: exe_trimmed,
            fps: self.settings.fps,
            bitrate_mbps: self.settings.bitrate_mbps,
            video_codec: self.settings.video_codec.clone(),
            replay_seconds: self.settings.replay_seconds,
            game_audio_only: self.settings.game_audio_only,
            discord_audio_track: self.settings.discord_audio_track,
            separate_audio_tracks: self.settings.separate_audio_tracks,
            auto_apply: true,
        };
        let label = prof.name.clone();
        self.settings.game_profiles.push(prof);
        self.save_settings();
        self.push_toast("Game profile created", label, p.success);
    }

    pub fn apply_game_profile(&mut self, prof: &GameProfile, p: Palette) {
        self.settings.fps = prof.fps;
        self.settings.bitrate_mbps = prof.bitrate_mbps;
        self.settings.video_codec = prof.video_codec.clone();
        self.settings.replay_seconds = prof.replay_seconds;
        self.settings.game_audio_only = prof.game_audio_only;
        self.settings.discord_audio_track = prof.discord_audio_track;
        self.settings.separate_audio_tracks = prof.separate_audio_tracks;
        self.save_settings();
        self.restart_replay_if_active(p);
        self.push_toast(
            format!("Profile applied: {}", prof.name),
            format!(
                "{} FPS • {} Mbps • {}",
                prof.fps,
                prof.bitrate_mbps,
                prof.video_codec.to_uppercase()
            ),
            p.primary,
        );
    }

    pub fn push_toast(
        &mut self,
        title: impl Into<String>,
        detail: impl Into<String>,
        color: Color32,
    ) {
        let now = Instant::now();
        self.toast = Some(Toast {
            title: title.into(),
            detail: detail.into(),
            color,
            created: now,
            expires: now + Duration::from_secs(4),
        });
    }

    pub fn record_visual_state(&self) -> RecordVisualState {
        if self.telemetry.recording {
            if self.telemetry.paused {
                RecordVisualState::Paused
            } else {
                RecordVisualState::Recording
            }
        } else {
            RecordVisualState::Idle
        }
    }

    fn tick_audio_waveform(&mut self) {
        if self.last_wave_tick.elapsed() < Duration::from_millis(42) {
            return;
        }
        self.last_wave_tick = Instant::now();
        let active =
            (self.telemetry.recording && !self.telemetry.paused) || self.telemetry.replay_active;
        if active {
            let lvl = self.engine.audio_level();
            self.audio_wave_bars.copy_within(1..32, 0);
            self.audio_wave_bars[31] = lvl;
        } else {
            for b in &mut self.audio_wave_bars {
                *b *= 0.80;
                if *b < 0.005 {
                    *b = 0.0;
                }
            }
        }
    }

    pub fn save_settings(&mut self) {
        if let Err(e) = self.settings.save() {
            self.push_toast("Settings save failed", e.to_string(), DARK.recording);
        }
    }

    pub fn open_folder_or_toast(
        &mut self,
        dir_res: pulse_capture_core::error::Result<PathBuf>,
        p: Palette,
    ) {
        match dir_res {
            Ok(dir) => {
                if let Err(e) = open_path_in_os(&dir.to_string_lossy()) {
                    self.push_toast("Could not open folder", e.to_string(), p.recording);
                }
            }
            Err(e) => {
                self.push_toast("Invalid folder path", e.to_string(), p.recording);
            }
        }
    }

    pub fn refresh_clips(&mut self) {
        self.clips = scan_clips(&self.settings);
    }

    pub fn refresh_sources(&mut self) {
        if let Ok(src) = capture::enumerate_sources() {
            self.sources = src;
        }
    }

    pub fn request_thumbnail(&mut self, clip: &ClipItem) {
        if self.thumbs.contains_key(&clip.path) || self.thumb_requested.contains(&clip.path) {
            return;
        }
        self.thumb_requested.insert(clip.path.clone());
        let path = clip.path.clone();
        let kind = clip.kind.clone();
        let tx = self.thumb_tx.clone();
        std::thread::spawn(move || {
            if let Some(res) = load_clip_thumbnail(&path, &kind) {
                let _ = tx.send(res);
            }
        });
    }

    fn drain_thumbnails(&mut self, ctx: &egui::Context) {
        while let Ok(res) = self.thumb_rx.try_recv() {
            let color_img = ColorImage::from_rgba_unmultiplied([res.width, res.height], &res.rgba);
            let tex = ctx.load_texture(
                format!("thumb_{}", res.clip_path),
                color_img,
                TextureOptions::LINEAR,
            );
            self.thumbs.insert(res.clip_path, tex);
        }
    }

    fn flash_overlay(&mut self, ms: u64) {
        self.overlay_flash_until = Some(Instant::now() + Duration::from_millis(ms));
        self.overlay_needs_reposition = true;
    }

    fn flash_overlay_banner(&mut self, text: impl Into<String>, ms: u64) {
        self.overlay_banner = Some((text.into(), Instant::now() + Duration::from_millis(ms)));
        self.flash_overlay(ms);
    }

    fn is_overlay_visible(&self) -> bool {
        self.overlay_pinned || self.overlay_flash_until.is_some_and(|t| Instant::now() < t)
    }

    fn effective_capture_settings_for_privacy(
        &self,
    ) -> std::result::Result<AppSettings, &'static str> {
        if self.settings.desktop_capture_enabled {
            return Ok(self.settings.clone());
        }
        if let Some(ref game) = self.detected_game {
            let mut s = self.settings.clone();
            s.capture_mode = "window".into();
            s.window_hwnd = Some(game.hwnd);
            s.window_title = Some(game.title.clone());
            return Ok(s);
        }
        if self.settings.capture_mode == "window" && self.settings.window_hwnd.is_some() {
            return Ok(self.settings.clone());
        }
        Err(
            "Desktop Capture is off. Focus a game window, pick Window mode, or turn on Desktop Capture.",
        )
    }

    pub fn sync_etw_monitor(&mut self) {
        if self.settings.overlay_fps_mode == "game_etw" {
            if matches!(self.etw_fps.state(), fps_etw::EtwFpsState::Inactive) {
                self.etw_fps = fps_etw::EtwFpsMonitor::start();
            }
        } else if !matches!(self.etw_fps.state(), fps_etw::EtwFpsState::Inactive) {
            self.etw_fps = fps_etw::EtwFpsMonitor::inactive();
        }
    }

    pub fn toggle_record(&mut self, p: Palette) {
        if self.engine.is_recording() {
            match self.engine.stop_recording() {
                Ok(info) => {
                    self.refresh_clips();
                    sound::play_cue(
                        sound::SoundCue::RecordStop,
                        self.settings.notification_sounds,
                    );
                    self.flash_overlay_banner(format!("Saved ({:.1}s)", info.duration_sec), 3000);
                    self.push_toast(
                        "Recording saved",
                        format!("{:.1}s • {} frames", info.duration_sec, info.video_frames),
                        p.success,
                    );
                }
                Err(e) => self.push_toast("Stop failed", e.to_string(), p.recording),
            }
        } else {
            let eff = match self.effective_capture_settings_for_privacy() {
                Ok(s) => s,
                Err(msg) => {
                    self.push_toast("Desktop Capture OFF", msg, p.warning);
                    return;
                }
            };
            match self.engine.start_recording(&eff) {
                Ok(_) => {
                    sound::play_cue(
                        sound::SoundCue::RecordStart,
                        self.settings.notification_sounds,
                    );
                    self.flash_overlay(4000);
                    let detail = if self.settings.desktop_capture_enabled {
                        "Hardware capture active".into()
                    } else if let Some(ref t) = eff.window_title {
                        format!("Game-only capture: {t}")
                    } else {
                        "Game-only window capture active".into()
                    };
                    self.push_toast("Recording started", detail, p.accent);
                }
                Err(e) => self.push_toast("Start failed", e.to_string(), p.recording),
            }
        }
    }

    pub fn save_replay_now(&mut self, p: Palette) {
        if !self.engine.is_replay_active() {
            self.toggle_replay_arm(p);
            return;
        }
        match self.engine.save_replay(&self.settings) {
            Ok(info) => {
                self.refresh_clips();
                sound::play_cue(
                    sound::SoundCue::ReplaySaved,
                    self.settings.notification_sounds,
                );
                self.flash_overlay_banner(
                    format!("Replay Saved ({:.0}s)", info.duration_sec),
                    3200,
                );
                self.push_toast(
                    "Instant Replay saved!",
                    format!(
                        "{:.1}s • {}",
                        info.duration_sec,
                        file_name_only(&info.output_path)
                    ),
                    p.success,
                );
            }
            Err(e) => self.push_toast("Replay save failed", e.to_string(), p.recording),
        }
    }

    pub fn take_screenshot_now(&mut self, p: Palette) {
        let eff = match self.effective_capture_settings_for_privacy() {
            Ok(s) => s,
            Err(msg) => {
                self.push_toast("Desktop Capture OFF", msg, p.warning);
                return;
            }
        };
        match self.engine.take_screenshot(&eff) {
            Ok(path) => {
                self.refresh_clips();
                sound::play_cue(
                    sound::SoundCue::Screenshot,
                    self.settings.notification_sounds,
                );
                self.flash_overlay_banner("Screenshot Saved", 2200);
                self.push_toast("Screenshot saved", file_name_only(&path), p.success);
            }
            Err(e) => self.push_toast("Screenshot failed", e.to_string(), p.recording),
        }
    }

    fn process_tray_events(&mut self, ctx: &egui::Context, p: Palette) {
        let actions: Vec<TrayAction> = self.tray_rx.try_iter().collect();
        for act in actions {
            match act {
                TrayAction::Open => {
                    self.is_hidden_to_tray = false;
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                TrayAction::ToggleRecord => self.toggle_record(p),
                TrayAction::TogglePause => self.toggle_pause_now(p),
                TrayAction::SaveReplay => self.save_replay_now(p),
                TrayAction::ToggleOverlay => {
                    self.overlay_pinned = !self.overlay_pinned;
                    self.overlay_flash_until = None;
                    if self.overlay_pinned {
                        self.overlay_needs_reposition = true;
                    }
                }
                TrayAction::Exit => {
                    if self.engine.is_recording() {
                        let _ = self.engine.stop_recording();
                    }
                    if self.engine.is_replay_active() {
                        self.engine.stop_replay();
                    }
                    self.allow_exit = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
    }

    fn process_global_hotkeys(&mut self, p: Palette) {
        let actions: Vec<HotkeyAction> = self.hotkey_rx.try_iter().collect();
        for act in actions {
            match act {
                HotkeyAction::ToggleRecord => self.toggle_record(p),
                HotkeyAction::SaveReplay => self.save_replay_now(p),
                HotkeyAction::Screenshot => self.take_screenshot_now(p),
                HotkeyAction::AddBookmark => self.add_bookmark_now(p),
                HotkeyAction::ToggleOverlay => {
                    self.overlay_pinned = !self.overlay_pinned;
                    self.overlay_flash_until = None;
                    if self.overlay_pinned {
                        self.overlay_needs_reposition = true;
                    }
                }
            }
        }
    }

    fn poll_telemetry(&mut self, p: Palette) {
        if self.last_poll.elapsed() < Duration::from_millis(500) {
            return;
        }
        self.last_poll = Instant::now();

        if self.last_game_scan.elapsed() >= Duration::from_secs(1) {
            self.last_game_scan = Instant::now();
            self.detected_game = game_detect::detect_foreground_game();

            if let Some(ref game) = self.detected_game {
                self.etw_fps.set_target_pid(game.pid);

                // Auto-apply matching Game Profile when focus shifts to a profiled game
                let exe_lower = game.exe_name.to_ascii_lowercase();
                if self.last_auto_profile_exe.as_deref() != Some(exe_lower.as_str())
                    && !self.engine.is_recording()
                    && let Some(prof) = self
                        .settings
                        .game_profiles
                        .iter()
                        .find(|gp| {
                            gp.auto_apply && gp.exe_name.eq_ignore_ascii_case(&game.exe_name)
                        })
                        .cloned()
                {
                    self.last_auto_profile_exe = Some(exe_lower);
                    self.apply_game_profile(&prof, p);
                }
            } else {
                self.etw_fps.set_target_pid(0);
                self.last_auto_profile_exe = None;
            }

            if !self.settings.desktop_capture_enabled && !self.engine.is_recording() {
                let want_replay = self.settings.auto_start_replay || self.settings.replay_enabled;
                match (&self.detected_game, want_replay) {
                    (Some(game), true) => {
                        if self.active_game_replay_hwnd != Some(game.hwnd)
                            || !self.engine.is_replay_active()
                        {
                            self.engine.stop_replay();
                            let mut game_cfg = self.settings.clone();
                            game_cfg.capture_mode = "window".into();
                            game_cfg.window_hwnd = Some(game.hwnd);
                            game_cfg.window_title = Some(game.title.clone());
                            if self.engine.start_replay(&game_cfg).is_ok() {
                                self.active_game_replay_hwnd = Some(game.hwnd);
                                startup::log_step(&format!(
                                    "Game-Only Instant Replay armed for '{}' ({})",
                                    game.title, game.exe_name
                                ));
                            }
                        }
                    }
                    (None, _) if self.active_game_replay_hwnd.is_some() => {
                        self.engine.stop_replay();
                        self.active_game_replay_hwnd = None;
                        startup::log_step(
                            "Game-Only Privacy Mode: game unfocused, paused Instant Replay buffer",
                        );
                    }
                    _ => {}
                }
            }
        }

        let host_bytes = self
            .engine
            .counters
            .host_bytes
            .load(std::sync::atomic::Ordering::Relaxed);
        self.telemetry = self.telemetry_collector.sample(
            &self.settings.output_dir,
            self.engine.live_fps(),
            self.engine.is_recording(),
            self.engine.is_paused(),
            self.engine.is_replay_active(),
            self.engine.replay_buffered_sec(),
            self.engine.elapsed_sec(),
            host_bytes,
        );
    }

    fn start_test_recording(&mut self) {
        if self.test_rec_running {
            return;
        }
        self.test_rec_running = true;
        self.test_rec_result = None;
        let settings_clone = self.settings.clone();
        let tx = self.test_rec_tx.clone();
        let ctx = self.egui_ctx.clone();
        std::thread::spawn(move || {
            let test_engine = RecordingEngine::new();
            let res = match test_engine.start_recording(&settings_clone) {
                Ok(_) => {
                    std::thread::sleep(Duration::from_secs(3));
                    match test_engine.stop_recording() {
                        Ok(info) => Ok(format!(
                            "Success! Recorded {:.1}s ({} frames, A/V delta {:.1} ms)",
                            info.duration_sec, info.video_frames, info.av_end_delta_ms
                        )),
                        Err(e) => Err(format!("Stop failed: {e}")),
                    }
                }
                Err(e) => Err(format!("Start failed: {e}")),
            };
            let _ = tx.send(res);
            ctx.request_repaint();
        });
    }

    fn render_first_run_modal(&mut self, ctx: &egui::Context, p: Palette) {
        if !self.show_first_run {
            return;
        }
        let screen = ctx.content_rect();
        let modal_w = (screen.width() - 80.0).clamp(440.0, 560.0);

        egui::Area::new(egui::Id::unique("first_run_backdrop_v2"))
            .fixed_pos(screen.min)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let _ = ui.allocate_response(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(
                    screen,
                    CornerRadius::ZERO,
                    Color32::from_black_alpha(195),
                );
            });

        egui::Area::new(egui::Id::unique("first_run_modal_v2"))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.2, p.border))
                    .corner_radius(CornerRadius::same(spacing::RADIUS_LG))
                    .inner_margin(Margin::same(24))
                    .show(ui, |ui| {
                        ui.set_width(modal_w);

                        ui.horizontal(|ui| {
                            if let Some(ref tex) = self.logo_tex {
                                ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::splat(38.0)));
                            }
                            ui.add_space(10.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new("Welcome to Pulse Capture")
                                        .font(sora(20.0))
                                        .color(p.text),
                                );
                                ui.label(
                                    RichText::new("Quick setup for your GPU and output folder.")
                                        .size(12.5)
                                        .color(p.muted),
                                );
                            });
                        });

                        ui.add_space(spacing::MD);

                        Frame::new()
                            .fill(p.elevated)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(CornerRadius::same(spacing::RADIUS_MD))
                            .inner_margin(Margin::same(14))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                egui::Sides::new().show(
                                    ui,
                                    |ui| {
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new("Detected GPU")
                                                    .size(11.5)
                                                    .color(p.muted),
                                            );
                                            ui.label(
                                                RichText::new(&self.gpu.name)
                                                    .font(sora(14.5))
                                                    .color(p.text),
                                            );
                                        });
                                    },
                                    |ui| {
                                        let badge = if self.gpu.nvenc_available {
                                            "NVENC Ready"
                                        } else {
                                            "Hardware Ready"
                                        };
                                        ui.label(
                                            RichText::new(badge)
                                                .size(12.0)
                                                .strong()
                                                .color(p.success),
                                        );
                                    },
                                );
                            });

                        ui.add_space(spacing::MD);

                        ui.label(
                            RichText::new("Recordings Output Folder")
                                .size(12.0)
                                .color(p.muted),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let te = egui::TextEdit::singleline(&mut self.settings.output_dir)
                                .desired_width((modal_w - 110.0).max(200.0));
                            if ui.add(te).changed() {
                                self.save_settings();
                            }
                            if secondary_button(
                                ui,
                                "fr_browse",
                                None,
                                "Browse...",
                                p.primary,
                                false,
                                30.0,
                                p,
                                "",
                            )
                            .clicked()
                                && let Some(dir) =
                                    settings::pick_folder_dialog("Select Recordings Output Folder")
                            {
                                self.settings.output_dir = dir;
                                self.save_settings();
                                self.refresh_clips();
                            }
                        });

                        ui.add_space(spacing::MD);

                        ui.horizontal(|ui| {
                            let btn_text = if self.test_rec_running {
                                "Testing 3s recording..."
                            } else {
                                "Run 3s Test Recording"
                            };
                            let resp = ui.add_enabled_ui(!self.test_rec_running, |ui| {
                                secondary_button(
                                    ui,
                                    "fr_test_rec",
                                    None,
                                    btn_text,
                                    p.accent,
                                    false,
                                    34.0,
                                    p,
                                    "Verify capture and encoding pipeline",
                                )
                            });
                            if resp.inner.clicked() {
                                self.start_test_recording();
                            }
                            if self.test_rec_running {
                                ui.add_space(8.0);
                                ui.spinner();
                            }
                        });

                        if let Some(ref res) = self.test_rec_result {
                            ui.add_space(8.0);
                            match res {
                                Ok(msg) => {
                                    ui.label(RichText::new(msg).size(12.5).color(p.success));
                                }
                                Err(err) => {
                                    ui.label(RichText::new(err).size(12.5).color(p.recording));
                                }
                            }
                        }

                        ui.add_space(spacing::LG);

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primary_button(
                                ui,
                                "fr_launch",
                                None,
                                "Launch Pulse Capture",
                                p.primary,
                                38.0,
                                p,
                                "",
                            )
                            .clicked()
                            {
                                self.settings.first_run_complete = true;
                                self.save_settings();
                                self.show_first_run = false;
                                self.refresh_clips();
                            }
                        });
                    });
            });
    }

    fn render_overlay_viewport(&mut self, ctx: &egui::Context, p: Palette) {
        if !self.is_overlay_visible() {
            return;
        }

        let ppp = ctx.pixels_per_point().max(1.0);
        let show_telem = self.settings.overlay_show_telemetry && !self.overlay_compact;
        let size = if self.overlay_compact {
            Vec2::new(204.0, 44.0)
        } else if show_telem {
            Vec2::new(476.0, 52.0)
        } else {
            Vec2::new(392.0, 52.0)
        };

        let target_pos = compute_overlay_corner(&self.settings.overlay_position, size, ppp);
        let do_reposition = self.overlay_needs_reposition;

        let mut builder = ViewportBuilder::default()
            .with_title("Pulse Capture Overlay")
            .with_inner_size(size)
            .with_decorations(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false);

        if let Some(pos) = target_pos {
            builder = builder.with_position(pos);
        }
        self.overlay_needs_reposition = false;

        let mut req_toggle_rec = false;
        let mut req_toggle_pause = false;
        let mut req_save_replay = false;
        let mut req_screenshot = false;
        let mut req_toggle_compact = false;
        let mut req_close = false;

        let is_rec = self.telemetry.recording;
        let is_paused = self.telemetry.paused;
        let is_replay = self.telemetry.replay_active;
        let elapsed = self.telemetry.elapsed_sec;
        let live_fps = self.telemetry.live_fps;
        let cpu_pct = self.telemetry.cpu_percent;
        let ram_gb = self.telemetry.ram_used_gb;
        let compact = self.overlay_compact;
        let show_fps = self.settings.overlay_show_fps;
        let etw_game_fps = if self.settings.overlay_fps_mode == "game_etw" {
            self.etw_fps.current_fps()
        } else {
            None
        };
        let desktop_capture_on = self.settings.desktop_capture_enabled;
        let banner_text = self.overlay_banner.as_ref().and_then(|(txt, exp)| {
            if Instant::now() < *exp {
                Some(txt.clone())
            } else {
                None
            }
        });
        if banner_text.is_none() {
            self.overlay_banner = None;
        }

        ctx.show_viewport_immediate(
            ViewportId::from_hash_of("pulse_overlay"),
            builder,
            |ov_ctx, _| {
                apply_theme_visuals(ov_ctx, "midnight");
                if do_reposition {
                    ov_ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
                    if let Some(pos) = target_pos {
                        ov_ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
                    }
                }
                ov_ctx.request_repaint_after(Duration::from_millis(200));

                let border_col = if is_rec && !is_paused {
                    with_alpha(DARK.recording, 175)
                } else if is_paused {
                    with_alpha(DARK.warning, 175)
                } else if is_replay {
                    with_alpha(DARK.accent, 155)
                } else {
                    with_alpha(DARK.primary, 155)
                };

                egui::CentralPanel::default()
                    .frame(
                        Frame::new()
                            .fill(DARK.sidebar)
                            .stroke(Stroke::new(1.3, border_col))
                            .inner_margin(Margin::symmetric(12, 8)),
                    )
                    .show(ov_ctx, |ui| {
                        ui.horizontal_centered(|ui| {
                            let dot_col = if is_rec && !is_paused {
                                DARK.recording
                            } else if is_paused {
                                DARK.warning
                            } else if is_replay {
                                DARK.accent
                            } else {
                                DARK.success
                            };

                            let grip = ui
                                .add(
                                    egui::Label::new(
                                        RichText::new("⋮⋮").size(13.0).color(DARK.muted),
                                    )
                                    .sense(egui::Sense::drag()),
                                )
                                .on_hover_text("Drag to move HUD");
                            if grip.drag_started() {
                                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
                            }

                            let ov_time = ui.input(|i| i.time);
                            let ov_pulse = ((ov_time * 4.2).sin() * 0.5 + 0.5) as f32;
                            let (dot_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
                            if is_rec {
                                ui.painter().circle_filled(
                                    dot_rect.center(),
                                    4.2 + ov_pulse * 2.8,
                                    with_alpha(dot_col, (35.0 + ov_pulse * 75.0) as u8),
                                );
                            }
                            ui.painter().circle_filled(dot_rect.center(), 4.0, dot_col);

                            let status_text = if let Some(ref b) = banner_text {
                                b.clone()
                            } else if is_rec {
                                format_duration(elapsed)
                            } else if is_replay {
                                "REPLAY".into()
                            } else {
                                "READY".into()
                            };
                            let status_color = if banner_text.is_some() {
                                DARK.success
                            } else {
                                DARK.text
                            };
                            let status_resp = ui.add(
                                egui::Label::new(
                                    RichText::new(status_text)
                                        .font(sora(13.0))
                                        .color(status_color),
                                )
                                .sense(egui::Sense::drag()),
                            );
                            if status_resp.drag_started() {
                                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
                            }

                            if !compact && banner_text.is_none() {
                                let sub = if is_paused {
                                    "PAUSED".into()
                                } else if show_fps {
                                    if let Some(gfps) = etw_game_fps {
                                        format!("{gfps:.0} FPS")
                                    } else if is_rec || is_replay {
                                        format!("{live_fps:.0} FPS")
                                    } else if !desktop_capture_on {
                                        "GAME".into()
                                    } else {
                                        "IDLE".into()
                                    }
                                } else if !desktop_capture_on {
                                    "GAME".into()
                                } else {
                                    "IDLE".into()
                                };
                                let sub_resp = ui.add(
                                    egui::Label::new(
                                        RichText::new(sub).size(11.0).color(DARK.muted),
                                    )
                                    .sense(egui::Sense::drag()),
                                );
                                if sub_resp.drag_started() {
                                    ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
                                }

                                if show_telem {
                                    ui.label(
                                        RichText::new(format!("CPU {cpu_pct:.0}% · {ram_gb:.1}G"))
                                            .size(10.5)
                                            .color(DARK.accent),
                                    );
                                }
                            }

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("X").on_hover_text("Hide HUD").clicked() {
                                        req_close = true;
                                    }
                                    if ui
                                        .small_button(if compact { "+" } else { "-" })
                                        .on_hover_text(if compact { "Expand" } else { "Compact" })
                                        .clicked()
                                    {
                                        req_toggle_compact = true;
                                    }
                                    if !compact {
                                        if ui
                                            .small_button("Shot")
                                            .on_hover_text("Capture PNG Screenshot")
                                            .clicked()
                                        {
                                            req_screenshot = true;
                                        }
                                        if is_replay
                                            && ui
                                                .small_button(
                                                    RichText::new("Save").color(DARK.accent),
                                                )
                                                .on_hover_text("Save Instant Replay")
                                                .clicked()
                                        {
                                            req_save_replay = true;
                                        }
                                        let lbl = if is_rec { "Stop" } else { "Rec" };
                                        if ui
                                            .small_button(RichText::new(lbl).strong().color(
                                                if is_rec { DARK.recording } else { DARK.primary },
                                            ))
                                            .clicked()
                                        {
                                            req_toggle_rec = true;
                                        }
                                        if is_rec
                                            && ui
                                                .small_button(if is_paused {
                                                    "Resume"
                                                } else {
                                                    "Pause"
                                                })
                                                .clicked()
                                        {
                                            req_toggle_pause = true;
                                        }
                                    }
                                },
                            );
                        });
                    });
            },
        );

        if req_close {
            self.overlay_pinned = false;
            self.overlay_flash_until = None;
        }
        if req_toggle_compact {
            self.overlay_compact = !self.overlay_compact;
            self.overlay_needs_reposition = true;
        }
        if req_toggle_rec {
            self.toggle_record(p);
        }
        if req_toggle_pause {
            self.toggle_pause_now(p);
        }
        if req_save_replay {
            self.save_replay_now(p);
        }
        if req_screenshot {
            self.take_screenshot_now(p);
        }
    }
}

impl eframe::App for PulseNativeApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Always finalize active recording and stop replay/hotkeys cleanly on window close or OS shutdown.
        if self.engine.is_recording() {
            startup::log_step("on_exit: finalizing active recording before shutdown");
            let _ = self.engine.stop_recording();
        }
        if self.engine.is_replay_active() {
            self.engine.stop_replay();
        }
        if let Some(old) = self.hotkey_mgr.take() {
            old.stop();
        }
        self.live_preview.set_enabled(false);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let p = apply_theme_visuals(&ctx, &self.settings.theme);
        let dark = p.is_dark;

        if !self.first_frame_logged {
            self.first_frame_logged = true;
            startup::log_step("First UI frame rendered");
            if self.start_minimized_pending && self._tray.is_some() {
                self.start_minimized_pending = false;
                self.is_hidden_to_tray = true;
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                startup::log_step("Started minimized to system tray (--minimized)");
            }
        }

        // Drain non-blocking background startup probe results
        while let Ok(msg) = self.startup_rx.try_recv() {
            match msg {
                StartupProbeMsg::Gpu(gpu) => {
                    self.telemetry_collector.set_gpu_status(gpu.clone());
                    self.telemetry.gpu_name = gpu.name.clone();
                    self.telemetry.gpu_vram_mb = gpu.vram_mb;
                    self.telemetry.nvenc_available = gpu.nvenc_available;
                    self.gpu = gpu;
                    if self.pending_replay_auto_arm {
                        self.pending_replay_auto_arm = false;
                        if self.settings.desktop_capture_enabled {
                            if let Err(e) = self.engine.start_replay(&self.settings) {
                                startup::log_step(&format!("Instant Replay auto-arm failed: {e}"));
                                self.settings.replay_enabled = false;
                                let _ = self.settings.save();
                                self.push_toast(
                                    "Instant Replay disabled",
                                    format!("Could not auto-arm on startup: {e}"),
                                    DARK.warning,
                                );
                            } else {
                                startup::log_step("Instant Replay auto-armed successfully");
                            }
                        } else {
                            startup::log_step(
                                "Game-Only Privacy Mode active: Instant Replay will arm automatically when a game opens",
                            );
                        }
                    }
                }
                StartupProbeMsg::Encoders(enc) => {
                    self.encoder_probe = enc;
                }
                StartupProbeMsg::Sources(sources) => {
                    self.sources = sources;
                }
                StartupProbeMsg::Audio { outputs, mics } => {
                    self.output_audio_devices = outputs;
                    self.mic_audio_devices = mics;
                }
                StartupProbeMsg::Clips(clips) => {
                    self.clips = clips;
                }
            }
        }

        // Close-to-tray on Windows when tray icon is active
        if ctx.input(|i| i.viewport().close_requested()) && self._tray.is_some() && !self.allow_exit
        {
            self.is_hidden_to_tray = true;
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }

        // Drain First-Run 3s test recording
        while let Ok(res) = self.test_rec_rx.try_recv() {
            self.test_rec_running = false;
            self.test_rec_result = Some(res);
            self.refresh_clips();
        }

        // Drain background Discord <10 MB compression
        while let Ok(res) = self.discord_export_rx.try_recv() {
            self.discord_export_running = false;
            match res {
                Ok(out_path) => {
                    self.refresh_clips();
                    let size_str = std::fs::metadata(&out_path)
                        .map(|m| format_bytes(m.len()))
                        .unwrap_or_default();
                    let copied = clipboard::copy_file_to_clipboard(&out_path).is_ok();
                    sound::play_cue(
                        sound::SoundCue::ReplaySaved,
                        self.settings.notification_sounds,
                    );
                    self.push_toast(
                        if copied {
                            "Discord <10 MB Ready (Copied)"
                        } else {
                            "Discord <10 MB Ready"
                        },
                        format!(
                            "{} ({}){}",
                            file_name_only(&out_path.to_string_lossy()),
                            size_str,
                            if copied {
                                " • Press Ctrl+V in Discord"
                            } else {
                                ""
                            }
                        ),
                        p.success,
                    );
                }
                Err(e) => self.push_toast("Discord export failed", e, p.recording),
            }
        }

        self.process_tray_events(&ctx, p);
        self.process_global_hotkeys(p);
        self.poll_telemetry(p);
        self.tick_audio_waveform();
        self.drain_thumbnails(&ctx);

        // Space toggles playback in Clip Editor when no text input has focus
        if self.nav == NavRoute::ClipEditor
            && !ctx.egui_wants_keyboard_input()
            && ctx.input(|i| i.key_pressed(egui::Key::Space))
            && let Some(ref mut vp) = self.video_player
        {
            vp.toggle_play();
        }

        let rec_state = self.record_visual_state();
        let time = ui.input(|i| i.time);
        let elapsed_str = format_duration(self.telemetry.elapsed_sec);

        // Collapsible Left Sidebar
        let sb = render_sidebar(
            ui,
            self.nav,
            self.sidebar_collapsed,
            self.clips.len(),
            self.logo_tex.as_ref(),
            &self.gpu,
            p,
        );
        if sb.toggle_collapse {
            self.sidebar_collapsed = !self.sidebar_collapsed;
        }
        if let Some(target) = sb.navigate_to {
            self.nav = target;
            if target == NavRoute::Library {
                self.refresh_clips();
            } else if target == NavRoute::CaptureStudio {
                self.refresh_sources();
            }
        }

        // Top Command Header
        let tb = render_topbar(
            ui,
            self.nav,
            rec_state,
            self.telemetry.replay_active,
            &elapsed_str,
            self.overlay_pinned,
            dark,
            &self.settings.hotkeys.screenshot,
            &self.settings.hotkeys.toggle_overlay,
            time,
            p,
        );
        if tb.screenshot {
            self.take_screenshot_now(p);
        }
        if tb.toggle_overlay {
            self.overlay_pinned = !self.overlay_pinned;
            self.overlay_flash_until = None;
            if self.overlay_pinned {
                self.overlay_needs_reposition = true;
            }
        }
        if tb.toggle_theme {
            // Cycle cleanly through all 5 curated theme presets
            let cur_idx = THEME_PRESETS
                .iter()
                .position(|(k, _, _, _)| *k == self.settings.theme)
                .unwrap_or(1);
            let next = THEME_PRESETS[(cur_idx + 1) % THEME_PRESETS.len()];
            self.settings.theme = next.0.into();
            self.save_settings();
            self.push_toast(format!("Theme: {}", next.1), next.2, next.3.primary);
        }

        // Stop live monitor preview automatically when away from Capture Studio (0% gaming overhead)
        if self.nav != NavRoute::CaptureStudio {
            self.live_preview.sync_and_update(&ctx, false, (0, 0, 0, 0));
        }

        // Main Workspace Canvas
        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg).inner_margin(Margin::same(20)))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.nav {
                        NavRoute::Overview => screens::overview::render(self, ui, p),
                        NavRoute::CaptureStudio => screens::capture_studio::render(self, ui, p),
                        NavRoute::Library => screens::library::render(self, ui, p),
                        NavRoute::ClipEditor => screens::clip_editor::render(self, ui, p),
                        NavRoute::AudioMixer => screens::audio_mixer::render(self, ui, p),
                        NavRoute::GameProfiles => screens::game_profiles::render(self, ui, p),
                        NavRoute::Overlay => screens::overlay::render(self, ui, p),
                        NavRoute::Settings => screens::settings::render(self, ui, p),
                    });
            });

        // Toast notifications, First-Run Wizard, Floating Overlay
        render_toast(&ctx, &mut self.toast, p);
        self.render_first_run_modal(&ctx, p);
        self.render_overlay_viewport(&ctx, p);

        // Adaptive repaint cadence:
        // - 8 ms (~120 Hz) during active in-app video playback
        // - 16 ms (~60 Hz) during active recording, waveform decay, toast animations, or hover
        // - 350 ms when idle
        let wave_decaying = self.audio_wave_bars.iter().any(|&b| b > 0.01);
        let video_playing = self.video_player.as_ref().is_some_and(|v| v.playing);
        let animating = self.telemetry.recording
            || self.telemetry.replay_active
            || wave_decaying
            || self.toast.is_some()
            || self.test_rec_running
            || self.discord_export_running
            || self.is_overlay_visible();

        let repaint_ms = if video_playing {
            8
        } else if animating {
            16
        } else {
            350
        };
        ctx.request_repaint_after(Duration::from_millis(repaint_ms));
    }
}

fn compute_overlay_corner(corner: &str, size: Vec2, ppp: f32) -> Option<Pos2> {
    let monitors = capture::enumerate_monitors().ok()?;
    let primary = monitors.first()?;
    let scale = ppp.max(1.0);
    let w = primary.width as f32 / scale;
    let h = primary.height as f32 / scale;
    let margin = 20.0;
    let pos = match corner {
        "top-left" => Pos2::new(margin, margin),
        "bottom-left" => Pos2::new(margin, (h - size.y - margin - 52.0).max(margin)),
        "bottom-right" => Pos2::new(
            (w - size.x - margin).max(margin),
            (h - size.y - margin - 52.0).max(margin),
        ),
        _ => Pos2::new((w - size.x - margin).max(margin), margin),
    };
    Some(pos)
}

fn load_clip_thumbnail(path: &str, kind: &str) -> Option<ThumbResult> {
    if kind == "screenshot" {
        let img = image::open(path).ok()?.thumbnail(480, 270).into_rgba8();
        return Some(ThumbResult {
            width: img.width() as usize,
            height: img.height() as usize,
            rgba: img.into_raw(),
            clip_path: path.to_string(),
        });
    }
    let (width, height, rgba) = extract_mp4_thumbnail_native(path, 480)?;
    Some(ThumbResult {
        width,
        height,
        rgba,
        clip_path: path.to_string(),
    })
}

fn scan_clips(settings: &AppSettings) -> Vec<ClipItem> {
    let out = PathBuf::from(&settings.output_dir);
    let rep = PathBuf::from(&settings.replay_output_dir);
    gallery::list_clips_in_dirs(&[out.as_path(), rep.as_path()]).unwrap_or_default()
}

fn open_path_in_os(path: &str) -> std::io::Result<std::process::Child> {
    #[cfg(windows)]
    {
        Command::new("explorer").arg(path).spawn()
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(path).spawn()
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        Command::new("xdg-open").arg(path).spawn()
    }
}

pub fn open_with_explorer(path: &str) {
    let _ = open_path_in_os(path);
}

pub fn file_name_only(path: &str) -> String {
    PathBuf::from(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path)
        .to_string()
}

pub fn format_duration(sec: f64) -> String {
    let s = sec.max(0.0) as u64;
    let hrs = s / 3600;
    let mins = (s % 3600) / 60;
    let rem = s % 60;
    if hrs > 0 {
        format!("{hrs:02}:{mins:02}:{rem:02}")
    } else {
        format!("{mins:02}:{rem:02}")
    }
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let kb = bytes as f64 / 1024.0;
    if kb < 1024.0 {
        return format!("{kb:.1} KB");
    }
    let mb = kb / 1024.0;
    if mb < 1024.0 {
        return format!("{mb:.1} MB");
    }
    format!("{:.2} GB", mb / 1024.0)
}
