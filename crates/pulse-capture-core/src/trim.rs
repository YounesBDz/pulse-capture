//! Lossless pure-Rust GOP-aligned MP4 clip trimmer (zero re-encoding, zero external ffmpeg).

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

use mp4::{
    AacConfig, AudioObjectType, AvcConfig, ChannelConfig, MediaConfig, Mp4Config, Mp4Reader,
    Mp4Sample, Mp4Writer, SampleFreqIndex, TrackConfig, TrackType,
};

use crate::error::{CaptureError, Result};

/// Trims an `.mp4` clip losslessly between `[start_sec, end_sec]` (snapped to the nearest
/// preceding video keyframe so playback begins cleanly without artifacts).
/// Returns the saved output path (`<stem>_trimmed_<ts>.mp4`).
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

    // Find first sample >= req_start_ts, then walk backward to the nearest keyframe (`is_sync`).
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

    // Build output path: `<stem>_trimmed_<ts>.mp4` next to input.
    let parent = input.parent().unwrap_or_else(|| Path::new("."));
    let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("clip");
    let now_ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let out_path = parent.join(format!("{stem}_trimmed_{now_ts}.mp4"));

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
