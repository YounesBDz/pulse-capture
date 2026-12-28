//! Zero-dependency in-memory studio audio engine for UI micro-interactions and capture events.
//!
//! Synthesizes crisp 16-bit 44.1 kHz PCM WAV buffers once in `'static` memory (`OnceLock`) with
//! soft exponential envelopes and warm 2nd/3rd harmonics, then plays them asynchronously via
//! native Win32 `PlaySoundW` (`SND_MEMORY | SND_ASYNC | SND_NODEFAULT`).

use std::f32::consts::TAU;
use std::sync::OnceLock;

const SAMPLE_RATE: u32 = 44_100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundCue {
    ReplaySaved,
    RecordStart,
    RecordStop,
    Screenshot,
    Bookmark,
    UiClick,
    TabSwitch,
    Success,
    Error,
}

static WAV_REPLAY_SAVED: OnceLock<Vec<u8>> = OnceLock::new();
static WAV_RECORD_START: OnceLock<Vec<u8>> = OnceLock::new();
static WAV_RECORD_STOP: OnceLock<Vec<u8>> = OnceLock::new();
static WAV_SCREENSHOT: OnceLock<Vec<u8>> = OnceLock::new();
static WAV_BOOKMARK: OnceLock<Vec<u8>> = OnceLock::new();
static WAV_UI_CLICK: OnceLock<Vec<u8>> = OnceLock::new();
static WAV_TAB_SWITCH: OnceLock<Vec<u8>> = OnceLock::new();
static WAV_SUCCESS: OnceLock<Vec<u8>> = OnceLock::new();
static WAV_ERROR: OnceLock<Vec<u8>> = OnceLock::new();

fn wav_bytes(cue: SoundCue) -> &'static [u8] {
    match cue {
        SoundCue::ReplaySaved => WAV_REPLAY_SAVED.get_or_init(|| {
            // Crisp ascending studio triad (A5 -> C#6 -> E6) clearly audible over gameplay.
            build_wav_pcm(&[
                (880.0, 68, 0.20),
                (0.0, 14, 0.0),
                (1108.73, 68, 0.21),
                (0.0, 14, 0.0),
                (1318.51, 145, 0.24),
            ])
        }),
        SoundCue::RecordStart => WAV_RECORD_START.get_or_init(|| {
            // Warm rising studio ping (D5 -> A5).
            build_wav_pcm(&[(587.33, 60, 0.17), (0.0, 12, 0.0), (880.0, 105, 0.20)])
        }),
        SoundCue::RecordStop => WAV_RECORD_STOP.get_or_init(|| {
            // Smooth descending confirmation (A5 -> D5).
            build_wav_pcm(&[(880.0, 58, 0.17), (0.0, 12, 0.0), (587.33, 115, 0.18)])
        }),
        SoundCue::Screenshot => WAV_SCREENSHOT.get_or_init(|| {
            // Crisp optical shutter click (short high-frequency snap + soft body).
            build_wav_pcm(&[(1760.0, 22, 0.14), (1174.66, 36, 0.13)])
        }),
        SoundCue::Bookmark => WAV_BOOKMARK.get_or_init(|| {
            // Sparkling highlight pin chime (C6 -> G6).
            build_wav_pcm(&[(1046.5, 55, 0.18), (0.0, 12, 0.0), (1567.98, 125, 0.21)])
        }),
        SoundCue::UiClick => WAV_UI_CLICK.get_or_init(|| {
            // Whisper-subtle 18ms tactile glass tap for studio buttons.
            build_wav_pcm(&[(920.0, 18, 0.075)])
        }),
        SoundCue::TabSwitch => WAV_TAB_SWITCH.get_or_init(|| {
            // Soft 24ms airy pitch glide for nav & tab transitions.
            build_wav_pcm(&[(660.0, 12, 0.055), (820.0, 16, 0.065)])
        }),
        SoundCue::Success => WAV_SUCCESS.get_or_init(|| {
            // Clean emerald confirmation chime (E5 -> B5).
            build_wav_pcm(&[(659.25, 55, 0.15), (0.0, 10, 0.0), (987.77, 120, 0.19)])
        }),
        SoundCue::Error => WAV_ERROR.get_or_init(|| {
            // Soft muted low double-thud (never harsh).
            build_wav_pcm(&[(260.0, 55, 0.14), (0.0, 22, 0.0), (210.0, 85, 0.15)])
        }),
    }
}

/// Synthesizes a valid mono 16-bit PCM WAV byte vector from `(freq_hz, duration_ms, gain)` segments.
pub fn build_wav_pcm(segments: &[(f32, u32, f32)]) -> Vec<u8> {
    let mut samples: Vec<i16> = Vec::new();
    for &(freq, dur_ms, gain) in segments {
        let count = ((SAMPLE_RATE as u64 * dur_ms as u64) / 1000) as usize;
        if count == 0 {
            continue;
        }
        let attack = (count / 10).clamp(1, 140);
        for i in 0..count {
            if freq <= 0.0 || gain <= 0.0 {
                samples.push(0);
                continue;
            }
            let t = i as f32 / SAMPLE_RATE as f32;
            let env = if i < attack {
                // Smooth raised-cosine attack eliminates any click artifacts.
                let a = i as f32 / attack as f32;
                0.5 - 0.5 * (std::f32::consts::PI * a).cos()
            } else {
                let frac = (i - attack) as f32 / (count - attack).max(1) as f32;
                (1.0 - frac).powf(2.1)
            };
            // Warm studio harmonic blend (fundamental + soft 2nd & subtle 3rd harmonic).
            let wave = (TAU * freq * t).sin() * 0.80
                + (TAU * freq * 2.0 * t).sin() * 0.15
                + (TAU * freq * 3.0 * t).sin() * 0.05;
            let val = (wave * env * gain * i16::MAX as f32).clamp(i16::MIN as f32, i16::MAX as f32);
            samples.push(val as i16);
        }
    }

    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// Plays a notification or UI micro-interaction sound asynchronously if `enabled` is true.
pub fn play_cue(cue: SoundCue, enabled: bool) {
    if !enabled {
        return;
    }
    let wav = wav_bytes(cue);
    #[cfg(windows)]
    {
        use windows::Win32::Media::Audio::{
            PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT,
        };
        use windows::core::PCWSTR;

        // SAFETY: `wav` is backed by a `'static` `OnceLock<Vec<u8>>` so the pointer stays valid
        // for the entire duration of asynchronous playback.
        unsafe {
            let _ = PlaySoundW(
                PCWSTR::from_raw(wav.as_ptr() as *const u16),
                None,
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = wav;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthesized_cues_produce_valid_wav_headers() {
        for cue in [
            SoundCue::ReplaySaved,
            SoundCue::RecordStart,
            SoundCue::RecordStop,
            SoundCue::Screenshot,
            SoundCue::Bookmark,
            SoundCue::UiClick,
            SoundCue::TabSwitch,
            SoundCue::Success,
            SoundCue::Error,
        ] {
            let bytes = wav_bytes(cue);
            assert!(bytes.len() > 44);
            assert_eq!(&bytes[0..4], b"RIFF");
            assert_eq!(&bytes[8..12], b"WAVE");
            assert_eq!(&bytes[36..40], b"data");
            let data_len = u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize;
            assert_eq!(data_len + 44, bytes.len());
        }
    }
}
