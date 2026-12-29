//! Audio subsystem: WASAPI loopback + microphone capture, drift-locked stereo mixer, and AAC encoding.

pub mod aac;
pub mod wasapi;

use std::collections::VecDeque;

use crate::audio::aac::AAC_FRAME_SAMPLES;
use crate::audio::wasapi::{AudioChunk, TARGET_CHANNELS, TARGET_SAMPLE_RATE};

/// One synchronized 1024-sample AAC frame across 3 independent audio stems:
/// `(pts_48k, system_or_game_pcm, discord_voice_pcm, mic_pcm)`.
pub type TripleAudioFrame = (u64, Vec<f32>, Vec<f32>, Vec<f32>);

/// Drift-locked 48 kHz stereo mixer that combines system loopback + microphone
/// and guarantees continuous timeline progression even when WASAPI loopback is idle.
pub struct DriftLockedAudioMixer {
    loopback_queue: VecDeque<f32>,
    discord_queue: VecDeque<f32>,
    mic_queue: VecDeque<f32>,
    /// Total stereo sample-frames emitted to the AAC encoder so far.
    pub emitted_frames: u64,
    /// Number of 1-sample micro-corrections applied to bound hardware crystal drift.
    pub drift_corrections: u64,
    /// Peak observed absolute drift in milliseconds.
    pub max_abs_drift_ms: f64,
    pub loopback_gain: f32,
    pub discord_gain: f32,
    pub mic_gain: f32,
    /// If true, mic audio is captured/mixed.
    pub mic_enabled: bool,
    /// If true, separate Discord/Voice chat audio is captured.
    pub discord_enabled: bool,
    /// If true, applies a smooth RMS noise gate (~ -42 dBFS) to suppress fan/keyboard hum.
    pub mic_noise_gate: bool,
    gate_gain: f32,
}

impl DriftLockedAudioMixer {
    pub fn new(mic_enabled: bool) -> Self {
        Self {
            loopback_queue: VecDeque::with_capacity(TARGET_SAMPLE_RATE as usize),
            discord_queue: VecDeque::with_capacity(TARGET_SAMPLE_RATE as usize / 2),
            mic_queue: VecDeque::with_capacity(TARGET_SAMPLE_RATE as usize),
            emitted_frames: 0,
            drift_corrections: 0,
            max_abs_drift_ms: 0.0,
            loopback_gain: 1.0,
            discord_gain: 1.0,
            mic_gain: 1.0,
            mic_enabled,
            discord_enabled: false,
            mic_noise_gate: false,
            gate_gain: 1.0,
        }
    }

    pub fn set_gains(&mut self, loopback_gain: f32, mic_gain: f32) {
        self.loopback_gain = loopback_gain.clamp(0.0, 2.0);
        self.mic_gain = mic_gain.clamp(0.0, 2.0);
    }

    pub fn set_discord(&mut self, enabled: bool, gain: f32) {
        self.discord_enabled = enabled;
        self.discord_gain = gain.clamp(0.0, 2.0);
    }

    pub fn set_mic_noise_gate(&mut self, enabled: bool) {
        self.mic_noise_gate = enabled;
        if !enabled {
            self.gate_gain = 1.0;
        }
    }

    /// Pushes a captured system loopback chunk into the loopback ring.
    pub fn push_loopback(&mut self, chunk: AudioChunk) {
        // Bound queue to ~250 ms to prevent runaway latency if an audio burst arrives.
        let max_floats = (TARGET_SAMPLE_RATE as usize / 4) * TARGET_CHANNELS;
        self.loopback_queue.extend(chunk.samples);
        while self.loopback_queue.len() > max_floats {
            self.loopback_queue.pop_front();
        }
    }

    /// Pushes a captured Discord/Voice-chat chunk into the voice ring.
    pub fn push_discord(&mut self, chunk: AudioChunk) {
        if !self.discord_enabled {
            return;
        }
        let max_floats = (TARGET_SAMPLE_RATE as usize / 4) * TARGET_CHANNELS;
        self.discord_queue.extend(chunk.samples);
        while self.discord_queue.len() > max_floats {
            self.discord_queue.pop_front();
        }
    }

    /// Pushes a captured microphone chunk into the mic ring.
    pub fn push_mic(&mut self, chunk: AudioChunk) {
        if !self.mic_enabled {
            return;
        }
        let max_floats = (TARGET_SAMPLE_RATE as usize / 4) * TARGET_CHANNELS;
        self.mic_queue.extend(chunk.samples);
        while self.mic_queue.len() > max_floats {
            self.mic_queue.pop_front();
        }
    }

    /// Computes a smooth per-frame mic noise gate gain (open above ~ -40 dBFS, closed below ~ -45 dBFS).
    fn compute_mic_gate_gain(&mut self, raw_mic: &[f32]) -> f32 {
        if !self.mic_noise_gate {
            self.gate_gain = 1.0;
            return 1.0;
        }
        if raw_mic.is_empty() {
            self.gate_gain *= 0.65;
            return self.gate_gain;
        }
        let sum_sq: f32 = raw_mic.iter().map(|s| s * s).sum();
        let rms = (sum_sq / raw_mic.len() as f32).sqrt();
        // ~0.010 is -40 dBFS (open threshold), ~0.0055 is -45 dBFS (close threshold).
        if rms >= 0.010 {
            self.gate_gain = (self.gate_gain + 0.55).min(1.0);
        } else if rms <= 0.0055 {
            self.gate_gain *= 0.55;
            if self.gate_gain < 0.01 {
                self.gate_gain = 0.0;
            }
        }
        self.gate_gain
    }

    /// Generates all 1024-sample AAC frames due up to `elapsed_hns` as 3 synchronized streams:
    /// `(pts_48k, system_or_game_pcm, discord_voice_pcm, mic_pcm)` for 3-track MP4 recording.
    pub fn drain_due_triple_frames(&mut self, elapsed_hns: i64) -> Vec<TripleAudioFrame> {
        let expected_frames =
            ((elapsed_hns.max(0) as u128 * TARGET_SAMPLE_RATE as u128) / 10_000_000u128) as u64;

        let mut frames_out = Vec::new();

        while self.emitted_frames + (AAC_FRAME_SAMPLES as u64) <= expected_frames {
            let drift_frames = self.emitted_frames as i64 - expected_frames as i64;
            let drift_ms = (drift_frames as f64) * 1000.0 / (TARGET_SAMPLE_RATE as f64);
            let residual_ms = (drift_ms + 21.333_333).abs().min(drift_ms.abs());
            if residual_ms > self.max_abs_drift_ms {
                self.max_abs_drift_ms = residual_ms;
            }

            let lb_buffered_frames = self.loopback_queue.len() / TARGET_CHANNELS;
            if lb_buffered_frames > (AAC_FRAME_SAMPLES * 4) {
                let _ = self.loopback_queue.pop_front();
                let _ = self.loopback_queue.pop_front();
                self.drift_corrections += 1;
            }
            let disc_buffered_frames = self.discord_queue.len() / TARGET_CHANNELS;
            if disc_buffered_frames > (AAC_FRAME_SAMPLES * 4) {
                let _ = self.discord_queue.pop_front();
                let _ = self.discord_queue.pop_front();
            }
            let mic_buffered_frames = self.mic_queue.len() / TARGET_CHANNELS;
            if mic_buffered_frames > (AAC_FRAME_SAMPLES * 4) {
                let _ = self.mic_queue.pop_front();
                let _ = self.mic_queue.pop_front();
            }

            let mut sys_pcm = Vec::with_capacity(AAC_FRAME_SAMPLES * TARGET_CHANNELS);
            let mut disc_pcm = Vec::with_capacity(AAC_FRAME_SAMPLES * TARGET_CHANNELS);
            let mut mic_raw = Vec::with_capacity(AAC_FRAME_SAMPLES * TARGET_CHANNELS);
            for _ in 0..AAC_FRAME_SAMPLES {
                let lb_l = self.loopback_queue.pop_front().unwrap_or(0.0);
                let lb_r = self.loopback_queue.pop_front().unwrap_or(0.0);
                sys_pcm.push((lb_l * self.loopback_gain).clamp(-1.0, 1.0));
                sys_pcm.push((lb_r * self.loopback_gain).clamp(-1.0, 1.0));

                if self.discord_enabled {
                    let dl = self.discord_queue.pop_front().unwrap_or(0.0);
                    let dr = self.discord_queue.pop_front().unwrap_or(0.0);
                    disc_pcm.push((dl * self.discord_gain).clamp(-1.0, 1.0));
                    disc_pcm.push((dr * self.discord_gain).clamp(-1.0, 1.0));
                } else {
                    disc_pcm.push(0.0);
                    disc_pcm.push(0.0);
                }

                if self.mic_enabled {
                    let ml = self.mic_queue.pop_front().unwrap_or(0.0);
                    let mr = self.mic_queue.pop_front().unwrap_or(0.0);
                    mic_raw.push(ml);
                    mic_raw.push(mr);
                } else {
                    mic_raw.push(0.0);
                    mic_raw.push(0.0);
                }
            }

            let gate = self.compute_mic_gate_gain(&mic_raw);
            let eff_mic_gain = self.mic_gain * gate;
            for s in &mut mic_raw {
                *s = (*s * eff_mic_gain).clamp(-1.0, 1.0);
            }

            let pts_48k = self.emitted_frames;
            self.emitted_frames += AAC_FRAME_SAMPLES as u64;
            frames_out.push((pts_48k, sys_pcm, disc_pcm, mic_raw));
        }

        frames_out
    }

    /// Generates all 1024-sample AAC frames due up to `elapsed_hns` as separate synchronized
    /// `(pts_48k, system_pcm, mic_pcm)` frames for 2-track MP4 recording.
    pub fn drain_due_split_frames(&mut self, elapsed_hns: i64) -> Vec<(u64, Vec<f32>, Vec<f32>)> {
        self.drain_due_triple_frames(elapsed_hns)
            .into_iter()
            .map(|(pts, sys, _disc, mic)| (pts, sys, mic))
            .collect()
    }

    /// Generates all 1024-sample AAC frames due up to `elapsed_hns` on the master QPC clock,
    /// mixed into a single stereo stream (for single-track mode).
    pub fn drain_due_frames(&mut self, elapsed_hns: i64) -> Vec<(u64, Vec<f32>)> {
        self.drain_due_split_frames(elapsed_hns)
            .into_iter()
            .map(|(pts, sys, mic)| {
                let mixed: Vec<f32> = sys
                    .into_iter()
                    .zip(mic)
                    .map(|(a, b)| (a + b).clamp(-1.0, 1.0))
                    .collect();
                (pts, mixed)
            })
            .collect()
    }

    /// Current audio timeline position in milliseconds.
    pub fn audio_time_ms(&self) -> f64 {
        (self.emitted_frames as f64 * 1000.0) / (TARGET_SAMPLE_RATE as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drift_locked_mixer_handles_intermittent_silence_over_10_minutes() {
        let mut mixer = DriftLockedAudioMixer::new(false);
        let step_hns = 100_000i64; // 10 ms ticks
        let ten_min_hns = 600 * 10_000_000i64;
        let mut t = 0i64;
        let mut total_aac_frames = 0u64;

        while t <= ten_min_hns {
            t += step_hns;
            if (t / 10_000_000) % 2 == 0 {
                mixer.push_loopback(AudioChunk {
                    samples: vec![0.1f32; 480 * 2],
                    qpc_hns: t,
                    is_silent: false,
                });
            }
            let due = mixer.drain_due_frames(t);
            total_aac_frames += due.len() as u64;
        }

        let audio_ms = mixer.audio_time_ms();
        let wall_ms = ten_min_hns as f64 / 10_000.0;
        let final_drift_ms = (audio_ms - wall_ms).abs();
        assert!(
            final_drift_ms < 22.0,
            "final 10-min drift {final_drift_ms:.3} ms exceeded 22 ms (limit 40 ms)"
        );
        assert!(total_aac_frames > 28_000);
    }

    #[test]
    fn drift_locked_mixer_compensates_continuous_crystal_skew_over_10_minutes() {
        let mut mixer = DriftLockedAudioMixer::new(false);
        let step_hns = 100_000i64; // 10 ms ticks
        let ten_min_hns = 600 * 10_000_000i64;
        let mut t = 0i64;

        // Continuous audio running +2083 ppm fast (481 frames per 10 ms instead of 480).
        while t <= ten_min_hns {
            t += step_hns;
            mixer.push_loopback(AudioChunk {
                samples: vec![0.1f32; 481 * 2],
                qpc_hns: t,
                is_silent: false,
            });
            let _ = mixer.drain_due_frames(t);
        }

        let audio_ms = mixer.audio_time_ms();
        let wall_ms = ten_min_hns as f64 / 10_000.0;
        let final_drift_ms = (audio_ms - wall_ms).abs();
        assert!(
            final_drift_ms < 22.0,
            "final 10-min skewed drift {final_drift_ms:.3} ms exceeded 22 ms"
        );
        assert!(
            mixer.drift_corrections > 0,
            "expected micro-slip drift corrections on skewed clock"
        );
    }

    #[test]
    fn split_frames_and_mic_noise_gate_separate_tracks_cleanly() {
        let mut mixer = DriftLockedAudioMixer::new(true);
        mixer.set_gains(0.5, 1.5);
        mixer.set_mic_noise_gate(true);

        // Push 10 frames of very quiet mic hum (0.001 RMS) + loud game audio (0.4).
        for _ in 0..10 {
            mixer.push_loopback(AudioChunk {
                samples: vec![0.4f32; AAC_FRAME_SAMPLES * 2],
                qpc_hns: 0,
                is_silent: false,
            });
            mixer.push_mic(AudioChunk {
                samples: vec![0.001f32; AAC_FRAME_SAMPLES * 2],
                qpc_hns: 0,
                is_silent: false,
            });
        }
        let split = mixer.drain_due_split_frames(180 * 10_000); // ~8 frames within 10 pushed
        assert!(!split.is_empty());
        let (_, sys_last, mic_last) = split.last().unwrap();
        // System audio scaled by 0.5 -> ~0.2
        assert!((sys_last[0] - 0.2).abs() < 0.01);
        // Mic noise gate suppressed low-level hum to near-zero
        assert!(
            mic_last[0].abs() < 0.0005,
            "mic hum was not gated: {}",
            mic_last[0]
        );

        // Now push clear voice (0.2 RMS) — gate must reopen!
        for _ in 0..8 {
            mixer.push_mic(AudioChunk {
                samples: vec![0.2f32; AAC_FRAME_SAMPLES * 2],
                qpc_hns: 0,
                is_silent: false,
            });
        }
        let split2 = mixer.drain_due_split_frames(320 * 10_000);
        let (_, _, mic_voice) = split2.last().unwrap();
        assert!(
            mic_voice[0] > 0.15,
            "mic gate failed to reopen for voice: {}",
            mic_voice[0]
        );
    }
}
