//! Native Windows clipboard file copy (`CF_HDROP`) so users can press `Ctrl+V` straight into
//! Discord, Telegram, WhatsApp, or File Explorer without hunting for files.

use std::path::Path;

/// Copies a file path onto the OS clipboard as a draggable file (`CF_HDROP` on Windows).
#[cfg(windows)]
pub fn copy_file_to_clipboard(path: &Path) -> Result<(), String> {
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{
        GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    use windows::Win32::UI::Shell::DROPFILES;

    const CF_HDROP: u32 = 15;

    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    // Strip extended-length `\\?\` prefix so Discord / Explorer accept the pasted path cleanly.
    let s = abs.to_string_lossy();
    let clean = s.strip_prefix(r"\\?\").unwrap_or(&s);
    if !Path::new(clean).exists() {
        return Err("File no longer exists on disk".into());
    }

    let wide: Vec<u16> = clean
        .encode_utf16()
        .chain(std::iter::once(0))
        .chain(std::iter::once(0))
        .collect();
    let header_size = std::mem::size_of::<DROPFILES>();
    let total_bytes = header_size + wide.len() * 2;

    unsafe {
        let hmem: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total_bytes)
            .map_err(|e| format!("GlobalAlloc failed: {e}"))?;
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            let _ = GlobalFree(Some(hmem));
            return Err("GlobalLock returned null".into());
        }
        let df = DROPFILES {
            pFiles: header_size as u32,
            pt: Default::default(),
            fNC: false.into(),
            fWide: true.into(),
        };
        std::ptr::copy_nonoverlapping(&df as *const DROPFILES as *const u8, ptr, header_size);
        std::ptr::copy_nonoverlapping(
            wide.as_ptr() as *const u8,
            ptr.add(header_size),
            wide.len() * 2,
        );
        let _ = GlobalUnlock(hmem);

        if OpenClipboard(None).is_err() {
            let _ = GlobalFree(Some(hmem));
            return Err("Could not open Windows clipboard (in use by another app)".into());
        }
        let _ = EmptyClipboard();
        let set_res = SetClipboardData(CF_HDROP, Some(HANDLE(hmem.0)));
        let _ = CloseClipboard();

        if set_res.is_err() {
            let _ = GlobalFree(Some(hmem));
            return Err(format!("SetClipboardData failed: {set_res:?}"));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn copy_file_to_clipboard(_path: &Path) -> Result<(), String> {
    Err("File clipboard copy is currently implemented for Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_copy_rejects_missing_file_cleanly() {
        let res = copy_file_to_clipboard(Path::new("Z:\\definitely_missing_pulse_clip_9999.mp4"));
        assert!(res.is_err());
    }
}
