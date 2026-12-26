//! Persistent user settings for Pulse Capture.

use std::fs;
use std::path::PathBuf;

use directories::{ProjectDirs, UserDirs};
use serde::{Deserialize, Serialize};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
};

use crate::error::Result;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeySettings {
    pub toggle_record: String,
    pub save_replay: String,
    pub screenshot: String,
    pub toggle_overlay: String,
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            toggle_record: "Alt+F9".into(),
            save_replay: "Alt+F10".into(),
            screenshot: "Alt+F1".into(),
            toggle_overlay: "Alt+Z".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub resolution: String,
    pub fps: u32,
    pub codec: String,
    pub bitrate_mbps: u32,
    pub audio_loopback: bool,
    pub audio_mic: bool,
    pub output_dir: String,
    #[serde(default = "default_capture_mode")]
    pub capture_mode: String, // "fullscreen" | "display" | "window"
    #[serde(default)]
    pub monitor_index: usize,
    #[serde(default)]
    pub window_hwnd: Option<isize>,
    #[serde(default)]
    pub window_title: Option<String>,
    pub replay_enabled: bool,
    pub replay_seconds: u32,
    #[serde(default = "default_replay_dir")]
    pub replay_output_dir: String,
    pub overlay_enabled: bool,
    pub overlay_position: String,
    pub theme: String,
    pub first_run_complete: bool,
    pub hotkeys: HotkeySettings,
}

fn default_capture_mode() -> String {
    "fullscreen".into()
}

fn default_replay_dir() -> String {
    UserDirs::new()
        .and_then(|u| u.video_dir().map(|p| p.join("Pulse Capture").join("Replays")))
        .unwrap_or_else(|| PathBuf::from("PulseCapture/Replays"))
        .to_string_lossy()
        .into_owned()
}

impl Default for AppSettings {
    fn default() -> Self {
        let default_dir = UserDirs::new()
            .and_then(|u| u.video_dir().map(|p| p.join("Pulse Capture")))
            .unwrap_or_else(|| PathBuf::from("PulseCapture"));
        let replay_dir = default_dir.join("Replays");
        Self {
            resolution: "Native".into(),
            fps: 60,
            codec: "H.264 (NVENC)".into(),
            bitrate_mbps: 16,
            audio_loopback: true,
            audio_mic: false,
            output_dir: default_dir.to_string_lossy().into_owned(),
            capture_mode: "fullscreen".into(),
            monitor_index: 0,
            window_hwnd: None,
            window_title: None,
            replay_enabled: false,
            replay_seconds: 120,
            replay_output_dir: replay_dir.to_string_lossy().into_owned(),
            overlay_enabled: true,
            overlay_position: "top-right".into(),
            theme: "dark".into(),
            first_run_complete: false,
            hotkeys: HotkeySettings::default(),
        }
    }
}

impl AppSettings {
    pub fn config_path() -> PathBuf {
        ProjectDirs::from("com", "PulseCapture", "PulseCapture")
            .map(|d| d.config_dir().join("settings.json"))
            .unwrap_or_else(|| PathBuf::from("pulse-capture-settings.json"))
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = fs::read_to_string(&path)
            && let Ok(parsed) = serde_json::from_str::<Self>(&raw)
        {
            return parsed;
        }
        Self::default()
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| crate::error::CaptureError::InvalidConfig(e.to_string()))?;
        fs::write(path, json)?;
        Ok(())
    }

    pub fn ensure_output_dir(&self) -> Result<PathBuf> {
        let dir = PathBuf::from(&self.output_dir);
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    pub fn ensure_replay_dir(&self) -> Result<PathBuf> {
        let target = if self.replay_output_dir.trim().is_empty() {
            PathBuf::from(&self.output_dir)
        } else {
            PathBuf::from(&self.replay_output_dir)
        };
        fs::create_dir_all(&target)?;
        Ok(target)
    }
}

/// Opens the native Windows folder picker dialog on an STA thread and returns the chosen path.
pub fn pick_folder_dialog(title: &str) -> Option<String> {
    let title_wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    std::thread::spawn(move || {
        // SAFETY: STA COM initialization required for `FileOpenDialog`.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let should_uninit = hr.is_ok();

        let result = (|| -> Option<String> {
            let dialog: IFileOpenDialog =
                unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()? };
            unsafe {
                let opts = dialog.GetOptions().ok()?;
                dialog
                    .SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
                    .ok()?;
                let _ = dialog.SetTitle(windows_core::PCWSTR(title_wide.as_ptr()));
                dialog.Show(None).ok()?;
                let item = dialog.GetResult().ok()?;
                let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
                let path = pwstr.to_string().ok();
                CoTaskMemFree(Some(pwstr.0 as *const _));
                path
            }
        })();

        if should_uninit {
            // SAFETY: Matches `CoInitializeEx` above.
            unsafe { CoUninitialize() };
        }
        result
    })
    .join()
    .ok()
    .flatten()
}
