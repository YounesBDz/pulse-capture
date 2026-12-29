//! Universal video encoder abstraction:
//! 1. NVIDIA NVENC zero-copy D3D11 (preferred on x86_64 NVIDIA GPUs)
//! 2. Windows Media Foundation Hardware H.264 (AMD AMF / Intel Quick Sync / ARM64 HW)
//! 3. Windows Media Foundation Software H.264 (works on any Windows 10/11 PC / VM)

pub mod mf_h264;
#[cfg(target_arch = "x86_64")]
pub mod nvenc;

use std::sync::atomic::{AtomicBool, Ordering};

use tracing::info;
#[cfg(target_arch = "x86_64")]
use tracing::warn;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;

static DISABLE_HW_ENCODERS: AtomicBool = AtomicBool::new(false);

/// Forces hardware encoders (NVENC / AMF / QSV) off so Software H.264 is used.
pub fn set_disable_hw_encoders(disabled: bool) {
    DISABLE_HW_ENCODERS.store(disabled, Ordering::Relaxed);
}

/// Returns true if hardware encoders were disabled via CLI flag or `PULSE_CAPTURE_DISABLE_HW_ENC=1`.
pub fn hw_encoders_disabled() -> bool {
    if DISABLE_HW_ENCODERS.load(Ordering::Relaxed) {
        return true;
    }
    matches!(
        std::env::var("PULSE_CAPTURE_DISABLE_HW_ENC").as_deref(),
        Ok("1") | Ok("true") | Ok("TRUE") | Ok("yes")
    )
}

use crate::d3d11::D3d11Context;
#[cfg(target_arch = "x86_64")]
use crate::d3d11::GpuVendor;
use crate::encoder::mf_h264::MfH264Encoder;
#[cfg(target_arch = "x86_64")]
use crate::encoder::nvenc::NvencD3d11Encoder;
use crate::error::Result;

/// Encoded compressed video packet ready for muxing or Instant Replay buffering.
#[derive(Debug, Clone)]
pub struct EncodedVideoPacket {
    /// Annex-B H.264 / HEVC bitstream bytes.
    pub data: Vec<u8>,
    /// Presentation timestamp in 90 kHz timescale.
    pub pts_90k: u64,
    /// Decode timestamp in 90 kHz timescale.
    pub dts_90k: i64,
    /// Whether this packet is an IDR keyframe.
    pub is_keyframe: bool,
}

/// Supported video codecs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoCodec {
    H264,
    Hevc,
}

impl VideoCodec {
    pub fn from_setting(s: &str) -> Self {
        if s.eq_ignore_ascii_case("hevc") || s.eq_ignore_ascii_case("h265") {
            Self::Hevc
        } else {
            Self::H264
        }
    }
}

/// Configuration for the video encoder.
#[derive(Debug, Clone)]
pub struct VideoEncoderConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_bps: u32,
    pub gop_seconds: u32,
    pub codec: VideoCodec,
}

impl Default for VideoEncoderConfig {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 60,
            bitrate_bps: 16_000_000,
            gop_seconds: 2,
            codec: VideoCodec::H264,
        }
    }
}

/// Universal video encoder that automatically picks the best backend for any Windows PC.
pub enum UniversalVideoEncoder {
    #[cfg(target_arch = "x86_64")]
    Nvenc(Box<NvencD3d11Encoder>),
    MediaFoundation(Box<MfH264Encoder>),
}

impl UniversalVideoEncoder {
    /// Opens NVENC zero-copy on NVIDIA x64 GPUs, falling back automatically to Media Foundation
    /// Hardware (AMD AMF / Intel Quick Sync / ARM64) and then Microsoft Software H.264 on any PC.
    pub fn new(d3d: &D3d11Context, cfg: &VideoEncoderConfig) -> Result<Self> {
        let hw_disabled = hw_encoders_disabled();

        #[cfg(target_arch = "x86_64")]
        if !hw_disabled && d3d.adapter_info.vendor == GpuVendor::Nvidia {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                NvencD3d11Encoder::new(d3d, cfg)
            })) {
                Ok(Ok(enc)) => {
                    info!(gpu = %d3d.adapter_info.name, "Selected NVIDIA NVENC Zero-Copy D3D11 encoder");
                    return Ok(Self::Nvenc(Box::new(enc)));
                }
                Ok(Err(e)) => {
                    warn!(error = %e, "NVENC unavailable on this NVIDIA GPU; falling back to Media Foundation H.264");
                }
                Err(_) => {
                    warn!("NVENC initialization panicked; falling back to Media Foundation H.264");
                }
            }
        }

        let mf = MfH264Encoder::new_with_mode(d3d, cfg, !hw_disabled)?;
        info!(
            gpu = %d3d.adapter_info.name,
            hardware = mf.is_hardware(),
            codec = ?mf.actual_codec(),
            hw_disabled,
            "Selected Windows Media Foundation encoder"
        );
        Ok(Self::MediaFoundation(Box::new(mf)))
    }

    pub fn actual_codec(&self) -> VideoCodec {
        match self {
            #[cfg(target_arch = "x86_64")]
            Self::Nvenc(e) => e.codec(),
            Self::MediaFoundation(mf) => mf.actual_codec(),
        }
    }

    pub fn backend_label(&self) -> &'static str {
        match self {
            #[cfg(target_arch = "x86_64")]
            Self::Nvenc(e) if e.codec() == VideoCodec::Hevc => "NVENC Zero-Copy (HEVC / H.265)",
            #[cfg(target_arch = "x86_64")]
            Self::Nvenc(_) => "NVENC Zero-Copy (H.264)",
            Self::MediaFoundation(mf)
                if mf.is_hardware() && mf.actual_codec() == VideoCodec::Hevc =>
            {
                "Hardware HEVC (AMF/QSV/ARM)"
            }
            Self::MediaFoundation(mf) if mf.is_hardware() => "Hardware H.264 (AMF/QSV/ARM)",
            Self::MediaFoundation(_) => "Software H.264",
        }
    }

    pub fn parameter_sets(&self) -> Result<Vec<u8>> {
        match self {
            #[cfg(target_arch = "x86_64")]
            Self::Nvenc(e) => e.parameter_sets(),
            Self::MediaFoundation(e) => Ok(e.parameter_sets()),
        }
    }

    pub fn host_bytes(&self) -> u64 {
        match self {
            #[cfg(target_arch = "x86_64")]
            Self::Nvenc(e) => e.input_stats().host_bytes,
            Self::MediaFoundation(e) => e.host_bytes(),
        }
    }

    pub fn registrations(&self) -> u64 {
        match self {
            #[cfg(target_arch = "x86_64")]
            Self::Nvenc(e) => e.input_stats().registrations,
            Self::MediaFoundation(_) => 0,
        }
    }

    pub fn encode_texture(
        &mut self,
        src_texture: &ID3D11Texture2D,
        pts_90k: u64,
        #[allow(unused_variables)] force_keyframe: bool,
    ) -> Result<Vec<EncodedVideoPacket>> {
        match self {
            #[cfg(target_arch = "x86_64")]
            Self::Nvenc(e) => e.encode_texture(src_texture, pts_90k, force_keyframe),
            Self::MediaFoundation(e) => e.encode_texture(src_texture, pts_90k),
        }
    }

    pub fn finish(&mut self, last_pts_90k: u64) -> Result<Vec<EncodedVideoPacket>> {
        match self {
            #[cfg(target_arch = "x86_64")]
            Self::Nvenc(e) => e.finish(),
            Self::MediaFoundation(e) => e.finish(last_pts_90k),
        }
    }
}
