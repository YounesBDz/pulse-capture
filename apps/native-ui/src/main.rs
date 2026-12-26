#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod hotkeys;
mod icons;
mod player;
mod theme;
mod tray;

use std::collections::{HashMap, HashSet};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use eframe::egui;
use egui::{
    Color32, ColorImage, CornerRadius, Frame, Margin, Pos2, RichText, Stroke, TextureHandle,
    TextureOptions, Vec2, ViewportBuilder, ViewportCommand, ViewportId,
};
use hotkeys::{GlobalHotkeyManager, HotkeyAction};
use icons::{Icon, paint_icon};
use player::InAppVideoPlayer;
use pulse_capture_core::capture::{self, CaptureSources};
use pulse_capture_core::engine::RecordingEngine;
use pulse_capture_core::gallery::{self, ClipItem};
use pulse_capture_core::settings::{self, AppSettings};
use pulse_capture_core::telemetry::{GpuStatus, SystemTelemetry, TelemetryCollector};

use theme::{
    DARK, Palette, apply_visuals, card_frame, load_logo_texture, primary_action_button, setup_fonts,
    sora_font,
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
    expires: Instant,
}

struct ThumbResult {
    clip_path: String,
    width: usize,
    height: usize,
    rgba: Vec<u8>,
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
    gallery_search: String,
    preview_clip: Option<ClipItem>,
    video_player: Option<InAppVideoPlayer>,
    renaming_path: Option<String>,
    rename_buf: String,
    last_poll: Instant,
    toast: Option<Toast>,

    // Brand logo & clip thumbnails
    logo_tex: Option<TextureHandle>,
    thumbs: HashMap<String, TextureHandle>,
    thumb_requested: HashSet<String>,
    thumb_tx: Sender<ThumbResult>,
    thumb_rx: Receiver<ThumbResult>,

    // Native Floating Overlay state (multi-viewport, zero extra processes)
    overlay_pinned: bool,
    overlay_flash_until: Option<Instant>,
    overlay_compact: bool,
    overlay_needs_reposition: bool,

    // Real Win32 Global Hotkeys
    egui_ctx: egui::Context,
    hotkey_tx: Sender<HotkeyAction>,
    hotkey_rx: Receiver<HotkeyAction>,
    hotkey_mgr: Option<GlobalHotkeyManager>,

    // Native Windows System Tray & Close-to-Tray
    _tray: Option<SystemTrayHandle>,
    tray_rx: Receiver<TrayAction>,
    allow_exit: bool,

    // First-Run Setup Wizard Modal
    show_first_run: bool,
    test_rec_running: bool,
    test_rec_result: Option<Result<String, String>>,
    test_rec_tx: Sender<Result<String, String>>,
    test_rec_rx: Receiver<Result<String, String>>,
}

impl PulseNativeApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_fonts(&cc.egui_ctx);
        let logo_tex = load_logo_texture(&cc.egui_ctx);

        let settings = AppSettings::load();
        let engine = RecordingEngine::new();
        if settings.replay_enabled {
            let _ = engine.start_replay(&settings);
        }
        let mut telemetry_collector = TelemetryCollector::new();
        let gpu = telemetry_collector.gpu_status();
        let telemetry = telemetry_collector.sample(
            &settings.output_dir,
            0.0,
            false,
            false,
            engine.is_replay_active(),
            engine.replay_buffered_sec(),
            0.0,
            0,
        );
        let sources = capture::enumerate_sources().unwrap_or(CaptureSources {
            monitors: Vec::new(),
            windows: Vec::new(),
        });
        let clips = scan_clips(&settings);

        let egui_ctx = cc.egui_ctx.clone();
        let (hotkey_tx, hotkey_rx) = crossbeam_channel::unbounded();
        let hotkey_mgr = Some(GlobalHotkeyManager::start(
            settings.hotkeys.clone(),
            hotkey_tx.clone(),
            egui_ctx.clone(),
        ));

        let (tray_tx, tray_rx) = crossbeam_channel::unbounded();
        let tray = SystemTrayHandle::create(egui_ctx.clone(), tray_tx);

        let (thumb_tx, thumb_rx) = crossbeam_channel::unbounded();
        let (test_rec_tx, test_rec_rx) = crossbeam_channel::unbounded();
        let show_first_run = !settings.first_run_complete;

        Self {
            engine,
            settings,
            telemetry_collector,
            gpu,
            telemetry,
            sources,
            clips,
            nav: NavTab::Home,
            settings_tab: SettingsTab::Video,
            gallery_filter: GalleryFilter::All,
            gallery_search: String::new(),
            preview_clip: None,
            video_player: None,
            renaming_path: None,
            rename_buf: String::new(),
            last_poll: Instant::now(),
            toast: None,
            logo_tex,
            thumbs: HashMap::new(),
            thumb_requested: HashSet::new(),
            thumb_tx,
            thumb_rx,
            overlay_pinned: false,
            overlay_flash_until: None,
            overlay_compact: false,
            overlay_needs_reposition: true,
            egui_ctx,
            hotkey_tx,
            hotkey_rx,
            hotkey_mgr,
            _tray: tray,
            tray_rx,
            allow_exit: false,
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

    fn process_tray_events(&mut self, ctx: &egui::Context, p: Palette) {
        let actions: Vec<TrayAction> = self.tray_rx.try_iter().collect();
        for act in actions {
            match act {
                TrayAction::Open => {
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                TrayAction::ToggleRecord => self.toggle_record(p),
                TrayAction::TogglePause => {
                    if self.engine.is_recording() {
                        let _ = self.engine.toggle_pause();
                        self.flash_overlay(2500);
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
                            if ui.button("Browse...").clicked() {
                                if let Some(dir) =
                                    settings::pick_folder_dialog("Select Recordings Output Folder")
                                {
                                    self.settings.output_dir = dir;
                                    self.save_settings();
                                    self.refresh_clips();
                                }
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
        self.video_player = if clip.kind == "video" {
            Some(InAppVideoPlayer::open(
                clip.path.clone(),
                clip.duration_sec.unwrap_or(10.0),
            ))
        } else {
            None
        };
        self.request_thumbnail(&clip);
        self.preview_clip = Some(clip);
    }

    fn close_preview(&mut self) {
        self.preview_clip = None;
        self.video_player = None;
    }

    fn push_toast(&mut self, title: impl Into<String>, detail: impl Into<String>, color: Color32) {
        self.toast = Some(Toast {
            title: title.into(),
            detail: detail.into(),
            color,
            expires: Instant::now() + Duration::from_secs(4),
        });
    }

    fn save_settings(&mut self) {
        let _ = self.settings.save();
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

    fn toggle_record(&mut self, p: Palette) {
        if self.engine.is_recording() {
            match self.engine.stop_recording() {
                Ok(info) => {
                    self.refresh_clips();
                    self.flash_overlay(3000);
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
            match self.engine.start_recording(&self.settings) {
                Ok(_) => {
                    self.flash_overlay(4000);
                    self.push_toast("Recording started", "Hardware capture active", p.accent);
                }
                Err(e) => self.push_toast("Start failed", e.to_string(), p.recording),
            }
        }
    }

    fn save_replay_now(&mut self, p: Palette) {
        if !self.engine.is_replay_active() {
            match self.engine.start_replay(&self.settings) {
                Ok(()) => {
                    self.settings.replay_enabled = true;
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
                self.flash_overlay(3000);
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
        match self.engine.take_screenshot(&self.settings) {
            Ok(path) => {
                self.refresh_clips();
                self.flash_overlay(2000);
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
        let elapsed = self.telemetry.elapsed_sec;
        let live_fps = self.telemetry.live_fps;
        let compact = self.overlay_compact;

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

                        ui.label(RichText::new("●").size(14.0).color(dot_col));
                        let status_resp = ui.add(
                            egui::Label::new(
                                RichText::new(if is_rec {
                                    format_duration(elapsed)
                                } else {
                                    "READY".into()
                                })
                                .font(sora_font(13.5))
                                .color(DARK.text),
                            )
                            .sense(egui::Sense::drag()),
                        );
                        if status_resp.drag_started() {
                            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
                        }

                        if !compact {
                            let sub = if is_paused {
                                "PAUSED".into()
                            } else if is_rec {
                                format!("{:.0} FPS", live_fps)
                            } else {
                                "NVENC".into()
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
            let _ = self.engine.toggle_pause();
        }
    }
}

impl eframe::App for PulseNativeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dark = self.settings.theme != "light";
        let p = apply_visuals(&ctx, dark);

        // Close-to-tray: intercept window close button (X) unless Exit was selected from System Tray
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_exit {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }

        // Drain 3s First-Run test recording completion
        while let Ok(res) = self.test_rec_rx.try_recv() {
            self.test_rec_running = false;
            self.test_rec_result = Some(res);
            self.refresh_clips();
        }

        self.process_tray_events(&ctx, p);
        self.process_global_hotkeys(p);
        self.poll_telemetry();
        self.drain_thumbnails(&ctx);
        // Repaint at 30 Hz while in-app video player is playing, else 5 Hz for live telemetry.
        let repaint_ms = if self.video_player.as_ref().is_some_and(|vp| vp.playing) {
            33
        } else {
            200
        };
        ctx.request_repaint_after(Duration::from_millis(repaint_ms));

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

                for (tab, icon, label) in [
                    (NavTab::Home, Icon::Home, "Home"),
                    (NavTab::Gallery, Icon::Gallery, "Gallery"),
                    (NavTab::Settings, Icon::Settings, "Settings"),
                    (NavTab::Overlay, Icon::Overlay, "Overlay"),
                ] {
                    let active = self.nav == tab;
                    let text = if tab == NavTab::Gallery && !self.clips.is_empty() {
                        format!("{label} ({})", self.clips.len())
                    } else {
                        label.to_string()
                    };
                    let row_frame = Frame::new()
                        .fill(if active { p.raised } else { Color32::TRANSPARENT })
                        .stroke(if active {
                            Stroke::new(1.0, p.border)
                        } else {
                            Stroke::NONE
                        })
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(12, 9));
                    let resp = row_frame
                        .show(ui, |ui| {
                            ui.set_width(168.0);
                            ui.horizontal(|ui| {
                                paint_icon(
                                    ui,
                                    icon,
                                    16.0,
                                    if active { p.accent } else { p.muted },
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(text)
                                        .size(13.5)
                                        .strong()
                                        .color(if active { p.text } else { p.muted }),
                                );
                            });
                        })
                        .response
                        .interact(egui::Sense::click());
                    if resp.clicked() {
                        self.nav = tab;
                        if tab == NavTab::Gallery {
                            self.refresh_clips();
                        }
                    }
                    ui.add_space(4.0);
                }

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
                let heading = match self.nav {
                    NavTab::Home => "Home",
                    NavTab::Gallery => "Gallery",
                    NavTab::Settings => "Settings",
                    NavTab::Overlay => "Overlay",
                };
                let is_rec = self.telemetry.recording;
                let is_paused = self.telemetry.paused;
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
                                format!("● REC {}", format_duration(elapsed))
                            };
                            let col = if is_paused { p.warning } else { p.recording };
                            ui.label(RichText::new(badge).font(sora_font(13.0)).color(col));
                        }
                    },
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if icon_chip_button(ui, Icon::Camera, "Screenshot", p.accent, p) {
                            self.take_screenshot_now(p);
                        }
                        if icon_chip_button(
                            ui,
                            Icon::Overlay,
                            if self.overlay_pinned {
                                "Overlay: ON"
                            } else {
                                "Overlay"
                            },
                            p.primary,
                            p,
                        ) {
                            self.overlay_pinned = !self.overlay_pinned;
                            self.overlay_flash_until = None;
                            if self.overlay_pinned {
                                self.overlay_needs_reposition = true;
                            }
                        }
                        if icon_chip_button(
                            ui,
                            if dark { Icon::Sun } else { Icon::Moon },
                            if dark { "Light" } else { "Dark" },
                            p.warning,
                            p,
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

        // Main Scrollable Canvas
        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg).inner_margin(Margin::same(22)))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| match self.nav {
                    NavTab::Home => self.render_home(ui, p),
                    NavTab::Gallery => self.render_gallery(ui, p),
                    NavTab::Settings => self.render_settings(ui, p),
                    NavTab::Overlay => self.render_overlay_tab(ui, p),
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

                            // Video / Image Viewport (exact fitted box)
                            let media_h = (modal_h - 140.0).max(200.0);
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

                            // Video Player Controls Bar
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
                                    ui.add_space(6.0);
                                    if icon_chip_button(ui, Icon::Replay, "Restart", p.muted, p) {
                                        vp.seek(0.0);
                                        vp.playing = true;
                                    }
                                    ui.add_space(10.0);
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
                            } else {
                                let meta = format!(
                                    "{}{}",
                                    format_bytes(clip.size_bytes),
                                    clip.width
                                        .zip(clip.height)
                                        .map(|(w, h)| format!(" • {w}×{h}"))
                                        .unwrap_or_default()
                                );
                                ui.label(RichText::new(meta).size(12.0).color(p.muted));
                            }
                        });
                });

            if close_modal {
                self.close_preview();
            }
        }

        // Toast Notification
        if let Some(ref toast) = self.toast {
            if Instant::now() < toast.expires {
                egui::Area::new(egui::Id::unique("pulse_toast"))
                    .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-20.0, -20.0))
                    .show(&ctx, |ui| {
                        Frame::new()
                            .fill(p.surface)
                            .stroke(Stroke::new(1.5, toast.color))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(16, 12))
                            .show(ui, |ui| {
                                ui.label(RichText::new(&toast.title).strong().color(p.text));
                                if !toast.detail.is_empty() {
                                    ui.label(
                                        RichText::new(&toast.detail).size(12.0).color(p.muted),
                                    );
                                }
                            });
                    });
            } else {
                self.toast = None;
            }
        }
    }
}

impl PulseNativeApp {
    fn render_home(&mut self, ui: &mut egui::Ui, p: Palette) {
        // 1. Hero Recording Banner (clean stacked layout: zero overlap at any window width)
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} • {} FPS • {} Mbps",
                            self.settings.codec, self.settings.fps, self.settings.bitrate_mbps
                        ))
                        .size(12.0)
                        .strong()
                        .color(p.accent),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(if self.telemetry.recording {
                            if self.telemetry.paused {
                                "Recording Paused"
                            } else {
                                "Recording Active"
                            }
                        } else {
                            "Ready to Capture"
                        })
                        .font(sora_font(22.0))
                        .color(p.text),
                    );
                    ui.label(
                        RichText::new(
                            "High-FPS hardware recording, instant replay, and studio-grade audio sync.",
                        )
                        .size(12.5)
                        .color(p.muted),
                    );
                });
            });

            ui.add_space(14.0);

            // Action Buttons Row (left-aligned, wraps cleanly without ever overlapping text)
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;

                let rec_label = if self.telemetry.recording {
                    format!("■  Stop ({})", format_duration(self.telemetry.elapsed_sec))
                } else {
                    "●  Start Recording".into()
                };
                let rec_bg = if self.telemetry.recording {
                    Some(p.recording)
                } else {
                    None
                };
                if primary_action_button(ui, &rec_label, rec_bg, p).clicked() {
                    self.toggle_record(p);
                }

                if self.telemetry.recording {
                    let p_lbl = if self.telemetry.paused {
                        "▶ Resume"
                    } else {
                        "⏸ Pause"
                    };
                    let p_btn = egui::Button::new(RichText::new(p_lbl).strong().color(p.warning))
                        .min_size(Vec2::new(104.0, 42.0))
                        .fill(p.raised)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(12));
                    if ui.add(p_btn).clicked() {
                        if let Ok(paused) = self.engine.toggle_pause() {
                            self.flash_overlay(3000);
                            self.push_toast(
                                if paused { "Paused" } else { "Resumed" },
                                "",
                                p.warning,
                            );
                        }
                    }
                }

                let replay_lbl = if self.telemetry.replay_active {
                    format!(
                        "⟳ Replay {}s/{}s",
                        self.telemetry.replay_buffered_sec as u32, self.settings.replay_seconds
                    )
                } else {
                    "⟳ Instant Replay: Off".into()
                };
                let r_btn = egui::Button::new(RichText::new(replay_lbl).strong().color(
                    if self.telemetry.replay_active {
                        p.accent
                    } else {
                        p.muted
                    },
                ))
                .min_size(Vec2::new(164.0, 42.0))
                .fill(p.raised)
                .stroke(Stroke::new(
                    1.0,
                    if self.telemetry.replay_active {
                        p.accent
                    } else {
                        p.border
                    },
                ))
                .corner_radius(CornerRadius::same(12));
                if ui.add(r_btn).clicked() {
                    if self.telemetry.replay_active {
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
                            Err(e) => {
                                self.push_toast("Replay start failed", e.to_string(), p.recording)
                            }
                        }
                    }
                }

                if self.telemetry.replay_active {
                    let save_btn = egui::Button::new(
                        RichText::new("Save Replay (Alt+F10)").strong().color(p.success),
                    )
                    .min_size(Vec2::new(162.0, 42.0))
                    .fill(p.raised)
                    .stroke(Stroke::new(1.2, p.success))
                    .corner_radius(CornerRadius::same(12));
                    if ui.add(save_btn).clicked() {
                        self.save_replay_now(p);
                    }
                }
            });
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
                ui.horizontal(|ui| {
                    for (mode, lbl) in [
                        ("fullscreen", "Full Screen"),
                        ("display", "Display"),
                        ("window", "Window"),
                    ] {
                        let active = self.settings.capture_mode == mode;
                        if ui
                            .selectable_label(active, RichText::new(lbl).strong())
                            .clicked()
                        {
                            self.settings.capture_mode = mode.into();
                            if mode == "window" {
                                self.refresh_sources();
                            }
                            self.save_settings();
                        }
                    }
                });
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
                        if ui.button("📂 Open Folder").clicked() {
                            if let Ok(dir) = self.settings.ensure_replay_dir() {
                                let _ = Command::new("explorer").arg(dir).spawn();
                            }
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
                    if ui.button("Browse...").clicked() {
                        if let Some(dir) =
                            settings::pick_folder_dialog("Select Instant Replay Folder")
                        {
                            self.settings.replay_output_dir = dir;
                            self.save_settings();
                        }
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
                if ui.button("📂 Open Folder").clicked() {
                    if let Ok(dir) = self.settings.ensure_output_dir() {
                        let _ = Command::new("explorer").arg(dir).spawn();
                    }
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
                                if ui.add(img).clicked() {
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
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.gallery_search)
                    .hint_text("Search recordings and screenshots...")
                    .desired_width(280.0),
            );
            ui.add_space(8.0);
            for (f, lbl) in [
                (GalleryFilter::All, "All"),
                (GalleryFilter::Video, "Videos"),
                (GalleryFilter::Screenshot, "Screenshots"),
            ] {
                ui.selectable_value(&mut self.gallery_filter, f, lbl);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("↻ Refresh").clicked() {
                    self.refresh_clips();
                }
                if ui.button("📂 Open Folder").clicked() {
                    if let Ok(dir) = self.settings.ensure_output_dir() {
                        let _ = Command::new("explorer").arg(dir).spawn();
                    }
                }
            });
        });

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
            .filter(|c| needle.is_empty() || c.name.to_ascii_lowercase().contains(&needle))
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
                            if ui.add(img).clicked() {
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
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&clip.name).strong().size(13.0).color(p.text),
                                )
                                .truncate(),
                            );
                        }

                        let meta = format!(
                            "{}{}{}",
                            format_bytes(clip.size_bytes),
                            clip.duration_sec
                                .map(|d| format!(" • {}", format_duration(d)))
                                .unwrap_or_default(),
                            clip.width
                                .zip(clip.height)
                                .map(|(w, h)| format!(" • {w}×{h}"))
                                .unwrap_or_default()
                        );
                        ui.label(RichText::new(meta).size(11.5).color(p.muted));
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui.small_button("▶ Preview").clicked() {
                                self.open_preview(clip.clone());
                            }
                            if ui.small_button("External").clicked() {
                                open_with_explorer(&clip.path);
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui
                                    .small_button(RichText::new("🗑").color(p.recording))
                                    .clicked()
                                {
                                    delete_target = Some(clip.path.clone());
                                }
                                if ui.small_button("✏").clicked() {
                                    self.renaming_path = Some(clip.path.clone());
                                    self.rename_buf = clip
                                        .name
                                        .rsplit_once('.')
                                        .map(|(s, _)| s.to_string())
                                        .unwrap_or_else(|| clip.name.clone());
                                }
                            });
                        });
                    });
                }
            });
            ui.add_space(10.0);
        }

        if let Some((old_p, new_stem)) = commit_rename {
            match gallery::rename_clip(&PathBuf::from(old_p), &new_stem) {
                Ok(_) => {
                    self.renaming_path = None;
                    self.refresh_clips();
                    self.push_toast("Clip renamed", new_stem, p.success);
                }
                Err(e) => self.push_toast("Rename failed", e.to_string(), p.recording),
            }
        }
        if let Some(del_p) = delete_target {
            match gallery::delete_clip(&PathBuf::from(&del_p)) {
                Ok(()) => {
                    self.thumbs.remove(&del_p);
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

                ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() - 360.0).max(0.0) * 0.5);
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
                            self.save_settings();
                            self.push_toast("Overlay corner updated", lbl, p.accent);
                        }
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
        ui.horizontal(|ui| {
            for (t, lbl) in [
                (SettingsTab::Video, "Video"),
                (SettingsTab::Audio, "Audio"),
                (SettingsTab::Hotkeys, "Hotkeys"),
                (SettingsTab::Storage, "Storage"),
                (SettingsTab::Overlay, "Overlay"),
            ] {
                ui.selectable_value(&mut self.settings_tab, t, RichText::new(lbl).strong());
            }
        });
        ui.add_space(14.0);

        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut changed = false;
            let mut hotkeys_changed = false;
            match self.settings_tab {
                SettingsTab::Video => {
                    ui.horizontal(|ui| {
                        ui.label("Frame Rate:");
                        for fps in [30u32, 60, 120] {
                            if ui
                                .selectable_value(&mut self.settings.fps, fps, format!("{fps} FPS"))
                                .clicked()
                            {
                                changed = true;
                            }
                        }
                    });
                    ui.add_space(10.0);
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut self.settings.bitrate_mbps, 4..=60)
                                .step_by(2.0)
                                .suffix(" Mbps")
                                .text("Video Bitrate"),
                        )
                        .changed();
                    ui.add_space(10.0);
                    egui::ComboBox::from_label("Encoder Codec")
                        .selected_text(&self.settings.codec)
                        .show_ui(ui, |ui| {
                            for c in ["H.264 (NVENC)", "HEVC (NVENC)", "AV1 (NVENC)"] {
                                if ui
                                    .selectable_value(&mut self.settings.codec, c.into(), c)
                                    .clicked()
                                {
                                    changed = true;
                                }
                            }
                        });
                }
                SettingsTab::Audio => {
                    changed |= ui
                        .checkbox(
                            &mut self.settings.audio_loopback,
                            "System Audio (WASAPI Loopback — 48 kHz stereo AAC)",
                        )
                        .changed();
                    ui.add_space(8.0);
                    changed |= ui
                        .checkbox(
                            &mut self.settings.audio_mic,
                            "Microphone Input (mix default mic)",
                        )
                        .changed();
                }
                SettingsTab::Hotkeys => {
                    ui.label(
                        RichText::new("Active Win32 global hotkeys (work system-wide & in-game):")
                            .size(12.5)
                            .color(p.muted),
                    );
                    ui.add_space(8.0);
                    for (lbl, field) in [
                        ("Start / Stop Recording", &mut self.settings.hotkeys.toggle_record),
                        ("Save Instant Replay", &mut self.settings.hotkeys.save_replay),
                        ("Take Screenshot", &mut self.settings.hotkeys.screenshot),
                        ("Toggle Overlay", &mut self.settings.hotkeys.toggle_overlay),
                    ] {
                        ui.horizontal(|ui| {
                            ui.label(format!("{lbl:24}"));
                            if ui.text_edit_singleline(field).changed() {
                                changed = true;
                                hotkeys_changed = true;
                            }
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
                        if ui.button("Browse...").clicked() {
                            if let Some(dir) =
                                settings::pick_folder_dialog("Select Recordings Output Folder")
                            {
                                self.settings.output_dir = dir;
                                changed = true;
                                self.refresh_clips();
                            }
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
                        if ui.button("Browse...").clicked() {
                            if let Some(dir) =
                                settings::pick_folder_dialog("Select Instant Replay Folder")
                            {
                                self.settings.replay_output_dir = dir;
                                changed = true;
                                self.refresh_clips();
                            }
                        }
                    });
                    ui.add_space(12.0);
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut self.settings.replay_seconds, 30..=1200)
                                .step_by(30.0)
                                .suffix("s")
                                .text("Instant Replay Duration"),
                        )
                        .changed();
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
                }
            }
            if changed {
                self.save_settings();
            }
            if hotkeys_changed {
                self.restart_hotkeys();
                self.push_toast("Global hotkeys updated", "Active system-wide", p.success);
            }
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
    let img = if kind == "screenshot" {
        image::open(path).ok()?.thumbnail(480, 270).into_rgba8()
    } else {
        // Extract first frame to a cached JPEG in %TEMP%\PulseCaptureThumbs using ffmpeg if installed.
        let cache_dir = std::env::temp_dir().join("PulseCaptureThumbs");
        let _ = std::fs::create_dir_all(&cache_dir);
        let safe_name: String = path
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let thumb_path = cache_dir.join(format!("{safe_name}.jpg"));
        if !thumb_path.exists() {
            let status = Command::new("ffmpeg")
                .creation_flags(0x0800_0000)
                .args([
                    "-y",
                    "-loglevel",
                    "quiet",
                    "-ss",
                    "0.2",
                    "-i",
                    path,
                    "-frames:v",
                    "1",
                    "-vf",
                    "scale=480:-1",
                ])
                .arg(&thumb_path)
                .status()
                .ok()?;
            if !status.success() {
                return None;
            }
        }
        image::open(&thumb_path).ok()?.into_rgba8()
    };

    Some(ThumbResult {
        width: img.width() as usize,
        height: img.height() as usize,
        rgba: img.into_raw(),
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
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(84.0);
        ui.label(RichText::new(label).size(12.0).color(p.muted));
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(RichText::new(value).font(sora_font(19.0)).color(p.text)).truncate(),
        );
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(sub).size(11.5).color(sub_color)).truncate());
    });
}

fn scan_clips(settings: &AppSettings) -> Vec<ClipItem> {
    let out = PathBuf::from(&settings.output_dir);
    let rep = PathBuf::from(&settings.replay_output_dir);
    gallery::list_clips_in_dirs(&[out.as_path(), rep.as_path()]).unwrap_or_default()
}

fn open_with_explorer(path: &str) {
    let _ = Command::new("explorer").arg(path).spawn();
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
    let bytes = include_bytes!("../../desktop/src-tauri/icons/icon.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Pulse Capture")
        .with_inner_size([1200.0, 780.0])
        .with_min_inner_size([920.0, 600.0]);

    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Pulse Capture",
        options,
        Box::new(|cc| Ok(Box::new(PulseNativeApp::new(cc)))),
    )
}
