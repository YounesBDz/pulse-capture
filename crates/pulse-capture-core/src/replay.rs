//! GOP-aligned in-memory ring buffer for Instant Replay (30 s to 20 min).
//!
//! Stores compressed H.264 Annex-B video packets and raw AAC-LC audio packets in RAM
//! with zero disk writes while armed. Evicts old GOPs cleanly on IDR keyframe boundaries
//! and dumps a valid, re-based MP4 file in milliseconds on Save Replay (`Alt+F10`).

use std::collections::VecDeque;
use std::path::Path;

use crate::audio::aac::EncodedAudioPacket;
use crate::encoder::{EncodedVideoPacket, VideoCodec};
use crate::error::{CaptureError, Result};
use crate::fmp4::FragmentedMp4Muxer;
use crate::muxer::PulseMp4Muxer;

/// Snapshot of the ring buffer ready to be muxed to disk without blocking capture.
pub struct ReplaySnapshot {
    pub sps_pps: Vec<u8>,
    pub width: u16,
    pub height: u16,
    pub fps: u32,
    pub codec: VideoCodec,
    pub has_audio: bool,
    pub has_voice_track: bool,
    pub has_mic_track: bool,
    pub video: Vec<EncodedVideoPacket>,
    pub audio: Vec<EncodedAudioPacket>,
    pub voice_audio: Vec<EncodedAudioPacket>,
    pub mic_audio: Vec<EncodedAudioPacket>,
    pub markers_sec: Vec<f64>,
}

/// GOP-aligned rolling memory buffer for Instant Replay.
pub struct ReplayRingBuffer {
    max_duration_90k: u64,
    sps_pps: Vec<u8>,
    width: u16,
    height: u16,
    fps: u32,
    codec: VideoCodec,
    has_audio: bool,
    has_voice_track: bool,
    has_mic_track: bool,
    video: VecDeque<EncodedVideoPacket>,
    audio: VecDeque<EncodedAudioPacket>,
    voice_audio: VecDeque<EncodedAudioPacket>,
    mic_audio: VecDeque<EncodedAudioPacket>,
    bookmarks_90k: VecDeque<u64>,
}

impl ReplayRingBuffer {
    pub fn new(
        max_seconds: u32,
        width: u16,
        height: u16,
        fps: u32,
        sps_pps: Vec<u8>,
        has_audio: bool,
    ) -> Self {
        Self::new_with_options(
            max_seconds,
            width,
            height,
            fps,
            VideoCodec::H264,
            sps_pps,
            has_audio,
            false,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_with_options(
        max_seconds: u32,
        width: u16,
        height: u16,
        fps: u32,
        codec: VideoCodec,
        sps_pps: Vec<u8>,
        has_audio: bool,
        has_voice_track: bool,
        has_mic_track: bool,
    ) -> Self {
        let clamped_sec = max_seconds.clamp(10, 1200) as u64;
        let init_v_cap = (clamped_sec as usize * fps.max(15) as usize).min(8192);
        let init_a_cap = (clamped_sec as usize * 48).min(4096);
        Self {
            max_duration_90k: clamped_sec * 90_000,
            sps_pps,
            width,
            height,
            fps: fps.max(15),
            codec,
            has_audio,
            has_voice_track,
            has_mic_track,
            video: VecDeque::with_capacity(init_v_cap),
            audio: VecDeque::with_capacity(init_a_cap),
            voice_audio: VecDeque::with_capacity(if has_voice_track { init_a_cap } else { 0 }),
            mic_audio: VecDeque::with_capacity(if has_mic_track { init_a_cap } else { 0 }),
            bookmarks_90k: VecDeque::new(),
        }
    }

    pub fn push_video(&mut self, pkt: EncodedVideoPacket) {
        self.video.push_back(pkt);
        self.evict_expired();
    }

    pub fn push_audio(&mut self, pkt: EncodedAudioPacket) {
        if !self.has_audio {
            return;
        }
        self.audio.push_back(pkt);
        Self::evict_audio_queue(&mut self.audio, self.max_duration_90k);
    }

    pub fn push_voice_audio(&mut self, pkt: EncodedAudioPacket) {
        if !self.has_voice_track {
            return;
        }
        self.voice_audio.push_back(pkt);
        Self::evict_audio_queue(&mut self.voice_audio, self.max_duration_90k);
    }

    pub fn push_mic_audio(&mut self, pkt: EncodedAudioPacket) {
        if !self.has_mic_track {
            return;
        }
        self.mic_audio.push_back(pkt);
        Self::evict_audio_queue(&mut self.mic_audio, self.max_duration_90k);
    }

    /// Bounds an audio queue by `max_duration_90k` + 5s slack so RAM never grows unbounded
    /// even if video capture temporarily stalls (e.g. UAC prompt or minimized window).
    fn evict_audio_queue(q: &mut VecDeque<EncodedAudioPacket>, max_duration_90k: u64) {
        let Some(newest_48k) = q.back().map(|a| a.pts_48k) else {
            return;
        };
        let max_48k = ((max_duration_90k as u128 * 48_000) / 90_000u128) as u64 + 48_000 * 5;
        let cutoff_48k = newest_48k.saturating_sub(max_48k);
        while let Some(front) = q.front() {
            if front.pts_48k + front.duration_48k as u64 <= cutoff_48k {
                q.pop_front();
            } else {
                break;
            }
        }
    }

    /// Drops a highlight bookmark at the latest buffered video PTS and returns its relative seconds.
    pub fn push_bookmark_now(&mut self) -> f64 {
        let pts = self.video.back().map(|p| p.pts_90k).unwrap_or(0);
        self.bookmarks_90k.push_back(pts);
        let first = self.video.front().map(|p| p.pts_90k).unwrap_or(0);
        pts.saturating_sub(first) as f64 / 90_000.0
    }

    /// Current buffered duration in seconds.
    pub fn buffered_seconds(&self) -> f64 {
        let (Some(first), Some(last)) = (self.video.front(), self.video.back()) else {
            return 0.0;
        };
        last.pts_90k.saturating_sub(first.pts_90k) as f64 / 90_000.0
    }

    /// Evicts oldest GOPs while keeping the buffer starting on an IDR keyframe and
    /// preserving at least `max_duration_90k` of recent footage.
    fn evict_expired(&mut self) {
        let Some(newest_pts) = self.video.back().map(|p| p.pts_90k) else {
            return;
        };
        let cutoff_90k = newest_pts.saturating_sub(self.max_duration_90k);

        // Find the latest IDR keyframe at or before `cutoff_90k` so we never break a GOP.
        let mut drop_until_idx: Option<usize> = None;
        for (idx, pkt) in self.video.iter().enumerate() {
            if pkt.pts_90k > cutoff_90k {
                break;
            }
            if pkt.is_keyframe {
                drop_until_idx = Some(idx);
            }
        }

        if let Some(target_idx) = drop_until_idx
            && target_idx > 0
        {
            for _ in 0..target_idx {
                self.video.pop_front();
            }
            if let Some(new_first_v_90k) = self.video.front().map(|p| p.pts_90k) {
                let cutoff_48k = ((new_first_v_90k as u128 * 48_000) / 90_000u128) as u64;
                while let Some(a) = self.audio.front() {
                    if a.pts_48k + a.duration_48k as u64 <= cutoff_48k {
                        self.audio.pop_front();
                    } else {
                        break;
                    }
                }
                while let Some(v) = self.voice_audio.front() {
                    if v.pts_48k + v.duration_48k as u64 <= cutoff_48k {
                        self.voice_audio.pop_front();
                    } else {
                        break;
                    }
                }
                while let Some(m) = self.mic_audio.front() {
                    if m.pts_48k + m.duration_48k as u64 <= cutoff_48k {
                        self.mic_audio.pop_front();
                    } else {
                        break;
                    }
                }
                while let Some(&bm) = self.bookmarks_90k.front() {
                    if bm < new_first_v_90k {
                        self.bookmarks_90k.pop_front();
                    } else {
                        break;
                    }
                }
            }
        }
    }

    /// Takes a fast in-memory snapshot starting from the first IDR keyframe in the buffer.
    pub fn snapshot(&self) -> Result<ReplaySnapshot> {
        let start_idx = self
            .video
            .iter()
            .position(|p| p.is_keyframe)
            .ok_or_else(|| {
                CaptureError::Pipeline(
                    "Instant Replay buffer has no keyframe yet (wait 1–2s)".into(),
                )
            })?;

        let base_v_90k = self.video[start_idx].pts_90k;
        let base_a_48k = ((base_v_90k as u128 * 48_000) / 90_000u128) as u64;

        let video: Vec<EncodedVideoPacket> = self
            .video
            .iter()
            .skip(start_idx)
            .map(|p| {
                let rel = p.pts_90k.saturating_sub(base_v_90k);
                EncodedVideoPacket {
                    data: p.data.clone(),
                    pts_90k: rel,
                    dts_90k: rel as i64,
                    is_keyframe: p.is_keyframe,
                }
            })
            .collect();

        let audio: Vec<EncodedAudioPacket> = self
            .audio
            .iter()
            .filter(|a| a.pts_48k >= base_a_48k)
            .map(|a| EncodedAudioPacket {
                data: a.data.clone(),
                pts_48k: a.pts_48k.saturating_sub(base_a_48k),
                duration_48k: a.duration_48k,
            })
            .collect();

        let voice_audio: Vec<EncodedAudioPacket> = self
            .voice_audio
            .iter()
            .filter(|a| a.pts_48k >= base_a_48k)
            .map(|a| EncodedAudioPacket {
                data: a.data.clone(),
                pts_48k: a.pts_48k.saturating_sub(base_a_48k),
                duration_48k: a.duration_48k,
            })
            .collect();

        let mic_audio: Vec<EncodedAudioPacket> = self
            .mic_audio
            .iter()
            .filter(|a| a.pts_48k >= base_a_48k)
            .map(|a| EncodedAudioPacket {
                data: a.data.clone(),
                pts_48k: a.pts_48k.saturating_sub(base_a_48k),
                duration_48k: a.duration_48k,
            })
            .collect();

        let markers_sec: Vec<f64> = self
            .bookmarks_90k
            .iter()
            .filter(|&&bm| bm >= base_v_90k)
            .map(|&bm| bm.saturating_sub(base_v_90k) as f64 / 90_000.0)
            .collect();

        Ok(ReplaySnapshot {
            sps_pps: self.sps_pps.clone(),
            width: self.width,
            height: self.height,
            fps: self.fps,
            codec: self.codec,
            has_audio: self.has_audio && !audio.is_empty(),
            has_voice_track: self.has_voice_track && !voice_audio.is_empty(),
            has_mic_track: self.has_mic_track && !mic_audio.is_empty(),
            video,
            audio,
            voice_audio,
            mic_audio,
            markers_sec,
        })
    }
}

/// Muxes a `ReplaySnapshot` directly to an MP4 file on disk (no re-encoding) and writes any
/// highlight bookmark sidecar next to the clip.
pub fn write_replay_snapshot(snapshot: ReplaySnapshot, output_path: &Path) -> Result<f64> {
    if snapshot.video.is_empty() {
        return Err(CaptureError::Pipeline("Replay snapshot is empty".into()));
    }

    let last_pts_90k = snapshot.video.last().map(|p| p.pts_90k).unwrap_or(0);
    let default_step = (90_000 / snapshot.fps.max(15)) as u64;
    let end_pts_90k = last_pts_90k + default_step;

    let mut audio_tracks = 0u8;
    if snapshot.has_audio {
        audio_tracks += 1;
    }
    if snapshot.has_voice_track {
        audio_tracks += 1;
    }
    if snapshot.has_mic_track {
        audio_tracks += 1;
    }

    let markers = snapshot.markers_sec;
    let dur = if snapshot.codec == VideoCodec::Hevc {
        let mut muxer = FragmentedMp4Muxer::create(
            output_path,
            snapshot.width,
            snapshot.height,
            snapshot.fps,
            snapshot.codec,
            &snapshot.sps_pps,
            audio_tracks,
        )?;
        for pkt in snapshot.video {
            muxer.write_video(pkt)?;
        }
        let mut next_track = 0usize;
        if snapshot.has_audio {
            for pkt in &snapshot.audio {
                muxer.write_audio_track(next_track, pkt)?;
            }
            next_track += 1;
        }
        if snapshot.has_voice_track {
            for pkt in &snapshot.voice_audio {
                muxer.write_audio_track(next_track, pkt)?;
            }
            next_track += 1;
        }
        if snapshot.has_mic_track {
            for pkt in &snapshot.mic_audio {
                muxer.write_audio_track(next_track, pkt)?;
            }
        }
        let (total_v_90k, _) = muxer.finish(end_pts_90k)?;
        total_v_90k as f64 / 90_000.0
    } else {
        let mut muxer = PulseMp4Muxer::create_with_audio_tracks(
            output_path,
            snapshot.width,
            snapshot.height,
            snapshot.fps,
            &snapshot.sps_pps,
            audio_tracks,
        )?;
        for pkt in snapshot.video {
            muxer.write_video(pkt)?;
        }
        let mut next_track = 0usize;
        if snapshot.has_audio {
            for pkt in &snapshot.audio {
                muxer.write_audio_track(next_track, pkt)?;
            }
            next_track += 1;
        }
        if snapshot.has_voice_track {
            for pkt in &snapshot.voice_audio {
                muxer.write_audio_track(next_track, pkt)?;
            }
            next_track += 1;
        }
        if snapshot.has_mic_track {
            for pkt in &snapshot.mic_audio {
                muxer.write_audio_track(next_track, pkt)?;
            }
        }
        let (total_v_90k, _) = muxer.finish(end_pts_90k)?;
        total_v_90k as f64 / 90_000.0
    };

    if !markers.is_empty() {
        let _ = crate::gallery::save_markers(output_path, &markers);
    }
    Ok(dur)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_evicts_on_idr_boundaries_and_rebases_to_zero() {
        let mut ring = ReplayRingBuffer::new(10, 1920, 1080, 60, vec![0, 0, 0, 1, 0x67], true);
        // Push 20 seconds of simulated 60 fps frames with IDR every 2 seconds (120 frames).
        for f in 0u64..1200 {
            let pts_90k = f * 1500;
            ring.push_video(EncodedVideoPacket {
                data: vec![0, 0, 0, 1, if f % 120 == 0 { 0x65 } else { 0x41 }, 1, 2],
                pts_90k,
                dts_90k: pts_90k as i64,
                is_keyframe: f % 120 == 0,
            });
        }

        let snap = ring.snapshot().expect("snapshot");
        assert!(snap.video[0].is_keyframe, "snapshot must start on IDR");
        assert_eq!(snap.video[0].pts_90k, 0, "snapshot must rebase to pts 0");
        let dur_sec = snap.video.last().unwrap().pts_90k as f64 / 90_000.0;
        assert!(
            (9.5..=12.5).contains(&dur_sec),
            "expected ~10-12s GOP-aligned window, got {dur_sec:.2}s"
        );
    }
}
