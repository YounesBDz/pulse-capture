//! Pulse Capture v0.3.0 core multimedia library (100% Pure Rust, Windows / macOS / Linux).

#[cfg(windows)]
pub mod audio;
#[cfg(windows)]
pub mod capture;
pub mod clock;
pub mod compress;
#[cfg(windows)]
pub mod d3d11;
#[cfg(windows)]
pub mod encoder;
#[cfg(windows)]
pub mod engine;
pub mod error;
#[cfg(windows)]
pub mod fmp4;
pub mod gallery;
#[cfg(windows)]
pub mod muxer;
#[cfg(windows)]
pub mod replay;
pub mod settings;
pub mod sync;
pub mod telemetry;
pub mod trim;

#[cfg(not(windows))]
mod unix_backend;
#[cfg(not(windows))]
pub use unix_backend::{audio, capture, d3d11, engine};
