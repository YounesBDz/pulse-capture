//! Persistent user settings for Pulse Capture.

use std::fs;
use std::path::PathBuf;

use directories::{ProjectDirs, UserDirs};
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
#[cfg(windows)]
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
    #[serde(default = "default_bookmark_hotkey")]
    pub bookmark: String,
}

fn default_bookmark_hotkey() -> String {
    "Alt+M".into()
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            toggle_record: "Alt+F9".into(),
            save_replay: "Alt+F10".into(),
            screenshot: "Alt+F1".into(),
            toggle_overlay: "Alt+Z".into(),
            bookmark: "Alt+M".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GameProfile {
    pub name: String,
    pub exe_name: String,
    pub fps: u32,
    pub bitrate_mbps: u32,
    pub video_codec: String, // "h264" | "hevc"
    pub replay_seconds: u32,
    pub game_audio_only: bool,
    pub discord_audio_track: bool,
    pub separate_audio_tracks: bool,
    #[serde(default = "default_true")]
    pub auto_apply: bool,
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
    #[serde(default)]
    pub output_audio_device_id: Option<String>,
    #[serde(default)]
    pub mic_audio_device_id: Option<String>,
    #[serde(default)]
    pub auto_replay_on_game: bool,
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
    #[serde(default)]
    pub start_with_windows: bool,
    #[serde(default = "default_true")]
    pub start_minimized_to_tray: bool,
    #[serde(default)]
    pub auto_start_replay: bool,
    #[serde(default = "default_true")]
    pub desktop_capture_enabled: bool,
    #[serde(default = "default_true")]
    pub notification_sounds: bool,
    #[serde(default = "default_true")]
    pub overlay_show_fps: bool,
    #[serde(default = "default_overlay_fps_mode")]
    pub overlay_fps_mode: String, // "capture" | "game_etw"
    #[serde(default)]
    pub separate_audio_tracks: bool,
    #[serde(default = "default_volume_pct")]
    pub system_volume_pct: u32,
    #[serde(default = "default_volume_pct")]
    pub mic_volume_pct: u32,
    #[serde(default)]
    pub mic_noise_gate: bool,
    #[serde(default = "default_video_codec")]
    pub video_codec: String, // "h264" | "hevc"
    #[serde(default = "default_encoder_preference")]
    pub encoder_preference: String, // "auto" | "nvenc" | "hw_mf" | "software"
    #[serde(default = "default_encoder_preset")]
    pub encoder_preset: String, // "performance" | "balanced" | "quality"
    #[serde(default = "default_true")]
    pub crash_safe_fmp4: bool,
    #[serde(default)]
    pub game_audio_only: bool,
    #[serde(default = "default_true")]
    pub per_game_subfolders: bool,
    #[serde(default)]
    pub max_storage_gb: u32,
    #[serde(default)]
    pub favorite_clips: Vec<String>,
    #[serde(default)]
    pub discord_audio_track: bool,
    #[serde(default = "default_volume_pct")]
    pub discord_volume_pct: u32,
    #[serde(default)]
    pub overlay_show_telemetry: bool,
    #[serde(default)]
    pub game_profiles: Vec<GameProfile>,
}

fn default_true() -> bool {
    true
}

fn default_volume_pct() -> u32 {
    100
}

fn default_video_codec() -> String {
    "h264".into()
}

fn default_encoder_preference() -> String {
    "auto".into()
}

fn default_encoder_preset() -> String {
    "balanced".into()
}

fn default_overlay_fps_mode() -> String {
    "capture".into()
}

fn default_capture_mode() -> String {
    "fullscreen".into()
}

fn default_replay_dir() -> String {
    UserDirs::new()
        .and_then(|u| {
            u.video_dir()
                .map(|p| p.join("Pulse Capture").join("Replays"))
        })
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
            codec: "H.264 (Auto: NVENC / HW / SW)".into(),
            bitrate_mbps: 16,
            audio_loopback: true,
            audio_mic: false,
            output_audio_device_id: None,
            mic_audio_device_id: None,
            auto_replay_on_game: false,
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
            start_with_windows: false,
            start_minimized_to_tray: true,
            auto_start_replay: false,
            desktop_capture_enabled: true,
            notification_sounds: true,
            overlay_show_fps: true,
            overlay_fps_mode: "capture".into(),
            separate_audio_tracks: false,
            system_volume_pct: 100,
            mic_volume_pct: 100,
            mic_noise_gate: false,
            video_codec: "h264".into(),
            encoder_preference: "auto".into(),
            encoder_preset: "balanced".into(),
            crash_safe_fmp4: true,
            game_audio_only: false,
            per_game_subfolders: true,
            max_storage_gb: 0,
            favorite_clips: Vec::new(),
            discord_audio_track: false,
            discord_volume_pct: 100,
            overlay_show_telemetry: false,
            game_profiles: Vec::new(),
        }
    }
}

impl AppSettings {
    pub fn config_path() -> PathBuf {
        ProjectDirs::from("com", "PulseCapture", "PulseCapture")
            .map(|d| d.config_dir().join("settings.json"))
            .unwrap_or_else(|| PathBuf::from("pulse-capture-settings.json"))
    }

    /// Clamps and validates all user settings so corrupt/manual JSON edits never break capture.
    pub fn sanitized(mut self) -> Self {
        let def = Self::default();
        self.fps = self.fps.clamp(15, 240);
        self.bitrate_mbps = self.bitrate_mbps.clamp(2, 100);
        self.replay_seconds = self.replay_seconds.clamp(30, 1200);
        self.system_volume_pct = self.system_volume_pct.min(200);
        self.mic_volume_pct = self.mic_volume_pct.min(200);
        self.discord_volume_pct = self.discord_volume_pct.min(200);
        self.max_storage_gb = self.max_storage_gb.min(2000);
        if !matches!(self.resolution.as_str(), "Native" | "1080p" | "720p") {
            self.resolution = def.resolution;
        }
        if !matches!(
            self.capture_mode.as_str(),
            "fullscreen" | "display" | "window"
        ) {
            self.capture_mode = def.capture_mode;
        }
        if !matches!(
            self.overlay_position.as_str(),
            "top-right" | "top-left" | "bottom-right" | "bottom-left"
        ) {
            self.overlay_position = def.overlay_position;
        }
        if !matches!(self.theme.as_str(), "dark" | "light") {
            self.theme = def.theme;
        }
        if !matches!(self.overlay_fps_mode.as_str(), "capture" | "game_etw") {
            self.overlay_fps_mode = def.overlay_fps_mode;
        }
        if !matches!(self.video_codec.as_str(), "h264" | "hevc") {
            self.video_codec = def.video_codec;
        }
        if self.output_dir.trim().is_empty() {
            self.output_dir = def.output_dir;
        }
        if self.replay_output_dir.trim().is_empty() {
            self.replay_output_dir = def.replay_output_dir;
        }
        self
    }

    pub fn load_from_path(path: &std::path::Path) -> Self {
        if let Ok(raw) = fs::read_to_string(path)
            && let Ok(parsed) = serde_json::from_str::<Self>(&raw)
        {
            return parsed.sanitized();
        }
        Self::default()
    }

    pub fn load() -> Self {
        Self::load_from_path(&Self::config_path())
    }

    pub fn save_to_path(&self, path: &std::path::Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let clean = self.clone().sanitized();
        let json = serde_json::to_string_pretty(&clean)
            .map_err(|e| crate::error::CaptureError::InvalidConfig(e.to_string()))?;
        fs::write(path, json)?;
        Ok(())
    }

    pub fn save(&self) -> Result<()> {
        self.save_to_path(&Self::config_path())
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

/// Opens the native OS folder picker dialog and returns the chosen path.
#[cfg(windows)]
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

/// Opens the native macOS folder picker via AppleScript (`osascript`).
#[cfg(target_os = "macos")]
pub fn pick_folder_dialog(title: &str) -> Option<String> {
    let safe_title = title.replace('"', "'");
    let script = format!("POSIX path of (choose folder with prompt \"{safe_title}\")");
    let out = std::process::Command::new("osascript")
        .args(["-e", &script])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if path.is_empty() { None } else { Some(path) }
}

/// Opens the native Linux folder picker via `zenity` or `kdialog`.
#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn pick_folder_dialog(title: &str) -> Option<String> {
    if let Ok(out) = std::process::Command::new("zenity")
        .args(["--file-selection", "--directory", "--title", title])
        .output()
        && out.status.success()
    {
        let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !path.is_empty() {
            return Some(path);
        }
    }
    if let Ok(out) = std::process::Command::new("kdialog")
        .args(["--getexistingdirectory", ".", "--title", title])
        .output()
        && out.status.success()
    {
        let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !path.is_empty() {
            return Some(path);
        }
    }
    None
}
