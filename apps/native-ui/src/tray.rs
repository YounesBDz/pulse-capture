//! System Tray integration (native Win32 tray icon on Windows; clean window exit on macOS/Linux).

use crossbeam_channel::Sender;

#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use std::time::Duration;
#[cfg(windows)]
use egui::{ViewportCommand, ViewportId};
#[cfg(windows)]
use tracing::warn;
#[cfg(windows)]
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
#[cfg(windows)]
use tray_icon::{
    Icon as TrayIconImage, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Open,
    ToggleRecord,
    TogglePause,
    SaveReplay,
    ToggleOverlay,
    Exit,
}

#[cfg(windows)]
pub struct SystemTrayHandle {
    _tray: TrayIcon,
}

#[cfg(not(windows))]
pub struct SystemTrayHandle;

#[cfg(not(windows))]
impl SystemTrayHandle {
    pub fn create(_ctx: egui::Context, _tx: Sender<TrayAction>) -> Option<Self> {
        None
    }
}

#[cfg(windows)]
impl SystemTrayHandle {
    pub fn create(ctx: egui::Context, tx: Sender<TrayAction>) -> Option<Self> {
        let open_item = MenuItem::with_id("open", "Open Pulse Capture", true, None);
        let record_item = MenuItem::with_id("record", "Start / Stop Recording", true, None);
        let pause_item = MenuItem::with_id("pause", "Pause / Resume Recording", true, None);
        let replay_item = MenuItem::with_id("replay", "Save Instant Replay (Alt+F10)", true, None);
        let overlay_item = MenuItem::with_id("overlay", "Toggle Floating Overlay", true, None);
        let sep = PredefinedMenuItem::separator();
        let exit_item = MenuItem::with_id("exit", "Exit", true, None);

        let menu = Menu::new();
        let _ = menu.append_items(&[
            &open_item,
            &record_item,
            &pause_item,
            &replay_item,
            &overlay_item,
            &sep,
            &exit_item,
        ]);

        let icon = load_tray_icon()?;
        let tray = match TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Pulse Capture")
            .with_icon(icon)
            .build()
        {
            Ok(t) => t,
            Err(e) => {
                warn!(error = %e, "Failed to create system tray icon");
                return None;
            }
        };

        let _ = thread::Builder::new()
            .name("pulse-native-tray".into())
            .spawn(move || {
                let menu_rx = MenuEvent::receiver();
                let tray_rx = TrayIconEvent::receiver();

                loop {
                    while let Ok(ev) = menu_rx.try_recv() {
                        let action = match ev.id.0.as_str() {
                            "open" => Some(TrayAction::Open),
                            "record" => Some(TrayAction::ToggleRecord),
                            "pause" => Some(TrayAction::TogglePause),
                            "replay" => Some(TrayAction::SaveReplay),
                            "overlay" => Some(TrayAction::ToggleOverlay),
                            "exit" => Some(TrayAction::Exit),
                            _ => None,
                        };
                        if let Some(act) = action {
                            if act == TrayAction::Open || act == TrayAction::Exit {
                                ctx.send_viewport_cmd_to(
                                    ViewportId::ROOT,
                                    ViewportCommand::Visible(true),
                                );
                                ctx.send_viewport_cmd_to(
                                    ViewportId::ROOT,
                                    ViewportCommand::Minimized(false),
                                );
                                ctx.send_viewport_cmd_to(
                                    ViewportId::ROOT,
                                    ViewportCommand::Focus,
                                );
                            }
                            let _ = tx.send(act);
                            ctx.request_repaint();
                        }
                    }

                    while let Ok(ev) = tray_rx.try_recv() {
                        let should_open = matches!(
                            ev,
                            TrayIconEvent::Click {
                                button: MouseButton::Left,
                                button_state: MouseButtonState::Up,
                                ..
                            } | TrayIconEvent::DoubleClick {
                                button: MouseButton::Left,
                                ..
                            }
                        );
                        if should_open {
                            ctx.send_viewport_cmd_to(
                                ViewportId::ROOT,
                                ViewportCommand::Visible(true),
                            );
                            ctx.send_viewport_cmd_to(
                                ViewportId::ROOT,
                                ViewportCommand::Minimized(false),
                            );
                            ctx.send_viewport_cmd_to(
                                ViewportId::ROOT,
                                ViewportCommand::Focus,
                            );
                            let _ = tx.send(TrayAction::Open);
                            ctx.request_repaint();
                        }
                    }

                    thread::sleep(Duration::from_millis(50));
                }
            });

        Some(Self { _tray: tray })
    }
}

#[cfg(windows)]
fn load_tray_icon() -> Option<TrayIconImage> {
    let bytes = include_bytes!("../../../assets/brand/icon.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    TrayIconImage::from_rgba(img.into_raw(), w, h).ok()
}
