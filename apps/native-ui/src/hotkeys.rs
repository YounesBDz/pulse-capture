//! Global hotkeys (`RegisterHotKey` on Windows; cross-platform syntax validation on all OSes).

use crossbeam_channel::Sender;
use pulse_capture_core::settings::HotkeySettings;

#[cfg(windows)]
use std::sync::Arc;
#[cfg(windows)]
use std::sync::atomic::{AtomicU32, Ordering};
#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use tracing::{info, warn};
#[cfg(windows)]
use windows::Win32::System::Threading::GetCurrentThreadId;
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PostThreadMessageW, WM_HOTKEY, WM_QUIT,
};

#[cfg(windows)]
const HK_TOGGLE_RECORD: i32 = 1;
#[cfg(windows)]
const HK_SAVE_REPLAY: i32 = 2;
#[cfg(windows)]
const HK_SCREENSHOT: i32 = 3;
#[cfg(windows)]
const HK_TOGGLE_OVERLAY: i32 = 4;
#[cfg(windows)]
const HK_BOOKMARK: i32 = 5;

const BIT_ALT: u32 = 1;
const BIT_CTRL: u32 = 2;
const BIT_SHIFT: u32 = 4;
const BIT_WIN: u32 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    ToggleRecord,
    SaveReplay,
    Screenshot,
    ToggleOverlay,
    AddBookmark,
}

#[cfg(windows)]
pub struct GlobalHotkeyManager {
    thread_id: Arc<AtomicU32>,
}

#[cfg(windows)]
impl GlobalHotkeyManager {
    pub fn start(
        hotkeys: HotkeySettings,
        tx: Sender<HotkeyAction>,
        ctx: egui::Context,
    ) -> Self {
        let thread_id = Arc::new(AtomicU32::new(0));
        let tid_clone = Arc::clone(&thread_id);

        let _ = thread::Builder::new()
            .name("pulse-native-hotkeys".into())
            .spawn(move || {
                let tid = unsafe { GetCurrentThreadId() };
                tid_clone.store(tid, Ordering::SeqCst);

                register_one(HK_TOGGLE_RECORD, &hotkeys.toggle_record);
                register_one(HK_SAVE_REPLAY, &hotkeys.save_replay);
                register_one(HK_SCREENSHOT, &hotkeys.screenshot);
                register_one(HK_TOGGLE_OVERLAY, &hotkeys.toggle_overlay);
                register_one(HK_BOOKMARK, &hotkeys.bookmark);

                let mut msg = MSG::default();
                while unsafe { GetMessageW(&mut msg, None, 0, 0).as_bool() } {
                    if msg.message == WM_HOTKEY {
                        let action = match msg.wParam.0 as i32 {
                            HK_TOGGLE_RECORD => Some(HotkeyAction::ToggleRecord),
                            HK_SAVE_REPLAY => Some(HotkeyAction::SaveReplay),
                            HK_SCREENSHOT => Some(HotkeyAction::Screenshot),
                            HK_TOGGLE_OVERLAY => Some(HotkeyAction::ToggleOverlay),
                            HK_BOOKMARK => Some(HotkeyAction::AddBookmark),
                            _ => None,
                        };
                        if let Some(act) = action {
                            let _ = tx.send(act);
                            ctx.request_repaint();
                        }
                    }
                }

                unsafe {
                    let _ = UnregisterHotKey(None, HK_TOGGLE_RECORD);
                    let _ = UnregisterHotKey(None, HK_SAVE_REPLAY);
                    let _ = UnregisterHotKey(None, HK_SCREENSHOT);
                    let _ = UnregisterHotKey(None, HK_TOGGLE_OVERLAY);
                    let _ = UnregisterHotKey(None, HK_BOOKMARK);
                }
            });

        Self { thread_id }
    }

    pub fn stop(&self) {
        let tid = self.thread_id.swap(0, Ordering::SeqCst);
        if tid != 0 {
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

#[cfg(windows)]
impl Drop for GlobalHotkeyManager {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(not(windows))]
pub struct GlobalHotkeyManager;

#[cfg(not(windows))]
impl GlobalHotkeyManager {
    pub fn start(
        _hotkeys: HotkeySettings,
        _tx: Sender<HotkeyAction>,
        _ctx: egui::Context,
    ) -> Self {
        Self
    }

    pub fn stop(&self) {}
}

#[cfg(windows)]
fn register_one(id: i32, combo: &str) {
    let Some((bits, vk)) = parse_hotkey_bits(combo) else {
        warn!(combo, "Could not parse global hotkey");
        return;
    };
    let mut mods = HOT_KEY_MODIFIERS(0);
    if (bits & BIT_ALT) != 0 {
        mods |= MOD_ALT;
    }
    if (bits & BIT_CTRL) != 0 {
        mods |= MOD_CONTROL;
    }
    if (bits & BIT_SHIFT) != 0 {
        mods |= MOD_SHIFT;
    }
    if (bits & BIT_WIN) != 0 {
        mods |= MOD_WIN;
    }
    match unsafe { RegisterHotKey(None, id, mods | MOD_NOREPEAT, vk) } {
        Ok(()) => info!(id, combo, "Registered global hotkey"),
        Err(e) => warn!(id, combo, error = %e, "Failed to register global hotkey"),
    }
}

/// Returns `true` if `combo` is a valid hotkey string (e.g. `"Alt+F9"`, `"Ctrl+Shift+R"`).
pub fn is_valid_hotkey(combo: &str) -> bool {
    parse_hotkey_bits(combo).is_some()
}

pub(crate) fn parse_hotkey_bits(combo: &str) -> Option<(u32, u32)> {
    let mut mods = 0u32;
    let mut key_part: Option<&str> = None;

    for raw in combo.split('+') {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        match token.to_ascii_lowercase().as_str() {
            "alt" | "option" => mods |= BIT_ALT,
            "ctrl" | "control" => mods |= BIT_CTRL,
            "shift" => mods |= BIT_SHIFT,
            "win" | "super" | "meta" | "cmd" | "command" => mods |= BIT_WIN,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_default_hotkeys() {
        assert!(is_valid_hotkey("Alt+F9"));
        assert!(is_valid_hotkey("Alt+F10"));
        assert!(is_valid_hotkey("Alt+F1"));
        assert!(is_valid_hotkey("Alt+Z"));
        assert!(is_valid_hotkey("Ctrl+Shift+R"));
        assert!(is_valid_hotkey("Win+PrintScreen"));
    }

    #[test]
    fn rejects_invalid_or_empty_hotkeys() {
        assert!(!is_valid_hotkey(""));
        assert!(!is_valid_hotkey("   "));
        assert!(!is_valid_hotkey("Alt+"));
        assert!(!is_valid_hotkey("Alt+UnknownKey99"));
        assert!(!is_valid_hotkey("Alt+!!!"));
    }
}
