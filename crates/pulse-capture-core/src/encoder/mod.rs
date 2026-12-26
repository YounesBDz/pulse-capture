//! Video encoder abstraction (Milestone 1: NVENC zero-copy D3D11; Milestone 2+: AMF, QSV, SW).

pub mod nvenc;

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

/// Configuration for the hardware video encoder.
#[derive(Debug, Clone)]
pub struct VideoEncoderConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_bps: u32,
    pub gop_seconds: u32,
}

impl Default for VideoEncoderConfig {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 60,
            bitrate_bps: 16_000_000,
            gop_seconds: 2,
        }
    }
}
