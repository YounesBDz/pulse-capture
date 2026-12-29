//! Windows startup registration (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`).

use std::path::Path;

#[cfg(windows)]
const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
#[cfg(windows)]
const VALUE_NAME: &str = "PulseCapture";

/// Formats the quoted executable command line stored in the Windows Run registry key.
pub fn format_startup_command(exe_path: &Path, minimized: bool) -> String {
    let quoted = format!("\"{}\"", exe_path.display());
    if minimized {
        format!("{quoted} --minimized")
    } else {
        quoted
    }
}

/// Checks whether Pulse Capture is currently registered to start with Windows.
#[cfg(windows)]
pub fn is_enabled() -> bool {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    let subkey_w: Vec<u16> = RUN_SUBKEY
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let value_w: Vec<u16> = VALUE_NAME
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut hkey = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(subkey_w.as_ptr()),
            Some(0),
            KEY_READ,
            &mut hkey,
        )
    }
    .is_err()
    {
        return false;
    }

    let mut reg_type = REG_VALUE_TYPE::default();
    let mut byte_len = 0u32;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR::from_raw(value_w.as_ptr()),
            None,
            Some(&mut reg_type),
            None,
            Some(&mut byte_len),
        )
    }
    .is_ok()
        && reg_type == REG_SZ
        && byte_len > 2;

    unsafe {
        let _ = RegCloseKey(hkey);
    }
    ok
}

#[cfg(not(windows))]
pub fn is_enabled() -> bool {
    false
}

/// Enables or disables starting Pulse Capture automatically when signing into Windows.
#[cfg(windows)]
pub fn set_enabled(enabled: bool, minimized: bool) -> Result<(), String> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW,
        RegOpenKeyExW, RegSetValueExW,
    };
    use windows::core::PCWSTR;

    let subkey_w: Vec<u16> = RUN_SUBKEY
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let value_w: Vec<u16> = VALUE_NAME
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let mut hkey = HKEY::default();
    let open_res = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(subkey_w.as_ptr()),
            Some(0),
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if open_res.is_err() {
        return Err(format!("Could not open Windows Run key: {open_res:?}"));
    }

    let result = if enabled {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Could not resolve executable path: {e}"))?;
        let cmd = format_startup_command(&exe, minimized);
        let cmd_w: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes =
            unsafe { std::slice::from_raw_parts(cmd_w.as_ptr() as *const u8, cmd_w.len() * 2) };
        let wr = unsafe {
            RegSetValueExW(
                hkey,
                PCWSTR::from_raw(value_w.as_ptr()),
                Some(0),
                REG_SZ,
                Some(bytes),
            )
        };
        if wr.is_err() {
            Err(format!("Failed to write startup entry: {wr:?}"))
        } else {
            Ok(())
        }
    } else {
        let del = unsafe { RegDeleteValueW(hkey, PCWSTR::from_raw(value_w.as_ptr())) };
        if del.is_err() && del != ERROR_FILE_NOT_FOUND {
            Err(format!("Failed to remove startup entry: {del:?}"))
        } else {
            Ok(())
        }
    };

    unsafe {
        let _ = RegCloseKey(hkey);
    }
    result
}

#[cfg(not(windows))]
pub fn set_enabled(_enabled: bool, _minimized: bool) -> Result<(), String> {
    Err("Windows startup registration is only supported on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn formats_quoted_startup_command_with_minimized_flag() {
        let exe = PathBuf::from(r"C:\Program Files\Pulse Capture\pulse-capture-native.exe");
        assert_eq!(
            format_startup_command(&exe, true),
            r#""C:\Program Files\Pulse Capture\pulse-capture-native.exe" --minimized"#
        );
        assert_eq!(
            format_startup_command(&exe, false),
            r#""C:\Program Files\Pulse Capture\pulse-capture-native.exe""#
        );
    }
}
