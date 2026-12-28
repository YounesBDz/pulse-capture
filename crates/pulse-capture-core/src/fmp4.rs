//! Crash-safe Fragmented MP4 (fMP4 / ISO BMFF) muxer supporting BOTH H.264 (AVC) and H.265 (HEVC),
//! plus 0, 1, or 2 separate 48 kHz stereo AAC-LC audio tracks.
//!
//! Flushes self-contained `moof` + `mdat` fragments to disk on every GOP (~2 seconds) so that even
//! if power is lost or the process is killed mid-recording, every flushed fragment up to the crash
//! remains 100% playable in VLC, Windows Media Player, Premiere, DaVinci Resolve, and FFmpeg.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use crate::audio::aac::{AAC_BITRATE_BPS, EncodedAudioPacket};
use crate::encoder::{EncodedVideoPacket, VideoCodec};
use crate::error::{CaptureError, Result};
use crate::muxer::{extract_sps_pps, iter_annexb_nals};

const VIDEO_TRACK_ID: u32 = 1;
const AUDIO_TRACK_ID: u32 = 2;
const MIC_AUDIO_TRACK_ID: u32 = 3;
const VIDEO_TIMESCALE: u32 = 90_000;
const AUDIO_TIMESCALE: u32 = 48_000;

struct QueuedSample {
    duration: u32,
    is_sync: bool,
    data: Vec<u8>,
}

/// Crash-safe Fragmented MP4 muxer (`ftyp` + `moov` + periodic `moof`/`mdat` fragments).
pub struct FragmentedMp4Muxer {
    writer: BufWriter<File>,
    codec: VideoCodec,
    audio_track_count: u8,
    default_frame_dur_90k: u32,
    pending_video: Option<EncodedVideoPacket>,
    seq_number: u32,

    // Current fragment queues (flushed to disk on every IDR keyframe / GOP boundary).
    frag_video: Vec<QueuedSample>,
    frag_audio: Vec<QueuedSample>,
    frag_mic: Vec<QueuedSample>,

    frag_video_base_dts: u64,
    frag_audio_base_dts: u64,
    frag_mic_base_dts: u64,

    pub total_video_90k: u64,
    pub total_audio_48k: u64,
    pub total_mic_audio_48k: u64,
    pub fragments_flushed: u32,
}

impl FragmentedMp4Muxer {
    /// Creates a crash-safe fragmented MP4 file for H.264 or HEVC video and 0/1/2 AAC tracks.
    pub fn create(
        path: &Path,
        width: u16,
        height: u16,
        fps: u32,
        codec: VideoCodec,
        annexb_param_sets: &[u8],
        audio_track_count: u8,
    ) -> Result<Self> {
        let tracks = audio_track_count.min(2);
        let file = File::create(path)?;
        let mut writer = BufWriter::with_capacity(256 * 1024, file);

        let ftyp = build_ftyp(codec);
        let moov = build_moov(width, height, codec, annexb_param_sets, tracks)?;
        writer.write_all(&ftyp)?;
        writer.write_all(&moov)?;
        writer.flush()?;

        Ok(Self {
            writer,
            codec,
            audio_track_count: tracks,
            default_frame_dur_90k: (VIDEO_TIMESCALE / fps.max(1)).max(1),
            pending_video: None,
            seq_number: 1,
            frag_video: Vec::with_capacity(256),
            frag_audio: Vec::with_capacity(128),
            frag_mic: Vec::with_capacity(128),
            frag_video_base_dts: 0,
            frag_audio_base_dts: 0,
            frag_mic_base_dts: 0,
            total_video_90k: 0,
            total_audio_48k: 0,
            total_mic_audio_48k: 0,
            fragments_flushed: 0,
        })
    }

    /// Buffers a video packet, computing exact inter-frame QPC duration and flushing a crash-safe
    /// `moof` + `mdat` fragment to disk at every new IDR keyframe boundary.
    pub fn write_video(&mut self, pkt: EncodedVideoPacket) -> Result<()> {
        let incoming_is_key = pkt.is_keyframe;
        if let Some(prev) = self.pending_video.replace(pkt) {
            let next_pts = self
                .pending_video
                .as_ref()
                .map(|p| p.pts_90k)
                .unwrap_or(prev.pts_90k);
            let raw_dur = next_pts.saturating_sub(prev.pts_90k);
            let dur = if raw_dur == 0 {
                1
            } else {
                raw_dur.min((VIDEO_TIMESCALE * 5) as u64) as u32
            };
            self.push_video_sample(&prev, dur);

            // Flush a complete GOP fragment cleanly whenever the next frame starts a new IDR GOP.
            if incoming_is_key && !self.frag_video.is_empty() {
                self.flush_fragment()?;
            }
        }
        Ok(())
    }

    /// Queues an AAC-LC packet for Audio Track 1 (System/Game or mixed).
    pub fn write_audio(&mut self, pkt: &EncodedAudioPacket) -> Result<()> {
        if self.audio_track_count == 0 {
            return Ok(());
        }
        self.frag_audio.push(QueuedSample {
            duration: pkt.duration_48k,
            is_sync: true,
            data: pkt.data.clone(),
        });
        self.total_audio_48k += pkt.duration_48k as u64;
        Ok(())
    }

    /// Queues an AAC-LC packet for Audio Track 2 (separate Microphone track).
    pub fn write_mic_audio(&mut self, pkt: &EncodedAudioPacket) -> Result<()> {
        if self.audio_track_count < 2 {
            return Ok(());
        }
        self.frag_mic.push(QueuedSample {
            duration: pkt.duration_48k,
            is_sync: true,
            data: pkt.data.clone(),
        });
        self.total_mic_audio_48k += pkt.duration_48k as u64;
        Ok(())
    }

    /// Flushes the final pending video frame and writes the last `moof` + `mdat` fragment.
    pub fn finish(mut self, end_pts_90k: u64) -> Result<(u64, u64)> {
        if let Some(last) = self.pending_video.take() {
            let tail = end_pts_90k.saturating_sub(last.pts_90k);
            let dur = if tail > 0 {
                tail.min((VIDEO_TIMESCALE * 5) as u64) as u32
            } else {
                self.default_frame_dur_90k
            };
            self.push_video_sample(&last, dur);
        }
        if !self.frag_video.is_empty() || !self.frag_audio.is_empty() || !self.frag_mic.is_empty() {
            self.flush_fragment()?;
        }
        self.writer.flush()?;
        Ok((self.total_video_90k, self.total_audio_48k))
    }

    fn push_video_sample(&mut self, pkt: &EncodedVideoPacket, duration: u32) {
        let lp = annexb_to_length_prefixed(&pkt.data, self.codec);
        if lp.is_empty() {
            return;
        }
        self.frag_video.push(QueuedSample {
            duration,
            is_sync: pkt.is_keyframe,
            data: lp,
        });
        self.total_video_90k += duration as u64;
    }

    /// Writes a self-contained `moof` + `mdat` fragment and flushes it immediately to disk.
    pub fn flush_fragment(&mut self) -> Result<()> {
        if self.frag_video.is_empty() && self.frag_audio.is_empty() && self.frag_mic.is_empty() {
            return Ok(());
        }

        // Collect active tracks in this fragment: (track_id, base_dts, samples, is_video)
        let mut active: Vec<(u32, u64, Vec<QueuedSample>, bool)> = Vec::with_capacity(3);
        if !self.frag_video.is_empty() {
            let v = std::mem::take(&mut self.frag_video);
            let dur_sum: u64 = v.iter().map(|s| s.duration as u64).sum();
            active.push((VIDEO_TRACK_ID, self.frag_video_base_dts, v, true));
            self.frag_video_base_dts += dur_sum;
        }
        if !self.frag_audio.is_empty() {
            let a = std::mem::take(&mut self.frag_audio);
            let dur_sum: u64 = a.iter().map(|s| s.duration as u64).sum();
            active.push((AUDIO_TRACK_ID, self.frag_audio_base_dts, a, false));
            self.frag_audio_base_dts += dur_sum;
        }
        if !self.frag_mic.is_empty() {
            let m = std::mem::take(&mut self.frag_mic);
            let dur_sum: u64 = m.iter().map(|s| s.duration as u64).sum();
            active.push((MIC_AUDIO_TRACK_ID, self.frag_mic_base_dts, m, false));
            self.frag_mic_base_dts += dur_sum;
        }

        // First pass: build `moof` with placeholder data_offsets = 0, recording exact patch positions.
        let mut moof_body = Vec::with_capacity(4096);
        // `mfhd` (Movie Fragment Header)
        let mut mfhd = Vec::with_capacity(8);
        mfhd.extend_from_slice(&0u32.to_be_bytes()); // version + flags
        mfhd.extend_from_slice(&self.seq_number.to_be_bytes());
        self.seq_number = self.seq_number.wrapping_add(1).max(1);
        write_box(&mut moof_body, *b"mfhd", &mfhd);

        let mut data_offset_patch_positions: Vec<(usize, usize)> = Vec::with_capacity(active.len());
        let mut mdat_payload_offset = 0usize;

        for (track_id, base_dts, samples, is_video) in &active {
            let mut traf_body = Vec::with_capacity(64 + samples.len() * 12);
            // `tfhd`: version=0, flags=0x020000 (default-base-is-moof)
            let mut tfhd = Vec::with_capacity(8);
            tfhd.extend_from_slice(&0x0002_0000u32.to_be_bytes());
            tfhd.extend_from_slice(&track_id.to_be_bytes());
            write_box(&mut traf_body, *b"tfhd", &tfhd);

            // `tfdt`: version=1 (64-bit baseMediaDecodeTime)
            let mut tfdt = Vec::with_capacity(12);
            tfdt.extend_from_slice(&0x0100_0000u32.to_be_bytes());
            tfdt.extend_from_slice(&base_dts.to_be_bytes());
            write_box(&mut traf_body, *b"tfdt", &tfdt);

            // `trun`: flags = 0x000701 (data-offset | sample-duration | sample-size | sample-flags)
            let mut trun = Vec::with_capacity(12 + samples.len() * 12);
            trun.extend_from_slice(&0x0000_0701u32.to_be_bytes());
            trun.extend_from_slice(&(samples.len() as u32).to_be_bytes());
            let trun_data_off_rel = trun.len();
            trun.extend_from_slice(&0i32.to_be_bytes()); // patched once total `moof` size is known

            let mut track_bytes = 0usize;
            for s in samples {
                let flags: u32 = if !*is_video || s.is_sync {
                    0x0200_0000 // sample_depends_on=2 (does not depend on others / sync)
                } else {
                    0x0101_0000 // sample_depends_on=1, sample_is_non_sync_sample=1
                };
                trun.extend_from_slice(&s.duration.to_be_bytes());
                trun.extend_from_slice(&(s.data.len() as u32).to_be_bytes());
                trun.extend_from_slice(&flags.to_be_bytes());
                track_bytes += s.data.len();
            }

            let traf_start_in_moof_body = moof_body.len();
            let trun_start_in_traf_body = traf_body.len();
            write_box(&mut traf_body, *b"trun", &trun);
            write_box(&mut moof_body, *b"traf", &traf_body);

            // Patch position inside final `moof` box:
            // 8 (moof hdr) + traf_start + 8 (traf hdr) + trun_start + 8 (trun hdr) + trun_data_off_rel
            let patch_pos =
                8 + traf_start_in_moof_body + 8 + trun_start_in_traf_body + 8 + trun_data_off_rel;
            data_offset_patch_positions.push((patch_pos, mdat_payload_offset));
            mdat_payload_offset += track_bytes;
        }

        let mut moof = Vec::with_capacity(8 + moof_body.len());
        write_box(&mut moof, *b"moof", &moof_body);

        // Second pass: patch every `trun.data_offset` = `moof.len() + 8 (mdat hdr) + track_offset`.
        let moof_len = moof.len();
        for (patch_pos, track_off) in data_offset_patch_positions {
            let offset = (moof_len + 8 + track_off) as i32;
            moof[patch_pos..patch_pos + 4].copy_from_slice(&offset.to_be_bytes());
        }

        // Write `moof` + `mdat` and flush straight to disk for crash-safety.
        self.writer.write_all(&moof)?;
        let mdat_total = (8 + mdat_payload_offset) as u32;
        self.writer.write_all(&mdat_total.to_be_bytes())?;
        self.writer.write_all(b"mdat")?;
        for (_, _, samples, _) in &active {
            for s in samples {
                self.writer.write_all(&s.data)?;
            }
        }
        self.writer.flush()?;
        self.fragments_flushed += 1;
        Ok(())
    }
}

/// Converts Annex-B H.264 or HEVC bitstream into 4-byte length-prefixed MP4 sample bytes.
pub fn annexb_to_length_prefixed(annexb: &[u8], codec: VideoCodec) -> Vec<u8> {
    let mut out = Vec::with_capacity(annexb.len() + 16);
    for nal in iter_annexb_nals(annexb) {
        if nal.is_empty() {
            continue;
        }
        let skip = match codec {
            VideoCodec::H264 => (nal[0] & 0x1F) == 9,         // H.264 AUD
            VideoCodec::Hevc => ((nal[0] >> 1) & 0x3F) == 35, // HEVC AUD
        };
        if skip {
            continue;
        }
        out.extend_from_slice(&(nal.len() as u32).to_be_bytes());
        out.extend_from_slice(nal);
    }
    out
}

/// Extracts HEVC VPS (NAL 32), SPS (NAL 33), and PPS (NAL 34) from Annex-B bytes.
pub fn extract_hevc_vps_sps_pps(annexb: &[u8]) -> Result<(Vec<u8>, Vec<u8>, Vec<u8>)> {
    let mut vps = None;
    let mut sps = None;
    let mut pps = None;
    for nal in iter_annexb_nals(annexb) {
        if nal.len() < 2 {
            continue;
        }
        match (nal[0] >> 1) & 0x3F {
            32 if vps.is_none() => vps = Some(nal.to_vec()),
            33 if sps.is_none() => sps = Some(nal.to_vec()),
            34 if pps.is_none() => pps = Some(nal.to_vec()),
            _ => {}
        }
    }
    match (vps, sps, pps) {
        (Some(v), Some(s), Some(p)) => Ok((v, s, p)),
        _ => Err(CaptureError::Pipeline(
            "failed to extract HEVC VPS/SPS/PPS parameter sets".into(),
        )),
    }
}

fn unescape_rbsp(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if i + 2 < bytes.len() && bytes[i] == 0 && bytes[i + 1] == 0 && bytes[i + 2] == 3 {
            out.push(0);
            out.push(0);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

fn write_box(out: &mut Vec<u8>, fourcc: [u8; 4], payload: &[u8]) {
    let size = (8 + payload.len()) as u32;
    out.extend_from_slice(&size.to_be_bytes());
    out.extend_from_slice(&fourcc);
    out.extend_from_slice(payload);
}

fn build_ftyp(codec: VideoCodec) -> Vec<u8> {
    let mut body = Vec::with_capacity(24);
    body.extend_from_slice(b"isom");
    body.extend_from_slice(&512u32.to_be_bytes());
    body.extend_from_slice(b"isom");
    body.extend_from_slice(b"iso6");
    body.extend_from_slice(b"mp41");
    match codec {
        VideoCodec::H264 => body.extend_from_slice(b"avc1"),
        VideoCodec::Hevc => body.extend_from_slice(b"hvc1"),
    }
    let mut out = Vec::with_capacity(8 + body.len());
    write_box(&mut out, *b"ftyp", &body);
    out
}

fn build_moov(
    width: u16,
    height: u16,
    codec: VideoCodec,
    annexb_params: &[u8],
    audio_tracks: u8,
) -> Result<Vec<u8>> {
    let mut body = Vec::with_capacity(1024);

    // `mvhd`
    let mut mvhd = Vec::with_capacity(100);
    mvhd.extend_from_slice(&0u32.to_be_bytes()); // version + flags
    mvhd.extend_from_slice(&0u32.to_be_bytes()); // creation_time
    mvhd.extend_from_slice(&0u32.to_be_bytes()); // modification_time
    mvhd.extend_from_slice(&1000u32.to_be_bytes()); // timescale
    mvhd.extend_from_slice(&0u32.to_be_bytes()); // duration (fragmented)
    mvhd.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // rate 1.0
    mvhd.extend_from_slice(&0x0100u16.to_be_bytes()); // volume 1.0
    mvhd.extend_from_slice(&[0u8; 10]); // reserved
    write_identity_matrix(&mut mvhd);
    mvhd.extend_from_slice(&[0u8; 24]); // pre_defined
    mvhd.extend_from_slice(&(2 + audio_tracks as u32).to_be_bytes()); // next_track_id
    write_box(&mut body, *b"mvhd", &mvhd);

    // Video `trak` (ID 1)
    let v_trak = build_video_trak(width, height, codec, annexb_params)?;
    body.extend_from_slice(&v_trak);

    // Audio `trak`s (ID 2 = System/Game, ID 3 = Mic)
    for idx in 0..audio_tracks {
        let track_id = AUDIO_TRACK_ID + idx as u32;
        body.extend_from_slice(&build_audio_trak(track_id));
    }

    // `mvex` (Movie Extends Box — mandatory for fragmented MP4)
    let mut mvex = Vec::with_capacity(96);
    write_trex(&mut mvex, VIDEO_TRACK_ID);
    for idx in 0..audio_tracks {
        write_trex(&mut mvex, AUDIO_TRACK_ID + idx as u32);
    }
    write_box(&mut body, *b"mvex", &mvex);

    let mut out = Vec::with_capacity(8 + body.len());
    write_box(&mut out, *b"moov", &body);
    Ok(out)
}

fn write_trex(mvex: &mut Vec<u8>, track_id: u32) {
    let mut trex = Vec::with_capacity(24);
    trex.extend_from_slice(&0u32.to_be_bytes()); // version + flags
    trex.extend_from_slice(&track_id.to_be_bytes());
    trex.extend_from_slice(&1u32.to_be_bytes()); // default_sample_description_index
    trex.extend_from_slice(&0u32.to_be_bytes()); // default_sample_duration
    trex.extend_from_slice(&0u32.to_be_bytes()); // default_sample_size
    trex.extend_from_slice(&0u32.to_be_bytes()); // default_sample_flags
    write_box(mvex, *b"trex", &trex);
}

fn write_identity_matrix(out: &mut Vec<u8>) {
    let mat: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];
    for v in mat {
        out.extend_from_slice(&v.to_be_bytes());
    }
}

fn build_tkhd(track_id: u32, width: u16, height: u16, is_audio: bool) -> Vec<u8> {
    let mut b = Vec::with_capacity(84);
    b.extend_from_slice(&0x0000_0003u32.to_be_bytes()); // version=0, flags=enabled|in_movie
    b.extend_from_slice(&0u32.to_be_bytes()); // creation
    b.extend_from_slice(&0u32.to_be_bytes()); // mod
    b.extend_from_slice(&track_id.to_be_bytes());
    b.extend_from_slice(&0u32.to_be_bytes()); // reserved
    b.extend_from_slice(&0u32.to_be_bytes()); // duration
    b.extend_from_slice(&[0u8; 8]); // reserved
    b.extend_from_slice(&0u16.to_be_bytes()); // layer
    b.extend_from_slice(&0u16.to_be_bytes()); // alternate_group
    b.extend_from_slice(&(if is_audio { 0x0100u16 } else { 0u16 }).to_be_bytes()); // volume
    b.extend_from_slice(&0u16.to_be_bytes()); // reserved
    write_identity_matrix(&mut b);
    b.extend_from_slice(&((width as u32) << 16).to_be_bytes());
    b.extend_from_slice(&((height as u32) << 16).to_be_bytes());
    let mut out = Vec::with_capacity(8 + b.len());
    write_box(&mut out, *b"tkhd", &b);
    out
}

fn build_mdhd(timescale: u32) -> Vec<u8> {
    let mut b = Vec::with_capacity(24);
    b.extend_from_slice(&0u32.to_be_bytes()); // version + flags
    b.extend_from_slice(&0u32.to_be_bytes()); // creation
    b.extend_from_slice(&0u32.to_be_bytes()); // mod
    b.extend_from_slice(&timescale.to_be_bytes());
    b.extend_from_slice(&0u32.to_be_bytes()); // duration
    b.extend_from_slice(&0x55C4u16.to_be_bytes()); // "und"
    b.extend_from_slice(&0u16.to_be_bytes()); // pre_defined
    let mut out = Vec::with_capacity(8 + b.len());
    write_box(&mut out, *b"mdhd", &b);
    out
}

fn build_hdlr(handler_type: [u8; 4], name: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(24 + name.len() + 1);
    b.extend_from_slice(&0u32.to_be_bytes()); // version + flags
    b.extend_from_slice(&0u32.to_be_bytes()); // pre_defined
    b.extend_from_slice(&handler_type);
    b.extend_from_slice(&[0u8; 12]); // reserved
    b.extend_from_slice(name);
    b.push(0);
    let mut out = Vec::with_capacity(8 + b.len());
    write_box(&mut out, *b"hdlr", &b);
    out
}

fn build_dinf() -> Vec<u8> {
    let mut url = Vec::with_capacity(4);
    url.extend_from_slice(&0x0000_0001u32.to_be_bytes()); // self-contained flag
    let mut url_box = Vec::with_capacity(12);
    write_box(&mut url_box, *b"url ", &url);

    let mut dref = Vec::with_capacity(8 + url_box.len());
    dref.extend_from_slice(&0u32.to_be_bytes());
    dref.extend_from_slice(&1u32.to_be_bytes());
    dref.extend_from_slice(&url_box);
    let mut dref_box = Vec::with_capacity(8 + dref.len());
    write_box(&mut dref_box, *b"dref", &dref);

    let mut out = Vec::with_capacity(8 + dref_box.len());
    write_box(&mut out, *b"dinf", &dref_box);
    out
}

fn append_empty_stbl_tables(stbl: &mut Vec<u8>) {
    let empty8 = [0u8; 8]; // version/flags (4) + entry_count=0 (4)
    let empty12 = [0u8; 12]; // stsz: version/flags (4) + sample_size=0 (4) + count=0 (4)
    write_box(stbl, *b"stts", &empty8);
    write_box(stbl, *b"stsc", &empty8);
    write_box(stbl, *b"stsz", &empty12);
    write_box(stbl, *b"stco", &empty8);
}

fn build_avcc(annexb: &[u8]) -> Result<Vec<u8>> {
    let (sps, pps) = extract_sps_pps(annexb)?;
    if sps.len() < 4 {
        return Err(CaptureError::Pipeline("H.264 SPS too short for avcC".into()));
    }
    let mut b = Vec::with_capacity(16 + sps.len() + pps.len());
    b.push(1); // configurationVersion
    b.push(sps[1]); // AVCProfileIndication
    b.push(sps[2]); // profile_compatibility
    b.push(sps[3]); // AVCLevelIndication
    b.push(0xFF); // lengthSizeMinusOne = 3 (4-byte lengths)
    b.push(0xE1); // numOfSequenceParameterSets = 1
    b.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    b.extend_from_slice(&sps);
    b.push(1); // numOfPictureParameterSets = 1
    b.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    b.extend_from_slice(&pps);
    let mut out = Vec::with_capacity(8 + b.len());
    write_box(&mut out, *b"avcC", &b);
    Ok(out)
}

fn build_hvcc(annexb: &[u8]) -> Result<Vec<u8>> {
    let (vps, sps, pps) = extract_hevc_vps_sps_pps(annexb)?;
    let rbsp = if sps.len() > 2 {
        unescape_rbsp(&sps[2..])
    } else {
        Vec::new()
    };

    // Byte 1..13 of HEVC SPS RBSP is byte-aligned `profile_tier_level` (Main profile fallback).
    let (profile_byte, compat_flags, constraint_flags, level_idc) = if rbsp.len() >= 13 {
        (
            rbsp[1],
            [rbsp[2], rbsp[3], rbsp[4], rbsp[5]],
            [rbsp[6], rbsp[7], rbsp[8], rbsp[9], rbsp[10], rbsp[11]],
            rbsp[12],
        )
    } else {
        (1u8, [0x60, 0, 0, 0], [0x90, 0, 0, 0, 0, 0], 120u8) // Main, Level 4.0 fallback
    };

    let mut b = Vec::with_capacity(48 + vps.len() + sps.len() + pps.len());
    b.push(1); // configurationVersion
    b.push(profile_byte); // general_profile_space(2) | general_tier_flag(1) | general_profile_idc(5)
    b.extend_from_slice(&compat_flags);
    b.extend_from_slice(&constraint_flags);
    b.push(level_idc);
    b.extend_from_slice(&0xF000u16.to_be_bytes()); // min_spatial_segmentation_idc = 0
    b.push(0xFC); // parallelismType = 0
    b.push(0xFD); // chromaFormat = 1 (4:2:0)
    b.push(0xF8); // bitDepthLumaMinus8 = 0 (8-bit)
    b.push(0xF8); // bitDepthChromaMinus8 = 0 (8-bit)
    b.extend_from_slice(&0u16.to_be_bytes()); // avgFrameRate = 0
    b.push(0x0F); // constantFrameRate=0, numTemporalLayers=1, temporalIdNested=1, lengthSizeMinusOne=3
    b.push(3); // numOfArrays = 3 (VPS, SPS, PPS)

    for (nal_type, nal_bytes) in [(32u8, &vps), (33u8, &sps), (34u8, &pps)] {
        b.push(0x80 | nal_type); // array_completeness=1 | nal_unit_type
        b.extend_from_slice(&1u16.to_be_bytes()); // numNalus = 1
        b.extend_from_slice(&(nal_bytes.len() as u16).to_be_bytes());
        b.extend_from_slice(nal_bytes);
    }

    let mut out = Vec::with_capacity(8 + b.len());
    write_box(&mut out, *b"hvcC", &b);
    Ok(out)
}

fn build_video_trak(
    width: u16,
    height: u16,
    codec: VideoCodec,
    annexb_params: &[u8],
) -> Result<Vec<u8>> {
    let mut entry = Vec::with_capacity(128);
    entry.extend_from_slice(&[0u8; 6]); // reserved
    entry.extend_from_slice(&1u16.to_be_bytes()); // data_reference_index
    entry.extend_from_slice(&[0u8; 16]); // pre_defined + reserved
    entry.extend_from_slice(&width.to_be_bytes());
    entry.extend_from_slice(&height.to_be_bytes());
    entry.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // horizresolution 72 dpi
    entry.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // vertresolution 72 dpi
    entry.extend_from_slice(&0u32.to_be_bytes()); // reserved
    entry.extend_from_slice(&1u16.to_be_bytes()); // frame_count
    entry.extend_from_slice(&[0u8; 32]); // compressorname
    entry.extend_from_slice(&0x0018u16.to_be_bytes()); // depth = 24
    entry.extend_from_slice(&(-1i16).to_be_bytes()); // pre_defined = -1

    let (sample_fourcc, cfg_box) = match codec {
        VideoCodec::H264 => (*b"avc1", build_avcc(annexb_params)?),
        VideoCodec::Hevc => (*b"hvc1", build_hvcc(annexb_params)?),
    };
    entry.extend_from_slice(&cfg_box);

    let mut sample_entry = Vec::with_capacity(8 + entry.len());
    write_box(&mut sample_entry, sample_fourcc, &entry);

    let mut stsd = Vec::with_capacity(8 + sample_entry.len());
    stsd.extend_from_slice(&0u32.to_be_bytes()); // version + flags
    stsd.extend_from_slice(&1u32.to_be_bytes()); // entry_count
    stsd.extend_from_slice(&sample_entry);

    let mut stbl = Vec::with_capacity(128 + stsd.len());
    write_box(&mut stbl, *b"stsd", &stsd);
    append_empty_stbl_tables(&mut stbl);

    let mut vmhd = Vec::with_capacity(12);
    vmhd.extend_from_slice(&0x0000_0001u32.to_be_bytes()); // version=0, flags=1
    vmhd.extend_from_slice(&[0u8; 8]);

    let mut minf = Vec::with_capacity(64 + stbl.len());
    write_box(&mut minf, *b"vmhd", &vmhd);
    minf.extend_from_slice(&build_dinf());
    write_box(&mut minf, *b"stbl", &stbl);

    let mut mdia = Vec::with_capacity(128 + minf.len());
    mdia.extend_from_slice(&build_mdhd(VIDEO_TIMESCALE));
    mdia.extend_from_slice(&build_hdlr(*b"vide", b"VideoHandler"));
    write_box(&mut mdia, *b"minf", &minf);

    let mut trak = Vec::with_capacity(128 + mdia.len());
    trak.extend_from_slice(&build_tkhd(VIDEO_TRACK_ID, width, height, false));
    write_box(&mut trak, *b"mdia", &mdia);

    let mut out = Vec::with_capacity(8 + trak.len());
    write_box(&mut out, *b"trak", &trak);
    Ok(out)
}

fn build_audio_trak(track_id: u32) -> Vec<u8> {
    // `esds` for 48 kHz Stereo AAC-LC (`AudioSpecificConfig = [0x11, 0x90]`)
    let mut esds = Vec::with_capacity(48);
    esds.extend_from_slice(&0u32.to_be_bytes()); // version + flags
    esds.extend_from_slice(&[
        0x03, 0x19, // ES_DescrTag, len 25
        0x00, track_id as u8, // ES_ID
        0x00, // flags
        0x04, 0x11, // DecoderConfigDescrTag, len 17
        0x40, // objectTypeIndication = MPEG-4 Audio
        0x15, // streamType = AudioStream (5<<2 | 1)
        0x00, 0x00, 0x00, // bufferSizeDB
    ]);
    esds.extend_from_slice(&AAC_BITRATE_BPS.to_be_bytes()); // maxBitrate
    esds.extend_from_slice(&AAC_BITRATE_BPS.to_be_bytes()); // avgBitrate
    esds.extend_from_slice(&[
        0x05, 0x02, // DecSpecificInfoTag, len 2
        0x11, 0x90, // AAC-LC (2), 48 kHz (idx 3), Stereo (2 ch)
        0x06, 0x01, 0x02, // SLConfigDescrTag
    ]);
    let mut esds_box = Vec::with_capacity(8 + esds.len());
    write_box(&mut esds_box, *b"esds", &esds);

    let mut mp4a = Vec::with_capacity(32 + esds_box.len());
    mp4a.extend_from_slice(&[0u8; 6]); // reserved
    mp4a.extend_from_slice(&1u16.to_be_bytes()); // data_reference_index
    mp4a.extend_from_slice(&[0u8; 8]); // reserved
    mp4a.extend_from_slice(&2u16.to_be_bytes()); // channelcount = 2
    mp4a.extend_from_slice(&16u16.to_be_bytes()); // samplesize = 16
    mp4a.extend_from_slice(&0u16.to_be_bytes()); // pre_defined
    mp4a.extend_from_slice(&0u16.to_be_bytes()); // reserved
    mp4a.extend_from_slice(&(AUDIO_TIMESCALE << 16).to_be_bytes()); // 48000.0 (16.16)
    mp4a.extend_from_slice(&esds_box);

    let mut mp4a_box = Vec::with_capacity(8 + mp4a.len());
    write_box(&mut mp4a_box, *b"mp4a", &mp4a);

    let mut stsd = Vec::with_capacity(8 + mp4a_box.len());
    stsd.extend_from_slice(&0u32.to_be_bytes());
    stsd.extend_from_slice(&1u32.to_be_bytes());
    stsd.extend_from_slice(&mp4a_box);

    let mut stbl = Vec::with_capacity(128 + stsd.len());
    write_box(&mut stbl, *b"stsd", &stsd);
    append_empty_stbl_tables(&mut stbl);

    let smhd = [0u8; 8]; // version/flags (4) + balance (2) + reserved (2)
    let mut minf = Vec::with_capacity(64 + stbl.len());
    write_box(&mut minf, *b"smhd", &smhd);
    minf.extend_from_slice(&build_dinf());
    write_box(&mut minf, *b"stbl", &stbl);

    let mut mdia = Vec::with_capacity(128 + minf.len());
    mdia.extend_from_slice(&build_mdhd(AUDIO_TIMESCALE));
    mdia.extend_from_slice(&build_hdlr(*b"soun", b"SoundHandler"));
    write_box(&mut mdia, *b"minf", &minf);

    let mut trak = Vec::with_capacity(128 + mdia.len());
    trak.extend_from_slice(&build_tkhd(track_id, 0, 0, true));
    write_box(&mut trak, *b"mdia", &mdia);

    let mut out = Vec::with_capacity(8 + trak.len());
    write_box(&mut out, *b"trak", &trak);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fmp4_flushes_crash_safe_fragments_for_h264_and_hevc() {
        let h264_params = [
            0x00, 0x00, 0x00, 0x01, 0x67, 0x64, 0x00, 0x28,
            0x00, 0x00, 0x00, 0x01, 0x68, 0xEE, 0x3C, 0x80,
        ];
        let tmp = std::env::temp_dir().join("pulse_fmp4_crash_test.mp4");
        let mut muxer =
            FragmentedMp4Muxer::create(&tmp, 1280, 720, 60, VideoCodec::H264, &h264_params, 2)
                .expect("create fmp4");
        muxer
            .write_video(EncodedVideoPacket {
                data: vec![0, 0, 0, 1, 0x65, 0x88, 0x84],
                pts_90k: 0,
                dts_90k: 0,
                is_keyframe: true,
            })
            .unwrap();
        muxer
            .write_audio(&EncodedAudioPacket {
                data: vec![0xDE, 0x04, 0x00, 0x26],
                pts_48k: 0,
                duration_48k: 1024,
            })
            .unwrap();
        muxer
            .write_mic_audio(&EncodedAudioPacket {
                data: vec![0xDE, 0x04, 0x00, 0x26],
                pts_48k: 0,
                duration_48k: 1024,
            })
            .unwrap();
        // Second IDR triggers automatic GOP fragment flush to disk BEFORE `finish()`!
        muxer
            .write_video(EncodedVideoPacket {
                data: vec![0, 0, 0, 1, 0x65, 0x88, 0x84],
                pts_90k: 180_000,
                dts_90k: 180_000,
                is_keyframe: true,
            })
            .unwrap();
        assert_eq!(muxer.fragments_flushed, 1, "GOP boundary must flush moof+mdat immediately");
        // Drop WITHOUT calling `finish()` to simulate a sudden crash / power loss!
        drop(muxer);

        let bytes = std::fs::read(&tmp).expect("read crashed file");
        assert!(bytes.windows(4).any(|w| w == b"ftyp"));
        assert!(bytes.windows(4).any(|w| w == b"moov"));
        assert!(bytes.windows(4).any(|w| w == b"moof"));
        assert!(bytes.windows(4).any(|w| w == b"mdat"));
        let _ = std::fs::remove_file(&tmp);

        // Verify HEVC `hvcC` extraction and box construction.
        let hevc_params = [
            0x00, 0x00, 0x00, 0x01, 0x40, 0x01, 0x0C, 0x01, // VPS (NAL 32)
            0x00, 0x00, 0x00, 0x01, 0x42, 0x01, 0x01, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00, 0x90,
            0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x78, // SPS (NAL 33)
            0x00, 0x00, 0x00, 0x01, 0x44, 0x01, 0xC1, 0x72, // PPS (NAL 34)
        ];
        let hvcc = build_hvcc(&hevc_params).expect("build hvcC");
        assert_eq!(&hvcc[4..8], b"hvcC");
    }

    #[test]
    #[ignore = "requires live desktop display, GPU encoder, and Windows audio service"]
    fn live_hevc_fmp4_and_process_loopback_end_to_end() {
        // 1. Verify Windows 10 2004+ / 11 per-process WASAPI loopback activates cleanly.
        let mut proc_audio = crate::audio::wasapi::WasapiCapture::start(
            crate::audio::wasapi::WasapiSource::ProcessLoopback(std::process::id()),
        )
        .expect("WASAPI ProcessLoopback must activate on Windows 11");
        proc_audio.stop();

        // 2. Record a real ~1.2s HEVC Crash-Safe Fragmented MP4 with separate Game + Mic tracks.
        let tmp_dir = std::env::temp_dir().join("pulse_v060_hevc_test");
        let _ = std::fs::create_dir_all(&tmp_dir);
        let cfg = crate::settings::AppSettings {
            output_dir: tmp_dir.to_string_lossy().into_owned(),
            video_codec: "hevc".into(),
            crash_safe_fmp4: true,
            audio_loopback: true,
            audio_mic: false,
            fps: 30,
            resolution: "720p".into(),
            ..Default::default()
        };

        let engine = crate::engine::RecordingEngine::new();
        let path = engine.start_recording(&cfg).expect("start HEVC fMP4 recording");
        std::thread::sleep(std::time::Duration::from_millis(1200));
        let info = engine.stop_recording().expect("stop HEVC fMP4 recording");
        assert!(info.video_frames >= 10, "expected >=10 HEVC frames, got {}", info.video_frames);

        // Verify the resulting fMP4 parses cleanly with ffprobe if installed!
        if let Ok(out) = std::process::Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_name,width,height",
                "-of",
                "csv=p=0",
                &path,
            ])
            .output()
        {
            let stdout = String::from_utf8_lossy(&out.stdout);
            println!("ffprobe verified fMP4 streams:\n{stdout}");
            assert!(
                out.status.success() && (stdout.contains("hevc") || stdout.contains("h264")),
                "ffprobe failed on recorded fMP4: status={:?}, stdout={stdout}, stderr={}",
                out.status,
                String::from_utf8_lossy(&out.stderr)
            );
        }

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
