//! Persistent user settings for Pulse Capture.

use std::fs;
use std::path::PathBuf;

use directories::{ProjectDirs, UserDirs};
use serde::{Deserialize, Serialize};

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
    pub replay_enabled: bool,
    pub replay_seconds: u32,
    pub overlay_enabled: bool,
    pub overlay_position: String,
    pub theme: String,
    pub first_run_complete: bool,
    pub hotkeys: HotkeySettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        let default_dir = UserDirs::new()
            .and_then(|u| u.video_dir().map(|p| p.join("Pulse Capture")))
            .unwrap_or_else(|| PathBuf::from("PulseCapture"));
        Self {
            resolution: "Native".into(),
            fps: 60,
            codec: "H.264 (NVENC)".into(),
            bitrate_mbps: 16,
            audio_loopback: true,
            audio_mic: false,
            output_dir: default_dir.to_string_lossy().into_owned(),
            replay_enabled: false,
            replay_seconds: 120,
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
}
