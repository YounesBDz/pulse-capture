#![cfg(windows)]
//! Automated QA & Regression Test Suite for Pulse Capture.
//! Covers crash-safe fMP4 duration/trimming, collision-free file naming, bounded replay audio
//! ring buffers, truncated crash-recovery, and live hardware/software/replay stress tests.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process::Command;

use pulse_capture_core::audio::aac::EncodedAudioPacket;
use pulse_capture_core::encoder::{EncodedVideoPacket, VideoCodec};
use pulse_capture_core::fmp4::FragmentedMp4Muxer;
use pulse_capture_core::gallery::{ensure_unique_path, scan_fmp4_duration_sec};
use pulse_capture_core::replay::ReplayRingBuffer;
use pulse_capture_core::trim::trim_mp4_lossless;

fn fake_h264_sps_pps() -> Vec<u8> {
    // Minimal valid Annex-B SPS + PPS NAL units (Baseline 640x360) for structural MP4 muxing tests.
    vec![
        0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0xC0, 0x1E, 0xD9, 0x00, 0xA0, 0x47, 0xFE, 0xC8, 0x00,
        0x00, 0x00, 0x01, 0x68, 0xCE, 0x38, 0x80,
    ]
}

fn fake_idr_nal() -> Vec<u8> {
    vec![0x00, 0x00, 0x00, 0x01, 0x65, 0x88, 0x84, 0x21, 0xA0]
}

fn fake_p_nal() -> Vec<u8> {
    vec![0x00, 0x00, 0x00, 0x01, 0x41, 0x9A, 0x22, 0x11]
}

fn ffprobe_available() -> bool {
    Command::new("ffprobe")
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn ffprobe_summary(path: &Path) -> Option<String> {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name,width,height:format=duration",
            "-of",
            "compact=p=0:nk=1",
        ])
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[test]
fn qa_unique_path_never_overwrites_existing_files() {
    let dir = std::env::temp_dir().join("pulse_qa_unique_path");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let p1 = ensure_unique_path(&dir, "clip_001", "mp4");
    assert_eq!(p1.file_name().unwrap(), "clip_001.mp4");
    fs::write(&p1, b"first").unwrap();

    let p2 = ensure_unique_path(&dir, "clip_001", "mp4");
    assert_eq!(p2.file_name().unwrap(), "clip_001_2.mp4");
    fs::write(&p2, b"second").unwrap();

    let p3 = ensure_unique_path(&dir, "clip_001", "mp4");
    assert_eq!(p3.file_name().unwrap(), "clip_001_3.mp4");

    // Original file untouched
    assert_eq!(fs::read(&p1).unwrap(), b"first");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn qa_replay_ring_buffer_bounds_audio_when_video_stalls() {
    // 30-second replay buffer; simulate 10 minutes of audio with ZERO video frames arriving.
    let mut ring = ReplayRingBuffer::new_with_options(
        30,
        1920,
        1080,
        60,
        VideoCodec::H264,
        fake_h264_sps_pps(),
        true,
        true,
        true,
    );

    // 10 minutes @ 48 kHz / 1024 samples per AAC frame = ~28,125 packets
    for i in 0..28_125u64 {
        let pkt = EncodedAudioPacket {
            data: vec![0xAB; 256],
            pts_48k: i * 1024,
            duration_48k: 1024,
        };
        ring.push_audio(pkt.clone());
        ring.push_voice_audio(pkt.clone());
        ring.push_mic_audio(pkt);
    }

    // Push a single IDR frame so snapshot succeeds and verify audio stayed bounded (<= 36s).
    ring.push_video(EncodedVideoPacket {
        data: fake_idr_nal(),
        pts_90k: 0,
        dts_90k: 0,
        is_keyframe: true,
    });
    let snap = ring.snapshot().expect("snapshot with 1 IDR");
    // 35s max slack @ 46.875 AAC frames/sec ~= 1641 packets (well below 28,125!)
    assert!(
        snap.audio.len() <= 1700,
        "system audio leaked unbounded: {} packets",
        snap.audio.len()
    );
    assert!(
        snap.voice_audio.len() <= 1700,
        "voice audio leaked unbounded: {} packets",
        snap.voice_audio.len()
    );
    assert!(
        snap.mic_audio.len() <= 1700,
        "mic audio leaked unbounded: {} packets",
        snap.mic_audio.len()
    );
}

#[test]
fn qa_fmp4_duration_and_lossless_trim_work_on_crash_safe_clips() {
    let dir = std::env::temp_dir().join("pulse_qa_fmp4_trim");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let src_path = dir.join("test_6s_fmp4.mp4");

    // Write 3 GOPs x 2 seconds = 6.0 seconds at 30 FPS (180 frames) + 1 AAC track
    let mut mux = FragmentedMp4Muxer::create(
        &src_path,
        640,
        360,
        30,
        VideoCodec::H264,
        &fake_h264_sps_pps(),
        1,
    )
    .expect("create fMP4");

    for f in 0..180u64 {
        let is_key = f % 60 == 0;
        let pts_90k = f * 3000; // 30 FPS -> 3000 ticks/frame at 90 kHz
        mux.write_video(EncodedVideoPacket {
            data: if is_key { fake_idr_nal() } else { fake_p_nal() },
            pts_90k,
            dts_90k: pts_90k as i64,
            is_keyframe: is_key,
        })
        .unwrap();
    }
    for a in 0..280u64 {
        mux.write_audio(&EncodedAudioPacket {
            data: vec![0xDE, 0xAD, 0xBE, 0xEF],
            pts_48k: a * 1024,
            duration_48k: 1024,
        })
        .unwrap();
    }
    let _ = mux.finish(180 * 3000).expect("finish fMP4");

    // 1. Verify fMP4 duration scanner reports ~6.0s (BUG-03 regression)
    let dur = scan_fmp4_duration_sec(&src_path, 90_000).expect("fMP4 duration must be detected");
    assert!(
        (dur - 6.0).abs() < 0.15,
        "expected ~6.0s fMP4 duration, got {dur:.3}s"
    );

    // 2. Losslessly trim [2.0s, 5.5s] on fMP4 (BUG-02 regression)
    let trimmed = trim_mp4_lossless(&src_path, 2.0, 5.5).expect("trim fMP4 must succeed");
    assert!(trimmed.exists());
    let clips = pulse_capture_core::gallery::list_clips(&dir).expect("list clips");
    let trim_item = clips
        .iter()
        .find(|c| Path::new(&c.path) == trimmed.as_path())
        .expect("trimmed clip must appear in gallery");
    let trim_dur = trim_item
        .duration_sec
        .expect("trimmed clip must report duration via gallery");
    assert!(
        (3.2..=4.5).contains(&trim_dur),
        "expected ~3.5-4.0s trimmed duration, got {trim_dur:.3}s"
    );

    // 3. Second trim in the same second must NOT overwrite the first trim (BUG-04 regression)
    let trimmed2 = trim_mp4_lossless(&src_path, 2.0, 5.5).expect("second trim must succeed");
    assert_ne!(trimmed, trimmed2, "second trim must get a unique filename");

    // 4. Crash-recovery simulation: append truncated garbage to a copy and verify earlier GOPs survive
    let crashed_path = dir.join("crashed_fmp4.mp4");
    fs::copy(&src_path, &crashed_path).unwrap();
    {
        let mut f = OpenOptions::new().append(true).open(&crashed_path).unwrap();
        // Incomplete `moof` header claiming 100 KB when power failed
        f.write_all(&100_000u32.to_be_bytes()).unwrap();
        f.write_all(b"moof").unwrap();
        f.write_all(&[0u8; 24]).unwrap();
    }
    let recovered_dur = scan_fmp4_duration_sec(&crashed_path, 90_000)
        .expect("truncated fMP4 must still recover all previously flushed fragments");
    assert!(
        (recovered_dur - 6.0).abs() < 0.15,
        "expected 6.0s recovered from truncated fMP4, got {recovered_dur:.3}s"
    );

    let _ = fs::remove_dir_all(&dir);
}

/// Live hardware QA stress test: Pause/Resume, rapid start/stop cycles, Software H.264 fallback,
/// Instant Replay save, fMP4 lossless trim, and `ffprobe` validation on all output MP4s.
#[cfg(windows)]
#[test]
#[ignore = "requires live Windows desktop display and GPU/audio hardware"]
fn qa_live_hardware_stress_and_ffprobe_suite() {
    use pulse_capture_core::engine::RecordingEngine;
    use pulse_capture_core::settings::AppSettings;
    use std::time::Duration;

    let base_dir = std::env::temp_dir().join("pulse_qa_live_stress");
    let _ = fs::remove_dir_all(&base_dir);
    let replay_dir = base_dir.join("Replays");

    let engine = RecordingEngine::new();

    // --- 1. Pause/Resume recording + fMP4 duration + lossless trim + ffprobe ---
    let mut cfg = AppSettings {
        output_dir: base_dir.to_string_lossy().into_owned(),
        replay_output_dir: replay_dir.to_string_lossy().into_owned(),
        fps: 60,
        resolution: "720p".into(),
        bitrate_mbps: 10,
        audio_loopback: true,
        audio_mic: false,
        crash_safe_fmp4: true,
        video_codec: "h264".into(),
        encoder_preference: "auto".into(),
        ..Default::default()
    };

    let p1 = engine
        .start_recording(&cfg)
        .expect("start pause/resume test");
    std::thread::sleep(Duration::from_millis(2200));
    assert!(engine.toggle_pause().expect("pause"));
    std::thread::sleep(Duration::from_millis(1200));
    assert!(!engine.toggle_pause().expect("resume"));
    std::thread::sleep(Duration::from_millis(2200));
    let info1 = engine.stop_recording().expect("stop pause/resume test");
    println!(
        "QA-1 Pause/Resume fMP4: dur={:.2}s, frames={}, unique={}, dup={}, drop={}, av_delta={:.1}ms, host_bytes={}",
        info1.duration_sec,
        info1.video_frames,
        info1.unique_frames,
        info1.duplicated_frames,
        info1.dropped_frames,
        info1.av_end_delta_ms,
        info1.nvenc_host_bytes
    );
    assert!(info1.duration_sec >= 3.5 && info1.duration_sec <= 6.0);
    assert!(Path::new(&p1).exists());
    let scanned_dur = scan_fmp4_duration_sec(Path::new(&p1), 90_000).expect("fMP4 duration");
    assert!(
        scanned_dur >= 3.0,
        "scanned fMP4 duration too short: {scanned_dur}"
    );
    if ffprobe_available() {
        let probe = ffprobe_summary(Path::new(&p1)).expect("ffprobe pause/resume fMP4");
        println!("QA-1 ffprobe: {probe}");
        assert!(probe.contains("h264"));
    }
    let trimmed = trim_mp4_lossless(Path::new(&p1), 0.5, 3.0).expect("lossless trim live fMP4");
    if ffprobe_available() {
        let probe = ffprobe_summary(&trimmed).expect("ffprobe trimmed live fMP4");
        println!("QA-1 trimmed ffprobe: {probe}");
        assert!(probe.contains("h264"));
    }

    // --- 2. 3 rapid start/stop cycles ---
    let mut cycle_paths = Vec::new();
    for i in 0..3 {
        let cp = engine.start_recording(&cfg).expect("rapid start");
        std::thread::sleep(Duration::from_millis(800));
        let ci = engine.stop_recording().expect("rapid stop");
        println!(
            "QA-2 Cycle {}: dur={:.2}s, frames={}",
            i + 1,
            ci.duration_sec,
            ci.video_frames
        );
        assert!(ci.video_frames >= 10);
        cycle_paths.push(cp);
    }
    assert_ne!(cycle_paths[0], cycle_paths[1]);
    assert_ne!(cycle_paths[1], cycle_paths[2]);

    // --- 3. Software H.264 Fallback test ---
    cfg.encoder_preference = "software".into();
    cfg.fps = 30;
    let sw_path = engine
        .start_recording(&cfg)
        .expect("start software H.264 fallback");
    std::thread::sleep(Duration::from_millis(1600));
    let sw_info = engine
        .stop_recording()
        .expect("stop software H.264 fallback");
    println!(
        "QA-3 Software H.264 Fallback: dur={:.2}s, frames={}, av_delta={:.1}ms",
        sw_info.duration_sec, sw_info.video_frames, sw_info.av_end_delta_ms
    );
    assert!(sw_info.video_frames >= 20);
    if ffprobe_available() {
        let probe = ffprobe_summary(Path::new(&sw_path)).expect("ffprobe software H.264");
        println!("QA-3 ffprobe: {probe}");
        assert!(probe.contains("h264"));
    }

    // --- 4. Instant Replay arm + 2 consecutive saves + clean stop ---
    cfg.encoder_preference = "auto".into();
    cfg.fps = 60;
    cfg.replay_seconds = 30;
    engine.start_replay(&cfg).expect("arm instant replay");
    std::thread::sleep(Duration::from_millis(2800));
    let r1 = engine.save_replay(&cfg).expect("save replay #1");
    std::thread::sleep(Duration::from_millis(400));
    let r2 = engine.save_replay(&cfg).expect("save replay #2");
    engine.stop_replay();
    println!(
        "QA-4 Instant Replay: #1={:.2}s ({}), #2={:.2}s ({})",
        r1.duration_sec, r1.output_path, r2.duration_sec, r2.output_path
    );
    assert_ne!(r1.output_path, r2.output_path);
    if ffprobe_available() {
        let p_r1 = ffprobe_summary(Path::new(&r1.output_path)).expect("ffprobe replay #1");
        println!("QA-4 replay #1 ffprobe: {p_r1}");
        assert!(p_r1.contains("h264"));
    }

    // --- 5. Screenshot during idle + invalid HWND graceful error ---
    let shot = engine.take_screenshot(&cfg).expect("screenshot");
    assert!(Path::new(&shot).exists());

    let mut bad_cfg = cfg.clone();
    bad_cfg.capture_mode = "window".into();
    bad_cfg.window_hwnd = Some(0x7FFF_FFFF);
    assert!(
        engine.start_recording(&bad_cfg).is_err(),
        "invalid HWND must return Err, never panic"
    );

    let _ = fs::remove_dir_all(&base_dir);
}
