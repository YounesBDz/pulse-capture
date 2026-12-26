#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod hotkeys;

use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

use hotkeys::{GlobalHotkeyManager, HotkeyAction};
use pulse_capture_core::capture::{self, CaptureSources};
use pulse_capture_core::engine::{RecordingEngine, RecordingFinishInfo, ReplaySaveInfo};
use pulse_capture_core::gallery::{self, ClipItem};
use pulse_capture_core::settings::{self, AppSettings};
use pulse_capture_core::telemetry::{GpuStatus, SystemTelemetry, TelemetryCollector};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, State, WindowEvent};

struct AppState {
    engine: RecordingEngine,
    settings: Mutex<AppSettings>,
    telemetry: Mutex<TelemetryCollector>,
    overlay_pinned: std::sync::atomic::AtomicBool,
    hotkey_mgr: Mutex<Option<GlobalHotkeyManager>>,
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "Settings lock poisoned".into())
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    settings.save().map_err(|e| e.to_string())?;
    {
        let mut guard = state
            .settings
            .lock()
            .map_err(|_| "Settings lock poisoned".to_string())?;
        *guard = settings.clone();
    }
    // Re-position overlay and re-register global hotkeys live when settings change.
    position_overlay(&app, &settings.overlay_position);
    restart_hotkeys(&app, settings.hotkeys.clone());
    Ok(settings)
}

#[tauri::command]
fn get_gpu_status(state: State<'_, AppState>) -> Result<GpuStatus, String> {
    state
        .telemetry
        .lock()
        .map(|t| t.gpu_status())
        .map_err(|_| "Telemetry lock poisoned".into())
}

#[tauri::command]
fn get_telemetry(state: State<'_, AppState>) -> Result<SystemTelemetry, String> {
    let output_dir = state
        .settings
        .lock()
        .map(|s| s.output_dir.clone())
        .unwrap_or_default();
    let live_fps = state.engine.live_fps();
    let recording = state.engine.is_recording();
    let paused = state.engine.is_paused();
    let replay_active = state.engine.is_replay_active();
    let replay_buffered_sec = state.engine.replay_buffered_sec();
    let elapsed_sec = state.engine.elapsed_sec();
    let host_bytes = state
        .engine
        .counters
        .host_bytes
        .load(std::sync::atomic::Ordering::Relaxed);

    let mut tel = state
        .telemetry
        .lock()
        .map_err(|_| "Telemetry lock poisoned".to_string())?;
    Ok(tel.sample(
        &output_dir,
        live_fps,
        recording,
        paused,
        replay_active,
        replay_buffered_sec,
        elapsed_sec,
        host_bytes,
    ))
}

/// NVIDIA ShadowPlay-style transient overlay flash: shows overlay for `ms` then hides
/// automatically unless the user explicitly pinned the overlay open.
fn flash_overlay(app: &AppHandle, ms: u64) {
    if let Some(win) = app.get_webview_window("overlay") {
        let _ = win.show();
        let _ = win.set_always_on_top(true);
    }
    let app_clone = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms));
        let pinned = app_clone
            .state::<AppState>()
            .overlay_pinned
            .load(std::sync::atomic::Ordering::Relaxed);
        if !pinned
            && let Some(win) = app_clone.get_webview_window("overlay")
        {
            let _ = win.hide();
        }
    });
}

#[tauri::command]
fn start_recording(app: AppHandle, state: State<'_, AppState>) -> Result<String, String> {
    let cfg = state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "Settings lock poisoned".to_string())?;
    let res = state.engine.start_recording(&cfg).map_err(|e| e.to_string())?;
    flash_overlay(&app, 4000);
    Ok(res)
}

#[tauri::command]
fn stop_recording(app: AppHandle, state: State<'_, AppState>) -> Result<RecordingFinishInfo, String> {
    let info = state.engine.stop_recording().map_err(|e| e.to_string())?;
    flash_overlay(&app, 3000);
    Ok(info)
}

#[tauri::command]
fn toggle_pause_recording(app: AppHandle, state: State<'_, AppState>) -> Result<bool, String> {
    let paused = state.engine.toggle_pause().map_err(|e| e.to_string())?;
    flash_overlay(&app, 3000);
    Ok(paused)
}

#[tauri::command]
fn run_test_recording(state: State<'_, AppState>) -> Result<RecordingFinishInfo, String> {
    let cfg = state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "Settings lock poisoned".to_string())?;
    state
        .engine
        .start_recording(&cfg)
        .map_err(|e| e.to_string())?;
    std::thread::sleep(Duration::from_secs(3));
    state.engine.stop_recording().map_err(|e| e.to_string())
}

#[tauri::command]
fn set_replay_enabled(state: State<'_, AppState>, enabled: bool) -> Result<bool, String> {
    let cfg = state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "Settings lock poisoned".to_string())?;
    if enabled {
        state.engine.start_replay(&cfg).map_err(|e| e.to_string())?;
    } else {
        state.engine.stop_replay();
    }
    if let Ok(mut guard) = state.settings.lock() {
        guard.replay_enabled = enabled;
        let _ = guard.save();
    }
    Ok(enabled)
}

#[tauri::command]
fn save_replay(app: AppHandle, state: State<'_, AppState>) -> Result<ReplaySaveInfo, String> {
    let cfg = state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "Settings lock poisoned".to_string())?;
    let info = state.engine.save_replay(&cfg).map_err(|e| e.to_string())?;
    flash_overlay(&app, 3000);
    Ok(info)
}

#[tauri::command]
fn take_screenshot(state: State<'_, AppState>) -> Result<String, String> {
    let cfg = state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "Settings lock poisoned".to_string())?;
    state.engine.take_screenshot(&cfg).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_clips(state: State<'_, AppState>) -> Result<Vec<ClipItem>, String> {
    let (out_dir, replay_dir) = state
        .settings
        .lock()
        .map(|s| (PathBuf::from(&s.output_dir), PathBuf::from(&s.replay_output_dir)))
        .map_err(|_| "Settings lock poisoned".to_string())?;
    gallery::list_clips_in_dirs(&[out_dir.as_path(), replay_dir.as_path()])
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn rename_clip(old_path: String, new_stem: String) -> Result<String, String> {
    gallery::rename_clip(&PathBuf::from(old_path), &new_stem)
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_clip(path: String) -> Result<(), String> {
    gallery::delete_clip(&PathBuf::from(path)).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_capture_sources() -> Result<CaptureSources, String> {
    capture::enumerate_sources().map_err(|e| e.to_string())
}

#[tauri::command]
fn pick_folder(title: Option<String>) -> Option<String> {
    settings::pick_folder_dialog(title.as_deref().unwrap_or("Select Output Folder"))
}

#[tauri::command]
fn open_output_folder(state: State<'_, AppState>) -> Result<(), String> {
    let cfg = state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "Settings lock poisoned".to_string())?;
    let dir = cfg.ensure_output_dir().map_err(|e| e.to_string())?;
    let _ = Command::new("explorer").arg(dir).spawn();
    Ok(())
}

#[tauri::command]
fn open_replay_folder(state: State<'_, AppState>) -> Result<(), String> {
    let cfg = state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "Settings lock poisoned".to_string())?;
    let dir = cfg.ensure_replay_dir().map_err(|e| e.to_string())?;
    let _ = Command::new("explorer").arg(dir).spawn();
    Ok(())
}

#[tauri::command]
fn open_clip_external(path: String) -> Result<(), String> {
    let _ = Command::new("cmd")
        .args(["/C", "start", "", &path])
        .spawn();
    Ok(())
}

/// Positions the floating overlay in the requested corner of the primary monitor.
fn position_overlay(app: &AppHandle, corner: &str) {
    let Some(win) = app.get_webview_window("overlay") else {
        return;
    };
    let Ok(Some(monitor)) = win.primary_monitor() else {
        return;
    };
    let mon_size = monitor.size();
    let mon_pos = monitor.position();
    let win_size = win.outer_size().unwrap_or(tauri::PhysicalSize {
        width: 320,
        height: 56,
    });
    let margin = 24i32;

    let (x, y) = match corner {
        "top-left" => (mon_pos.x + margin, mon_pos.y + margin),
        "bottom-left" => (
            mon_pos.x + margin,
            mon_pos.y + mon_size.height as i32 - win_size.height as i32 - margin - 48,
        ),
        "bottom-right" => (
            mon_pos.x + mon_size.width as i32 - win_size.width as i32 - margin,
            mon_pos.y + mon_size.height as i32 - win_size.height as i32 - margin - 48,
        ),
        // Default: top-right (NVIDIA ShadowPlay style)
        _ => (
            mon_pos.x + mon_size.width as i32 - win_size.width as i32 - margin,
            mon_pos.y + margin,
        ),
    };
    let _ = win.set_position(PhysicalPosition::new(x, y));
}

fn restart_hotkeys(app: &AppHandle, hotkeys: pulse_capture_core::settings::HotkeySettings) {
    let state = app.state::<AppState>();
    let app_handle = app.clone();
    let new_mgr = GlobalHotkeyManager::start(hotkeys, move |action| {
        let st = app_handle.state::<AppState>();
        match action {
            HotkeyAction::ToggleRecord => {
                if st.engine.is_recording() {
                    let _ = st.engine.stop_recording();
                    flash_overlay(&app_handle, 3000);
                } else if let Ok(cfg) = st.settings.lock().map(|s| s.clone())
                    && st.engine.start_recording(&cfg).is_ok()
                {
                    flash_overlay(&app_handle, 4000);
                }
            }
            HotkeyAction::SaveReplay => {
                if let Ok(cfg) = st.settings.lock().map(|s| s.clone()) {
                    if st.engine.is_replay_active() {
                        if st.engine.save_replay(&cfg).is_ok() {
                            flash_overlay(&app_handle, 3000);
                        }
                    } else if st.engine.start_replay(&cfg).is_ok() {
                        flash_overlay(&app_handle, 2500);
                    }
                }
            }
            HotkeyAction::Screenshot => {
                if let Ok(cfg) = st.settings.lock().map(|s| s.clone()) {
                    let _ = st.engine.take_screenshot(&cfg);
                    flash_overlay(&app_handle, 2000);
                }
            }
            HotkeyAction::ToggleOverlay => {
                if let Some(w) = app_handle.get_webview_window("overlay") {
                    if w.is_visible().unwrap_or(false) {
                        st.overlay_pinned
                            .store(false, std::sync::atomic::Ordering::Relaxed);
                        let _ = w.hide();
                    } else {
                        if let Ok(pos) = st.settings.lock().map(|s| s.overlay_position.clone()) {
                            position_overlay(&app_handle, &pos);
                        }
                        st.overlay_pinned
                            .store(true, std::sync::atomic::Ordering::Relaxed);
                        let _ = w.show();
                        let _ = w.set_always_on_top(true);
                    }
                }
            }
        }
    });

    if let Ok(mut guard) = state.hotkey_mgr.lock() {
        if let Some(old) = guard.take() {
            old.stop();
        }
        *guard = Some(new_mgr);
    }
}

#[tauri::command]
async fn set_overlay_compact(app: AppHandle, compact: bool) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("overlay") {
        let size = if compact {
            LogicalSize::new(164.0, 44.0)
        } else {
            LogicalSize::new(320.0, 56.0)
        };
        win.set_size(size).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn set_overlay_position(
    app: AppHandle,
    state: State<'_, AppState>,
    position: String,
) -> Result<(), String> {
    if let Ok(mut guard) = state.settings.lock() {
        guard.overlay_position = position.clone();
        let _ = guard.save();
    }
    position_overlay(&app, &position);
    Ok(())
}

#[tauri::command]
async fn close_overlay_window(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state
        .overlay_pinned
        .store(false, std::sync::atomic::Ordering::Relaxed);
    if let Some(win) = app.get_webview_window("overlay") {
        let _ = win.hide();
    }
    Ok(())
}

#[tauri::command]
async fn toggle_overlay_window(app: AppHandle, state: State<'_, AppState>) -> Result<bool, String> {
    if let Some(win) = app.get_webview_window("overlay") {
        let visible = win.is_visible().unwrap_or(false);
        if visible {
            state
                .overlay_pinned
                .store(false, std::sync::atomic::Ordering::Relaxed);
            let _ = win.hide();
            return Ok(false);
        }
        state
            .overlay_pinned
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = win.show();
        let _ = win.set_always_on_top(true);
        return Ok(true);
    }
    Err("Overlay window not initialized".into())
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let settings = AppSettings::load();
    let engine = RecordingEngine::new();
    if settings.replay_enabled {
        let _ = engine.start_replay(&settings);
    }

    let initial_hotkeys = settings.hotkeys.clone();
    let initial_overlay_pos = settings.overlay_position.clone();

    let app_state = AppState {
        engine,
        settings: Mutex::new(settings),
        telemetry: Mutex::new(TelemetryCollector::new()),
        overlay_pinned: std::sync::atomic::AtomicBool::new(false),
        hotkey_mgr: Mutex::new(None),
    };

    tauri::Builder::default()
        .manage(app_state)
        .setup(move |app| {
            position_overlay(app.handle(), &initial_overlay_pos);
            restart_hotkeys(app.handle(), initial_hotkeys.clone());
            let open_i = MenuItem::with_id(app, "open", "Open Pulse Capture", true, None::<&str>)?;
            let rec_i = MenuItem::with_id(app, "record", "Start / Stop Recording", true, None::<&str>)?;
            let pause_i = MenuItem::with_id(app, "pause", "Pause / Resume Recording", true, None::<&str>)?;
            let replay_i = MenuItem::with_id(app, "save_replay", "Save Instant Replay (Alt+F10)", true, None::<&str>)?;
            let overlay_i = MenuItem::with_id(app, "overlay", "Toggle Floating Overlay", true, None::<&str>)?;
            let exit_i = MenuItem::with_id(app, "exit", "Exit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open_i, &rec_i, &pause_i, &replay_i, &overlay_i, &exit_i])?;

            if let Some(icon) = app.default_window_icon().cloned() {
                let _ = TrayIconBuilder::new()
                    .icon(icon)
                    .tooltip("Pulse Capture")
                    .menu(&menu)
                    .on_menu_event(|app, event| match event.id.as_ref() {
                        "open" => {
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.show();
                                let _ = w.unminimize();
                                let _ = w.set_focus();
                            }
                        }
                        "record" => {
                            let state = app.state::<AppState>();
                            if state.engine.is_recording() {
                                let _ = state.engine.stop_recording();
                                flash_overlay(app, 3000);
                            } else if let Ok(cfg) = state.settings.lock().map(|s| s.clone()) {
                                if state.engine.start_recording(&cfg).is_ok() {
                                    flash_overlay(app, 4000);
                                }
                            }
                        }
                        "pause" => {
                            let state = app.state::<AppState>();
                            if state.engine.toggle_pause().is_ok() {
                                flash_overlay(app, 3000);
                            }
                        }
                        "save_replay" => {
                            let state = app.state::<AppState>();
                            if let Ok(cfg) = state.settings.lock().map(|s| s.clone())
                                && state.engine.save_replay(&cfg).is_ok()
                            {
                                flash_overlay(app, 3000);
                            }
                        }
                        "overlay" => {
                            let state = app.state::<AppState>();
                            if let Some(w) = app.get_webview_window("overlay") {
                                if w.is_visible().unwrap_or(false) {
                                    state
                                        .overlay_pinned
                                        .store(false, std::sync::atomic::Ordering::Relaxed);
                                    let _ = w.hide();
                                } else {
                                    state
                                        .overlay_pinned
                                        .store(true, std::sync::atomic::Ordering::Relaxed);
                                    let _ = w.show();
                                    let _ = w.set_always_on_top(true);
                                }
                            }
                        }
                        "exit" => {
                            let state = app.state::<AppState>();
                            if state.engine.is_recording() {
                                let _ = state.engine.stop_recording();
                            }
                            state.engine.stop_replay();
                            app.exit(0);
                        }
                        _ => {}
                    })
                    .on_tray_icon_event(|tray, event| {
                        if let TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        } = event
                        {
                            let app = tray.app_handle();
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.show();
                                let _ = w.unminimize();
                                let _ = w.set_focus();
                            }
                        }
                    })
                    .build(app);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Clicking the Close (X) button minimizes Pulse Capture to the System Tray
            // so active recordings / Instant Replay keep running; use Tray -> Exit to quit.
            if window.label() == "main"
                && let WindowEvent::CloseRequested { api, .. } = event
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            get_gpu_status,
            get_telemetry,
            start_recording,
            stop_recording,
            toggle_pause_recording,
            run_test_recording,
            set_replay_enabled,
            save_replay,
            take_screenshot,
            list_clips,
            rename_clip,
            delete_clip,
            list_capture_sources,
            pick_folder,
            open_output_folder,
            open_replay_folder,
            open_clip_external,
            close_overlay_window,
            toggle_overlay_window,
            set_overlay_compact,
            set_overlay_position,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Pulse Capture");
}
