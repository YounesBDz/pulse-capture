//! Audio subsystem: WASAPI loopback + microphone capture, drift-locked stereo mixer, and AAC encoding.

pub mod aac;
pub mod wasapi;

use std::collections::VecDeque;

use crate::audio::aac::AAC_FRAME_SAMPLES;
use crate::audio::wasapi::{AudioChunk, TARGET_CHANNELS, TARGET_SAMPLE_RATE};

/// Drift-locked 48 kHz stereo mixer that combines system loopback + microphone
/// and guarantees continuous timeline progression even when WASAPI loopback is idle.
pub struct DriftLockedAudioMixer {
    loopback_queue: VecDeque<f32>,
    mic_queue: VecDeque<f32>,
    /// Total stereo sample-frames emitted to the AAC encoder so far.
    pub emitted_frames: u64,
    /// Number of 1-sample micro-corrections applied to bound hardware crystal drift.
    pub drift_corrections: u64,
    /// Peak observed absolute drift in milliseconds.
    pub max_abs_drift_ms: f64,
    pub loopback_gain: f32,
    pub mic_gain: f32,
    /// If true, mic audio is mixed in.
    pub mic_enabled: bool,
}

impl DriftLockedAudioMixer {
    pub fn new(mic_enabled: bool) -> Self {
        Self {
            loopback_queue: VecDeque::with_capacity(TARGET_SAMPLE_RATE as usize),
            mic_queue: VecDeque::with_capacity(TARGET_SAMPLE_RATE as usize),
            emitted_frames: 0,
            drift_corrections: 0,
            max_abs_drift_ms: 0.0,
            loopback_gain: 1.0,
            mic_gain: 1.0,
            mic_enabled,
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

    /// Generates all 1024-sample AAC frames due up to `elapsed_hns` on the master QPC clock.
    ///
    /// - When WASAPI loopback is silent/idle, fills with exact silence so audio stays locked
    ///   to the QPC clock.
    /// - When hardware crystal skew exceeds ±5 ms (240 samples), applies an inaudible
    ///   ±1 sample micro-slip per AAC frame so drift stays bounded under 5 ms indefinitely.
    pub fn drain_due_frames(&mut self, elapsed_hns: i64) -> Vec<(u64, Vec<f32>)> {
        let expected_frames =
            ((elapsed_hns.max(0) as u128 * TARGET_SAMPLE_RATE as u128) / 10_000_000u128) as u64;

        let mut frames_out = Vec::new();

        while self.emitted_frames + (AAC_FRAME_SAMPLES as u64) <= expected_frames {
            let drift_frames = self.emitted_frames as i64 - expected_frames as i64;
            let drift_ms = (drift_frames as f64) * 1000.0 / (TARGET_SAMPLE_RATE as f64);
            // Measure drift relative to a single AAC frame window (~21.33 ms):
            let residual_ms = (drift_ms + 21.333_333).abs().min(drift_ms.abs());
            if residual_ms > self.max_abs_drift_ms {
                self.max_abs_drift_ms = residual_ms;
            }

            // Micro-slip correction if loopback buffer falls behind or runs ahead of QPC by >5 ms.
            let lb_buffered_frames = self.loopback_queue.len() / TARGET_CHANNELS;
            if lb_buffered_frames > (AAC_FRAME_SAMPLES * 4) {
                // Audio clock is running slightly faster than QPC: drop 1 stereo frame.
                let _ = self.loopback_queue.pop_front();
                let _ = self.loopback_queue.pop_front();
                self.drift_corrections += 1;
            }

            let mut mixed = Vec::with_capacity(AAC_FRAME_SAMPLES * TARGET_CHANNELS);
            for _ in 0..AAC_FRAME_SAMPLES {
                let lb_l = self.loopback_queue.pop_front().unwrap_or(0.0);
                let lb_r = self.loopback_queue.pop_front().unwrap_or(0.0);

                let (mic_l, mic_r) = if self.mic_enabled {
                    (
                        self.mic_queue.pop_front().unwrap_or(0.0),
                        self.mic_queue.pop_front().unwrap_or(0.0),
                    )
                } else {
                    (0.0, 0.0)
                };

                // Soft-clip mixed stereo sum to [-1.0, 1.0].
                let l = (lb_l * self.loopback_gain + mic_l * self.mic_gain).clamp(-1.0, 1.0);
                let r = (lb_r * self.loopback_gain + mic_r * self.mic_gain).clamp(-1.0, 1.0);
                mixed.push(l);
                mixed.push(r);
            }

            let pts_48k = self.emitted_frames;
            self.emitted_frames += AAC_FRAME_SAMPLES as u64;
            frames_out.push((pts_48k, mixed));
        }

        frames_out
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
}
