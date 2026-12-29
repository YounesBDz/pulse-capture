//! Application navigation routes, settings categories, and library filter enums.

use crate::icons::Icon;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavRoute {
    Overview,
    CaptureStudio,
    Library,
    ClipEditor,
    AudioMixer,
    GameProfiles,
    Overlay,
    Settings,
}

impl NavRoute {
    pub fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::CaptureStudio => "Capture Studio",
            Self::Library => "Library",
            Self::ClipEditor => "Clip Editor",
            Self::AudioMixer => "Audio Mixer",
            Self::GameProfiles => "Game Profiles",
            Self::Overlay => "Overlay",
            Self::Settings => "Settings",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Overview => "Status, recent clips, and quick actions",
            Self::CaptureStudio => "Sources, encoding, instant replay, and live capture",
            Self::Library => "Recordings, screenshots, favorites, and Discord export",
            Self::ClipEditor => "Native timeline playback, bookmarks, and lossless trim",
            Self::AudioMixer => "Game, Discord voice, and microphone channels",
            Self::GameProfiles => "Per-game capture presets and auto-detection",
            Self::Overlay => "Floating multi-viewport HUD and telemetry",
            Self::Settings => "Video, audio, hotkeys, storage, and application preferences",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Overview => Icon::Home,
            Self::CaptureStudio => Icon::Capture,
            Self::Library => Icon::Gallery,
            Self::ClipEditor => Icon::Scissors,
            Self::AudioMixer => Icon::Sliders,
            Self::GameProfiles => Icon::Gamepad,
            Self::Overlay => Icon::Overlay,
            Self::Settings => Icon::Settings,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsCategory {
    Video,
    Audio,
    Hotkeys,
    Storage,
    Overlay,
    Appearance,
    General,
}

impl SettingsCategory {
    pub const ALL: [Self; 7] = [
        Self::Video,
        Self::Audio,
        Self::Hotkeys,
        Self::Storage,
        Self::Overlay,
        Self::Appearance,
        Self::General,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Hotkeys => "Hotkeys",
            Self::Storage => "Storage",
            Self::Overlay => "Overlay",
            Self::Appearance => "Appearance",
            Self::General => "General",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryMediaFilter {
    All,
    Video,
    Screenshot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryViewMode {
    Grid,
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryDateFilter {
    AllTime,
    Today,
    Last7Days,
    Last30Days,
}

impl LibraryDateFilter {
    pub const ALL: [Self; 4] = [
        Self::AllTime,
        Self::Today,
        Self::Last7Days,
        Self::Last30Days,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::AllTime => "All Time",
            Self::Today => "Today",
            Self::Last7Days => "Last 7 Days",
            Self::Last30Days => "Last 30 Days",
        }
    }

    pub fn max_age_ms(self) -> Option<u64> {
        match self {
            Self::AllTime => None,
            Self::Today => Some(24 * 60 * 60 * 1000),
            Self::Last7Days => Some(7 * 24 * 60 * 60 * 1000),
            Self::Last30Days => Some(30 * 24 * 60 * 60 * 1000),
        }
    }
}
