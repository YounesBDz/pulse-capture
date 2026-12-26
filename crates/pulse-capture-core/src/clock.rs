//! Monotonic QPC master clock shared across WGC video capture and WASAPI audio capture.
//!
//! Both `Direct3D11CaptureFrame::SystemRelativeTime` and `IAudioCaptureClient::GetBuffer`'s
//! `pu64QPCPosition` report timestamps in 100-nanosecond (HNS) units derived from the
//! Windows QueryPerformanceCounter (QPC) clock.

use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

/// 100-nanosecond ticks per second (Windows HNS / TimeSpan unit).
pub const HNS_PER_SEC: i64 = 10_000_000;

/// Monotonic QPC-based master clock.
#[derive(Debug, Clone, Copy)]
pub struct MasterClock {
    freq: i64,
    start_hns: i64,
}

impl MasterClock {
    /// Creates a new master clock anchored at the current QPC instant.
    pub fn start_now() -> Self {
        let mut freq = 0i64;
        // SAFETY: `QueryPerformanceFrequency` writes a non-zero frequency on Windows XP+.
        unsafe {
            let _ = QueryPerformanceFrequency(&mut freq);
        }
        let freq = freq.max(1);
        let start_hns = qpc_now_hns_with_freq(freq);
        Self { freq, start_hns }
    }

    /// Returns the QPC frequency in ticks per second.
    #[inline]
    pub fn frequency(&self) -> i64 {
        self.freq
    }

    /// Returns the start anchor in 100-nanosecond QPC units.
    #[inline]
    pub fn start_hns(&self) -> i64 {
        self.start_hns
    }

    /// Returns the current QPC time in 100-nanosecond units.
    #[inline]
    pub fn now_hns(&self) -> i64 {
        qpc_now_hns_with_freq(self.freq)
    }

    /// Returns elapsed time since `start_now()` in 100-nanosecond units (clamped >= 0).
    #[inline]
    pub fn elapsed_hns(&self) -> i64 {
        (self.now_hns() - self.start_hns).max(0)
    }

    /// Converts an absolute QPC timestamp (in 100-nanosecond units) to elapsed HNS since start.
    #[inline]
    pub fn relative_hns(&self, absolute_hns: i64) -> i64 {
        (absolute_hns - self.start_hns).max(0)
    }

    /// Converts elapsed HNS to a 90 kHz MPEG/MP4 video timestamp.
    #[inline]
    pub fn hns_to_90k(hns: i64) -> u64 {
        let clamped = hns.max(0) as u128;
        ((clamped * 90_000) / (HNS_PER_SEC as u128)) as u64
    }

    /// Converts elapsed HNS to audio sample count at `sample_rate` Hz.
    #[inline]
    pub fn hns_to_samples(hns: i64, sample_rate: u32) -> u64 {
        let clamped = hns.max(0) as u128;
        ((clamped * sample_rate as u128) / (HNS_PER_SEC as u128)) as u64
    }

    /// Converts HNS to milliseconds (f64).
    #[inline]
    pub fn hns_to_ms(hns: i64) -> f64 {
        hns as f64 / 10_000.0
    }
}

/// Reads current QPC counter and converts to 100-nanosecond units using u128 to avoid overflow.
#[inline]
fn qpc_now_hns_with_freq(freq: i64) -> i64 {
    let mut counter = 0i64;
    // SAFETY: `QueryPerformanceCounter` writes the current monotonic counter.
    unsafe {
        let _ = QueryPerformanceCounter(&mut counter);
    }
    let hns = (counter as i128 * HNS_PER_SEC as i128) / (freq as i128);
    hns as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions_preserve_accuracy_over_10_minutes() {
        let ten_min_hns = 600 * HNS_PER_SEC;
        assert_eq!(MasterClock::hns_to_90k(ten_min_hns), 600 * 90_000);
        assert_eq!(MasterClock::hns_to_samples(ten_min_hns, 48_000), 600 * 48_000);
    }
}
