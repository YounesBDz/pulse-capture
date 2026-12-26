//! Real Windows global hotkey manager using Win32 `RegisterHotKey`.
//!
//! Works system-wide even when Pulse Capture is minimized to the tray or while in-game.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::thread;

use pulse_capture_core::settings::HotkeySettings;
use tracing::{info, warn};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PostThreadMessageW, WM_HOTKEY, WM_QUIT,
};

pub const HK_TOGGLE_RECORD: i32 = 1;
pub const HK_SAVE_REPLAY: i32 = 2;
pub const HK_SCREENSHOT: i32 = 3;
pub const HK_TOGGLE_OVERLAY: i32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    ToggleRecord,
    SaveReplay,
    Screenshot,
    ToggleOverlay,
}

/// Manages a background Win32 message-loop thread that listens for global hotkeys.
pub struct GlobalHotkeyManager {
    thread_id: Arc<AtomicU32>,
}

impl GlobalHotkeyManager {
    pub fn start<F>(hotkeys: HotkeySettings, on_action: F) -> Self
    where
        F: Fn(HotkeyAction) + Send + 'static,
    {
        let thread_id = Arc::new(AtomicU32::new(0));
        let tid_clone = Arc::clone(&thread_id);

        let _ = thread::Builder::new()
            .name("pulse-global-hotkeys".into())
            .spawn(move || {
                // SAFETY: Current Win32 thread ID.
                let tid = unsafe { GetCurrentThreadId() };
                tid_clone.store(tid, Ordering::SeqCst);

                register_one(HK_TOGGLE_RECORD, &hotkeys.toggle_record);
                register_one(HK_SAVE_REPLAY, &hotkeys.save_replay);
                register_one(HK_SCREENSHOT, &hotkeys.screenshot);
                register_one(HK_TOGGLE_OVERLAY, &hotkeys.toggle_overlay);

                let mut msg = MSG::default();
                // SAFETY: Standard Win32 thread message loop for `WM_HOTKEY`.
                while unsafe { GetMessageW(&mut msg, None, 0, 0).as_bool() } {
                    if msg.message == WM_HOTKEY {
                        let action = match msg.wParam.0 as i32 {
                            HK_TOGGLE_RECORD => Some(HotkeyAction::ToggleRecord),
                            HK_SAVE_REPLAY => Some(HotkeyAction::SaveReplay),
                            HK_SCREENSHOT => Some(HotkeyAction::Screenshot),
                            HK_TOGGLE_OVERLAY => Some(HotkeyAction::ToggleOverlay),
                            _ => None,
                        };
                        if let Some(act) = action {
                            on_action(act);
                        }
                    }
                }

                // SAFETY: Clean up registered hotkeys on thread exit.
                unsafe {
                    let _ = UnregisterHotKey(None, HK_TOGGLE_RECORD);
                    let _ = UnregisterHotKey(None, HK_SAVE_REPLAY);
                    let _ = UnregisterHotKey(None, HK_SCREENSHOT);
                    let _ = UnregisterHotKey(None, HK_TOGGLE_OVERLAY);
                }
            });

        Self { thread_id }
    }

    /// Stops the hotkey thread so hotkeys can be re-registered after settings change.
    pub fn stop(&self) {
        let tid = self.thread_id.swap(0, Ordering::SeqCst);
        if tid != 0 {
            // SAFETY: Post `WM_QUIT` to terminate `GetMessageW` cleanly.
            unsafe {
                let _ = PostThreadMessageW(
                    tid,
                    WM_QUIT,
                    windows::Win32::Foundation::WPARAM(0),
                    windows::Win32::Foundation::LPARAM(0),
                );
            }
        }
    }
}

impl Drop for GlobalHotkeyManager {
    fn drop(&mut self) {
        self.stop();
    }
}

fn register_one(id: i32, combo: &str) {
    let Some((mods, vk)) = parse_hotkey(combo) else {
        warn!(combo, "Could not parse global hotkey");
        return;
    };
    // SAFETY: Registers thread-owned global hotkey with `MOD_NOREPEAT`.
    match unsafe { RegisterHotKey(None, id, mods | MOD_NOREPEAT, vk) } {
        Ok(()) => info!(id, combo, "Registered global hotkey"),
        Err(e) => warn!(id, combo, error = %e, "Failed to register global hotkey"),
    }
}

/// Parses human-readable shortcuts like `"Alt+F9"`, `"Ctrl+Shift+R"`, `"Alt+Z"`, `"F10"`.
fn parse_hotkey(combo: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut mods = HOT_KEY_MODIFIERS(0);
    let mut key_part: Option<&str> = None;

    for raw in combo.split('+') {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        match token.to_ascii_lowercase().as_str() {
            "alt" => mods |= MOD_ALT,
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "shift" => mods |= MOD_SHIFT,
            "win" | "super" | "meta" => mods |= MOD_WIN,
            _ => key_part = Some(token),
        }
    }

    let key = key_part?.to_ascii_uppercase();
    let vk: u32 = match key.as_str() {
        "F1" => 0x70,
        "F2" => 0x71,
        "F3" => 0x72,
        "F4" => 0x73,
        "F5" => 0x74,
        "F6" => 0x75,
        "F7" => 0x76,
        "F8" => 0x77,
        "F9" => 0x78,
        "F10" => 0x79,
        "F11" => 0x7A,
        "F12" => 0x7B,
        "SPACE" => 0x20,
        "PRINTSCREEN" | "PRTSC" => 0x2C,
        "PAUSE" => 0x13,
        "INSERT" | "INS" => 0x2D,
        "HOME" => 0x24,
        "END" => 0x23,
        s if s.len() == 1 => {
            let b = s.as_bytes()[0];
            if b.is_ascii_uppercase() || b.is_ascii_digit() {
                b as u32
            } else {
                return None;
            }
        }
        _ => return None,
    };

    Some((mods, vk))
}
