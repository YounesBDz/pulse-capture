//! Zero-DLL-injection foreground game window detector for Game-Only Privacy Mode.
//!
//! Uses only standard Win32 window/process queries (`GetForegroundWindow`, `GetWindowRect`,
//! `GetMonitorInfoW`, `QueryFullProcessImageNameW`) — never injects into or hooks games.

/// A detected foreground game window suitable for game-only WGC capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundGame {
    pub hwnd: isize,
    pub pid: u32,
    pub title: String,
    pub exe_name: String,
}

/// Executables that represent desktop shells, browsers, IDEs, chat apps, or Pulse Capture itself
/// and must NOT trigger Game-Only capture when Desktop Capture is OFF.
pub fn is_excluded_desktop_or_app_exe(exe_name: &str) -> bool {
    let lower = exe_name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "" | "explorer.exe"
            | "searchhost.exe"
            | "searchapp.exe"
            | "shellexperiencehost.exe"
            | "startmenuexperiencehost.exe"
            | "applicationframehost.exe"
            | "lockapp.exe"
            | "textinputhost.exe"
            | "dwm.exe"
            | "pulse-capture-native.exe"
            | "pulsecapture.exe"
            | "chrome.exe"
            | "msedge.exe"
            | "firefox.exe"
            | "brave.exe"
            | "opera.exe"
            | "vivaldi.exe"
            | "discord.exe"
            | "slack.exe"
            | "teams.exe"
            | "ms-teams.exe"
            | "spotify.exe"
            | "code.exe"
            | "devenv.exe"
            | "windowsterminal.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "cmd.exe"
            | "notepad.exe"
            | "taskmgr.exe"
            | "regedit.exe"
            | "mmc.exe"
            | "obs64.exe"
            | "steam.exe"
            | "steamwebhelper.exe"
            | "epicgameslauncher.exe"
    )
}

/// Returns true if a window rectangle fills >= 95% of its monitor (fullscreen / borderless game).
pub fn covers_monitor_fullscreen(
    win_w: i32,
    win_h: i32,
    mon_w: i32,
    mon_h: i32,
) -> bool {
    if win_w <= 0 || win_h <= 0 || mon_w <= 0 || mon_h <= 0 {
        return false;
    }
    let w_ratio = win_w as f32 / mon_w as f32;
    let h_ratio = win_h as f32 / mon_h as f32;
    w_ratio >= 0.95 && h_ratio >= 0.95
}

/// Returns true if the executable name matches common game binary naming patterns even in windowed mode.
pub fn looks_like_game_exe(exe_name: &str) -> bool {
    let lower = exe_name.trim().to_ascii_lowercase();
    lower.contains("-win64-shipping.exe")
        || lower.contains("-win32-shipping.exe")
        || lower.contains("valorant-win64")
        || lower.contains("cs2.exe")
        || lower.contains("r5apex")
        || lower.contains("fortniteclient")
        || lower.contains("overwatch.exe")
        || lower.contains("league of legends.exe")
        || lower.contains("dota2.exe")
        || lower.contains("eldenring.exe")
        || lower.contains("cyberpunk2077.exe")
        || lower.contains("gta5.exe")
        || lower.contains("gtav.exe")
        || lower.contains("minecraft")
        || lower.contains("robloxplayerbeta.exe")
        || lower.contains("cod.exe")
        || lower.contains("rocketleague.exe")
        || lower.contains("destiny2.exe")
        || lower.contains("helldivers2.exe")
}

/// Queries the currently focused foreground window and returns `Some(ForegroundGame)` when a game
/// is in focus, or `None` when the user is on the desktop / browser / non-game app.
#[cfg(windows)]
pub fn detect_foreground_game() -> Option<ForegroundGame> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    };

    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }

        let mut pid = 0u32;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return None;
        }

        let exe_name = query_process_exe_name(pid).unwrap_or_default();
        if is_excluded_desktop_or_app_exe(&exe_name) {
            return None;
        }

        let title_len = GetWindowTextLengthW(hwnd);
        if title_len <= 0 {
            return None;
        }
        let mut title_buf = vec![0u16; (title_len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut title_buf);
        if copied <= 0 {
            return None;
        }
        let title = String::from_utf16_lossy(&title_buf[..copied as usize])
            .trim()
            .to_string();
        if title.is_empty() || title == "Program Manager" {
            return None;
        }

        let mut win_rect = RECT::default();
        if GetWindowRect(hwnd, &mut win_rect).is_err() {
            return None;
        }
        let win_w = win_rect.right - win_rect.left;
        let win_h = win_rect.bottom - win_rect.top;
        if win_w < 640 || win_h < 360 {
            return None;
        }

        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mon_info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let is_fullscreen = if GetMonitorInfoW(hmon, &mut mon_info).as_bool() {
            let mon_w = mon_info.rcMonitor.right - mon_info.rcMonitor.left;
            let mon_h = mon_info.rcMonitor.bottom - mon_info.rcMonitor.top;
            covers_monitor_fullscreen(win_w, win_h, mon_w, mon_h)
        } else {
            false
        };

        if !is_fullscreen && !looks_like_game_exe(&exe_name) {
            return None;
        }

        Some(ForegroundGame {
            hwnd: hwnd.0 as isize,
            pid,
            title,
            exe_name,
        })
    }
}

#[cfg(windows)]
fn query_process_exe_name(pid: u32) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::core::PWSTR;

    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let res = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR::from_raw(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        res.ok()?;
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        std::path::Path::new(&full)
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_string())
    }
}

#[cfg(not(windows))]
pub fn detect_foreground_game() -> Option<ForegroundGame> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excludes_desktop_and_browsers_while_detecting_fullscreen_games() {
        assert!(is_excluded_desktop_or_app_exe("explorer.exe"));
        assert!(is_excluded_desktop_or_app_exe("CHROME.EXE"));
        assert!(is_excluded_desktop_or_app_exe("pulse-capture-native.exe"));
        assert!(!is_excluded_desktop_or_app_exe("cs2.exe"));
        assert!(looks_like_game_exe("Game-Win64-Shipping.exe"));
        assert!(looks_like_game_exe("cs2.exe"));
        assert!(covers_monitor_fullscreen(1920, 1080, 1920, 1080));
        assert!(!covers_monitor_fullscreen(1280, 720, 1920, 1080));
    }
}
