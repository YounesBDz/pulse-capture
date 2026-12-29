//! Lossless pure-Rust GOP-aligned MP4 & crash-safe fMP4 clip trimmer (zero re-encoding,
//! zero external ffmpeg).

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use mp4::{
    AacConfig, AudioObjectType, AvcConfig, ChannelConfig, MediaConfig, Mp4Config, Mp4Reader,
    Mp4Sample, Mp4Writer, SampleFreqIndex, TrackConfig, TrackType,
};

use crate::error::{CaptureError, Result};
use crate::gallery::ensure_unique_path;

/// Trims an `.mp4` or crash-safe fragmented `.mp4` (fMP4) clip losslessly between
/// `[start_sec, end_sec]` (snapped to the nearest preceding GOP/keyframe boundary so playback
/// begins cleanly without artifacts). Never overwrites existing files.
pub fn trim_mp4_lossless(input: &Path, start_sec: f64, end_sec: f64) -> Result<PathBuf> {
    if !input.exists() {
        return Err(CaptureError::InvalidConfig(format!(
            "Clip does not exist: {}",
            input.display()
        )));
    }
    if end_sec <= start_sec + 0.2 {
        return Err(CaptureError::InvalidConfig(
            "End time must be at least 0.2s after start time".into(),
        ));
    }

    let size = std::fs::metadata(input)?.len();
    let f_in = File::open(input)?;
    let mut reader = Mp4Reader::read_header(BufReader::new(f_in), size)?;

    let mut video_tid: Option<u32> = None;
    let mut audio_tid: Option<u32> = None;
    for (&tid, track) in reader.tracks() {
        match track.track_type() {
            Ok(TrackType::Video) if video_tid.is_none() => video_tid = Some(tid),
            Ok(TrackType::Audio) if audio_tid.is_none() => audio_tid = Some(tid),
            _ => {}
        }
    }
    let v_tid = video_tid.ok_or_else(|| CaptureError::Pipeline("MP4 has no video track".into()))?;

    let v_track = reader
        .tracks()
        .get(&v_tid)
        .ok_or_else(|| CaptureError::Pipeline("Video track disappeared".into()))?;
    let v_timescale = v_track.timescale().max(1);
    let v_width = v_track.width();
    let v_height = v_track.height();
    let v_count = v_track.sample_count();

    let sps = v_track
        .sequence_parameter_set()
        .map(|s| s.to_vec())
        .unwrap_or_default();
    let pps = v_track
        .picture_parameter_set()
        .map(|s| s.to_vec())
        .unwrap_or_default();

    // Crash-safe fragmented MP4 (fMP4) or HEVC clips (no AVC SPS/PPS) use the fragment-aware
    // lossless trimmer so H.264/HEVC fMP4s and multi-track audio are preserved verbatim.
    if is_fragmented_mp4(input) || v_count == 0 || sps.is_empty() || pps.is_empty() {
        return trim_fmp4_lossless(input, start_sec, end_sec, v_timescale);
    }
    let v_lang = v_track.language().to_string();

    let audio_meta = audio_tid.and_then(|atid| {
        let at = reader.tracks().get(&atid)?;
        let aac = AacConfig {
            bitrate: at.bitrate().max(64_000),
            profile: at
                .audio_profile()
                .unwrap_or(AudioObjectType::AacLowComplexity),
            freq_index: at.sample_freq_index().unwrap_or(SampleFreqIndex::Freq48000),
            chan_conf: at.channel_config().unwrap_or(ChannelConfig::Stereo),
        };
        Some((
            atid,
            at.timescale().max(1),
            at.sample_count(),
            MediaConfig::AacConfig(aac),
            at.language().to_string(),
        ))
    });

    // Read all video samples to snap cleanly to the nearest preceding sync (IDR) sample.
    let mut v_samples: Vec<Mp4Sample> = Vec::with_capacity(v_count as usize);
    for idx in 1..=v_count {
        if let Some(s) = reader.read_sample(v_tid, idx)? {
            v_samples.push(s);
        }
    }
    if v_samples.is_empty() {
        return Err(CaptureError::Pipeline(
            "Video track contains no samples".into(),
        ));
    }

    let req_start_ts = (start_sec.max(0.0) * v_timescale as f64) as u64;
    let req_end_ts = (end_sec * v_timescale as f64) as u64;

    let mut start_idx = v_samples
        .iter()
        .position(|s| s.start_time >= req_start_ts)
        .unwrap_or(0);
    while start_idx > 0 && !v_samples[start_idx].is_sync {
        start_idx -= 1;
    }

    let actual_start_ts = v_samples[start_idx].start_time;
    let actual_start_sec = actual_start_ts as f64 / v_timescale as f64;

    let mut trimmed_video: Vec<Mp4Sample> = Vec::new();
    for mut s in v_samples.into_iter().skip(start_idx) {
        if s.start_time > req_end_ts && !trimmed_video.is_empty() {
            break;
        }
        s.start_time = s.start_time.saturating_sub(actual_start_ts);
        trimmed_video.push(s);
    }

    let actual_end_sec = trimmed_video
        .last()
        .map(|s| (actual_start_ts + s.start_time + s.duration as u64) as f64 / v_timescale as f64)
        .unwrap_or(end_sec);

    let out_path = build_trimmed_output_path(input);

    let f_out = File::create(&out_path)?;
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
    let mut writer = Mp4Writer::write_start(BufWriter::new(f_out), &mp4_cfg)?;

    writer.add_track(&TrackConfig {
        track_type: TrackType::Video,
        timescale: v_timescale,
        language: v_lang,
        media_conf: MediaConfig::AvcConfig(AvcConfig {
            width: v_width,
            height: v_height,
            seq_param_set: sps,
            pic_param_set: pps,
        }),
    })?;

    if let Some((atid, a_ts, a_count, a_cfg, a_lang)) = audio_meta {
        writer.add_track(&TrackConfig {
            track_type: TrackType::Audio,
            timescale: a_ts,
            language: a_lang,
            media_conf: a_cfg,
        })?;

        let a_start_ts = (actual_start_sec * a_ts as f64) as u64;
        let a_end_ts = (actual_end_sec * a_ts as f64) as u64;
        let mut first_a_ts: Option<u64> = None;
        for idx in 1..=a_count {
            if let Some(mut s) = reader.read_sample(atid, idx)? {
                if s.start_time < a_start_ts {
                    continue;
                }
                if s.start_time > a_end_ts {
                    break;
                }
                let base = *first_a_ts.get_or_insert(s.start_time);
                s.start_time = s.start_time.saturating_sub(base);
                writer.write_sample(2, &s)?;
            }
        }
    }

    for s in &trimmed_video {
        writer.write_sample(1, s)?;
    }

    writer.write_end()?;
    Ok(out_path)
}

fn is_fragmented_mp4(path: &Path) -> bool {
    let Ok(mut f) = File::open(path) else {
        return false;
    };
    let Ok(file_len) = f.metadata().map(|m| m.len()) else {
        return false;
    };
    let mut pos: u64 = 0;
    while pos + 8 <= file_len {
        if f.seek(SeekFrom::Start(pos)).is_err() {
            break;
        }
        let mut hdr = [0u8; 8];
        if f.read_exact(&mut hdr).is_err() {
            break;
        }
        let mut box_size = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as u64;
        if &hdr[4..8] == b"moof" {
            return true;
        }
        if box_size == 1 {
            let mut ext = [0u8; 8];
            if f.read_exact(&mut ext).is_err() {
                break;
            }
            box_size = u64::from_be_bytes(ext);
        } else if box_size == 0 {
            break;
        }
        if box_size < 8 || pos + box_size > file_len {
            break;
        }
        pos += box_size;
    }
    false
}

fn build_trimmed_output_path(input: &Path) -> PathBuf {
    let parent = input.parent().unwrap_or_else(|| Path::new("."));
    let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("clip");
    let now_ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    ensure_unique_path(parent, &format!("{stem}_trimmed_{now_ts}"), "mp4")
}

struct FragmentRef {
    moof_offset: u64,
    moof_size: u64,
    mdat_offset: u64,
    mdat_size: u64,
    video_start_sec: f64,
    video_end_sec: f64,
}

/// Lossless GOP-fragment trimmer for crash-safe fragmented MP4 (H.264 & HEVC, 0..=3 audio tracks).
/// Preserves exact `ftyp` + `moov` boxes, selects `moof`+`mdat` fragments overlapping `[start_sec, end_sec]`,
/// rebases every track's `tfdt` to `0`, and renumbers `mfhd` sequence numbers cleanly.
fn trim_fmp4_lossless(
    input: &Path,
    start_sec: f64,
    end_sec: f64,
    video_timescale: u32,
) -> Result<PathBuf> {
    let mut f = File::open(input)?;
    let file_len = f.metadata()?.len();

    let mut header_boxes: Vec<(u64, u64)> = Vec::new();
    let mut fragments: Vec<FragmentRef> = Vec::new();
    let mut pending_moof: Option<(u64, u64, f64, f64)> = None;
    let mut pos: u64 = 0;

    while pos + 8 <= file_len {
        f.seek(SeekFrom::Start(pos))?;
        let mut hdr = [0u8; 8];
        if f.read_exact(&mut hdr).is_err() {
            break;
        }
        let mut box_size = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as u64;
        let box_type = [hdr[4], hdr[5], hdr[6], hdr[7]];
        let mut hdr_len = 8u64;
        if box_size == 1 {
            let mut ext = [0u8; 8];
            if f.read_exact(&mut ext).is_err() {
                break;
            }
            box_size = u64::from_be_bytes(ext);
            hdr_len = 16;
        } else if box_size == 0 {
            box_size = file_len - pos;
        }
        if box_size < hdr_len || pos + box_size > file_len {
            break;
        }

        match &box_type {
            b"ftyp" | b"moov" => {
                header_boxes.push((pos, box_size));
            }
            b"moof" => {
                let mut moof_bytes = vec![0u8; box_size as usize];
                f.seek(SeekFrom::Start(pos))?;
                f.read_exact(&mut moof_bytes)?;
                let (v_start_ticks, v_dur_ticks) =
                    extract_moof_track1_range(&moof_bytes[hdr_len as usize..]);
                let ts = video_timescale.max(1) as f64;
                let s_sec = v_start_ticks as f64 / ts;
                let e_sec = (v_start_ticks + v_dur_ticks) as f64 / ts;
                pending_moof = Some((pos, box_size, s_sec, e_sec));
            }
            b"mdat" => {
                if let Some((m_off, m_sz, s_sec, e_sec)) = pending_moof.take() {
                    fragments.push(FragmentRef {
                        moof_offset: m_off,
                        moof_size: m_sz,
                        mdat_offset: pos,
                        mdat_size: box_size,
                        video_start_sec: s_sec,
                        video_end_sec: e_sec,
                    });
                }
            }
            _ => {}
        }

        pos += box_size;
    }

    if header_boxes.is_empty() || fragments.is_empty() {
        return Err(CaptureError::Pipeline(
            "Fragmented MP4 contains no valid GOP fragments to trim".into(),
        ));
    }

    let selected: Vec<&FragmentRef> = fragments
        .iter()
        .filter(|fr| fr.video_end_sec > start_sec && fr.video_start_sec < end_sec)
        .collect();
    let chosen: Vec<&FragmentRef> = if selected.is_empty() {
        // Snap to the closest fragment covering `start_sec`.
        let idx = fragments
            .iter()
            .rposition(|fr| fr.video_start_sec <= start_sec)
            .unwrap_or(0);
        vec![&fragments[idx]]
    } else {
        selected
    };

    let out_path = build_trimmed_output_path(input);
    let mut out = BufWriter::with_capacity(256 * 1024, File::create(&out_path)?);

    // Copy `ftyp` + `moov` verbatim.
    for (off, sz) in header_boxes {
        copy_range(&mut f, &mut out, off, sz)?;
    }

    // Track base decode time per track_id from the first selected fragment so all tracks rebase to 0.
    let mut base_dts_by_track: std::collections::HashMap<u32, u64> =
        std::collections::HashMap::new();
    for (seq_idx, fr) in chosen.iter().enumerate() {
        let mut moof_bytes = vec![0u8; fr.moof_size as usize];
        f.seek(SeekFrom::Start(fr.moof_offset))?;
        f.read_exact(&mut moof_bytes)?;

        rebase_moof_in_place(
            &mut moof_bytes,
            (seq_idx + 1) as u32,
            &mut base_dts_by_track,
        );
        out.write_all(&moof_bytes)?;
        copy_range(&mut f, &mut out, fr.mdat_offset, fr.mdat_size)?;
    }

    out.flush()?;
    Ok(out_path)
}

fn copy_range(src: &mut File, dst: &mut BufWriter<File>, offset: u64, len: u64) -> Result<()> {
    src.seek(SeekFrom::Start(offset))?;
    let mut remaining = len;
    let mut buf = [0u8; 64 * 1024];
    while remaining > 0 {
        let n = remaining.min(buf.len() as u64) as usize;
        src.read_exact(&mut buf[..n])?;
        dst.write_all(&buf[..n])?;
        remaining -= n as u64;
    }
    Ok(())
}

fn extract_moof_track1_range(moof_body: &[u8]) -> (u64, u64) {
    let mut off = 0usize;
    while off + 8 <= moof_body.len() {
        let sz = u32::from_be_bytes(moof_body[off..off + 4].try_into().unwrap_or([0; 4])) as usize;
        if sz < 8 || off + sz > moof_body.len() {
            break;
        }
        if &moof_body[off + 4..off + 8] == b"traf" {
            let traf = &moof_body[off + 8..off + sz];
            let mut tid = 0u32;
            let mut base = 0u64;
            let mut dur = 0u64;
            let mut cur = 0usize;
            while cur + 8 <= traf.len() {
                let csz =
                    u32::from_be_bytes(traf[cur..cur + 4].try_into().unwrap_or([0; 4])) as usize;
                if csz < 8 || cur + csz > traf.len() {
                    break;
                }
                let body = &traf[cur + 8..cur + csz];
                match &traf[cur + 4..cur + 8] {
                    b"tfhd" if body.len() >= 8 => {
                        tid = u32::from_be_bytes(body[4..8].try_into().unwrap_or([0; 4]));
                    }
                    b"tfdt" if body.len() >= 8 => {
                        if body[0] == 1 && body.len() >= 12 {
                            base = u64::from_be_bytes(body[4..12].try_into().unwrap_or([0; 8]));
                        } else {
                            base =
                                u32::from_be_bytes(body[4..8].try_into().unwrap_or([0; 4])) as u64;
                        }
                    }
                    b"trun" if body.len() >= 8 => {
                        let flags = u32::from_be_bytes(body[0..4].try_into().unwrap_or([0; 4]))
                            & 0x00FF_FFFF;
                        let count = u32::from_be_bytes(body[4..8].try_into().unwrap_or([0; 4]));
                        let mut p = 8usize;
                        if (flags & 0x001) != 0 {
                            p += 4;
                        }
                        if (flags & 0x004) != 0 {
                            p += 4;
                        }
                        let has_dur = (flags & 0x100) != 0;
                        let has_sz = (flags & 0x200) != 0;
                        let has_fl = (flags & 0x400) != 0;
                        let has_ct = (flags & 0x800) != 0;
                        let stride = (has_dur as usize
                            + has_sz as usize
                            + has_fl as usize
                            + has_ct as usize)
                            * 4;
                        for _ in 0..count {
                            if p + stride > body.len() {
                                break;
                            }
                            if has_dur {
                                dur +=
                                    u32::from_be_bytes(body[p..p + 4].try_into().unwrap_or([0; 4]))
                                        as u64;
                            }
                            p += stride;
                        }
                    }
                    _ => {}
                }
                cur += csz;
            }
            if tid == 1 {
                return (base, dur);
            }
        }
        off += sz;
    }
    (0, 0)
}

fn rebase_moof_in_place(
    moof: &mut [u8],
    new_seq: u32,
    base_dts_by_track: &mut std::collections::HashMap<u32, u64>,
) {
    if moof.len() < 8 {
        return;
    }
    let mut off = 8usize;
    while off + 8 <= moof.len() {
        let sz = u32::from_be_bytes(moof[off..off + 4].try_into().unwrap_or([0; 4])) as usize;
        if sz < 8 || off + sz > moof.len() {
            break;
        }
        let ty = [moof[off + 4], moof[off + 5], moof[off + 6], moof[off + 7]];
        if &ty == b"mfhd" && sz >= 16 {
            moof[off + 12..off + 16].copy_from_slice(&new_seq.to_be_bytes());
        } else if &ty == b"traf" {
            let traf = &mut moof[off + 8..off + sz];
            let mut tid = 0u32;
            let mut cur = 0usize;
            while cur + 8 <= traf.len() {
                let csz =
                    u32::from_be_bytes(traf[cur..cur + 4].try_into().unwrap_or([0; 4])) as usize;
                if csz < 8 || cur + csz > traf.len() {
                    break;
                }
                let cty = [traf[cur + 4], traf[cur + 5], traf[cur + 6], traf[cur + 7]];
                let body = &mut traf[cur + 8..cur + csz];
                if &cty == b"tfhd" && body.len() >= 8 {
                    tid = u32::from_be_bytes(body[4..8].try_into().unwrap_or([0; 4]));
                } else if &cty == b"tfdt" && body.len() >= 8 && tid != 0 {
                    if body[0] == 1 && body.len() >= 12 {
                        let dts = u64::from_be_bytes(body[4..12].try_into().unwrap_or([0; 8]));
                        let base = *base_dts_by_track.entry(tid).or_insert(dts);
                        let rebased = dts.saturating_sub(base);
                        body[4..12].copy_from_slice(&rebased.to_be_bytes());
                    } else {
                        let dts =
                            u32::from_be_bytes(body[4..8].try_into().unwrap_or([0; 4])) as u64;
                        let base = *base_dts_by_track.entry(tid).or_insert(dts);
                        let rebased = dts.saturating_sub(base) as u32;
                        body[4..8].copy_from_slice(&rebased.to_be_bytes());
                    }
                }
                cur += csz;
            }
        }
        off += sz;
    }
}
