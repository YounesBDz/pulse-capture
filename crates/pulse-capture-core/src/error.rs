use thiserror::Error;

/// Top-level error type for Pulse Capture core operations.
#[derive(Debug, Error)]
pub enum CaptureError {
    #[cfg(windows)]
    #[error("Windows API error: {0}")]
    Windows(#[from] windows_core::Error),

    #[cfg(all(windows, target_arch = "x86_64"))]
    #[error("NVENC encoder error: {0}")]
    Nvenc(#[from] rusty_nvenc::Error),

    #[error("MP4 muxer error: {0}")]
    Mp4(#[from] mp4::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("No NVIDIA GPU adapter found for Direct3D 11")]
    NoNvidiaAdapter,

    #[error("No monitor found at index {0}")]
    MonitorNotFound(usize),

    #[error("Invalid configuration: {0}")]
    InvalidConfig(String),

    #[error("Audio pipeline error: {0}")]
    Audio(String),

    #[error("Media Foundation AAC encoder error: {0}")]
    Aac(String),

    #[error("Capture pipeline error: {0}")]
    Pipeline(String),
}

pub type Result<T> = std::result::Result<T, CaptureError>;
