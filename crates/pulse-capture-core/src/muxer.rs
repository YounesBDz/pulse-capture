//! MP4 muxer combining H.264 (NVENC Annex-B -> AVCC) and AAC-LC (Media Foundation) tracks.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use mp4::{
    AacConfig, AudioObjectType, AvcConfig, Bytes, ChannelConfig, MediaConfig, Mp4Config,
    Mp4Sample, Mp4Writer, SampleFreqIndex, TrackConfig, TrackType,
};

use crate::audio::aac::{AAC_BITRATE_BPS, EncodedAudioPacket};
use crate::encoder::EncodedVideoPacket;
use crate::error::{CaptureError, Result};

const VIDEO_TRACK_ID: u32 = 1;
const AUDIO_TRACK_ID: u32 = 2;
const MIC_AUDIO_TRACK_ID: u32 = 3;
const VIDEO_TIMESCALE: u32 = 90_000;
const AUDIO_TIMESCALE: u32 = 48_000;

/// Stateful MP4 muxer that buffers 1 video frame so each VFR frame gets its exact QPC duration,
/// supporting 0, 1 (mixed), or 2 (separate System + Mic) 48 kHz stereo AAC-LC audio tracks.
pub struct PulseMp4Muxer {
    writer: Mp4Writer<BufWriter<File>>,
    pending_video: Option<EncodedVideoPacket>,
    default_frame_dur_90k: u32,
    pub total_video_90k: u64,
    pub total_audio_48k: u64,
    pub total_mic_audio_48k: u64,
    audio_track_count: u8,
}

impl PulseMp4Muxer {
    /// Creates an MP4 file with an H.264 video track and an optional 48 kHz stereo AAC-LC track.
    pub fn create(
        path: &Path,
        width: u16,
        height: u16,
        fps: u32,
        annexb_sps_pps: &[u8],
        enable_audio: bool,
    ) -> Result<Self> {
        Self::create_with_audio_tracks(
            path,
            width,
            height,
            fps,
            annexb_sps_pps,
            if enable_audio { 1 } else { 0 },
        )
    }

    /// Creates an MP4 file with an H.264 video track and `audio_track_count` (`0`, `1`, or `2`)
    /// stereo 48 kHz AAC-LC tracks (Track 2 = System/Game, Track 3 = Microphone).
    pub fn create_with_audio_tracks(
        path: &Path,
        width: u16,
        height: u16,
        fps: u32,
        annexb_sps_pps: &[u8],
        audio_track_count: u8,
    ) -> Result<Self> {
        let (sps, pps) = extract_sps_pps(annexb_sps_pps)?;
        let tracks = audio_track_count.min(2);

        let file = File::create(path)?;
        let buf = BufWriter::with_capacity(256 * 1024, file);

        let mp4_cfg = Mp4Config {
            major_brand: "isom".parse()?,
            minor_version: 512,
            compatible_brands: vec![
                "isom".parse()?,
                "iso2".parse()?,
                "avc1".parse()?,
                "mp41".parse()?,
            ],
            timescale: 1000,
        };

        let mut writer = Mp4Writer::write_start(buf, &mp4_cfg)?;

        writer.add_track(&TrackConfig {
            track_type: TrackType::Video,
            timescale: VIDEO_TIMESCALE,
            language: "und".to_string(),
            media_conf: MediaConfig::AvcConfig(AvcConfig {
                width,
                height,
                seq_param_set: sps,
                pic_param_set: pps,
            }),
        })?;

        for _ in 0..tracks {
            writer.add_track(&TrackConfig {
                track_type: TrackType::Audio,
                timescale: AUDIO_TIMESCALE,
                language: "und".to_string(),
                media_conf: MediaConfig::AacConfig(AacConfig {
                    bitrate: AAC_BITRATE_BPS,
                    profile: AudioObjectType::AacLowComplexity,
                    freq_index: SampleFreqIndex::Freq48000,
                    chan_conf: ChannelConfig::Stereo,
                }),
            })?;
        }

        let default_frame_dur_90k = (VIDEO_TIMESCALE / fps.max(1)).max(1);

        Ok(Self {
            writer,
            pending_video: None,
            default_frame_dur_90k,
            total_video_90k: 0,
            total_audio_48k: 0,
            total_mic_audio_48k: 0,
            audio_track_count: tracks,
        })
    }

    /// Writes an encoded H.264 Annex-B video packet using exact inter-frame QPC durations.
    pub fn write_video(&mut self, pkt: EncodedVideoPacket) -> Result<()> {
        if let Some(prev) = self.pending_video.replace(pkt) {
            let next_pts = self.pending_video.as_ref().map(|p| p.pts_90k).unwrap_or(prev.pts_90k);
            let raw_dur = next_pts.saturating_sub(prev.pts_90k);
            // Clamp degenerate 0-tick or huge pause gaps to sane bounds while tracking exact time.
            let dur = if raw_dur == 0 {
                1
            } else {
                raw_dur.min((VIDEO_TIMESCALE * 5) as u64) as u32
            };
            self.emit_video_sample(&prev, dur)?;
        }
        Ok(())
    }

    /// Writes an encoded raw AAC-LC audio packet to Track 1 (System/Game or mixed audio).
    pub fn write_audio(&mut self, pkt: &EncodedAudioPacket) -> Result<()> {
        if self.audio_track_count == 0 {
            return Ok(());
        }
        let sample = Mp4Sample {
            start_time: self.total_audio_48k,
            duration: pkt.duration_48k,
            rendering_offset: 0,
            is_sync: true,
            bytes: Bytes::copy_from_slice(&pkt.data),
        };
        self.writer.write_sample(AUDIO_TRACK_ID, &sample)?;
        self.total_audio_48k += pkt.duration_48k as u64;
        Ok(())
    }

    /// Writes an encoded raw AAC-LC audio packet to Track 2 (separate Microphone track).
    pub fn write_mic_audio(&mut self, pkt: &EncodedAudioPacket) -> Result<()> {
        if self.audio_track_count < 2 {
            return Ok(());
        }
        let sample = Mp4Sample {
            start_time: self.total_mic_audio_48k,
            duration: pkt.duration_48k,
            rendering_offset: 0,
            is_sync: true,
            bytes: Bytes::copy_from_slice(&pkt.data),
        };
        self.writer.write_sample(MIC_AUDIO_TRACK_ID, &sample)?;
        self.total_mic_audio_48k += pkt.duration_48k as u64;
        Ok(())
    }

    /// Flushes the final pending video frame (extending it to `end_pts_90k`) and writes `moov`.
    pub fn finish(mut self, end_pts_90k: u64) -> Result<(u64, u64)> {
        if let Some(last) = self.pending_video.take() {
            let tail = end_pts_90k.saturating_sub(last.pts_90k);
            let dur = if tail > 0 {
                tail.min((VIDEO_TIMESCALE * 5) as u64) as u32
            } else {
                self.default_frame_dur_90k
            };
            self.emit_video_sample(&last, dur)?;
        }
        self.writer.write_end()?;
        Ok((self.total_video_90k, self.total_audio_48k))
    }

    fn emit_video_sample(&mut self, pkt: &EncodedVideoPacket, duration: u32) -> Result<()> {
        let avcc = annexb_to_avcc(&pkt.data);
        if avcc.is_empty() {
            return Ok(());
        }
        let sample = Mp4Sample {
            start_time: self.total_video_90k,
            duration,
            rendering_offset: 0,
            is_sync: pkt.is_keyframe,
            bytes: Bytes::from(avcc),
        };
        self.writer.write_sample(VIDEO_TRACK_ID, &sample)?;
        self.total_video_90k += duration as u64;
        Ok(())
    }
}

/// Extracts SPS (NAL type 7) and PPS (NAL type 8) from an Annex-B byte stream.
pub fn extract_sps_pps(annexb: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut sps = None;
    let mut pps = None;
    for nal in iter_annexb_nals(annexb) {
        if nal.is_empty() {
            continue;
        }
        match nal[0] & 0x1F {
            7 if sps.is_none() => sps = Some(nal.to_vec()),
            8 if pps.is_none() => pps = Some(nal.to_vec()),
            _ => {}
        }
    }
    match (sps, pps) {
        (Some(s), Some(p)) => Ok((s, p)),
        _ => Err(CaptureError::Pipeline(
            "failed to extract H.264 SPS/PPS from NVENC parameter sets".into(),
        )),
    }
}

/// Converts an Annex-B H.264 bitstream into 4-byte length-prefixed AVCC format for MP4.
pub fn annexb_to_avcc(annexb: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(annexb.len() + 16);
    for nal in iter_annexb_nals(annexb) {
        if nal.is_empty() {
            continue;
        }
        let nal_type = nal[0] & 0x1F;
        // Skip Access Unit Delimiters (9); keep slice/SPS/PPS/SEI NALUs.
        if nal_type == 9 {
            continue;
        }
        out.extend_from_slice(&(nal.len() as u32).to_be_bytes());
        out.extend_from_slice(nal);
    }
    out
}

/// Iterates over NAL units separated by 3-byte (`00 00 01`) or 4-byte (`00 00 00 01`) start codes.
pub fn iter_annexb_nals(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i] == 0 && data[i + 1] == 0 {
            if i + 4 <= data.len() && data[i + 2] == 0 && data[i + 3] == 1 {
                starts.push((i, i + 4));
                i += 4;
                continue;
            } else if data[i + 2] == 1 {
                starts.push((i, i + 3));
                i += 3;
                continue;
            }
        }
        i += 1;
    }

    let mut nals = Vec::with_capacity(starts.len());
    for (idx, &(_sc_start, payload_start)) in starts.iter().enumerate() {
        let payload_end = if idx + 1 < starts.len() {
            starts[idx + 1].0
        } else {
            data.len()
        };
        if payload_start < payload_end {
            nals.push(&data[payload_start..payload_end]);
        }
    }
    nals
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_annexb_and_converts_to_avcc() {
        let sample = [
            0x00, 0x00, 0x00, 0x01, 0x67, 0x64, 0x00, 0x28, // SPS
            0x00, 0x00, 0x00, 0x01, 0x68, 0xEE, 0x3C, 0x80, // PPS
            0x00, 0x00, 0x01, 0x65, 0x88, 0x84, // IDR slice
        ];
        let (sps, pps) = extract_sps_pps(&sample).expect("sps/pps");
        assert_eq!(sps, vec![0x67, 0x64, 0x00, 0x28]);
        assert_eq!(pps, vec![0x68, 0xEE, 0x3C, 0x80]);

        let avcc = annexb_to_avcc(&sample);
        assert_eq!(u32::from_be_bytes(avcc[0..4].try_into().unwrap()), 4);
        assert_eq!(avcc[4], 0x67);
    }

    #[test]
    fn muxes_multi_track_mp4_with_separate_system_and_mic_tracks() {
        let tmp = std::env::temp_dir().join("pulse_multitrack_test.mp4");
        let sps_pps = [
            0x00, 0x00, 0x00, 0x01, 0x67, 0x64, 0x00, 0x28,
            0x00, 0x00, 0x00, 0x01, 0x68, 0xEE, 0x3C, 0x80,
        ];
        let mut muxer =
            PulseMp4Muxer::create_with_audio_tracks(&tmp, 1280, 720, 60, &sps_pps, 2)
                .expect("create 2-audio-track mp4");
        muxer
            .write_video(EncodedVideoPacket {
                data: vec![0, 0, 0, 1, 0x65, 0x88, 0x84],
                pts_90k: 0,
                dts_90k: 0,
                is_keyframe: true,
            })
            .expect("write video");
        muxer
            .write_audio(&EncodedAudioPacket {
                data: vec![0xDE, 0x04, 0x00, 0x26],
                pts_48k: 0,
                duration_48k: 1024,
            })
            .expect("write sys audio");
        muxer
            .write_mic_audio(&EncodedAudioPacket {
                data: vec![0xDE, 0x04, 0x00, 0x26],
                pts_48k: 0,
                duration_48k: 1024,
            })
            .expect("write mic audio");
        muxer.finish(1500).expect("finish mp4");

        let f = File::open(&tmp).expect("reopen");
        let size = f.metadata().unwrap().len();
        let reader = mp4::Mp4Reader::read_header(std::io::BufReader::new(f), size).expect("read");
        assert_eq!(reader.tracks().len(), 3, "expected 1 video + 2 audio tracks");
        let _ = std::fs::remove_file(&tmp);
    }
}
