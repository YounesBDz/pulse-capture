//! Official NVIDIA NVENC encoder via `rusty_nvenc` with zero-copy D3D11 texture input.
//!
//! Uses a small GPU-resident ring of BGRA `D3d11Texture` surfaces on the same NVIDIA
//! `ID3D11Device` as Windows.Graphics.Capture:
//! - Each captured WGC `ID3D11Texture2D` is copied GPU-to-GPU (`CopyResource`) into the
//!   next ring slot so WGC can recycle its frame pool immediately.
//! - NVENC registers each ring texture once and converts BGRA -> NV12 on-GPU during encode.
//! - `InputStats::host_bytes` stays strictly 0 (true zero-copy).

use rusty_nvenc::{
    ColorDescription, Config, D3d11Device, D3d11Texture, Encoder, InputStats, PictureType,
    PixelFormat, Preset, Profile, RateControl, TextureFrame, Tuning,
};
use windows::Win32::Graphics::Direct3D11::{D3D11_BOX, ID3D11Resource, ID3D11Texture2D};
use windows_core::Interface;

use crate::d3d11::D3d11Context;
use crate::encoder::{EncodedVideoPacket, EncoderPreset, VideoCodec, VideoEncoderConfig};
use crate::error::{CaptureError, Result};

const RING_SIZE: usize = 6;

/// Zero-copy NVENC H.264 / HEVC encoder backed by a D3D11 texture ring.
pub struct NvencD3d11Encoder {
    encoder: Encoder,
    nv_device: D3d11Device,
    d3d: D3d11Context,
    ring: Vec<D3d11Texture>,
    ring_cursor: usize,
    width: u32,
    height: u32,
    codec: VideoCodec,
}

impl NvencD3d11Encoder {
    /// Opens an NVENC H.264 or HEVC session on `d3d` with zero-copy BGRA texture input.
    pub fn new(d3d: &D3d11Context, cfg: &VideoEncoderConfig) -> Result<Self> {
        let width = cfg.width & !1;
        let height = cfg.height & !1;
        if width == 0 || height == 0 {
            return Err(CaptureError::InvalidConfig(
                "video dimensions must be >= 2x2".into(),
            ));
        }

        let nv_device = d3d.to_nvenc_device()?;

        let mut enc_cfg = match cfg.codec {
            VideoCodec::Hevc => Config::hevc(width, height),
            VideoCodec::H264 => Config::h264(width, height),
        };
        enc_cfg.pixel_format = PixelFormat::Bgra8;
        enc_cfg.color = Some(ColorDescription::BGRA_DESKTOP);
        // Use HighQuality tuning + P4 preset for smooth local recording (UltraLowLatency shrinks
        // VBV to 1 frame and causes visible motion judder during playback). Keep b_frames=0 for
        // deterministic CFR timestamps and zero decoder reorder stutter at 60/120 FPS.
        enc_cfg.preset = match cfg.preset {
            EncoderPreset::Performance => Preset::P2,
            EncoderPreset::Balanced => {
                if cfg.fps >= 90 {
                    Preset::P3
                } else {
                    Preset::P4
                }
            }
            EncoderPreset::Quality => Preset::P5,
        };
        enc_cfg.tuning = Tuning::HighQuality;
        enc_cfg.profile = match cfg.codec {
            VideoCodec::Hevc => Profile::Auto,
            VideoCodec::H264 => Profile::H264High,
        };
        enc_cfg.frame_rate = (cfg.fps.max(1), 1);
        enc_cfg.gop_length = Some((cfg.fps.max(1) * cfg.gop_seconds.max(1)).max(1));
        enc_cfg.b_frames = Some(0);
        enc_cfg.zero_reorder_delay = Some(true);
        enc_cfg.rate_control = RateControl::vbr(
            cfg.bitrate_bps,
            cfg.bitrate_bps.saturating_add(cfg.bitrate_bps / 2),
        );

        let (encoder, actual_codec) = match Encoder::with_d3d11(&enc_cfg, &nv_device) {
            Ok(enc) => (enc, cfg.codec),
            Err(hevc_err) if cfg.codec == VideoCodec::Hevc => {
                tracing::warn!(error = %hevc_err, "NVENC HEVC unavailable on this GPU; falling back to NVENC H.264");
                let mut h264_cfg = Config::h264(width, height);
                h264_cfg.pixel_format = enc_cfg.pixel_format;
                h264_cfg.color = enc_cfg.color;
                h264_cfg.preset = enc_cfg.preset;
                h264_cfg.tuning = enc_cfg.tuning;
                h264_cfg.profile = Profile::H264High;
                h264_cfg.frame_rate = enc_cfg.frame_rate;
                h264_cfg.gop_length = enc_cfg.gop_length;
                h264_cfg.b_frames = enc_cfg.b_frames;
                h264_cfg.zero_reorder_delay = enc_cfg.zero_reorder_delay;
                h264_cfg.rate_control = enc_cfg.rate_control;
                (
                    Encoder::with_d3d11(&h264_cfg, &nv_device)?,
                    VideoCodec::H264,
                )
            }
            Err(e) => return Err(e.into()),
        };

        let mut ring = Vec::with_capacity(RING_SIZE);
        for _ in 0..RING_SIZE {
            ring.push(nv_device.create_texture(PixelFormat::Bgra8, width, height)?);
        }

        Ok(Self {
            encoder,
            nv_device,
            d3d: d3d.clone(),
            ring,
            ring_cursor: 0,
            width,
            height,
            codec: actual_codec,
        })
    }

    pub fn codec(&self) -> VideoCodec {
        self.codec
    }

    /// Returns Annex-B SPS/PPS parameter sets needed by the MP4 muxer's `avcC` box.
    pub fn parameter_sets(&self) -> Result<Vec<u8>> {
        Ok(self.encoder.parameter_sets()?)
    }

    /// Returns zero-copy input statistics (`host_bytes` must be 0).
    pub fn input_stats(&self) -> InputStats {
        self.encoder.input_stats()
    }

    /// Copies `src_texture` GPU-to-GPU into the ring and encodes it with NVENC.
    pub fn encode_texture(
        &mut self,
        src_texture: &ID3D11Texture2D,
        pts_90k: u64,
        force_keyframe: bool,
    ) -> Result<Vec<EncodedVideoPacket>> {
        let slot_idx = self.ring_cursor;
        self.ring_cursor = (self.ring_cursor + 1) % self.ring.len();
        let dst_nv = &self.ring[slot_idx];

        // GPU-to-GPU copy from WGC capture surface into our persistent NVENC ring texture.
        // Using `CopySubresourceRegion` handles even-aligned cropping if monitor size is odd.
        let src_res: ID3D11Resource = src_texture.cast()?;
        // SAFETY: `dst_nv.as_raw()` is a live `ID3D11Texture2D` owned by `self.ring`.
        // We borrow it without taking ownership (`from_raw_borrowed`), then cast to `ID3D11Resource`.
        let dst_tex: ID3D11Texture2D = unsafe {
            ID3D11Texture2D::from_raw_borrowed(&dst_nv.as_raw())
                .ok_or_else(|| CaptureError::Pipeline("null D3D11 ring texture".into()))?
                .clone()
        };
        let dst_res: ID3D11Resource = dst_tex.cast()?;

        let src_box = D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: self.width,
            bottom: self.height,
            back: 1,
        };
        // SAFETY: Both resources belong to `self.d3d.device` (multithread-protected).
        unsafe {
            self.d3d.context.CopySubresourceRegion(
                &dst_res,
                0,
                0,
                0,
                0,
                &src_res,
                0,
                Some(&src_box),
            );
        }
        self.nv_device.flush();

        let mut tf = TextureFrame::new(dst_nv, pts_90k);
        tf.force_keyframe = force_keyframe;
        self.encoder.send_texture(&tf)?;

        let mut out = Vec::new();
        while let Some(pkt) = self.encoder.receive_packet()? {
            out.push(EncodedVideoPacket {
                is_keyframe: matches!(pkt.picture_type, PictureType::Idr | PictureType::I),
                pts_90k: pkt.pts,
                dts_90k: pkt.dts,
                data: pkt.data,
            });
        }
        Ok(out)
    }

    /// Flushes remaining frames from NVENC at end of recording.
    pub fn finish(&mut self) -> Result<Vec<EncodedVideoPacket>> {
        self.encoder.finish()?;
        let mut out = Vec::new();
        while let Some(pkt) = self.encoder.receive_packet()? {
            out.push(EncodedVideoPacket {
                is_keyframe: matches!(pkt.picture_type, PictureType::Idr | PictureType::I),
                pts_90k: pkt.pts,
                dts_90k: pkt.dts,
                data: pkt.data,
            });
        }
        Ok(out)
    }
}
