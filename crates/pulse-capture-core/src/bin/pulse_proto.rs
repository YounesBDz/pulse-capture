//! Milestone 1 CLI Prototype: Windows.Graphics.Capture -> NVENC D3D11 (zero-copy)
//! + WASAPI loopback/mic -> Media Foundation AAC-LC -> MP4 with QPC drift-locked A/V sync.

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn main() {
    eprintln!(
        "pulse-proto requires Windows x86_64 with NVIDIA NVENC; use pulse-capture-native instead."
    );
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win_x64 {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use anyhow::{Context, Result};
    use clap::Parser;
    use tracing::{info, warn};
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

    use pulse_capture_core::audio::DriftLockedAudioMixer;
    use pulse_capture_core::audio::aac::{AAC_BITRATE_BPS, MfAacEncoder};
    use pulse_capture_core::audio::wasapi::{
        TARGET_CHANNELS, TARGET_SAMPLE_RATE, WasapiCapture, WasapiSource,
    };
    use pulse_capture_core::capture::{WgcCaptureSession, enumerate_monitors};
    use pulse_capture_core::clock::MasterClock;
    use pulse_capture_core::d3d11::D3d11Context;
    use pulse_capture_core::encoder::VideoEncoderConfig;
    use pulse_capture_core::encoder::nvenc::NvencD3d11Encoder;
    use pulse_capture_core::muxer::PulseMp4Muxer;
    use pulse_capture_core::sync::AvSyncMonitor;

    #[derive(Parser, Debug)]
    #[command(
        name = "pulse-proto",
        about = "Pulse Capture Milestone 1 Prototype: Zero-copy WGC + NVENC + WASAPI/AAC A/V sync"
    )]
    struct Args {
        /// Output MP4 file path.
        #[arg(short, long, default_value = "pulse_capture_m1.mp4")]
        output: PathBuf,

        /// Recording duration in seconds.
        #[arg(short, long, default_value_t = 10)]
        duration: u64,

        /// Target frame rate (fps).
        #[arg(long, default_value_t = 60)]
        fps: u32,

        /// Video bitrate in Mbps.
        #[arg(long, default_value_t = 16)]
        bitrate_mbps: u32,

        /// Monitor index (0 = primary).
        #[arg(long, default_value_t = 0)]
        monitor: usize,

        /// Disable system audio loopback capture.
        #[arg(long, default_value_t = false)]
        no_audio: bool,

        /// Also mix default microphone input with system audio.
        #[arg(long, default_value_t = false)]
        mic: bool,
    }

    pub fn main() -> Result<()> {
        tracing_subscriber::fmt()
            .with_env_filter(
                tracing_subscriber::EnvFilter::try_from_default_env()
                    .unwrap_or_else(|_| "info".into()),
            )
            .init();

        let args = Args::parse();

        // Initialize WinRT (MTA) for Windows.Graphics.Capture and Media Foundation.
        // SAFETY: Paired with `RoUninitialize` before exit.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.context("RoInitialize failed")?;
        let res = run(args);
        // SAFETY: Matches `RoInitialize`.
        unsafe { RoUninitialize() };
        res
    }

    fn run(args: Args) -> Result<()> {
        let monitors = enumerate_monitors()?;
        info!(count = monitors.len(), "Detected display monitors");
        for m in &monitors {
            info!(
                index = m.index,
                width = m.width,
                height = m.height,
                primary = m.is_primary,
                "  Monitor"
            );
        }

        let d3d =
            D3d11Context::create_nvidia().context("Failed to initialize NVIDIA D3D11 device")?;
        info!(
            gpu = %d3d.adapter_info.name,
            vram_mb = d3d.adapter_info.dedicated_vram_mb,
            "Initialized NVIDIA D3D11 device (Optimus-safe)"
        );

        let capture = WgcCaptureSession::start_monitor(&d3d, args.monitor)
            .context("Failed to start Windows.Graphics.Capture session")?;
        info!(
            width = capture.width,
            height = capture.height,
            fps = args.fps,
            "Started WGC monitor capture"
        );

        let enc_cfg = VideoEncoderConfig {
            width: capture.width,
            height: capture.height,
            fps: args.fps,
            bitrate_bps: args.bitrate_mbps * 1_000_000,
            gop_seconds: 2,
            ..Default::default()
        };
        let mut video_encoder = NvencD3d11Encoder::new(&d3d, &enc_cfg)
            .context("Failed to create NVENC D3D11 encoder")?;
        let sps_pps = video_encoder.parameter_sets()?;

        let enable_audio = !args.no_audio;
        let mut loopback = if enable_audio {
            match WasapiCapture::start(WasapiSource::SystemLoopback) {
                Ok(c) => {
                    info!("Started WASAPI system loopback capture (48 kHz stereo)");
                    Some(c)
                }
                Err(e) => {
                    warn!(error = %e, "WASAPI loopback unavailable; falling back to silence-locked audio");
                    None
                }
            }
        } else {
            None
        };

        let mut mic = if enable_audio && args.mic {
            match WasapiCapture::start(WasapiSource::Microphone) {
                Ok(c) => {
                    info!("Started WASAPI microphone capture");
                    Some(c)
                }
                Err(e) => {
                    warn!(error = %e, "WASAPI microphone unavailable; continuing without mic");
                    None
                }
            }
        } else {
            None
        };

        let mut aac_encoder = if enable_audio {
            Some(
                MfAacEncoder::new(TARGET_SAMPLE_RATE, TARGET_CHANNELS as u32, AAC_BITRATE_BPS)
                    .context("Failed to initialize Media Foundation AAC encoder")?,
            )
        } else {
            None
        };

        let mut mixer = DriftLockedAudioMixer::new(mic.is_some());
        let mut muxer = PulseMp4Muxer::create(
            &args.output,
            capture.width as u16,
            capture.height as u16,
            args.fps,
            &sps_pps,
            enable_audio,
        )?;

        let mut sync_mon = AvSyncMonitor::default();

        // Wait for the first WGC frame so video and audio share the exact same t=0 anchor.
        let first_frame = capture
            .recv_timeout(Duration::from_secs(2))
            .context("Timed out waiting for first WGC frame")?;

        // Drain any pre-roll WASAPI buffers captured before t=0.
        if let Some(ref lb) = loopback {
            while lb.chunks().try_recv().is_ok() {}
        }
        if let Some(ref m) = mic {
            while m.chunks().try_recv().is_ok() {}
        }

        let clock = MasterClock::start_now();
        let wall_start = Instant::now();
        let target_dur = Duration::from_secs(args.duration);
        let min_frame_interval_hns = 10_000_000i64 / (args.fps.max(1) as i64);

        // Encode initial IDR keyframe at pts = 0.
        let initial_packets = video_encoder.encode_texture(&first_frame.texture, 0, true)?;
        for pkt in initial_packets {
            sync_mon.record_video(pkt.pts_90k);
            muxer.write_video(pkt)?;
        }
        let mut last_video_hns: i64 = 0;
        let mut last_frame = first_frame;

        info!(
            output = %args.output.display(),
            duration_sec = args.duration,
            "Recording started..."
        );

        while wall_start.elapsed() < target_dur {
            // 1. Drain any available WASAPI loopback & mic chunks into the drift-locked mixer.
            if let Some(ref lb) = loopback {
                while let Ok(chunk) = lb.chunks().try_recv() {
                    mixer.push_loopback(chunk);
                }
            }
            if let Some(ref m) = mic {
                while let Ok(chunk) = m.chunks().try_recv() {
                    mixer.push_mic(chunk);
                }
            }

            // 2. Receive WGC frames (short timeout so audio cadence stays tight even on static desktop).
            match capture.recv_timeout(Duration::from_millis(6)) {
                Some(frame) => {
                    let rel_hns = clock.relative_hns(frame.system_relative_time_hns);
                    // Pace to target FPS if desktop refreshes faster than target (e.g. 144Hz -> 60fps).
                    if rel_hns - last_video_hns >= (min_frame_interval_hns * 85) / 100 {
                        let pts_90k = MasterClock::hns_to_90k(rel_hns);
                        let packets =
                            video_encoder.encode_texture(&frame.texture, pts_90k, false)?;
                        for pkt in packets {
                            sync_mon.record_video(pkt.pts_90k);
                            muxer.write_video(pkt)?;
                        }
                        last_video_hns = rel_hns;
                        last_frame = frame;
                    }
                }
                None => {
                    // Static desktop: WGC only fires on damage. Repeat last GPU texture at ~30 fps
                    // cadence so A/V live delta stays < 35 ms and players seek cleanly.
                    let now_hns = clock.elapsed_hns();
                    let keepalive_hns = (min_frame_interval_hns * 2).max(333_333);
                    if now_hns - last_video_hns >= keepalive_hns {
                        let pts_90k = MasterClock::hns_to_90k(now_hns);
                        let packets =
                            video_encoder.encode_texture(&last_frame.texture, pts_90k, false)?;
                        for pkt in packets {
                            sync_mon.record_video(pkt.pts_90k);
                            muxer.write_video(pkt)?;
                        }
                        last_video_hns = now_hns;
                    }
                }
            }

            // 3. Emit all due 1024-sample AAC frames anchored to the QPC master clock.
            if let Some(ref mut aac) = aac_encoder {
                let elapsed_hns = clock.elapsed_hns();
                for (pts_48k, pcm_f32) in mixer.drain_due_frames(elapsed_hns) {
                    let packets = aac.encode_f32(&pcm_f32, pts_48k)?;
                    for pkt in packets {
                        sync_mon.record_audio(pkt.pts_48k + pkt.duration_48k as u64);
                        muxer.write_audio(&pkt)?;
                    }
                }
            }
        }

        // Flush encoders & finalize MP4 at exact QPC end timestamp.
        let end_hns = clock.elapsed_hns();
        capture.stop();
        if let Some(ref mut lb) = loopback {
            lb.stop();
        }
        if let Some(ref mut m) = mic {
            m.stop();
        }

        for pkt in video_encoder.finish()? {
            sync_mon.record_video(pkt.pts_90k);
            muxer.write_video(pkt)?;
        }
        if let Some(ref mut aac) = aac_encoder {
            for pkt in aac.finish()? {
                sync_mon.record_audio(pkt.pts_48k + pkt.duration_48k as u64);
                muxer.write_audio(&pkt)?;
            }
        }

        let stats = video_encoder.input_stats();
        let (total_v_90k, total_a_48k) = muxer.finish(MasterClock::hns_to_90k(end_hns))?;
        let elapsed_sec = wall_start.elapsed().as_secs_f64();

        let report = sync_mon.build_report(
            elapsed_sec,
            total_v_90k,
            total_a_48k,
            mixer.drift_corrections,
            stats.host_bytes,
            stats.registrations,
        );

        println!("\n=== Pulse Capture Milestone 1 Verification Report ===");
        println!("Output file            : {}", args.output.display());
        println!("Wall duration          : {:.3} s", report.duration_sec);
        println!(
            "Video track            : {} frames ({:.2} ms)",
            report.video_frames, report.video_duration_ms
        );
        println!(
            "Audio track (AAC 48k)  : {} frames ({:.2} ms)",
            report.audio_frames, report.audio_duration_ms
        );
        println!(
            "A/V end delta          : {:.2} ms (target: < 40.00 ms)",
            report.av_end_delta_ms
        );
        println!("Peak live A/V delta    : {:.2} ms", report.peak_av_drift_ms);
        println!(
            "Audio drift slips      : {}",
            report.audio_drift_corrections
        );
        println!(
            "NVENC zero-copy check  : host_bytes={} (MUST be 0), registrations={}",
            report.nvenc_host_bytes, report.nvenc_registrations
        );

        Ok(())
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn main() -> anyhow::Result<()> {
    win_x64::main()
}
