#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod clipboard;
mod fps_etw;
mod game_detect;
mod hotkeys;
mod icons;
mod player;
mod sound;
mod startup;
mod theme;
mod tray;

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
use hotkeys::{GlobalHotkeyManager, HotkeyAction, is_valid_hotkey};
use icons::{Icon, paint_icon};
use player::{InAppVideoPlayer, extract_mp4_thumbnail_native};
use pulse_capture_core::audio::wasapi::{AudioDeviceInfo, enumerate_audio_devices};
use pulse_capture_core::capture::{self, CaptureSources};
use pulse_capture_core::compress::compress_mp4_for_discord;
use pulse_capture_core::engine::RecordingEngine;
use pulse_capture_core::gallery::{self, ClipItem};
use pulse_capture_core::settings::{self, AppSettings};
use pulse_capture_core::telemetry::{GpuStatus, SystemTelemetry, TelemetryCollector};
use pulse_capture_core::trim::trim_mp4_lossless;

use theme::{
    DARK, Palette, RecordVisualState, apply_visuals, card_frame, circular_record_button,
    hero_frame, lerp_color, load_logo_texture, paint_audio_waveform, paint_live_status_badge,
    paint_top_ambient_bar, primary_action_button, segmented_pill_bar, setup_fonts, sora_font,
    studio_button, studio_icon_chip, with_alpha,
};
use tray::{SystemTrayHandle, TrayAction};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavTab {
    Home,
    Gallery,
    Settings,
    Overlay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    Video,
    Audio,
    Hotkeys,
    Storage,
    Overlay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GalleryFilter {
    All,
    Video,
    Screenshot,
}

struct Toast {
    title: String,
    detail: String,
    color: Color32,
    created: Instant,
    expires: Instant,
}

struct ThumbResult {
    clip_path: String,
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

enum StartupProbeMsg {
    Gpu(GpuStatus),
    Sources(CaptureSources),
    Audio {
        outputs: Vec<AudioDeviceInfo>,
        mics: Vec<AudioDeviceInfo>,
    },
    Clips(Vec<ClipItem>),
}

struct PulseNativeApp {
    engine: RecordingEngine,
    settings: AppSettings,
    telemetry_collector: TelemetryCollector,
    gpu: GpuStatus,
    telemetry: SystemTelemetry,
    sources: CaptureSources,
    clips: Vec<ClipItem>,
    nav: NavTab,
    settings_tab: SettingsTab,
    gallery_filter: GalleryFilter,
    gallery_game_filter: Option<String>,
    gallery_favorites_only: bool,
    gallery_search: String,
    preview_clip: Option<ClipItem>,
    preview_markers: Vec<f64>,
    video_player: Option<InAppVideoPlayer>,
    trim_start: f64,
    trim_end: f64,
    discord_export_running: bool,
    discord_export_tx: Sender<Result<PathBuf, String>>,
    discord_export_rx: Receiver<Result<PathBuf, String>>,
    output_audio_devices: Vec<AudioDeviceInfo>,
    mic_audio_devices: Vec<AudioDeviceInfo>,
    renaming_path: Option<String>,
    rename_buf: String,
    confirm_delete_path: Option<String>,
    confirm_reset_settings: bool,
    last_poll: Instant,
    toast: Option<Toast>,

    // Brand logo & clip thumbnails
    logo_tex: Option<TextureHandle>,
    thumbs: HashMap<String, TextureHandle>,
    thumb_requested: HashSet<String>,
    thumb_tx: Sender<ThumbResult>,
    thumb_rx: Receiver<ThumbResult>,

    // Non-blocking background startup probe (GPU/NVENC, sources, audio, clips)
    startup_rx: Receiver<StartupProbeMsg>,
    pending_replay_auto_arm: bool,
    first_frame_logged: bool,
    start_minimized_pending: bool,

    // Native Floating Overlay state (multi-viewport, zero extra processes)
    overlay_pinned: bool,
    overlay_flash_until: Option<Instant>,
    overlay_banner: Option<(String, Instant)>,
    overlay_compact: bool,
    overlay_needs_reposition: bool,

    // Game-Only Privacy Mode & Zero-DLL-Injection ETW FPS Monitor
    detected_game: Option<game_detect::ForegroundGame>,
    active_game_replay_hwnd: Option<isize>,
    last_game_scan: Instant,
    etw_fps: fps_etw::EtwFpsMonitor,

    // Real Win32 Global Hotkeys
    egui_ctx: egui::Context,
    hotkey_tx: Sender<HotkeyAction>,
    hotkey_rx: Receiver<HotkeyAction>,
    hotkey_mgr: Option<GlobalHotkeyManager>,

    // Native Windows System Tray & Close-to-Tray
    _tray: Option<SystemTrayHandle>,
    tray_rx: Receiver<TrayAction>,
    allow_exit: bool,
    is_hidden_to_tray: bool,

    // Live audio waveform ring buffer + peak-hold caps (fixed stack arrays — zero allocations)
    audio_wave_bars: [f32; 32],
    audio_wave_peaks: [f32; 32],
    last_wave_tick: Instant,
    nav_changed_at: Instant,

    // First-Run Setup Wizard Modal
    show_first_run: bool,
    test_rec_running: bool,
    test_rec_result: Option<Result<String, String>>,
    test_rec_tx: Sender<Result<String, String>>,
    test_rec_rx: Receiver<Result<String, String>>,
}

impl PulseNativeApp {
    fn new(cc: &eframe::CreationContext<'_>, renderer_label: &str, start_minimized: bool) -> Self {
        // Graphics initialization succeeded; re-enable modal panic dialogs for any runtime panic.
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
        // Sync Windows Startup checkbox with the actual HKCU\...\Run registry entry.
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

        // Instant non-blocking telemetry init — GPU/NVENC detection runs on background thread
        // so missing/broken GPU drivers or encoders can NEVER block or crash window startup.
        let mut telemetry_collector = TelemetryCollector::new_fast();
        let gpu = telemetry_collector.gpu_status();
        let telemetry = telemetry_collector.sample(
            &settings.output_dir,
            0.0,
            false,
            false,
            false,
            0.0,
            0.0,
            0,
        );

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

        // Spawn non-blocking background probe for GPU/NVENC, monitors/windows, audio, and clips.
        let probe_settings = settings.clone();
        let probe_ctx = egui_ctx.clone();
        let _ = std::thread::Builder::new()
            .name("pulse-startup-probe".into())
            .spawn(move || {
                startup::log_step("Background startup probe started");

                let gpu = std::panic::catch_unwind(pulse_capture_core::telemetry::detect_gpu)
                    .unwrap_or_else(|_| GpuStatus {
                        name: "Standard Windows Graphics (Software H.264 Fallback)".into(),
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

                let outputs = std::panic::catch_unwind(|| enumerate_audio_devices(false))
                    .unwrap_or_default();
                let mics = std::panic::catch_unwind(|| enumerate_audio_devices(true))
                    .unwrap_or_default();
                startup::log_step(&format!(
                    "Background probe: {} audio output(s), {} microphone(s)",
                    outputs.len(),
                    mics.len()
                ));
                let _ = startup_tx.send(StartupProbeMsg::Audio { outputs, mics });
                probe_ctx.request_repaint();

                let clips = std::panic::catch_unwind(|| scan_clips(&probe_settings))
                    .unwrap_or_default();
                startup::log_step(&format!("Background probe: {} clip(s) indexed", clips.len()));
                let _ = startup_tx.send(StartupProbeMsg::Clips(clips));
                probe_ctx.request_repaint();
            });

        startup::log_step("PulseNativeApp::new completed; entering main UI loop");

        Self {
            engine,
            settings,
            telemetry_collector,
            gpu,
            telemetry,
            sources: CaptureSources {
                monitors: Vec::new(),
                windows: Vec::new(),
            },
            clips: Vec::new(),
            nav: NavTab::Home,
            settings_tab: SettingsTab::Video,
            gallery_filter: GalleryFilter::All,
            gallery_game_filter: None,
            gallery_favorites_only: false,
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
            audio_wave_peaks: [0.0; 32],
            last_wave_tick: Instant::now(),
            nav_changed_at: Instant::now() - Duration::from_secs(1),
            show_first_run,
            test_rec_running: false,
            test_rec_result: None,
            test_rec_tx,
            test_rec_rx,
        }
    }

    fn restart_hotkeys(&mut self) {
        if let Some(old) = self.hotkey_mgr.take() {
            old.stop();
        }
        self.hotkey_mgr = Some(GlobalHotkeyManager::start(
            self.settings.hotkeys.clone(),
            self.hotkey_tx.clone(),
            self.egui_ctx.clone(),
        ));
    }

    /// Hot-restarts the rolling Instant Replay buffer when source/duration settings change while armed.
    fn restart_replay_if_active(&mut self, p: Palette) {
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
                TrayAction::TogglePause => {
                    if self.engine.is_recording() {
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
                    } else {
                        self.push_toast(
                            "Not recording",
                            "Start a recording before pausing",
                            p.warning,
                        );
                    }
                }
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

        egui::Area::new(egui::Id::unique("first_run_backdrop"))
            .fixed_pos(screen.min)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let _ = ui.allocate_response(screen.size(), egui::Sense::click());
                ui.painter()
                    .rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(195));
            });

        egui::Area::new(egui::Id::unique("first_run_modal"))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.5, p.border))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(Margin::same(24))
                    .show(ui, |ui| {
                        ui.set_width(modal_w);

                        // Header with logo
                        ui.horizontal(|ui| {
                            if let Some(ref tex) = self.logo_tex {
                                ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::splat(40.0)));
                            }
                            ui.add_space(10.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new("Welcome to Pulse Capture")
                                        .font(sora_font(20.0))
                                        .color(p.text),
                                );
                                ui.label(
                                    RichText::new("Quick setup — verify your GPU and output folder.")
                                        .size(12.5)
                                        .color(p.muted),
                                );
                            });
                        });

                        ui.add_space(18.0);

                        // Detected GPU Card
                        Frame::new()
                            .fill(p.raised)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(CornerRadius::same(12))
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
                                                    .font(sora_font(14.5))
                                                    .color(p.text),
                                            );
                                        });
                                    },
                                    |ui| {
                                        let badge = if self.gpu.nvenc_available {
                                            "● NVENC Ready"
                                        } else {
                                            "● Hardware Ready"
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

                        ui.add_space(14.0);

                        // Output folder picker
                        ui.label(RichText::new("Recordings Output Folder").size(12.5).color(p.muted));
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let te = egui::TextEdit::singleline(&mut self.settings.output_dir)
                                .desired_width((modal_w - 110.0).max(200.0));
                            if ui.add(te).changed() {
                                self.save_settings();
                            }
                            if ui.button("Browse...").clicked()
                                && let Some(dir) =
                                    settings::pick_folder_dialog("Select Recordings Output Folder")
                            {
                                self.settings.output_dir = dir;
                                self.save_settings();
                                self.refresh_clips();
                            }
                        });

                        ui.add_space(14.0);

                        // 3s Hardware Test Recording
                        ui.horizontal(|ui| {
                            let btn_text = if self.test_rec_running {
                                "Testing 3s recording..."
                            } else {
                                "Run 3s Test Recording"
                            };
                            let btn = ui.add_enabled(
                                !self.test_rec_running,
                                egui::Button::new(RichText::new(btn_text).strong())
                                    .min_size(Vec2::new(190.0, 34.0))
                                    .corner_radius(CornerRadius::same(10)),
                            );
                            if btn.clicked() {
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

                        ui.add_space(20.0);

                        // Footer launch action
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primary_action_button(ui, "Launch Pulse Capture", None, p).clicked()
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

    fn flash_overlay(&mut self, ms: u64) {
        self.overlay_flash_until = Some(Instant::now() + Duration::from_millis(ms));
        self.overlay_needs_reposition = true;
    }

    fn is_overlay_visible(&self) -> bool {
        self.overlay_pinned
            || self
                .overlay_flash_until
                .is_some_and(|t| Instant::now() < t)
    }

    fn open_preview(&mut self, clip: ClipItem) {
        let dur = clip.duration_sec.unwrap_or(10.0).max(0.1);
        self.trim_start = 0.0;
        self.trim_end = dur;
        self.preview_markers = gallery::load_markers(&PathBuf::from(&clip.path));
        self.video_player = if clip.kind == "video" {
            Some(InAppVideoPlayer::open(clip.path.clone(), dur))
        } else {
            None
        };
        self.request_thumbnail(&clip);
        self.preview_clip = Some(clip);
    }

    fn close_preview(&mut self) {
        self.preview_clip = None;
        self.preview_markers.clear();
        self.video_player = None;
    }

    fn is_clip_favorite(&self, path: &str) -> bool {
        self.settings
            .favorite_clips
            .iter()
            .any(|p| p.eq_ignore_ascii_case(path))
    }

    fn toggle_clip_favorite(&mut self, path: &str, p: Palette) {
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
                "★ Saved to Favorites",
                format!("{} (protected from storage auto-cap)", file_name_only(path)),
                p.warning,
            );
        }
    }

    fn copy_clip_to_clipboard(&mut self, path: &str, p: Palette) {
        match clipboard::copy_file_to_clipboard(&PathBuf::from(path)) {
            Ok(()) => {
                sound::play_cue(sound::SoundCue::Success, self.settings.notification_sounds);
                self.push_toast(
                    "Copied to Clipboard",
                    format!("Press Ctrl+V in Discord or Explorer ({})", file_name_only(path)),
                    p.success,
                );
            }
            Err(e) => {
                sound::play_cue(sound::SoundCue::Error, self.settings.notification_sounds);
                self.push_toast("Clipboard copy failed", e, p.recording);
            }
        }
    }

    fn start_discord_export(&mut self, path: String, p: Palette) {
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
                let res = compress_mp4_for_discord(&PathBuf::from(&path), 9.2)
                    .map_err(|e| e.to_string());
                let _ = tx.send(res);
                ctx.request_repaint();
            });
    }

    fn add_bookmark_now(&mut self, p: Palette) {
        match self.engine.add_bookmark() {
            Ok(t) => {
                sound::play_cue(sound::SoundCue::Bookmark, self.settings.notification_sounds);
                let ts = format_duration(t);
                self.flash_overlay_banner(format!("★ Bookmark {ts}"), 2200);
                self.push_toast(
                    "★ Highlight Bookmark Added",
                    format!("Marked at {ts} — saved with this clip"),
                    p.warning,
                );
            }
            Err(e) => {
                sound::play_cue(sound::SoundCue::Error, self.settings.notification_sounds);
                self.push_toast("Bookmark unavailable", e.to_string(), p.warning);
            }
        }
    }

    fn push_toast(&mut self, title: impl Into<String>, detail: impl Into<String>, color: Color32) {
        let now = Instant::now();
        self.toast = Some(Toast {
            title: title.into(),
            detail: detail.into(),
            color,
            created: now,
            expires: now + Duration::from_secs(4),
        });
    }

    fn record_visual_state(&self) -> RecordVisualState {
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

    /// Shifts the live WASAPI audio level into the 32-bar fixed ring buffer + updates peak-hold caps.
    fn tick_audio_waveform(&mut self) {
        if self.last_wave_tick.elapsed() < Duration::from_millis(42) {
            return;
        }
        self.last_wave_tick = Instant::now();
        let active = (self.telemetry.recording && !self.telemetry.paused)
            || self.telemetry.replay_active;
        if active {
            let lvl = self.engine.audio_level();
            self.audio_wave_bars.copy_within(1..32, 0);
            self.audio_wave_bars[31] = lvl;
            self.audio_wave_peaks.copy_within(1..32, 0);
            self.audio_wave_peaks[31] = lvl;
            for i in 0..32 {
                if self.audio_wave_bars[i] >= self.audio_wave_peaks[i] {
                    self.audio_wave_peaks[i] = self.audio_wave_bars[i];
                } else {
                    self.audio_wave_peaks[i] = (self.audio_wave_peaks[i] - 0.018).max(0.0);
                }
            }
        } else {
            for i in 0..32 {
                self.audio_wave_bars[i] *= 0.80;
                if self.audio_wave_bars[i] < 0.005 {
                    self.audio_wave_bars[i] = 0.0;
                }
                self.audio_wave_peaks[i] = (self.audio_wave_peaks[i] - 0.025).max(0.0);
            }
        }
    }

    fn save_settings(&mut self) {
        if let Err(e) = self.settings.save() {
            self.push_toast("Settings save failed", e.to_string(), DARK.recording);
        }
    }

    fn open_folder_or_toast(&mut self, dir_res: pulse_capture_core::error::Result<PathBuf>, p: Palette) {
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

    fn refresh_clips(&mut self) {
        self.clips = scan_clips(&self.settings);
    }

    fn refresh_sources(&mut self) {
        if let Ok(src) = capture::enumerate_sources() {
            self.sources = src;
        }
    }

    fn request_thumbnail(&mut self, clip: &ClipItem) {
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

    fn flash_overlay_banner(&mut self, text: impl Into<String>, ms: u64) {
        self.overlay_banner = Some((text.into(), Instant::now() + Duration::from_millis(ms)));
        self.flash_overlay(ms);
    }

    fn effective_capture_settings_for_privacy(
        &self,
    ) -> std::result::Result<AppSettings, &'static str> {
        if self.settings.desktop_capture_enabled {
            return Ok(self.settings.clone());
        }
        // Game-Only Privacy Mode: never capture the raw desktop monitor.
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
        Err("Desktop Capture is OFF — focus a game window, pick Window mode, or enable Desktop Capture")
    }

    fn sync_etw_monitor(&mut self) {
        if self.settings.overlay_fps_mode == "game_etw" {
            if matches!(self.etw_fps.state(), fps_etw::EtwFpsState::Inactive) {
                self.etw_fps = fps_etw::EtwFpsMonitor::start();
            }
        } else if !matches!(self.etw_fps.state(), fps_etw::EtwFpsState::Inactive) {
            self.etw_fps = fps_etw::EtwFpsMonitor::inactive();
        }
    }

    fn toggle_record(&mut self, p: Palette) {
        if self.engine.is_recording() {
            match self.engine.stop_recording() {
                Ok(info) => {
                    self.refresh_clips();
                    sound::play_cue(sound::SoundCue::RecordStop, self.settings.notification_sounds);
                    self.flash_overlay_banner(
                        format!("✓ Saved ({:.1}s)", info.duration_sec),
                        3000,
                    );
                    self.push_toast(
                        "Recording saved",
                        format!(
                            "{:.1}s • {} frames",
                            info.duration_sec, info.video_frames
                        ),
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
                    sound::play_cue(sound::SoundCue::RecordStart, self.settings.notification_sounds);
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

    fn save_replay_now(&mut self, p: Palette) {
        if !self.engine.is_replay_active() {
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
                        format!("Rolling {}s RAM buffer active", self.settings.replay_seconds),
                        p.accent,
                    );
                }
                Err(e) => self.push_toast("Replay start failed", e.to_string(), p.recording),
            }
            return;
        }
        match self.engine.save_replay(&self.settings) {
            Ok(info) => {
                self.refresh_clips();
                sound::play_cue(sound::SoundCue::ReplaySaved, self.settings.notification_sounds);
                self.flash_overlay_banner(
                    format!("✓ Replay Saved ({:.0}s)", info.duration_sec),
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

    fn take_screenshot_now(&mut self, p: Palette) {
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
                sound::play_cue(sound::SoundCue::Screenshot, self.settings.notification_sounds);
                self.flash_overlay_banner("✓ Screenshot Saved", 2200);
                self.push_toast("Screenshot saved", file_name_only(&path), p.success);
            }
            Err(e) => self.push_toast("Screenshot failed", e.to_string(), p.recording),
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

    fn poll_telemetry(&mut self) {
        if self.last_poll.elapsed() < Duration::from_millis(500) {
            return;
        }
        self.last_poll = Instant::now();

        // Foreground game detection (zero DLL injection) for Game-Only Privacy Mode & ETW FPS.
        if self.last_game_scan.elapsed() >= Duration::from_secs(1) {
            self.last_game_scan = Instant::now();
            self.detected_game = game_detect::detect_foreground_game();

            if let Some(ref game) = self.detected_game {
                self.etw_fps.set_target_pid(game.pid);
            } else {
                self.etw_fps.set_target_pid(0);
            }

            // Game-Only Privacy Mode: auto-arm Instant Replay ONLY when a game is focused,
            // and stop buffering the moment the user leaves the game back to desktop.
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

    fn render_overlay_viewport(&mut self, ctx: &egui::Context, p: Palette) {
        if !self.is_overlay_visible() {
            return;
        }

        let ppp = ctx.pixels_per_point().max(1.0);
        let size = if self.overlay_compact {
            Vec2::new(186.0, 44.0)
        } else {
            Vec2::new(340.0, 52.0)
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
        let mut req_toggle_compact = false;
        let mut req_close = false;

        let is_rec = self.telemetry.recording;
        let is_paused = self.telemetry.paused;
        let is_replay = self.telemetry.replay_active;
        let elapsed = self.telemetry.elapsed_sec;
        let live_fps = self.telemetry.live_fps;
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

        ctx.show_viewport_immediate(ViewportId::from_hash_of("pulse_overlay"), builder, |ov_ctx, _| {
            apply_visuals(ov_ctx, true);
            if do_reposition {
                ov_ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
                if let Some(pos) = target_pos {
                    ov_ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
                }
            }
            ov_ctx.request_repaint_after(Duration::from_millis(200));

            egui::CentralPanel::default()
                .frame(
                    Frame::new()
                        .fill(DARK.bg)
                        .stroke(Stroke::new(1.5, DARK.primary))
                        .inner_margin(Margin::symmetric(10, 8)),
                )
                .show(ov_ctx, |ui| {
                    ui.horizontal_centered(|ui| {
                        let dot_col = if is_rec && !is_paused {
                            DARK.recording
                        } else if is_paused {
                            DARK.warning
                        } else {
                            DARK.success
                        };

                        // Drag handle (drag anywhere on the grip or status label to move overlay)
                        let grip_resp = ui
                            .add(
                                egui::Label::new(
                                    RichText::new("⋮⋮").size(14.0).color(DARK.muted),
                                )
                                .sense(egui::Sense::drag()),
                            )
                            .on_hover_text("Drag to move overlay");
                        if grip_resp.drag_started() {
                            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
                        }

                        let ov_time = ui.input(|i| i.time);
                        let ov_pulse = ((ov_time * 4.2).sin() * 0.5 + 0.5) as f32;
                        let (dot_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
                        if is_rec {
                            ui.painter().circle_filled(
                                dot_rect.center(),
                                4.5 + ov_pulse * 3.0,
                                with_alpha(dot_col, (35.0 + ov_pulse * 70.0) as u8),
                            );
                        }
                        ui.painter().circle_filled(dot_rect.center(), 4.2, dot_col);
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
                                    .font(sora_font(13.5))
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
                                    format!("{:.0} GAME FPS", gfps)
                                } else if is_rec || is_replay {
                                    format!("{:.0} FPS", live_fps)
                                } else if !desktop_capture_on {
                                    "GAME ONLY".into()
                                } else {
                                    "READY".into()
                                }
                            } else if !desktop_capture_on {
                                "GAME ONLY".into()
                            } else {
                                "READY".into()
                            };
                            let sub_resp = ui.add(
                                egui::Label::new(RichText::new(sub).size(11.5).color(DARK.muted))
                                    .sense(egui::Sense::drag()),
                            );
                            if sub_resp.drag_started() {
                                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
                            }
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("✕").on_hover_text("Hide overlay").clicked() {
                                req_close = true;
                            }
                            if ui
                                .small_button(if compact { "⤢" } else { "⤡" })
                                .on_hover_text(if compact { "Expand" } else { "Shrink" })
                                .clicked()
                            {
                                req_toggle_compact = true;
                            }
                            if !compact {
                                let lbl = if is_rec { "■ Stop" } else { "● Rec" };
                                if ui
                                    .small_button(RichText::new(lbl).color(if is_rec {
                                        DARK.recording
                                    } else {
                                        DARK.accent
                                    }))
                                    .clicked()
                                {
                                    req_toggle_rec = true;
                                }
                                if is_rec
                                    && ui
                                        .small_button(if is_paused { "▶" } else { "⏸" })
                                        .clicked()
                                {
                                    req_toggle_pause = true;
                                }
                            }
                        });
                    });
                });
        });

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
            match self.engine.toggle_pause() {
                Ok(paused) => {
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
    }
}

impl eframe::App for PulseNativeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dark = self.settings.theme != "light";
        let p = apply_visuals(&ctx, dark);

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

        // Close-to-tray: intercept window close button (X) when System Tray is active (Windows)
        if ctx.input(|i| i.viewport().close_requested())
            && self._tray.is_some()
            && !self.allow_exit
        {
            self.is_hidden_to_tray = true;
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }

        // Drain 3s First-Run test recording completion
        while let Ok(res) = self.test_rec_rx.try_recv() {
            self.test_rec_running = false;
            self.test_rec_result = Some(res);
            self.refresh_clips();
        }

        // Drain background Discord <10 MB compression results
        while let Ok(res) = self.discord_export_rx.try_recv() {
            self.discord_export_running = false;
            match res {
                Ok(out_path) => {
                    self.refresh_clips();
                    let size_str = std::fs::metadata(&out_path)
                        .map(|m| format_bytes(m.len()))
                        .unwrap_or_default();
                    let copied = clipboard::copy_file_to_clipboard(&out_path).is_ok();
                    sound::play_cue(sound::SoundCue::ReplaySaved, self.settings.notification_sounds);
                    self.push_toast(
                        if copied {
                            "Discord <10 MB Ready — Copied!"
                        } else {
                            "Discord <10 MB Ready"
                        },
                        format!(
                            "{} ({}){}",
                            file_name_only(&out_path.to_string_lossy()),
                            size_str,
                            if copied { " • Press Ctrl+V in Discord" } else { "" }
                        ),
                        p.success,
                    );
                }
                Err(e) => {
                    self.push_toast("Discord compress failed", e, p.recording);
                }
            }
        }

        self.process_tray_events(&ctx, p);
        self.process_global_hotkeys(p);
        self.poll_telemetry();
        self.drain_thumbnails(&ctx);
        self.tick_audio_waveform();

        // Lightweight native repaint scheduling:
        // - Zero polling when hidden in System Tray (woken directly by hotkeys / tray events)
        // - 30 Hz only while actively animating (recording, paused, video playback, toast, test)
        // - Gentle ~16 Hz breathing pulse on Home idle
        // - Low-power 2 Hz telemetry refresh on static tabs
        if !self.is_hidden_to_tray {
            let nav_transitioning = self.nav_changed_at.elapsed() < Duration::from_millis(220);
            let actively_animating = self.telemetry.recording
                || self.telemetry.replay_active
                || self.video_player.as_ref().is_some_and(|vp| vp.playing)
                || self.toast.is_some()
                || self.test_rec_running
                || self.discord_export_running
                || nav_transitioning;
            let repaint_ms = if nav_transitioning {
                16
            } else if actively_animating {
                33
            } else if self.nav == NavTab::Home {
                60
            } else {
                500
            };
            ctx.request_repaint_after(Duration::from_millis(repaint_ms));
        } else if (!self.settings.desktop_capture_enabled
            && (self.settings.auto_start_replay || self.settings.replay_enabled))
            || self.overlay_pinned
            || self.overlay_flash_until.is_some()
        {
            ctx.request_repaint_after(Duration::from_millis(1000));
        }

        let ui_time = ctx.input(|i| i.time);
        let rec_state = self.record_visual_state();

        // Render native multi-viewport Floating Overlay if visible
        self.render_overlay_viewport(&ctx, p);

        // First-Run Setup Wizard modal
        self.render_first_run_modal(&ctx, p);

        // Left Navigation Rail
        egui::Panel::left("nav_rail")
            .exact_size(226.0)
            .frame(
                Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(Margin::same(16)),
            )
            .show(ui, |ui| {
                // High-DPI Logo + Sora Wordmark
                ui.horizontal(|ui| {
                    if let Some(ref tex) = self.logo_tex {
                        ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::splat(36.0)));
                    }
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.label(RichText::new("Pulse").font(sora_font(16.0)).color(p.text));
                            ui.label(RichText::new("Capture").font(sora_font(16.0)).color(p.accent));
                        });
                        ui.label(
                            RichText::new("GAME RECORDER")
                                .size(9.5)
                                .strong()
                                .color(p.muted),
                        );
                    });
                });

                ui.add_space(22.0);

                let mut nav_rects = [egui::Rect::NOTHING; 4];
                let nav_items = [
                    (NavTab::Home, Icon::Home, "Home"),
                    (NavTab::Gallery, Icon::Gallery, "Gallery"),
                    (NavTab::Settings, Icon::Settings, "Settings"),
                    (NavTab::Overlay, Icon::Overlay, "Overlay"),
                ];
                let active_idx = nav_items
                    .iter()
                    .position(|(t, _, _)| *t == self.nav)
                    .unwrap_or(0);

                for (idx, (tab, icon, label)) in nav_items.into_iter().enumerate() {
                    let active = self.nav == tab;
                    let text = if tab == NavTab::Gallery && !self.clips.is_empty() {
                        format!("{label} ({})", self.clips.len())
                    } else {
                        label.to_string()
                    };
                    let (row_rect, resp) =
                        ui.allocate_exact_size(Vec2::new(192.0, 40.0), egui::Sense::click());
                    nav_rects[idx] = row_rect;
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let hov = ui.ctx().animate_bool_with_time(
                        egui::Id::unique(("nav_hov", label)),
                        resp.hovered(),
                        0.15,
                    );
                    let fill = if active {
                        lerp_color(p.raised, p.primary, 0.14)
                    } else if hov > 0.01 {
                        with_alpha(p.raised, (hov * 195.0) as u8)
                    } else {
                        Color32::TRANSPARENT
                    };
                    ui.painter()
                        .rect_filled(row_rect, CornerRadius::same(11), fill);
                    if active {
                        ui.painter().rect_stroke(
                            row_rect,
                            CornerRadius::same(11),
                            Stroke::new(1.0, lerp_color(p.border, p.accent, 0.45)),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let icon_rect = egui::Rect::from_center_size(
                        Pos2::new(row_rect.left() + 22.0, row_rect.center().y),
                        Vec2::splat(16.0),
                    );
                    let mut icon_ui = ui.new_child(egui::UiBuilder::new().max_rect(icon_rect));
                    let icon_col = if active {
                        p.accent
                    } else {
                        lerp_color(p.muted, p.text, hov * 0.75)
                    };
                    paint_icon(&mut icon_ui, icon, 16.0, icon_col);
                    ui.painter().text(
                        Pos2::new(row_rect.left() + 40.0, row_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        text,
                        egui::FontId::proportional(13.5),
                        if active {
                            p.text
                        } else {
                            lerp_color(p.muted, p.text, hov * 0.85)
                        },
                    );
                    if resp.clicked() && self.nav != tab {
                        self.nav = tab;
                        self.nav_changed_at = Instant::now();
                        sound::play_cue(sound::SoundCue::TabSwitch, self.settings.notification_sounds);
                        if tab == NavTab::Gallery {
                            self.refresh_clips();
                        }
                    }
                    ui.add_space(4.0);
                }

                // Smoothly gliding active indicator pill along the left rail
                let target_y = nav_rects[active_idx].center().y;
                let slide_y = ui.ctx().animate_value_with_time(
                    egui::Id::unique("nav_active_slide_y"),
                    target_y,
                    0.18,
                );
                let pill_x = nav_rects[active_idx].left() + 2.5;
                let bar = egui::Rect::from_center_size(Pos2::new(pill_x, slide_y), Vec2::new(3.5, 22.0));
                if p.is_dark {
                    ui.painter().rect_filled(
                        bar.expand(2.0),
                        CornerRadius::same(3),
                        with_alpha(p.accent, 65),
                    );
                }
                ui.painter().rect_filled(bar, CornerRadius::same(2), p.accent);

                // Bottom GPU Status Card
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    Frame::new()
                        .fill(p.raised)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width(168.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("GPU Engine").size(11.0).color(p.muted));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(if self.gpu.nvenc_available {
                                                "● NVENC"
                                            } else {
                                                "● Ready"
                                            })
                                            .size(11.0)
                                            .strong()
                                            .color(p.success),
                                        );
                                    },
                                );
                            });
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(&self.gpu.name)
                                    .size(12.0)
                                    .strong()
                                    .color(p.text),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "Hardware Encoder • {:.1} GB",
                                    self.gpu.vram_mb as f64 / 1024.0
                                ))
                                .size(10.5)
                                .color(p.muted),
                            );
                        });
                });
            });

        // Top Bar (clean Sides layout: left heading + right compact icon buttons)
        egui::Panel::top("top_bar")
            .exact_size(58.0)
            .frame(
                Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(Margin::symmetric(22, 12)),
            )
            .show(ui, |ui| {
                let top_rect = ui.max_rect();
                paint_top_ambient_bar(
                    ui.painter(),
                    top_rect,
                    rec_state,
                    self.telemetry.replay_active,
                    ui_time,
                    p,
                );
                let heading = match self.nav {
                    NavTab::Home => "Home",
                    NavTab::Gallery => "Gallery",
                    NavTab::Settings => "Settings",
                    NavTab::Overlay => "Overlay",
                };
                let is_rec = self.telemetry.recording;
                let is_paused = self.telemetry.paused;
                let is_replay = self.telemetry.replay_active;
                let elapsed = self.telemetry.elapsed_sec;

                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.label(RichText::new(heading).font(sora_font(18.0)).color(p.text));

                        if is_rec {
                            ui.add_space(12.0);
                            let badge = if is_paused {
                                format!("PAUSED {}", format_duration(elapsed))
                            } else {
                                format!("REC {}", format_duration(elapsed))
                            };
                            paint_live_status_badge(ui, rec_state, is_replay, &badge, ui_time, p);
                        } else if is_replay {
                            ui.add_space(12.0);
                            paint_live_status_badge(
                                ui,
                                RecordVisualState::Idle,
                                true,
                                "REPLAY ARMED",
                                ui_time,
                                p,
                            );
                        }
                    },
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let ss_tip = format!(
                            "Capture lossless PNG screenshot ({})",
                            self.settings.hotkeys.screenshot
                        );
                        if studio_icon_chip(
                            ui,
                            "top_ss",
                            Icon::Camera,
                            "Screenshot",
                            p.accent,
                            false,
                            p,
                            &ss_tip,
                        ) {
                            self.take_screenshot_now(p);
                        }
                        let ov_tip = format!(
                            "Pin or hide floating game overlay ({})",
                            self.settings.hotkeys.toggle_overlay
                        );
                        if studio_icon_chip(
                            ui,
                            "top_ov",
                            Icon::Overlay,
                            if self.overlay_pinned {
                                "Overlay: ON"
                            } else {
                                "Overlay"
                            },
                            p.accent,
                            self.overlay_pinned,
                            p,
                            &ov_tip,
                        ) {
                            self.overlay_pinned = !self.overlay_pinned;
                            self.overlay_flash_until = None;
                            if self.overlay_pinned {
                                self.overlay_needs_reposition = true;
                            }
                        }
                        if studio_icon_chip(
                            ui,
                            "top_theme",
                            if dark { Icon::Sun } else { Icon::Moon },
                            if dark { "Light" } else { "Dark" },
                            p.warning,
                            false,
                            p,
                            "Switch between Dark Graphite and Light studio theme",
                        ) {
                            self.settings.theme = if dark {
                                "light".into()
                            } else {
                                "dark".into()
                            };
                            self.save_settings();
                        }
                    },
                );
            });

        // Main Scrollable Canvas (with crisp 180ms ease-out page transition on tab switch)
        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg).inner_margin(Margin::same(22)))
            .show(ui, |ui| {
                let nav_dt = (self.nav_changed_at.elapsed().as_secs_f32() / 0.18).clamp(0.0, 1.0);
                let ease_out = 1.0 - (1.0 - nav_dt).powi(3);
                let slide_offset = (1.0 - ease_out) * 10.0;
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if slide_offset > 0.2 {
                        ui.add_space(slide_offset);
                    }
                    match self.nav {
                        NavTab::Home => self.render_home(ui, p),
                        NavTab::Gallery => self.render_gallery(ui, p),
                        NavTab::Settings => self.render_settings(ui, p),
                        NavTab::Overlay => self.render_overlay_tab(ui, p),
                    }
                });
            });

        // In-App Video & Screenshot Preview Modal (fixed aspect, never clips off-screen)
        if let Some(clip) = self.preview_clip.clone() {
            let mut close_modal = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            let screen = ctx.content_rect();
            let modal_w = (screen.width() - 80.0).clamp(480.0, 860.0);
            let modal_h = (screen.height() - 80.0).clamp(360.0, 580.0);

            // Dimmed backdrop
            egui::Area::new(egui::Id::unique("preview_backdrop"))
                .fixed_pos(screen.min)
                .order(egui::Order::Foreground)
                .show(&ctx, |ui| {
                    let bg_resp = ui.allocate_response(screen.size(), egui::Sense::click());
                    ui.painter()
                        .rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(190));
                    if bg_resp.clicked() {
                        close_modal = true;
                    }
                });

            // Centered Modal Card
            egui::Area::new(egui::Id::unique("preview_modal_card"))
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .order(egui::Order::Tooltip)
                .show(&ctx, |ui| {
                    Frame::new()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.5, p.border))
                        .corner_radius(CornerRadius::same(16))
                        .inner_margin(Margin::same(18))
                        .show(ui, |ui| {
                            ui.set_width(modal_w);
                            ui.set_max_height(modal_h);

                            // Header
                            ui.horizontal(|ui| {
                                paint_icon(
                                    ui,
                                    if clip.kind == "video" {
                                        Icon::Gallery
                                    } else {
                                        Icon::Camera
                                    },
                                    18.0,
                                    p.accent,
                                );
                                ui.add_space(6.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&clip.name)
                                            .font(sora_font(15.5))
                                            .color(p.text),
                                    )
                                    .truncate(),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if icon_chip_button(ui, Icon::Close, "Close", p.muted, p) {
                                            close_modal = true;
                                        }
                                        ui.add_space(6.0);
                                        if icon_chip_button(
                                            ui,
                                            Icon::Play,
                                            "Windows Player",
                                            p.accent,
                                            p,
                                        ) {
                                            open_with_explorer(&clip.path);
                                        }
                                    },
                                );
                            });

                            ui.add_space(10.0);

                            // Video / Image Viewport (exact fitted box leaving room for player + trim bar)
                            let media_h = (modal_h - 182.0).max(180.0);
                            let media_size = Vec2::new(modal_w, media_h);
                            Frame::new()
                                .fill(Color32::BLACK)
                                .stroke(Stroke::new(1.0, p.border))
                                .corner_radius(CornerRadius::same(12))
                                .show(ui, |ui| {
                                    ui.set_min_size(media_size);
                                    ui.set_max_size(media_size);
                                    let tex_opt = if let Some(ref mut vp) = self.video_player {
                                        vp.update_texture(&ctx).cloned()
                                    } else {
                                        self.thumbs.get(&clip.path).cloned()
                                    };
                                    if let Some(tex) = tex_opt {
                                        ui.centered_and_justified(|ui| {
                                            ui.add(
                                                egui::Image::new(&tex)
                                                    .max_size(media_size)
                                                    .corner_radius(10.0),
                                            );
                                        });
                                    } else {
                                        ui.centered_and_justified(|ui| {
                                            ui.label(
                                                RichText::new("Loading video stream...")
                                                    .color(p.muted),
                                            );
                                        });
                                    }
                                });

                            ui.add_space(10.0);

                            // Video Player Controls Bar (native Media Foundation + WASAPI audio + lossless trimmer)
                            let mut trim_request: Option<(String, f64, f64)> = None;
                            let mut copy_request: Option<String> = None;
                            let mut discord_request: Option<String> = None;
                            if let Some(ref mut vp) = self.video_player {
                                ui.horizontal(|ui| {
                                    if icon_chip_button(
                                        ui,
                                        if vp.playing { Icon::Pause } else { Icon::Play },
                                        if vp.playing { "Pause" } else { "Play" },
                                        p.accent,
                                        p,
                                    ) {
                                        vp.toggle_play();
                                    }
                                    ui.add_space(4.0);
                                    if ui
                                        .small_button(if vp.muted { "Unmute" } else { "Mute" })
                                        .clicked()
                                    {
                                        vp.toggle_mute();
                                    }
                                    ui.add_space(4.0);
                                    if icon_chip_button(ui, Icon::Replay, "Restart", p.muted, p) {
                                        vp.seek(0.0);
                                        vp.playing = true;
                                    }
                                    ui.add_space(8.0);
                                    let mut pos = vp.current_sec;
                                    let slider = ui.add(
                                        egui::Slider::new(&mut pos, 0.0..=vp.duration_sec)
                                            .show_value(false),
                                    );
                                    if slider.changed() {
                                        vp.seek(pos);
                                    }
                                    ui.add_space(8.0);
                                    ui.label(
                                        RichText::new(format!(
                                            "{} / {}",
                                            format_duration(vp.current_sec),
                                            format_duration(vp.duration_sec)
                                        ))
                                        .size(12.0)
                                        .color(p.muted),
                                    );
                                });

                                if !self.preview_markers.is_empty() {
                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new("Bookmarks:")
                                                .size(11.5)
                                                .strong()
                                                .color(p.warning),
                                        );
                                        for &m in &self.preview_markers {
                                            if ui
                                                .small_button(
                                                    RichText::new(format!(
                                                        "★ {}",
                                                        format_duration(m)
                                                    ))
                                                    .color(p.warning),
                                                )
                                                .on_hover_text("Jump playhead to this highlight bookmark")
                                                .clicked()
                                            {
                                                vp.seek(m.clamp(0.0, vp.duration_sec));
                                            }
                                        }
                                    });
                                }

                                ui.add_space(6.0);
                                let dur = vp.duration_sec.max(0.2);
                                self.trim_end = self.trim_end.clamp(0.2, dur);
                                self.trim_start =
                                    self.trim_start.clamp(0.0, (self.trim_end - 0.2).max(0.0));
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new("Trim:").size(12.0).color(p.muted));
                                    ui.add(
                                        egui::DragValue::new(&mut self.trim_start)
                                            .speed(0.1)
                                            .range(0.0..=(self.trim_end - 0.2).max(0.0))
                                            .prefix("Start ")
                                            .suffix("s"),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut self.trim_end)
                                            .speed(0.1)
                                            .range((self.trim_start + 0.2).min(dur)..=dur)
                                            .prefix("End ")
                                            .suffix("s"),
                                    );
                                    if ui.small_button("Set In").clicked() {
                                        self.trim_start =
                                            vp.current_sec.min((self.trim_end - 0.2).max(0.0));
                                    }
                                    if ui.small_button("Set Out").clicked() {
                                        self.trim_end =
                                            vp.current_sec.max((self.trim_start + 0.2).min(dur));
                                    }
                                    if ui
                                        .small_button("±10s")
                                        .on_hover_text("Set trim range to ±10s around playhead")
                                        .clicked()
                                    {
                                        self.trim_start = (vp.current_sec - 10.0).max(0.0);
                                        self.trim_end = (vp.current_sec + 10.0)
                                            .min(dur)
                                            .max((self.trim_start + 0.2).min(dur));
                                    }
                                    if ui
                                        .small_button(
                                            RichText::new("Save Trim")
                                                .strong()
                                                .color(p.accent),
                                        )
                                        .clicked()
                                    {
                                        trim_request = Some((
                                            clip.path.clone(),
                                            self.trim_start,
                                            self.trim_end,
                                        ));
                                    }
                                    if ui
                                        .small_button("Copy File")
                                        .on_hover_text("Copy MP4 to Windows clipboard (Ctrl+V in Discord)")
                                        .clicked()
                                    {
                                        copy_request = Some(clip.path.clone());
                                    }
                                    let disc_btn = ui
                                        .add_enabled(
                                            !self.discord_export_running,
                                            egui::Button::new(
                                                RichText::new(if self.discord_export_running {
                                                    "Compressing..."
                                                } else {
                                                    "Discord <10MB"
                                                })
                                                .strong()
                                                .color(p.success),
                                            )
                                            .small(),
                                        )
                                        .on_hover_text(
                                            "Compress natively under 10 MB for Discord & auto-copy to clipboard",
                                        );
                                    if disc_btn.clicked() {
                                        discord_request = Some(clip.path.clone());
                                    }
                                });
                            } else {
                                ui.horizontal(|ui| {
                                    let meta = format!(
                                        "{}{}",
                                        format_bytes(clip.size_bytes),
                                        clip.width
                                            .zip(clip.height)
                                            .map(|(w, h)| format!(" • {w}×{h}"))
                                            .unwrap_or_default()
                                    );
                                    ui.label(RichText::new(meta).size(12.0).color(p.muted));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .small_button("Copy File")
                                                .on_hover_text("Copy screenshot to clipboard (Ctrl+V)")
                                                .clicked()
                                            {
                                                copy_request = Some(clip.path.clone());
                                            }
                                        },
                                    );
                                });
                            }
                            if let Some((path, s, e)) = trim_request {
                                match trim_mp4_lossless(&PathBuf::from(&path), s, e) {
                                    Ok(out) => {
                                        self.refresh_clips();
                                        self.push_toast(
                                            "Clip trimmed (lossless)",
                                            file_name_only(&out.to_string_lossy()),
                                            p.success,
                                        );
                                    }
                                    Err(err) => {
                                        self.push_toast("Trim failed", err.to_string(), p.recording);
                                    }
                                }
                            }
                            if let Some(cp) = copy_request {
                                self.copy_clip_to_clipboard(&cp, p);
                            }
                            if let Some(dp) = discord_request {
                                self.start_discord_export(dp, p);
                            }
                        });
                });

            if close_modal {
                self.close_preview();
            }
        }

        // Animated Toast Notification with accent stripe & live progress bar
        if let Some(ref toast) = self.toast {
            let now = Instant::now();
            if now < toast.expires {
                let total = (toast.expires - toast.created).as_secs_f32().max(0.1);
                let rem = (toast.expires - now).as_secs_f32().clamp(0.0, total);
                let frac = rem / total;
                let enter = ((now - toast.created).as_secs_f32() / 0.18).clamp(0.0, 1.0);
                let slide_y = -20.0 + (1.0 - enter) * 14.0;

                egui::Area::new(egui::Id::unique("pulse_toast"))
                    .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-20.0, slide_y))
                    .order(egui::Order::Tooltip)
                    .show(&ctx, |ui| {
                        let resp = Frame::new()
                            .fill(p.surface)
                            .stroke(Stroke::new(1.2, with_alpha(toast.color, 180)))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(16, 12))
                            .shadow(egui::Shadow {
                                offset: [0, 6],
                                blur: 18,
                                spread: 0,
                                color: Color32::from_black_alpha(110),
                            })
                            .show(ui, |ui| {
                                ui.set_min_width(220.0);
                                ui.label(
                                    RichText::new(&toast.title)
                                        .font(sora_font(13.0))
                                        .color(toast.color),
                                );
                                if !toast.detail.is_empty() {
                                    ui.add_space(2.0);
                                    ui.label(
                                        RichText::new(&toast.detail).size(12.0).color(p.text),
                                    );
                                }
                                ui.add_space(6.0);
                                let (bar_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width().max(180.0), 3.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(
                                    bar_rect,
                                    CornerRadius::same(2),
                                    p.raised,
                                );
                                let fill_r = egui::Rect::from_min_size(
                                    bar_rect.min,
                                    Vec2::new(bar_rect.width() * frac, bar_rect.height()),
                                );
                                ui.painter().rect_filled(
                                    fill_r,
                                    CornerRadius::same(2),
                                    toast.color,
                                );
                            })
                            .response;
                        let _ = resp;
                    });
            } else {
                self.toast = None;
            }
        }
    }
}

impl PulseNativeApp {
    fn render_home(&mut self, ui: &mut egui::Ui, p: Palette) {
        let time = ui.input(|i| i.time);
        let rec_state = self.record_visual_state();

        // 1. Studio Recording Control Deck (Large circular Record button + live status + waveform)
        hero_frame(p, rec_state).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                // Left: Large Premium Circular Record Button
                let rec_tip = if self.telemetry.recording {
                    format!("Stop Recording ({})", self.settings.hotkeys.toggle_record)
                } else {
                    format!("Start Recording ({})", self.settings.hotkeys.toggle_record)
                };
                if circular_record_button(ui, rec_state, time, p, &rec_tip).clicked() {
                    self.toggle_record(p);
                }

                ui.add_space(18.0);

                // Right: Live status badge, studio title, timer, and shadowed rounded controls
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        let status_text = match rec_state {
                            RecordVisualState::Recording => {
                                format!("REC  {}", format_duration(self.telemetry.elapsed_sec))
                            }
                            RecordVisualState::Paused => {
                                format!("PAUSED  {}", format_duration(self.telemetry.elapsed_sec))
                            }
                            RecordVisualState::Idle if self.telemetry.replay_active => {
                                format!(
                                    "REPLAY ARMED  {}s / {}s",
                                    self.telemetry.replay_buffered_sec as u32,
                                    self.settings.replay_seconds
                                )
                            }
                            RecordVisualState::Idle => "STUDIO READY".into(),
                        };
                        paint_live_status_badge(
                            ui,
                            rec_state,
                            self.telemetry.replay_active,
                            &status_text,
                            time,
                            p,
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!(
                                "{} • {} FPS • {} Mbps",
                                self.settings.resolution,
                                self.settings.fps,
                                self.settings.bitrate_mbps
                            ))
                            .size(12.0)
                            .strong()
                            .color(p.accent),
                        );
                    });

                    ui.add_space(6.0);

                    let headline = match rec_state {
                        RecordVisualState::Recording => "Recording in Progress",
                        RecordVisualState::Paused => "Recording Paused",
                        RecordVisualState::Idle => "Ready to Capture",
                    };
                    ui.label(RichText::new(headline).font(sora_font(23.0)).color(p.text));
                    ui.label(
                        RichText::new(format!(
                            "{} • Zero-copy GPU capture with drift-locked WASAPI audio",
                            self.settings.codec
                        ))
                        .size(12.0)
                        .color(p.muted),
                    );

                    ui.add_space(12.0);

                    // Studio Action Row: Pause/Resume (Amber), Instant Replay (Cyan), Save Replay (Green), Screenshot
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;

                        if self.telemetry.recording {
                            let is_p = self.telemetry.paused;
                            let p_lbl = if is_p { "Resume" } else { "Pause" };
                            let p_ico = if is_p { Icon::Play } else { Icon::Pause };
                            if studio_button(
                                ui,
                                "hero_pause",
                                p_ico,
                                p_lbl,
                                p.warning,
                                is_p,
                                114.0,
                                38.0,
                                p,
                                if is_p {
                                    "Resume active recording"
                                } else {
                                    "Pause recording cleanly without A/V drift"
                                },
                            )
                            .clicked()
                                && let Ok(paused) = self.engine.toggle_pause()
                            {
                                self.flash_overlay(3000);
                                self.push_toast(
                                    if paused { "Recording Paused" } else { "Recording Resumed" },
                                    format_duration(self.telemetry.elapsed_sec),
                                    p.warning,
                                );
                            }
                        }

                        let rep_on = self.telemetry.replay_active;
                        let rep_lbl = if rep_on {
                            format!(
                                "Replay {}s/{}s",
                                self.telemetry.replay_buffered_sec as u32,
                                self.settings.replay_seconds
                            )
                        } else {
                            "Instant Replay: Off".into()
                        };
                        if studio_button(
                            ui,
                            "hero_replay",
                            Icon::Replay,
                            &rep_lbl,
                            p.accent,
                            rep_on,
                            162.0,
                            38.0,
                            p,
                            "Toggle rolling in-memory GOP Instant Replay buffer",
                        )
                        .clicked()
                        {
                            if rep_on {
                                self.engine.stop_replay();
                                self.settings.replay_enabled = false;
                                self.save_settings();
                                self.push_toast("Instant Replay stopped", "", p.accent);
                            } else {
                                match self.engine.start_replay(&self.settings) {
                                    Ok(()) => {
                                        self.settings.replay_enabled = true;
                                        self.save_settings();
                                        self.push_toast(
                                            "Instant Replay armed",
                                            format!(
                                                "Rolling {}s RAM buffer active",
                                                self.settings.replay_seconds
                                            ),
                                            p.accent,
                                        );
                                    }
                                    Err(e) => self.push_toast(
                                        "Replay start failed",
                                        e.to_string(),
                                        p.recording,
                                    ),
                                }
                            }
                        }

                        if rep_on {
                            let save_tip = format!(
                                "Save buffered replay instantly to MP4 ({})",
                                self.settings.hotkeys.save_replay
                            );
                            if studio_button(
                                ui,
                                "hero_save_replay",
                                Icon::Folder,
                                "Save Replay",
                                p.success,
                                true,
                                134.0,
                                38.0,
                                p,
                                &save_tip,
                            )
                            .clicked()
                            {
                                self.save_replay_now(p);
                            }
                        }

                        let shot_tip = format!(
                            "Capture lossless PNG screenshot ({})",
                            self.settings.hotkeys.screenshot
                        );
                        if studio_button(
                            ui,
                            "hero_shot",
                            Icon::Camera,
                            "Screenshot",
                            p.accent,
                            false,
                            126.0,
                            38.0,
                            p,
                            &shot_tip,
                        )
                        .clicked()
                        {
                            self.take_screenshot_now(p);
                        }

                        if self.telemetry.recording || rep_on {
                            let bm_tip = format!(
                                "Drop a highlight bookmark pin on the timeline ({})",
                                self.settings.hotkeys.bookmark
                            );
                            if studio_button(
                                ui,
                                "hero_bookmark",
                                Icon::Overlay,
                                "★ Bookmark",
                                p.warning,
                                false,
                                122.0,
                                38.0,
                                p,
                                &bm_tip,
                            )
                            .clicked()
                            {
                                self.add_bookmark_now(p);
                            }
                        }
                    });
                });
            });

            ui.add_space(16.0);

            // Live Real-Time WASAPI Audio Waveform Meter (32 GPU-painted bars + peak-hold caps)
            paint_audio_waveform(
                ui,
                &self.audio_wave_bars,
                &self.audio_wave_peaks,
                rec_state,
                self.telemetry.replay_active,
                time,
                p,
            );
        });

        ui.add_space(16.0);

        // 2. Capture Source + Instant Replay Folder Row (equal heights)
        ui.columns(2, |cols| {
            card_frame(p).show(&mut cols[0], |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(104.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Capture Source")
                            .font(sora_font(15.0))
                            .color(p.text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("↻ Refresh").clicked() {
                            self.refresh_sources();
                        }
                    });
                });
                ui.add_space(8.0);
                let modes = ["fullscreen", "display", "window"];
                let sel_mode = modes
                    .iter()
                    .position(|&m| m == self.settings.capture_mode)
                    .unwrap_or(0);
                if let Some(new_idx) = segmented_pill_bar(
                    ui,
                    "capture_source_mode",
                    &["Full Screen", "Display", "Window"],
                    sel_mode,
                    p.accent,
                    p,
                ) {
                    let mode = modes[new_idx];
                    self.settings.capture_mode = mode.into();
                    sound::play_cue(sound::SoundCue::UiClick, self.settings.notification_sounds);
                    if mode == "window" {
                        self.refresh_sources();
                    }
                    self.save_settings();
                    self.restart_replay_if_active(p);
                }
                ui.add_space(8.0);
                if self.settings.capture_mode == "display" {
                    let mut saved = false;
                    egui::ComboBox::from_id_salt("display_select")
                        .width(ui.available_width())
                        .selected_text(format!("Display {}", self.settings.monitor_index + 1))
                        .show_ui(ui, |ui| {
                            for m in &self.sources.monitors {
                                let txt = format!(
                                    "Display {}{} — {}×{}",
                                    m.index + 1,
                                    if m.is_primary { " (Primary)" } else { "" },
                                    m.width,
                                    m.height
                                );
                                if ui
                                    .selectable_value(&mut self.settings.monitor_index, m.index, txt)
                                    .clicked()
                                {
                                    saved = true;
                                }
                            }
                        });
                    if saved {
                        self.save_settings();
                        self.restart_replay_if_active(p);
                    }
                } else if self.settings.capture_mode == "window" {
                    let sel_title = self
                        .settings
                        .window_title
                        .clone()
                        .unwrap_or_else(|| "Select an open window...".into());
                    let mut saved = false;
                    egui::ComboBox::from_id_salt("window_select")
                        .width(ui.available_width())
                        .selected_text(sel_title)
                        .show_ui(ui, |ui| {
                            for w in &self.sources.windows {
                                let txt = format!("{} ({}×{})", w.title, w.width, w.height);
                                let selected = self.settings.window_hwnd == Some(w.hwnd);
                                if ui.selectable_label(selected, txt).clicked() {
                                    self.settings.window_hwnd = Some(w.hwnd);
                                    self.settings.window_title = Some(w.title.clone());
                                    saved = true;
                                }
                            }
                        });
                    if saved {
                        self.save_settings();
                        self.restart_replay_if_active(p);
                    }
                } else {
                    ui.label(
                        RichText::new("Capturing primary display at native resolution via WGC.")
                            .size(12.5)
                            .color(p.muted),
                    );
                }
            });

            card_frame(p).show(&mut cols[1], |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(104.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Instant Replay Output")
                            .font(sora_font(15.0))
                            .color(p.text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_chip_button(ui, Icon::Folder, "Open Folder", p.warning, p) {
                            let res = self.settings.ensure_replay_dir();
                            self.open_folder_or_toast(res, p);
                        }
                    });
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.settings.replay_output_dir)
                            .desired_width(ui.available_width() - 88.0),
                    );
                    if resp.changed() {
                        self.save_settings();
                    }
                    if ui.button("Browse...").clicked()
                        && let Some(dir) =
                            settings::pick_folder_dialog("Select Instant Replay Folder")
                    {
                        self.settings.replay_output_dir = dir;
                        self.save_settings();
                        self.refresh_clips();
                    }
                });
                ui.add_space(8.0);
                let slider = ui.add(
                    egui::Slider::new(&mut self.settings.replay_seconds, 30..=1200)
                        .step_by(30.0)
                        .suffix("s")
                        .text("Buffer"),
                );
                if slider.changed() {
                    self.save_settings();
                }
                if slider.drag_stopped() {
                    self.restart_replay_if_active(p);
                }
            });
        });

        ui.add_space(16.0);

        // 3. 4 Telemetry Cards
        ui.columns(4, |cols| {
            telemetry_card(
                &mut cols[0],
                p,
                "Capture FPS",
                &if self.telemetry.recording {
                    format!("{:.1} live", self.telemetry.live_fps)
                } else {
                    format!("{} target", self.settings.fps)
                },
                "Zero-copy GPU capture",
                p.success,
            );
            telemetry_card(
                &mut cols[1],
                p,
                "CPU Usage",
                &format!("{:.1}%", self.telemetry.cpu_percent),
                &format!(
                    "RAM {:.1} / {:.1} GB",
                    self.telemetry.ram_used_gb, self.telemetry.ram_total_gb
                ),
                p.muted,
            );
            telemetry_card(
                &mut cols[2],
                p,
                "GPU Encoder",
                if self.gpu.nvenc_available {
                    "NVENC Active"
                } else {
                    "AMF / QSV / SW"
                },
                &self.gpu.name,
                p.accent,
            );
            telemetry_card(
                &mut cols[3],
                p,
                "Disk Space",
                &format!("{:.1} GB free", self.telemetry.disk_free_gb),
                &format!("of {:.0} GB total", self.telemetry.disk_total_gb),
                p.warning,
            );
        });

        ui.add_space(18.0);

        // 4. Recent Captures with real video/image thumbnails
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Recent Captures")
                    .font(sora_font(16.0))
                    .color(p.text),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("View All →").clicked() {
                    self.refresh_clips();
                    self.nav = NavTab::Gallery;
                }
                if icon_chip_button(ui, Icon::Folder, "Open Folder", p.warning, p) {
                    let res = self.settings.ensure_output_dir();
                    self.open_folder_or_toast(res, p);
                }
            });
        });
        ui.add_space(8.0);

        if self.clips.is_empty() {
            card_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.add_space(14.0);
                    ui.label(RichText::new("No clips yet").strong().color(p.text));
                    ui.label(
                        RichText::new(format!(
                            "Click Start Recording or press {} to capture your first clip.",
                            self.settings.hotkeys.toggle_record
                        ))
                        .size(12.5)
                        .color(p.muted),
                    );
                    ui.add_space(14.0);
                });
            });
        } else {
            let preview_list: Vec<ClipItem> = self.clips.iter().take(6).cloned().collect();
            for clip in &preview_list {
                self.request_thumbnail(clip);
            }
            for row in preview_list.chunks(3) {
                ui.columns(3, |cols| {
                    for (idx, clip) in row.iter().enumerate() {
                        card_frame(p).show(&mut cols[idx], |ui| {
                            ui.set_width(ui.available_width());
                            let thumb_h = 112.0;
                            if let Some(tex) = self.thumbs.get(&clip.path) {
                                let img = egui::Image::new(tex)
                                    .fit_to_exact_size(Vec2::new(ui.available_width(), thumb_h))
                                    .corner_radius(10.0)
                                    .sense(egui::Sense::click());
                                let resp = ui.add(img);
                                if resp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    ui.painter().rect_filled(
                                        resp.rect,
                                        CornerRadius::same(10),
                                        Color32::from_black_alpha(75),
                                    );
                                    ui.painter().rect_stroke(
                                        resp.rect,
                                        CornerRadius::same(10),
                                        Stroke::new(1.5, p.accent),
                                        egui::StrokeKind::Inside,
                                    );
                                    ui.painter().circle_filled(
                                        resp.rect.center(),
                                        18.0,
                                        with_alpha(p.primary, 220),
                                    );
                                    ui.painter().text(
                                        resp.rect.center() + Vec2::new(1.5, 0.0),
                                        egui::Align2::CENTER_CENTER,
                                        "▶",
                                        egui::FontId::proportional(14.0),
                                        Color32::WHITE,
                                    );
                                }
                                if resp.clicked() {
                                    sound::play_cue(
                                        sound::SoundCue::UiClick,
                                        self.settings.notification_sounds,
                                    );
                                    self.open_preview(clip.clone());
                                }
                            } else {
                                let btn = egui::Button::new(
                                    RichText::new(if clip.kind == "video" { "VIDEO" } else { "IMAGE" })
                                        .size(13.0)
                                        .color(p.muted),
                                )
                                .min_size(Vec2::new(ui.available_width(), thumb_h))
                                .fill(p.raised)
                                .corner_radius(CornerRadius::same(10));
                                if ui.add(btn).clicked() {
                                    self.open_preview(clip.clone());
                                }
                            }
                            ui.add_space(6.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&clip.name).strong().size(13.0).color(p.text),
                                )
                                .truncate(),
                            );
                            ui.horizontal(|ui| {
                                let meta = format!(
                                    "{}{}",
                                    format_bytes(clip.size_bytes),
                                    clip.duration_sec
                                        .map(|d| format!(" • {}", format_duration(d)))
                                        .unwrap_or_default()
                                );
                                ui.label(RichText::new(meta).size(11.5).color(p.muted));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("▶ Preview").clicked() {
                                            self.open_preview(clip.clone());
                                        }
                                    },
                                );
                            });
                        });
                    }
                });
                ui.add_space(10.0);
            }
        }
    }

    fn render_gallery(&mut self, ui: &mut egui::Ui, p: Palette) {
        let mut game_folders: Vec<String> = self
            .clips
            .iter()
            .filter_map(|c| c.game_folder.clone())
            .collect();
        game_folders.sort();
        game_folders.dedup();
        if let Some(ref sel) = self.gallery_game_filter
            && !game_folders.iter().any(|g| g == sel)
        {
            self.gallery_game_filter = None;
        }

        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.gallery_search)
                    .hint_text("Search recordings and screenshots...")
                    .desired_width(230.0),
            );
            ui.add_space(6.0);
            let g_filters = [
                GalleryFilter::All,
                GalleryFilter::Video,
                GalleryFilter::Screenshot,
            ];
            let g_sel = g_filters
                .iter()
                .position(|&f| f == self.gallery_filter)
                .unwrap_or(0);
            if let Some(new_idx) = segmented_pill_bar(
                ui,
                "gallery_kind_filter",
                &["All", "Videos", "Screenshots"],
                g_sel,
                p.accent,
                p,
            ) {
                self.gallery_filter = g_filters[new_idx];
                sound::play_cue(sound::SoundCue::UiClick, self.settings.notification_sounds);
            }
            ui.add_space(6.0);
            if !game_folders.is_empty() {
                let sel_label = self
                    .gallery_game_filter
                    .as_deref()
                    .unwrap_or("All Games");
                egui::ComboBox::from_id_salt("gallery_game_filter")
                    .width(145.0)
                    .selected_text(sel_label)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(self.gallery_game_filter.is_none(), "All Games")
                            .clicked()
                        {
                            self.gallery_game_filter = None;
                        }
                        for gf in &game_folders {
                            let active = self.gallery_game_filter.as_deref() == Some(gf.as_str());
                            if ui.selectable_label(active, gf).clicked() {
                                self.gallery_game_filter = Some(gf.clone());
                            }
                        }
                    });
            }
            let fav_lbl = if self.gallery_favorites_only {
                RichText::new("★ Favorites").strong().color(p.warning)
            } else {
                RichText::new("☆ Favorites").color(p.muted)
            };
            if ui
                .selectable_label(self.gallery_favorites_only, fav_lbl)
                .on_hover_text("Filter to starred favorite clips (protected from storage auto-cap)")
                .clicked()
            {
                self.gallery_favorites_only = !self.gallery_favorites_only;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Refresh").clicked() {
                    self.refresh_clips();
                }
                if icon_chip_button(ui, Icon::Folder, "Open Folder", p.warning, p) {
                    let res = self.settings.ensure_output_dir();
                    self.open_folder_or_toast(res, p);
                }
            });
        });

        if self.discord_export_running {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new("Compressing clip for Discord (<10 MB) in background...")
                        .size(12.5)
                        .color(p.accent),
                );
            });
        }

        ui.add_space(14.0);

        let needle = self.gallery_search.trim().to_ascii_lowercase();
        let filtered: Vec<ClipItem> = self
            .clips
            .iter()
            .filter(|c| match self.gallery_filter {
                GalleryFilter::All => true,
                GalleryFilter::Video => c.kind == "video",
                GalleryFilter::Screenshot => c.kind == "screenshot",
            })
            .filter(|c| {
                self.gallery_game_filter
                    .as_deref()
                    .is_none_or(|gf| c.game_folder.as_deref() == Some(gf))
            })
            .filter(|c| !self.gallery_favorites_only || self.is_clip_favorite(&c.path))
            .filter(|c| {
                needle.is_empty()
                    || c.name.to_ascii_lowercase().contains(&needle)
                    || c.game_folder
                        .as_deref()
                        .is_some_and(|g| g.to_ascii_lowercase().contains(&needle))
            })
            .cloned()
            .collect();

        if filtered.is_empty() {
            card_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.add_space(20.0);
                    ui.label(RichText::new("No matching clips").strong().color(p.text));
                    ui.add_space(20.0);
                });
            });
            return;
        }

        for clip in &filtered {
            self.request_thumbnail(clip);
        }

        let mut delete_target: Option<String> = None;
        let mut commit_rename: Option<(String, String)> = None;
        let mut toggle_fav_target: Option<String> = None;
        let mut copy_target: Option<String> = None;
        let mut discord_target: Option<String> = None;

        for row in filtered.chunks(3) {
            ui.columns(3, |cols| {
                for (idx, clip) in row.iter().enumerate() {
                    card_frame(p).show(&mut cols[idx], |ui| {
                        ui.set_width(ui.available_width());
                        let thumb_h = 128.0;
                        if let Some(tex) = self.thumbs.get(&clip.path) {
                            let img = egui::Image::new(tex)
                                .fit_to_exact_size(Vec2::new(ui.available_width(), thumb_h))
                                .corner_radius(10.0)
                                .sense(egui::Sense::click());
                            let resp = ui.add(img);
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                ui.painter().rect_filled(
                                    resp.rect,
                                    CornerRadius::same(10),
                                    Color32::from_black_alpha(75),
                                );
                                ui.painter().rect_stroke(
                                    resp.rect,
                                    CornerRadius::same(10),
                                    Stroke::new(1.5, p.accent),
                                    egui::StrokeKind::Inside,
                                );
                                ui.painter().circle_filled(
                                    resp.rect.center(),
                                    20.0,
                                    with_alpha(p.primary, 225),
                                );
                                ui.painter().text(
                                    resp.rect.center() + Vec2::new(1.5, 0.0),
                                    egui::Align2::CENTER_CENTER,
                                    "▶",
                                    egui::FontId::proportional(15.0),
                                    Color32::WHITE,
                                );
                            }
                            if resp.clicked() {
                                sound::play_cue(
                                    sound::SoundCue::UiClick,
                                    self.settings.notification_sounds,
                                );
                                self.open_preview(clip.clone());
                            }
                        } else {
                            let btn = egui::Button::new(
                                RichText::new(if clip.kind == "video" { "VIDEO" } else { "IMAGE" })
                                    .size(13.0)
                                    .color(p.muted),
                            )
                            .min_size(Vec2::new(ui.available_width(), thumb_h))
                            .fill(p.raised)
                            .corner_radius(CornerRadius::same(10));
                            if ui.add(btn).clicked() {
                                self.open_preview(clip.clone());
                            }
                        }

                        ui.add_space(8.0);
                        let is_fav = self.is_clip_favorite(&clip.path);
                        if self.renaming_path.as_deref() == Some(clip.path.as_str()) {
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.rename_buf)
                                        .desired_width(140.0),
                                );
                                if ui.small_button("Save").clicked() {
                                    commit_rename = Some((clip.path.clone(), self.rename_buf.clone()));
                                }
                                if ui.small_button("✕").clicked() {
                                    self.renaming_path = None;
                                }
                            });
                        } else {
                            ui.horizontal(|ui| {
                                if ui
                                    .small_button(if is_fav {
                                        RichText::new("★").color(p.warning)
                                    } else {
                                        RichText::new("☆").color(p.muted)
                                    })
                                    .on_hover_text(if is_fav {
                                        "Starred Favorite (protected from storage auto-cap)"
                                    } else {
                                        "Star as Favorite to protect from storage auto-cap"
                                    })
                                    .clicked()
                                {
                                    toggle_fav_target = Some(clip.path.clone());
                                }
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&clip.name).strong().size(13.0).color(p.text),
                                    )
                                    .truncate(),
                                );
                            });
                        }

                        let meta = format!(
                            "{}{}{}{}{}",
                            clip.game_folder
                                .as_deref()
                                .map(|g| format!("{g} • "))
                                .unwrap_or_default(),
                            format_bytes(clip.size_bytes),
                            clip.duration_sec
                                .map(|d| format!(" • {}", format_duration(d)))
                                .unwrap_or_default(),
                            clip.width
                                .zip(clip.height)
                                .map(|(w, h)| format!(" • {w}×{h}"))
                                .unwrap_or_default(),
                            if clip.marker_count > 0 {
                                format!(" • ★{}", clip.marker_count)
                            } else {
                                String::new()
                            }
                        );
                        ui.label(RichText::new(meta).size(11.5).color(p.muted));
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            if ui.small_button("▶").on_hover_text("Play & Trim").clicked() {
                                self.open_preview(clip.clone());
                            }
                            if ui
                                .small_button("Copy")
                                .on_hover_text("Copy file to clipboard (Ctrl+V in Discord)")
                                .clicked()
                            {
                                copy_target = Some(clip.path.clone());
                            }
                            if clip.kind == "video"
                                && ui
                                    .add_enabled(
                                        !self.discord_export_running,
                                        egui::Button::new(
                                            RichText::new("<10MB").color(p.success),
                                        )
                                        .small(),
                                    )
                                    .on_hover_text("Compress under 10 MB for Discord & auto-copy")
                                    .clicked()
                            {
                                discord_target = Some(clip.path.clone());
                            }
                            if ui.small_button("Ext").on_hover_text("Open in Windows").clicked() {
                                open_with_explorer(&clip.path);
                            }
                            let confirming =
                                self.confirm_delete_path.as_deref() == Some(clip.path.as_str());
                            if confirming {
                                if ui
                                    .small_button(RichText::new("Confirm?").strong().color(p.recording))
                                    .clicked()
                                {
                                    delete_target = Some(clip.path.clone());
                                    self.confirm_delete_path = None;
                                }
                                if ui.small_button("Cancel").clicked() {
                                    self.confirm_delete_path = None;
                                }
                            } else {
                                if ui.small_button("Rename").clicked() {
                                    self.confirm_delete_path = None;
                                    self.renaming_path = Some(clip.path.clone());
                                    self.rename_buf = clip
                                        .name
                                        .rsplit_once('.')
                                        .map(|(s, _)| s.to_string())
                                        .unwrap_or_else(|| clip.name.clone());
                                }
                                if ui
                                    .small_button(RichText::new("Del").color(p.recording))
                                    .on_hover_text("Delete clip")
                                    .clicked()
                                {
                                    self.confirm_delete_path = Some(clip.path.clone());
                                }
                            }
                        });
                    });
                }
            });
            ui.add_space(10.0);
        }

        if let Some(fav_p) = toggle_fav_target {
            self.toggle_clip_favorite(&fav_p, p);
        }
        if let Some(cp) = copy_target {
            self.copy_clip_to_clipboard(&cp, p);
        }
        if let Some(dp) = discord_target {
            self.start_discord_export(dp, p);
        }
        if let Some((old_p, new_stem)) = commit_rename {
            match gallery::rename_clip(&PathBuf::from(&old_p), &new_stem) {
                Ok(new_path) => {
                    if let Some(pos) = self
                        .settings
                        .favorite_clips
                        .iter()
                        .position(|f| f.eq_ignore_ascii_case(&old_p))
                    {
                        self.settings.favorite_clips[pos] =
                            new_path.to_string_lossy().into_owned();
                        self.save_settings();
                    }
                    self.renaming_path = None;
                    self.refresh_clips();
                    self.push_toast("Clip renamed", new_stem, p.success);
                }
                Err(e) => self.push_toast("Rename failed", e.to_string(), p.recording),
            }
        }
        if let Some(del_p) = delete_target {
            if self
                .preview_clip
                .as_ref()
                .is_some_and(|c| c.path == del_p)
            {
                self.close_preview();
            }
            match gallery::delete_clip(&PathBuf::from(&del_p)) {
                Ok(()) => {
                    self.thumbs.remove(&del_p);
                    self.settings
                        .favorite_clips
                        .retain(|f| !f.eq_ignore_ascii_case(&del_p));
                    self.save_settings();
                    self.refresh_clips();
                    self.push_toast("Clip deleted", file_name_only(&del_p), p.accent);
                }
                Err(e) => self.push_toast("Delete failed", e.to_string(), p.recording),
            }
        }
    }

    fn render_overlay_tab(&mut self, ui: &mut egui::Ui, p: Palette) {
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.add_space(12.0);
                ui.label(
                    RichText::new("Floating Game Overlay")
                        .font(sora_font(22.0))
                        .color(p.text),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Always-on-top draggable status bar with compact mode and auto-hide on Record/Stop.",
                    )
                    .size(13.0)
                    .color(p.muted),
                );
                ui.add_space(16.0);

                let corners = ["top-right", "top-left", "bottom-right", "bottom-left"];
                let corner_labels = ["Top Right", "Top Left", "Bottom Right", "Bottom Left"];
                let c_sel = corners
                    .iter()
                    .position(|&c| c == self.settings.overlay_position)
                    .unwrap_or(0);
                ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() - 376.0).max(0.0) * 0.5);
                    if let Some(new_idx) = segmented_pill_bar(
                        ui,
                        "overlay_tab_corner",
                        &corner_labels,
                        c_sel,
                        p.accent,
                        p,
                    ) {
                        self.settings.overlay_position = corners[new_idx].into();
                        self.overlay_needs_reposition = true;
                        sound::play_cue(sound::SoundCue::UiClick, self.settings.notification_sounds);
                        self.save_settings();
                        self.push_toast("Overlay corner updated", corner_labels[new_idx], p.accent);
                    }
                });

                ui.add_space(16.0);
                let btn_lbl = if self.overlay_pinned {
                    "Close Floating Overlay"
                } else {
                    "Open Floating Overlay"
                };
                if primary_action_button(ui, btn_lbl, None, p).clicked() {
                    self.overlay_pinned = !self.overlay_pinned;
                    self.overlay_flash_until = None;
                    if self.overlay_pinned {
                        self.overlay_needs_reposition = true;
                    }
                }
                ui.add_space(12.0);
            });
        });
    }

    fn render_settings(&mut self, ui: &mut egui::Ui, p: Palette) {
        let s_tabs = [
            SettingsTab::Video,
            SettingsTab::Audio,
            SettingsTab::Hotkeys,
            SettingsTab::Storage,
            SettingsTab::Overlay,
        ];
        let s_sel = s_tabs
            .iter()
            .position(|&t| t == self.settings_tab)
            .unwrap_or(0);
        if let Some(new_idx) = segmented_pill_bar(
            ui,
            "settings_tabs_bar",
            &["Video", "Audio", "Hotkeys", "Storage", "Overlay"],
            s_sel,
            p.primary,
            p,
        ) {
            self.settings_tab = s_tabs[new_idx];
            sound::play_cue(sound::SoundCue::TabSwitch, self.settings.notification_sounds);
        }
        ui.add_space(14.0);

        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut changed = false;
            let mut video_changed = false;
            let mut hotkeys_changed = false;
            match self.settings_tab {
                SettingsTab::Video => {
                    ui.horizontal(|ui| {
                        ui.label("Resolution:");
                        for res in ["Native", "1080p", "720p"] {
                            if ui
                                .selectable_value(&mut self.settings.resolution, res.into(), res)
                                .clicked()
                            {
                                changed = true;
                                video_changed = true;
                            }
                        }
                    });
                    ui.label(
                        RichText::new(
                            "1080p / 720p uses zero-copy D3D11 GPU hardware scaling (host_bytes = 0).",
                        )
                        .size(11.5)
                        .color(p.muted),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.label("Frame Rate:");
                        for fps in [30u32, 60, 120] {
                            if ui
                                .selectable_value(&mut self.settings.fps, fps, format!("{fps} FPS"))
                                .clicked()
                            {
                                changed = true;
                                video_changed = true;
                            }
                        }
                    });
                    ui.add_space(10.0);
                    let br_resp = ui.add(
                        egui::Slider::new(&mut self.settings.bitrate_mbps, 4..=60)
                            .step_by(2.0)
                            .suffix(" Mbps")
                            .text("Video Bitrate"),
                    );
                    if br_resp.changed() {
                        changed = true;
                    }
                    if br_resp.drag_stopped() {
                        video_changed = true;
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.label("Video Codec:");
                        for (val, lbl) in [
                            ("h264", "H.264 (AVC — Universal)"),
                            ("hevc", "H.265 / HEVC (Higher Quality, Auto Fallback)"),
                        ] {
                            if ui
                                .selectable_value(&mut self.settings.video_codec, val.into(), lbl)
                                .clicked()
                            {
                                changed = true;
                                video_changed = true;
                            }
                        }
                    });
                    ui.add_space(6.0);
                    changed |= ui
                        .checkbox(
                            &mut self.settings.crash_safe_fmp4,
                            "Crash-Safe Recording (Fragmented MP4 — flushes playable 2s GOP chunks)",
                        )
                        .changed();
                    ui.add_space(10.0);
                    #[cfg(windows)]
                    let active_engine = {
                        let c = if self.settings.video_codec == "hevc" {
                            "HEVC / H.265"
                        } else {
                            "H.264"
                        };
                        if self.gpu.nvenc_available {
                            format!("{c} (NVIDIA NVENC Zero-Copy)")
                        } else {
                            format!("{c} (Hardware AMF/QSV GPU-NV12 / Software Auto)")
                        }
                    };
                    #[cfg(target_os = "macos")]
                    let active_engine = "H.264 (Apple VideoToolbox Hardware)".to_string();
                    #[cfg(all(not(windows), not(target_os = "macos")))]
                    let active_engine = "H.264 (Linux x264 / Hardware Auto)".to_string();
                    self.settings.codec = active_engine.clone();
                    ui.horizontal(|ui| {
                        ui.label("Active Video Encoder:");
                        ui.label(RichText::new(active_engine).strong().color(p.accent));
                    });
                    ui.add_space(14.0);
                    ui.separator();
                    ui.add_space(10.0);
                    ui.label(RichText::new("Privacy & Instant Replay Automation").strong().color(p.text));
                    ui.add_space(6.0);
                    if ui
                        .checkbox(
                            &mut self.settings.desktop_capture_enabled,
                            "Desktop Capture (uncheck for Game-Only Privacy Mode)",
                        )
                        .changed()
                    {
                        changed = true;
                        if !self.settings.desktop_capture_enabled && self.engine.is_replay_active() {
                            self.engine.stop_replay();
                            self.active_game_replay_hwnd = None;
                            self.push_toast(
                                "Game-Only Privacy Mode ON",
                                "Desktop won't be recorded; replay auto-arms when a game opens",
                                p.accent,
                            );
                        }
                    }
                    let privacy_note = if self.settings.desktop_capture_enabled {
                        "Full monitor & desktop recording allowed."
                    } else if let Some(ref g) = self.detected_game {
                        &format!("Game-Only active — detected: {} ({})", g.title, g.exe_name)
                    } else {
                        "Game-Only active — pauses replay on desktop and records only games."
                    };
                    ui.label(RichText::new(privacy_note).size(11.5).color(p.muted));
                    ui.add_space(8.0);
                    if ui
                        .checkbox(
                            &mut self.settings.auto_start_replay,
                            "Auto-start Instant Replay when Pulse Capture launches",
                        )
                        .changed()
                    {
                        changed = true;
                        if self.settings.auto_start_replay
                            && self.settings.desktop_capture_enabled
                            && !self.engine.is_replay_active()
                            && self.engine.start_replay(&self.settings).is_ok()
                        {
                            self.settings.replay_enabled = true;
                            self.push_toast(
                                "Instant Replay armed",
                                "Will auto-start every launch",
                                p.success,
                            );
                        }
                    }
                }
                SettingsTab::Audio => {
                    ui.horizontal(|ui| {
                        changed |= ui
                            .checkbox(
                                &mut self.settings.notification_sounds,
                                "Notification Sounds (chime on Replay Save, Record Start/Stop, Screenshot)",
                            )
                            .changed();
                        if ui.small_button("🔊 Test Chime").clicked() {
                            sound::play_cue(sound::SoundCue::ReplaySaved, true);
                        }
                    });
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        changed |= ui
                            .checkbox(
                                &mut self.settings.audio_loopback,
                                "System Audio (WASAPI Loopback — 48 kHz stereo AAC)",
                            )
                            .changed();
                        if ui.small_button("↻ Refresh Devices").clicked() {
                            self.output_audio_devices = enumerate_audio_devices(false);
                            self.mic_audio_devices = enumerate_audio_devices(true);
                        }
                    });
                    if self.settings.audio_loopback {
                        let sel_name = self
                            .settings
                            .output_audio_device_id
                            .as_deref()
                            .and_then(|id| {
                                self.output_audio_devices
                                    .iter()
                                    .find(|d| d.id == id)
                                    .map(|d| d.name.as_str())
                            })
                            .unwrap_or("Windows Default Output");
                        egui::ComboBox::from_id_salt("out_audio_dev")
                            .width(380.0)
                            .selected_text(sel_name)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        self.settings.output_audio_device_id.is_none(),
                                        "Windows Default Output",
                                    )
                                    .clicked()
                                {
                                    self.settings.output_audio_device_id = None;
                                    changed = true;
                                }
                                for dev in &self.output_audio_devices {
                                    let active = self.settings.output_audio_device_id.as_deref()
                                        == Some(dev.id.as_str());
                                    if ui.selectable_label(active, &dev.name).clicked() {
                                        self.settings.output_audio_device_id = Some(dev.id.clone());
                                        changed = true;
                                    }
                                }
                            });
                    }
                    ui.add_space(12.0);
                    changed |= ui
                        .checkbox(
                            &mut self.settings.audio_mic,
                            "Microphone Input (mix into recording)",
                        )
                        .changed();
                    if self.settings.audio_mic {
                        let sel_mic = self
                            .settings
                            .mic_audio_device_id
                            .as_deref()
                            .and_then(|id| {
                                self.mic_audio_devices
                                    .iter()
                                    .find(|d| d.id == id)
                                    .map(|d| d.name.as_str())
                            })
                            .unwrap_or("Windows Default Microphone");
                        egui::ComboBox::from_id_salt("mic_audio_dev")
                            .width(380.0)
                            .selected_text(sel_mic)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        self.settings.mic_audio_device_id.is_none(),
                                        "Windows Default Microphone",
                                    )
                                    .clicked()
                                {
                                    self.settings.mic_audio_device_id = None;
                                    changed = true;
                                }
                                for dev in &self.mic_audio_devices {
                                    let active = self.settings.mic_audio_device_id.as_deref()
                                        == Some(dev.id.as_str());
                                    if ui.selectable_label(active, &dev.name).clicked() {
                                        self.settings.mic_audio_device_id = Some(dev.id.clone());
                                        changed = true;
                                    }
                                }
                            });
                    }
                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(10.0);
                    ui.label(RichText::new("Audio Mixing & Multi-Track").strong().color(p.text));
                    ui.add_space(6.0);
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut self.settings.system_volume_pct, 0..=200)
                                .step_by(5.0)
                                .suffix("%")
                                .text("System / Game Volume"),
                        )
                        .changed();
                    ui.add_space(6.0);
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut self.settings.mic_volume_pct, 0..=200)
                                .step_by(5.0)
                                .suffix("%")
                                .text("Microphone Gain"),
                        )
                        .changed();
                    ui.add_space(8.0);
                    changed |= ui
                        .checkbox(
                            &mut self.settings.mic_noise_gate,
                            "Microphone Noise Gate (cuts background fan & keyboard hum when quiet)",
                        )
                        .changed();
                    ui.add_space(6.0);
                    changed |= ui
                        .checkbox(
                            &mut self.settings.separate_audio_tracks,
                            "Separate Audio Tracks (Track 1: System/Game, Track 2: Discord/Voice, Track 3: Mic)",
                        )
                        .changed();
                    ui.label(
                        RichText::new(
                            "Saves Game, Discord/Voice, and Mic as independent 48 kHz AAC tracks in the MP4 for DaVinci Resolve, Premiere, or CapCut.",
                        )
                        .size(11.5)
                        .color(p.muted),
                    );
                    ui.add_space(8.0);
                    changed |= ui
                        .checkbox(
                            &mut self.settings.discord_audio_track,
                            "Capture Discord / Voice Chat on Separate Track (Discord, Vesktop, TeamSpeak)",
                        )
                        .changed();
                    if self.settings.discord_audio_track {
                        ui.add_space(4.0);
                        changed |= ui
                            .add(
                                egui::Slider::new(&mut self.settings.discord_volume_pct, 0..=200)
                                    .step_by(5.0)
                                    .suffix("%")
                                    .text("Discord / Voice Volume"),
                            )
                            .changed();
                        ui.label(
                            RichText::new(
                                "Uses Windows Per-App WASAPI Process Loopback — mute teammates in your editor without losing game sound.",
                            )
                            .size(11.5)
                            .color(p.muted),
                        );
                    }
                    ui.add_space(8.0);
                    changed |= ui
                        .checkbox(
                            &mut self.settings.game_audio_only,
                            "Game-Only Audio Isolation (Per-App WASAPI — excludes Discord, Spotify & browsers)",
                        )
                        .changed();
                    ui.label(
                        RichText::new(
                            "Captures only the targeted game process's audio on Windows 10 2004+ / 11 (Window capture & Game-Only Privacy Mode; falls back to System Audio on desktop capture).",
                        )
                        .size(11.5)
                        .color(p.muted),
                    );
                }
                SettingsTab::Hotkeys => {
                    ui.label(
                        RichText::new("Active Win32 global hotkeys (click Apply after editing):")
                            .size(12.5)
                            .color(p.muted),
                    );
                    ui.add_space(8.0);
                    for (lbl, field) in [
                        ("Start / Stop Recording", &mut self.settings.hotkeys.toggle_record),
                        ("Save Instant Replay", &mut self.settings.hotkeys.save_replay),
                        ("Take Screenshot", &mut self.settings.hotkeys.screenshot),
                        ("Add Highlight Bookmark", &mut self.settings.hotkeys.bookmark),
                        ("Toggle Overlay", &mut self.settings.hotkeys.toggle_overlay),
                    ] {
                        ui.horizontal(|ui| {
                            ui.label(format!("{lbl:24}"));
                            ui.text_edit_singleline(field);
                        });
                    }
                    ui.add_space(8.0);
                    if ui.button("Apply Global Hotkeys").clicked() {
                        hotkeys_changed = true;
                        changed = true;
                    }
                }
                SettingsTab::Storage => {
                    ui.label("Recordings Output Folder:");
                    ui.horizontal(|ui| {
                        changed |= ui
                            .add(
                                egui::TextEdit::singleline(&mut self.settings.output_dir)
                                    .desired_width(420.0),
                            )
                            .changed();
                        if ui.button("Browse...").clicked()
                            && let Some(dir) =
                                settings::pick_folder_dialog("Select Recordings Output Folder")
                        {
                            self.settings.output_dir = dir;
                            changed = true;
                            self.refresh_clips();
                        }
                    });
                    ui.add_space(12.0);
                    ui.label("Instant Replay Output Folder:");
                    ui.horizontal(|ui| {
                        changed |= ui
                            .add(
                                egui::TextEdit::singleline(&mut self.settings.replay_output_dir)
                                    .desired_width(420.0),
                            )
                            .changed();
                        if ui.button("Browse...").clicked()
                            && let Some(dir) =
                                settings::pick_folder_dialog("Select Instant Replay Folder")
                        {
                            self.settings.replay_output_dir = dir;
                            changed = true;
                            self.refresh_clips();
                        }
                    });
                    ui.add_space(12.0);
                    let dur_slider = ui.add(
                        egui::Slider::new(&mut self.settings.replay_seconds, 30..=1200)
                            .step_by(30.0)
                            .suffix("s")
                            .text("Instant Replay Duration"),
                    );
                    if dur_slider.changed() {
                        changed = true;
                    }
                    if dur_slider.drag_stopped() {
                        self.restart_replay_if_active(p);
                    }
                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(10.0);
                    ui.label(RichText::new("Clip Organization & Storage Cap").strong().color(p.text));
                    ui.add_space(6.0);
                    changed |= ui
                        .checkbox(
                            &mut self.settings.per_game_subfolders,
                            "Organize clips in per-game subfolders (e.g. Valorant/Valorant_2026-04-19.mp4)",
                        )
                        .changed();
                    ui.add_space(6.0);
                    let cap_label = if self.settings.max_storage_gb == 0 {
                        "Max Storage Auto-Cap (0 = Unlimited)".to_string()
                    } else {
                        format!("Max Storage Auto-Cap ({} GB)", self.settings.max_storage_gb)
                    };
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut self.settings.max_storage_gb, 0..=500)
                                .step_by(10.0)
                                .suffix(" GB")
                                .text(cap_label),
                        )
                        .changed();
                    ui.label(
                        RichText::new(
                            "Automatically deletes the oldest unstarred clips when the folder exceeds your cap. ★ Favorites are never deleted.",
                        )
                        .size(11.5)
                        .color(p.muted),
                    );
                    ui.add_space(14.0);
                    ui.separator();
                    ui.add_space(10.0);
                    ui.label(RichText::new("Windows Startup").strong().color(p.text));
                    ui.add_space(6.0);
                    if ui
                        .checkbox(
                            &mut self.settings.start_with_windows,
                            "Start Pulse Capture automatically when Windows boots",
                        )
                        .changed()
                    {
                        match autostart::set_enabled(
                            self.settings.start_with_windows,
                            self.settings.start_minimized_to_tray,
                        ) {
                            Ok(()) => {
                                changed = true;
                                self.push_toast(
                                    if self.settings.start_with_windows {
                                        "Windows Startup enabled"
                                    } else {
                                        "Windows Startup disabled"
                                    },
                                    if self.settings.start_with_windows
                                        && self.settings.start_minimized_to_tray
                                    {
                                        "Will launch silently in the system tray"
                                    } else {
                                        "Registry startup entry updated"
                                    },
                                    p.success,
                                );
                            }
                            Err(e) => {
                                self.settings.start_with_windows = autostart::is_enabled();
                                self.push_toast("Startup toggle failed", e, p.recording);
                            }
                        }
                    }
                    if self.settings.start_with_windows
                        && ui
                            .checkbox(
                                &mut self.settings.start_minimized_to_tray,
                                "Start minimized in the system tray (--minimized)",
                            )
                            .changed()
                    {
                        let _ = autostart::set_enabled(true, self.settings.start_minimized_to_tray);
                        changed = true;
                    }
                    ui.add_space(14.0);
                    if ui.button("Run First-Run Setup Wizard").clicked() {
                        self.test_rec_result = None;
                        self.show_first_run = true;
                    }
                }
                SettingsTab::Overlay => {
                    ui.label("Overlay Screen Corner:");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        for (pos, lbl) in [
                            ("top-right", "Top Right"),
                            ("top-left", "Top Left"),
                            ("bottom-right", "Bottom Right"),
                            ("bottom-left", "Bottom Left"),
                        ] {
                            let active = self.settings.overlay_position == pos;
                            if ui
                                .selectable_label(active, RichText::new(lbl).strong())
                                .clicked()
                            {
                                self.settings.overlay_position = pos.into();
                                self.overlay_needs_reposition = true;
                                changed = true;
                            }
                        }
                    });
                    ui.add_space(14.0);
                    ui.separator();
                    ui.add_space(10.0);
                    changed |= ui
                        .checkbox(
                            &mut self.settings.overlay_show_fps,
                            "Show Live FPS Counter in Floating Overlay",
                        )
                        .changed();
                    if self.settings.overlay_show_fps {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label("FPS Counter Mode:");
                            for (mode, lbl) in [
                                ("capture", "Capture FPS (No Admin)"),
                                ("game_etw", "Game FPS (ETW — Zero DLL Injection)"),
                            ] {
                                if ui
                                    .selectable_value(
                                        &mut self.settings.overlay_fps_mode,
                                        mode.into(),
                                        lbl,
                                    )
                                    .clicked()
                                {
                                    self.sync_etw_monitor();
                                    changed = true;
                                }
                            }
                        });
                        let etw_note = match self.etw_fps.state() {
                            fps_etw::EtwFpsState::Active => (
                                "ETW DXGI present monitor active (zero DLL injection).",
                                p.success,
                            ),
                            fps_etw::EtwFpsState::NeedsPermission => (
                                "Game FPS (ETW) needs Administrator or 'Performance Log Users' permission — falling back to Capture FPS.",
                                p.warning,
                            ),
                            fps_etw::EtwFpsState::Unavailable(err) => {
                                ui.label(
                                    RichText::new(format!("ETW unavailable ({err}) — using Capture FPS."))
                                        .size(11.5)
                                        .color(p.warning),
                                );
                                ("", p.muted)
                            }
                            fps_etw::EtwFpsState::Inactive => (
                                "Shows live capture/encoder framerate without requiring admin privileges.",
                                p.muted,
                            ),
                        };
                        if !etw_note.0.is_empty() {
                            ui.label(RichText::new(etw_note.0).size(11.5).color(etw_note.1));
                        }
                    }
                }
            }
            if changed {
                self.save_settings();
            }
            if video_changed {
                self.restart_replay_if_active(p);
            }
            if hotkeys_changed {
                let hk = &self.settings.hotkeys;
                let invalid = [
                    ("Record", hk.toggle_record.as_str()),
                    ("Save Replay", hk.save_replay.as_str()),
                    ("Screenshot", hk.screenshot.as_str()),
                    ("Bookmark", hk.bookmark.as_str()),
                    ("Overlay", hk.toggle_overlay.as_str()),
                ]
                .into_iter()
                .find(|(_, v)| !is_valid_hotkey(v));
                if let Some((name, bad)) = invalid {
                    self.push_toast(
                        "Invalid hotkey",
                        format!("{name} hotkey '{bad}' is not recognized (e.g. Alt+F9)"),
                        p.recording,
                    );
                } else {
                    self.restart_hotkeys();
                    self.push_toast("Global hotkeys updated", "Active system-wide", p.success);
                }
            }

            ui.add_space(16.0);
            ui.separator();
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if studio_button(
                    ui,
                    "settings_save",
                    Icon::Folder,
                    "Save Settings",
                    p.success,
                    false,
                    136.0,
                    34.0,
                    p,
                    "Validate and persist all settings to disk",
                )
                .clicked()
                {
                    self.settings = self.settings.clone().sanitized();
                    match self.settings.save() {
                        Ok(()) => self.push_toast(
                            "Settings saved",
                            AppSettings::config_path().to_string_lossy().into_owned(),
                            p.success,
                        ),
                        Err(e) => self.push_toast("Save failed", e.to_string(), p.recording),
                    }
                }

                ui.add_space(8.0);
                if self.confirm_reset_settings {
                    if studio_button(
                        ui,
                        "settings_reset_confirm",
                        Icon::Refresh,
                        "Confirm Reset?",
                        p.recording,
                        true,
                        142.0,
                        34.0,
                        p,
                        "Restore all settings to factory defaults",
                    )
                    .clicked()
                    {
                        self.confirm_reset_settings = false;
                        self.settings = AppSettings {
                            first_run_complete: true,
                            ..Default::default()
                        };
                        self.save_settings();
                        self.restart_hotkeys();
                        self.restart_replay_if_active(p);
                        self.refresh_clips();
                        self.push_toast("Settings reset", "Restored default settings", p.accent);
                    }
                    if ui.small_button("Cancel").clicked() {
                        self.confirm_reset_settings = false;
                    }
                } else if studio_button(
                    ui,
                    "settings_reset",
                    Icon::Refresh,
                    "Reset to Defaults",
                    p.warning,
                    false,
                    150.0,
                    34.0,
                    p,
                    "Restore default Video, Audio, Hotkey, Storage, and Overlay settings",
                )
                .clicked()
                {
                    self.confirm_reset_settings = true;
                }
            });
        });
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

    // 100% Native Windows Media Foundation thumbnail decoder (zero external ffmpeg required).
    let (width, height, rgba) = extract_mp4_thumbnail_native(path, 480)?;
    Some(ThumbResult {
        width,
        height,
        rgba,
        clip_path: path.to_string(),
    })
}

fn icon_chip_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    icon_color: Color32,
    p: Palette,
) -> bool {
    let resp = Frame::new()
        .fill(p.raised)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                paint_icon(ui, icon, 14.0, icon_color);
                ui.add_space(4.0);
                ui.label(RichText::new(label).size(12.5).strong().color(p.text));
            });
        })
        .response
        .interact(egui::Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().rect_stroke(
            resp.rect,
            CornerRadius::same(10),
            Stroke::new(1.2, icon_color),
            egui::StrokeKind::Inside,
        );
    }
    resp.clicked()
}

fn telemetry_card(
    ui: &mut egui::Ui,
    p: Palette,
    label: &str,
    value: &str,
    sub: &str,
    sub_color: Color32,
) {
    let inner = card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(88.0);
        ui.label(RichText::new(label).size(11.5).strong().color(p.muted));
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(RichText::new(value).font(sora_font(19.5)).color(p.text)).truncate(),
        );
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(sub).size(11.5).color(sub_color)).truncate());
    });
    let r = inner.response.rect;
    // Crisp top accent hairline on each telemetry card
    ui.painter().line_segment(
        [
            Pos2::new(r.left() + 18.0, r.top() + 1.0),
            Pos2::new(r.right() - 18.0, r.top() + 1.0),
        ],
        Stroke::new(1.8, with_alpha(sub_color, if inner.response.hovered() { 220 } else { 110 })),
    );
    if inner.response.hovered() {
        ui.painter().rect_stroke(
            r,
            CornerRadius::same(15),
            Stroke::new(1.1, with_alpha(sub_color, 130)),
            egui::StrokeKind::Inside,
        );
    }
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

fn open_with_explorer(path: &str) {
    let _ = open_path_in_os(path);
}

fn file_name_only(path: &str) -> String {
    PathBuf::from(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path)
        .to_string()
}

fn format_duration(sec: f64) -> String {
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

fn format_bytes(bytes: u64) -> String {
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

fn load_window_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../../../assets/brand/icon.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RendererBackend {
    Dx12,
    Vulkan,
    OpenGl,
    Software,
}

impl RendererBackend {
    fn label(self) -> &'static str {
        match self {
            Self::Dx12 => "wgpu / DirectX 12",
            Self::Vulkan => "wgpu / Vulkan",
            Self::OpenGl => "glow / OpenGL",
            Self::Software => "wgpu / Software (WARP/CPU)",
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "dx12" | "d3d12" | "directx12" => Some(Self::Dx12),
            "vulkan" | "vk" => Some(Self::Vulkan),
            "opengl" | "gl" | "glow" => Some(Self::OpenGl),
            "software" | "sw" | "warp" | "cpu" => Some(Self::Software),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
struct CliOptions {
    forced_renderer: Option<RendererBackend>,
    disable_hw_encoders: bool,
    allow_multiple: bool,
    start_minimized: bool,
    show_version: bool,
    show_help: bool,
    parse_error: Option<String>,
}

fn parse_cli_args(args: &[String]) -> CliOptions {
    let mut opts = CliOptions::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--version" | "-V" => opts.show_version = true,
            "--help" | "-h" => opts.show_help = true,
            "--dx12" => opts.forced_renderer = Some(RendererBackend::Dx12),
            "--vulkan" => opts.forced_renderer = Some(RendererBackend::Vulkan),
            "--opengl" | "--glow" => opts.forced_renderer = Some(RendererBackend::OpenGl),
            "--software" | "--warp" => opts.forced_renderer = Some(RendererBackend::Software),
            "--no-hw-enc" | "--software-encoder" => opts.disable_hw_encoders = true,
            "--allow-multiple" => opts.allow_multiple = true,
            "--minimized" | "--tray" => opts.start_minimized = true,
            "--renderer" => {
                if let Some(val) = args.get(i + 1) {
                    if let Some(r) = RendererBackend::parse(val) {
                        opts.forced_renderer = Some(r);
                    } else {
                        opts.parse_error = Some(format!(
                            "Unknown renderer '{val}'. Valid options: dx12, vulkan, opengl, software."
                        ));
                    }
                    i += 1;
                } else {
                    opts.parse_error = Some(
                        "--renderer requires a value: dx12, vulkan, opengl, or software.".into(),
                    );
                }
            }
            other if other.starts_with("--renderer=") => {
                let val = &other["--renderer=".len()..];
                if let Some(r) = RendererBackend::parse(val) {
                    opts.forced_renderer = Some(r);
                } else {
                    opts.parse_error = Some(format!(
                        "Unknown renderer '{val}'. Valid options: dx12, vulkan, opengl, software."
                    ));
                }
            }
            _ => {}
        }
        i += 1;
    }
    opts
}

fn build_viewport(start_minimized: bool) -> egui::ViewportBuilder {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Pulse Capture")
        .with_inner_size([1200.0, 780.0])
        .with_min_inner_size([920.0, 600.0])
        .with_visible(!start_minimized);

    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }
    viewport
}

fn build_wgpu_options(
    backends: eframe::egui_wgpu::wgpu::Backends,
    require_software_cpu: bool,
    backend_name: &'static str,
) -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew, wgpu};
    use std::sync::Arc;

    let mut setup = WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = backends;

    // Conservative device limits so older GPUs and Microsoft WARP software renderer never fail
    // device creation due to an oversized max_texture_dimension_2d requirement.
    setup.device_descriptor = Arc::new(|adapter| {
        let info = adapter.get_info();
        let adapter_limits = adapter.limits();
        let base_limits = if info.backend == wgpu::Backend::Gl
            || info.device_type == wgpu::DeviceType::Cpu
        {
            wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter_limits.clone())
        } else {
            wgpu::Limits::downlevel_defaults().using_resolution(adapter_limits.clone())
        };
        wgpu::DeviceDescriptor {
            label: Some("pulse-capture egui wgpu device"),
            required_limits: wgpu::Limits {
                max_texture_dimension_2d: adapter_limits.max_texture_dimension_2d.min(8192),
                ..base_limits
            },
            ..Default::default()
        }
    });

    setup.native_adapter_selector = Some(Arc::new(move |adapters, surface| {
        let mut compatible: Vec<&wgpu::Adapter> = adapters
            .iter()
            .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
            .collect();

        if require_software_cpu {
            if let Some(cpu) = compatible
                .iter()
                .find(|a| a.get_info().device_type == wgpu::DeviceType::Cpu)
            {
                return Ok((*cpu).clone());
            }
            return Err(format!(
                "No software/CPU {backend_name} adapter found among {} enumerated adapter(s)",
                adapters.len()
            ));
        }

        // Prefer Discrete > Integrated > Virtual > Other (never silently pick CPU WARP on
        // the DX12/Vulkan hardware pass so Vulkan and OpenGL get tried before Software).
        compatible.retain(|a| a.get_info().device_type != wgpu::DeviceType::Cpu);
        compatible.sort_by_key(|a| match a.get_info().device_type {
            wgpu::DeviceType::DiscreteGpu => 0,
            wgpu::DeviceType::IntegratedGpu => 1,
            wgpu::DeviceType::VirtualGpu => 2,
            wgpu::DeviceType::Other => 3,
            wgpu::DeviceType::Cpu => 4,
        });

        compatible
            .first()
            .map(|a| (*a).clone())
            .ok_or_else(|| {
                format!(
                    "No compatible hardware {backend_name} adapter found ({} total enumerated)",
                    adapters.len()
                )
            })
    }));

    WgpuConfiguration {
        wgpu_setup: WgpuSetup::CreateNew(setup),
        ..Default::default()
    }
}

fn launch_with_backend(backend: RendererBackend, start_minimized: bool) -> Result<(), String> {
    use eframe::egui_wgpu::wgpu;

    let label = backend.label();
    let options = match backend {
        RendererBackend::Dx12 => eframe::NativeOptions {
            viewport: build_viewport(start_minimized),
            renderer: eframe::Renderer::Wgpu,
            wgpu_options: build_wgpu_options(wgpu::Backends::DX12, false, "DirectX 12"),
            ..Default::default()
        },
        RendererBackend::Vulkan => eframe::NativeOptions {
            viewport: build_viewport(start_minimized),
            renderer: eframe::Renderer::Wgpu,
            wgpu_options: build_wgpu_options(wgpu::Backends::VULKAN, false, "Vulkan"),
            ..Default::default()
        },
        RendererBackend::OpenGl => eframe::NativeOptions {
            viewport: build_viewport(start_minimized),
            renderer: eframe::Renderer::Glow,
            ..Default::default()
        },
        RendererBackend::Software => eframe::NativeOptions {
            viewport: build_viewport(start_minimized),
            renderer: eframe::Renderer::Wgpu,
            wgpu_options: build_wgpu_options(
                wgpu::Backends::DX12 | wgpu::Backends::VULKAN,
                true,
                "Software",
            ),
            ..Default::default()
        },
    };

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        eframe::run_native(
            "Pulse Capture",
            options,
            Box::new(move |cc| Ok(Box::new(PulseNativeApp::new(cc, label, start_minimized)))),
        )
    }));

    match result {
        Ok(Ok(())) => Ok(()),
        Ok(Err(err)) => Err(err.to_string()),
        Err(payload) => {
            if let Some(msg) = startup::take_last_probe_panic() {
                Err(msg)
            } else if let Some(s) = payload.downcast_ref::<&str>() {
                Err(format!("Panic: {s}"))
            } else if let Some(s) = payload.downcast_ref::<String>() {
                Err(format!("Panic: {s}"))
            } else {
                Err("Unexpected panic during graphics initialization".into())
            }
        }
    }
}

fn main() -> eframe::Result<()> {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let cli = parse_cli_args(&raw_args);

    if cli.show_version {
        println!("Pulse Capture {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if cli.show_help {
        println!(
            "Pulse Capture {} — Pure Rust Cross-Platform Game & Screen Recorder",
            env!("CARGO_PKG_VERSION")
        );
        println!(
            "Usage: PulseCapture [--renderer dx12|vulkan|opengl|software] [--dx12|--vulkan|--opengl|--software] [--no-hw-enc] [--minimized] [--allow-multiple] [--help] [--version]"
        );
        return Ok(());
    }

    startup::init_startup_logging(&raw_args);
    startup::install_panic_hook();

    if let Some(err) = cli.parse_error {
        startup::log_step(&format!("CLI parse error: {err}"));
        startup::show_fatal_error_dialog(
            "Pulse Capture — Invalid Launch Option",
            &format!(
                "{err}\n\nSupported flags:\n  --renderer dx12|vulkan|opengl|software\n  --dx12 | --vulkan | --opengl | --software\n  --no-hw-enc\n  --allow-multiple\n\nLogs:\n{}",
                startup::log_paths_summary()
            ),
        );
        return Err(eframe::Error::AppCreation(Box::from(err)));
    }

    #[cfg(windows)]
    if cli.disable_hw_encoders {
        pulse_capture_core::encoder::set_disable_hw_encoders(true);
        startup::log_step("Hardware video encoders disabled (--no-hw-enc); Software H.264 forced");
    }

    let _single_instance_guard = match startup::SingleInstanceGuard::acquire(cli.allow_multiple) {
        startup::SingleInstanceOutcome::Acquired(guard) => guard,
        startup::SingleInstanceOutcome::FocusedExisting => {
            return Ok(());
        }
        startup::SingleInstanceOutcome::StuckLock(detail) => {
            let msg = format!(
                "Pulse Capture could not start because another instance appears to be holding the startup lock, but no window could be found.\n\n\
                 Details: {detail}\n\n\
                 To fix this:\n\
                 1. Check Task Manager for a stuck 'pulse-capture-native.exe' process and end it, OR\n\
                 2. Launch with --allow-multiple to bypass the single-instance lock.\n\n\
                 Startup logs saved to:\n{}",
                startup::log_paths_summary()
            );
            startup::show_warning_dialog("Pulse Capture — Instance Already Running", &msg);
            return Ok(());
        }
    };

    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .try_init();

    let candidates: Vec<RendererBackend> = if let Some(forced) = cli.forced_renderer {
        startup::log_step(&format!("Renderer forced via CLI: {}", forced.label()));
        vec![forced]
    } else {
        #[cfg(windows)]
        {
            vec![
                RendererBackend::Dx12,
                RendererBackend::Vulkan,
                RendererBackend::OpenGl,
                RendererBackend::Software,
            ]
        }
        #[cfg(not(windows))]
        {
            vec![
                RendererBackend::OpenGl,
                RendererBackend::Vulkan,
                RendererBackend::Software,
            ]
        }
    };

    let mut failures: Vec<String> = Vec::new();
    let total = candidates.len();

    for (idx, backend) in candidates.iter().copied().enumerate() {
        let has_more_fallbacks = idx + 1 < total;
        startup::log_step(&format!(
            "Attempting renderer {}/{}: {}",
            idx + 1,
            total,
            backend.label()
        ));
        startup::set_renderer_probe_mode(has_more_fallbacks);

        match launch_with_backend(backend, cli.start_minimized) {
            Ok(()) => {
                startup::set_renderer_probe_mode(false);
                startup::log_step(&format!(
                    "Pulse Capture exited cleanly (renderer: {})",
                    backend.label()
                ));
                return Ok(());
            }
            Err(err) => {
                startup::set_renderer_probe_mode(false);
                let line = format!("{}: {err}", backend.label());
                startup::log_step(&format!("Renderer failed -> {line}"));
                tracing::warn!(renderer = backend.label(), error = %err, "Renderer initialization failed");
                failures.push(line);
            }
        }
    }

    let details = failures.join("\n");
    startup::write_crash_record("Graphics Initialization Failed", &details);
    let msg = format!(
        "Pulse Capture could not open a graphics window with any available renderer.\n\n\
         Attempts:\n{details}\n\n\
         Troubleshooting:\n\
         - Try launching with --renderer software\n\
         - Update your GPU driver (or install Windows Media Feature Pack on Windows N)\n\n\
         Startup logs saved to:\n{}",
        startup::log_paths_summary()
    );
    startup::show_fatal_error_dialog("Pulse Capture — Startup Error", &msg);
    Err(eframe::Error::AppCreation(Box::from(details)))
}

#[cfg(test)]
mod startup_tests {
    use super::*;

    #[test]
    fn cli_parses_all_renderer_flags_and_shorthands() {
        let cases = [
            (vec!["--renderer", "dx12"], Some(RendererBackend::Dx12)),
            (vec!["--renderer=vulkan"], Some(RendererBackend::Vulkan)),
            (vec!["--renderer", "opengl"], Some(RendererBackend::OpenGl)),
            (vec!["--renderer=glow"], Some(RendererBackend::OpenGl)),
            (vec!["--renderer", "software"], Some(RendererBackend::Software)),
            (vec!["--dx12"], Some(RendererBackend::Dx12)),
            (vec!["--vulkan"], Some(RendererBackend::Vulkan)),
            (vec!["--opengl"], Some(RendererBackend::OpenGl)),
            (vec!["--software"], Some(RendererBackend::Software)),
        ];
        for (raw, expected) in cases {
            let args: Vec<String> = raw.into_iter().map(String::from).collect();
            let parsed = parse_cli_args(&args);
            assert!(parsed.parse_error.is_none());
            assert_eq!(parsed.forced_renderer, expected);
        }
    }

    #[test]
    fn cli_rejects_invalid_renderer_and_parses_safety_flags() {
        let bad = parse_cli_args(&["--renderer".into(), "bogus".into()]);
        assert!(bad.parse_error.is_some());

        let flags = parse_cli_args(&[
            "--no-hw-enc".into(),
            "--allow-multiple".into(),
            "--minimized".into(),
        ]);
        assert!(flags.disable_hw_encoders);
        assert!(flags.allow_multiple);
        assert!(flags.start_minimized);
        assert!(flags.parse_error.is_none());
    }
}
