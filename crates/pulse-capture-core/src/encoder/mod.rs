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

/// User-selectable encoder backend preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncoderPreference {
    Auto,
    Nvenc,
    HardwareMf,
    Software,
}

impl EncoderPreference {
    pub fn from_setting(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "nvenc" => Self::Nvenc,
            "hw_mf" | "amf" | "qsv" | "mf_hw" => Self::HardwareMf,
            "software" | "sw" | "cpu" => Self::Software,
            _ => Self::Auto,
        }
    }
}

/// Quality vs. speed preset for hardware/software encoders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncoderPreset {
    Performance,
    Balanced,
    Quality,
}

impl EncoderPreset {
    pub fn from_setting(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "performance" | "fast" => Self::Performance,
            "quality" | "hq" => Self::Quality,
            _ => Self::Balanced,
        }
    }
}

/// Real hardware encoder probe report discovered via Windows Media Foundation (`MFTEnumEx`).
#[derive(Debug, Clone, Default)]
pub struct EncoderProbeReport {
    pub hw_h264_mft: bool,
    pub hw_hevc_mft: bool,
    pub hw_av1_mft: bool,
    pub sw_h264_mft: bool,
}

/// Queries Windows Media Foundation (`MFTEnumEx`) for hardware H.264, HEVC, and AV1 MFTs.
pub fn probe_available_encoders() -> EncoderProbeReport {
    use windows::Win32::Media::MediaFoundation::{
        IMFActivate, MF_VERSION, MFMediaType_Video, MFSTARTUP_NOSOCKET, MFShutdown, MFStartup,
        MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_SORTANDFILTER,
        MFT_ENUM_FLAG_SYNCMFT, MFT_REGISTER_TYPE_INFO, MFTEnumEx, MFVideoFormat_AV1,
        MFVideoFormat_H264, MFVideoFormat_HEVC,
    };
    use windows::Win32::System::Com::CoTaskMemFree;

    let mf_ok = unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) }.is_ok();
    if !mf_ok {
        return EncoderProbeReport::default();
    }

    let has_mft = |subtype: windows_core::GUID, hw: bool| -> bool {
        let out_info = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: subtype,
        };
        let flags = if hw {
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER
        } else {
            MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER
        };
        let mut raw: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count: u32 = 0;
        let ok = unsafe {
            MFTEnumEx(
                MFT_CATEGORY_VIDEO_ENCODER,
                flags,
                None,
                Some(&out_info),
                &mut raw,
                &mut count,
            )
        }
        .is_ok();
        if !raw.is_null() {
            unsafe {
                let slice = std::slice::from_raw_parts_mut(raw, count as usize);
                for slot in slice.iter_mut() {
                    let _ = slot.take();
                }
                CoTaskMemFree(Some(raw as *const _));
            }
        }
        ok && count > 0
    };

    let report = EncoderProbeReport {
        hw_h264_mft: has_mft(MFVideoFormat_H264, true),
        hw_hevc_mft: has_mft(MFVideoFormat_HEVC, true),
        hw_av1_mft: has_mft(MFVideoFormat_AV1, true),
        sw_h264_mft: has_mft(MFVideoFormat_H264, false),
    };

    unsafe {
        let _ = MFShutdown();
    }
    report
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
    pub preference: EncoderPreference,
    pub preset: EncoderPreset,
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
            preference: EncoderPreference::Auto,
            preset: EncoderPreset::Balanced,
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
    /// Hardware (AMD AMF / Intel Quick Sync / ARM64) and then Microsoft Software H.264 on any PC,
    /// respecting the user's `EncoderPreference`.
    pub fn new(d3d: &D3d11Context, cfg: &VideoEncoderConfig) -> Result<Self> {
        let hw_disabled = hw_encoders_disabled() || cfg.preference == EncoderPreference::Software;
        let try_nvenc = !hw_disabled
            && matches!(
                cfg.preference,
                EncoderPreference::Auto | EncoderPreference::Nvenc
            );

        #[cfg(target_arch = "x86_64")]
        if try_nvenc && d3d.adapter_info.vendor == GpuVendor::Nvidia {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                NvencD3d11Encoder::new(d3d, cfg)
            })) {
                Ok(Ok(enc)) => {
                    info!(gpu = %d3d.adapter_info.name, preset = ?cfg.preset, "Selected NVIDIA NVENC Zero-Copy D3D11 encoder");
                    return Ok(Self::Nvenc(Box::new(enc)));
                }
                Ok(Err(e)) => {
                    warn!(error = %e, "NVENC unavailable on this NVIDIA GPU; falling back to Media Foundation");
                }
                Err(_) => {
                    warn!("NVENC initialization panicked; falling back to Media Foundation");
                }
            }
        }

        let mf = MfH264Encoder::new_with_mode(d3d, cfg, !hw_disabled)?;
        info!(
            gpu = %d3d.adapter_info.name,
            hardware = mf.is_hardware(),
            codec = ?mf.actual_codec(),
            preference = ?cfg.preference,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoder_preference_and_preset_parse_safely() {
        assert_eq!(
            EncoderPreference::from_setting("auto"),
            EncoderPreference::Auto
        );
        assert_eq!(
            EncoderPreference::from_setting("nvenc"),
            EncoderPreference::Nvenc
        );
        assert_eq!(
            EncoderPreference::from_setting("hw_mf"),
            EncoderPreference::HardwareMf
        );
        assert_eq!(
            EncoderPreference::from_setting("software"),
            EncoderPreference::Software
        );
        assert_eq!(
            EncoderPreference::from_setting("unknown"),
            EncoderPreference::Auto
        );

        assert_eq!(
            EncoderPreset::from_setting("performance"),
            EncoderPreset::Performance
        );
        assert_eq!(
            EncoderPreset::from_setting("balanced"),
            EncoderPreset::Balanced
        );
        assert_eq!(
            EncoderPreset::from_setting("quality"),
            EncoderPreset::Quality
        );
        assert_eq!(
            EncoderPreset::from_setting("invalid"),
            EncoderPreset::Balanced
        );
    }

    #[test]
    fn mf_encoder_probe_runs_without_panicking() {
        let report = probe_available_encoders();
        // Every Windows 10/11 system ships with at least Microsoft's Software H.264 MFT or HW MFT.
        assert!(report.sw_h264_mft || report.hw_h264_mft);
    }
}
