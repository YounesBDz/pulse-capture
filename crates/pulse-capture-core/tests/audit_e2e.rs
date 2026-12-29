//! Comprehensive Pulse Capture Functionality & Error-State Audit Test Suite.
//! Covers Settings persistence/sanitization, Gallery file ops, Resolution scaler,
//! WASAPI enumeration, Error handling, and REAL Windows hardware Recording / Pause /
//! Resume / Stop / Instant Replay / Handoff / Screenshot / Lossless Trim.

#![allow(clippy::field_reassign_with_default)]

use std::fs;
#[cfg(windows)]
use std::fs::File;
#[cfg(windows)]
use std::io::BufReader;
use std::path::PathBuf;
#[cfg(windows)]
use std::sync::Mutex;
#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use std::time::Duration;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use pulse_capture_core::audio::wasapi::enumerate_audio_devices;
use pulse_capture_core::d3d11::resolve_target_dimensions;
use pulse_capture_core::engine::RecordingEngine;
use pulse_capture_core::gallery::{delete_clip, list_clips_in_dirs, rename_clip};
use pulse_capture_core::settings::AppSettings;
#[cfg(windows)]
use pulse_capture_core::telemetry::detect_gpu;
use pulse_capture_core::trim::trim_mp4_lossless;

/// Serialize hardware capture tests so parallel test threads never fight over WGC/NVENC.
#[cfg(windows)]
static HW_LOCK: Mutex<()> = Mutex::new(());

fn temp_test_dir(tag: &str) -> PathBuf {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("pulse_audit_{tag}_{ts}"));
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

#[test]
fn settings_roundtrip_sanitization_and_corrupt_json_recovery() {
    let dir = temp_test_dir("settings");
    let cfg_path = dir.join("settings.json");

    // 1. Save & reload roundtrip
    let mut s = AppSettings::default();
    s.fps = 120;
    s.bitrate_mbps = 24;
    s.resolution = "1080p".into();
    s.replay_seconds = 180;
    s.theme = "light".into();
    s.output_dir = dir.to_string_lossy().into_owned();
    s.save_to_path(&cfg_path).expect("save valid settings");

    let loaded = AppSettings::load_from_path(&cfg_path);
    assert_eq!(loaded.fps, 120);
    assert_eq!(loaded.bitrate_mbps, 24);
    assert_eq!(loaded.resolution, "1080p");
    assert_eq!(loaded.replay_seconds, 180);
    assert_eq!(loaded.theme, "light");

    // 2. Sanitize extreme / invalid values
    let mut bad = AppSettings::default();
    bad.fps = 0;
    bad.bitrate_mbps = 9999;
    bad.replay_seconds = 1;
    bad.resolution = "INVALID".into();
    bad.capture_mode = "hacked".into();
    bad.overlay_position = "center-mars".into();
    bad.theme = "neon".into();
    bad.output_dir = "   ".into();
    let clean = bad.sanitized();
    assert_eq!(clean.fps, 15);
    assert_eq!(clean.bitrate_mbps, 100);
    assert_eq!(clean.replay_seconds, 30);
    assert_eq!(clean.resolution, "Native");
    assert_eq!(clean.capture_mode, "fullscreen");
    assert_eq!(clean.overlay_position, "top-right");
    assert_eq!(clean.theme, "dark");
    assert!(!clean.output_dir.trim().is_empty());

    // 3. Corrupt JSON recovers cleanly without panicking
    fs::write(&cfg_path, "{ not valid json !!!").expect("write corrupt json");
    let recovered = AppSettings::load_from_path(&cfg_path);
    assert_eq!(recovered.fps, 60);

    // 4. Invalid directory returns Err cleanly
    let mut bad_dir = AppSettings::default();
    #[cfg(windows)]
    {
        bad_dir.output_dir = "C:\\pulse_bad<>|dir".into();
    }
    #[cfg(not(windows))]
    {
        bad_dir.output_dir = "/dev/null/pulse_bad_dir".into();
    }
    assert!(bad_dir.ensure_output_dir().is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn gallery_list_rename_delete_and_error_cases() {
    let dir = temp_test_dir("gallery");
    let mp4_path = dir.join("clip_a.mp4");
    let png_path = dir.join("shot_a.png");
    let txt_path = dir.join("ignore.txt");
    fs::write(&mp4_path, b"dummy").unwrap();
    fs::write(&png_path, b"dummy").unwrap();
    fs::write(&txt_path, b"dummy").unwrap();

    // Deduplicates duplicate directory inputs and ignores non-media files
    let clips = list_clips_in_dirs(&[dir.as_path(), dir.as_path()]).expect("list clips");
    assert_eq!(clips.len(), 2);

    // Invalid rename names rejected
    assert!(rename_clip(&mp4_path, "").is_err());
    assert!(rename_clip(&mp4_path, "   ").is_err());
    assert!(rename_clip(&mp4_path, "...").is_err());
    assert!(rename_clip(&mp4_path, "///:::***").is_err());

    // Valid rename preserves extension
    let renamed = rename_clip(&mp4_path, "my_highlight").expect("rename clip");
    assert_eq!(renamed.file_name().unwrap(), "my_highlight.mp4");
    assert!(renamed.exists());
    assert!(!mp4_path.exists());

    // Collision rejected
    let other_mp4 = dir.join("other.mp4");
    fs::write(&other_mp4, b"dummy").unwrap();
    assert!(rename_clip(&other_mp4, "my_highlight").is_err());

    // Delete removes file and is safe if repeated
    delete_clip(&renamed).expect("delete clip");
    assert!(!renamed.exists());
    delete_clip(&renamed).expect("idempotent delete");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn resolution_scaler_dimensions_are_even_and_preserve_aspect() {
    assert_eq!(resolve_target_dimensions(3840, 2160, "1080p"), (1920, 1080));
    assert_eq!(resolve_target_dimensions(2560, 1440, "720p"), (1280, 720));
    assert_eq!(
        resolve_target_dimensions(1920, 1080, "Native"),
        (1920, 1080)
    );
    // Never upscales smaller sources
    assert_eq!(resolve_target_dimensions(1280, 720, "1080p"), (1280, 720));
    // Rounds odd dimensions down to even
    assert_eq!(
        resolve_target_dimensions(1919, 1079, "Native"),
        (1918, 1078)
    );
}

#[test]
fn engine_error_states_never_crash_or_freeze() {
    let engine = RecordingEngine::new();
    let settings = AppSettings::default();

    assert!(!engine.is_recording());
    assert!(!engine.is_paused());
    assert!(!engine.is_replay_active());
    assert!(engine.stop_recording().is_err());
    assert!(engine.toggle_pause().is_err());
    assert!(engine.save_replay(&settings).is_err());

    let mut invalid_settings = AppSettings::default();
    #[cfg(windows)]
    {
        invalid_settings.output_dir = "C:\\pulse_invalid<>|folder".into();
    }
    #[cfg(not(windows))]
    {
        invalid_settings.output_dir = "/dev/null/pulse_invalid_folder".into();
    }
    assert!(engine.start_recording(&invalid_settings).is_err());
    assert!(engine.take_screenshot(&invalid_settings).is_err());

    // Trim error cases
    assert!(trim_mp4_lossless(&PathBuf::from("C:\\nonexistent_pulse_clip.mp4"), 0.0, 2.0).is_err());
    let dir = temp_test_dir("trim_err");
    let fake = dir.join("fake.mp4");
    fs::write(&fake, b"not an mp4").unwrap();
    assert!(trim_mp4_lossless(&fake, 2.0, 1.0).is_err());
    assert!(trim_mp4_lossless(&fake, 0.0, 2.0).is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn wasapi_audio_device_enumeration_works() {
    let outputs = enumerate_audio_devices(false);
    let mics = enumerate_audio_devices(true);
    // Should succeed cleanly on Windows without panicking; at least 0+ active devices.
    println!("WASAPI outputs: {}, mics: {}", outputs.len(), mics.len());
}

#[cfg(windows)]
#[test]
fn real_hardware_record_pause_resume_stop_and_lossless_trim() {
    let _guard = HW_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = temp_test_dir("rec_e2e");
    let gpu = detect_gpu();
    println!(
        "Detected GPU: {} (NVENC: {})",
        gpu.name, gpu.nvenc_available
    );

    let mut settings = AppSettings::default();
    settings.output_dir = dir.to_string_lossy().into_owned();
    settings.replay_output_dir = dir.to_string_lossy().into_owned();
    settings.fps = 60;
    settings.bitrate_mbps = 12;
    settings.resolution = "Native".into();
    settings.audio_loopback = true;
    settings.audio_mic = false;

    let engine = RecordingEngine::new();
    let rec_path = engine
        .start_recording(&settings)
        .expect("start real hardware recording");
    assert!(engine.is_recording());

    // Repeated start click must cleanly error instead of crashing
    assert!(engine.start_recording(&settings).is_err());

    thread::sleep(Duration::from_millis(1400));

    // Pause -> verify paused state -> Resume -> verify resumed state
    assert!(engine.toggle_pause().expect("pause recording"));
    assert!(engine.is_paused());
    thread::sleep(Duration::from_millis(600));
    assert!(!engine.toggle_pause().expect("resume recording"));
    assert!(!engine.is_paused());

    thread::sleep(Duration::from_millis(1400));

    let info = engine.stop_recording().expect("stop real recording");
    assert!(!engine.is_recording());
    assert_eq!(info.output_path, rec_path);
    assert!(
        info.video_frames >= 30,
        "expected >=30 video frames, got {}",
        info.video_frames
    );
    assert!(
        info.audio_frames >= 10,
        "expected >=10 audio frames, got {}",
        info.audio_frames
    );
    if gpu.nvenc_available {
        assert_eq!(
            info.nvenc_host_bytes, 0,
            "NVENC zero-copy must have host_bytes == 0"
        );
    }
    assert!(
        info.av_end_delta_ms.abs() < 60.0,
        "A/V sync delta too large after pause/resume: {} ms",
        info.av_end_delta_ms
    );

    // Verify valid MP4 container with Video + Audio tracks via Mp4Reader
    let path_buf = PathBuf::from(&rec_path);
    let fsize = fs::metadata(&path_buf).expect("mp4 exists").len();
    assert!(fsize > 10_000, "MP4 file suspiciously small: {fsize}");
    let reader = mp4::Mp4Reader::read_header(BufReader::new(File::open(&path_buf).unwrap()), fsize)
        .expect("valid MP4 header");
    assert!(reader.tracks().len() >= 2, "expected video + audio tracks");

    // Verify lossless GOP-aligned clip trimmer on the REAL recorded MP4
    let trimmed = trim_mp4_lossless(&path_buf, 0.2, 1.8).expect("lossless trim real MP4");
    let tsize = fs::metadata(&trimmed).expect("trimmed mp4 exists").len();
    assert!(tsize > 5_000, "trimmed MP4 too small: {tsize}");
    let t_reader =
        mp4::Mp4Reader::read_header(BufReader::new(File::open(&trimmed).unwrap()), tsize)
            .expect("trimmed MP4 parses cleanly");
    assert!(!t_reader.tracks().is_empty());

    println!(
        "E2E Record+Pause+Resume+Trim PASS: {} frames, {} audio frames, A/V delta {:.2} ms, host_bytes={}, trimmed={} bytes",
        info.video_frames, info.audio_frames, info.av_end_delta_ms, info.nvenc_host_bytes, tsize
    );

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn real_hardware_instant_replay_save_and_recording_handoff() {
    let _guard = HW_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = temp_test_dir("replay_e2e");

    let mut settings = AppSettings::default();
    settings.output_dir = dir.to_string_lossy().into_owned();
    settings.replay_output_dir = dir.to_string_lossy().into_owned();
    settings.fps = 60;
    settings.bitrate_mbps = 10;
    settings.replay_seconds = 30;
    settings.audio_loopback = true;
    settings.audio_mic = false;

    let engine = RecordingEngine::new();
    engine.start_replay(&settings).expect("arm instant replay");
    assert!(engine.is_replay_active());

    thread::sleep(Duration::from_millis(2400));
    assert!(
        engine.replay_buffered_sec() > 0.5,
        "expected buffered replay > 0.5s, got {}",
        engine.replay_buffered_sec()
    );

    let saved = engine.save_replay(&settings).expect("save instant replay");
    let rp_path = PathBuf::from(&saved.output_path);
    let rsize = fs::metadata(&rp_path).expect("replay mp4 exists").len();
    assert!(rsize > 10_000, "replay MP4 too small: {rsize}");
    let reader = mp4::Mp4Reader::read_header(BufReader::new(File::open(&rp_path).unwrap()), rsize)
        .expect("replay MP4 header valid");
    assert!(!reader.tracks().is_empty());

    // Verify clean Replay -> Manual Recording -> Replay auto-resume handoff
    let _rec_path = engine
        .start_recording(&settings)
        .expect("start recording while replay armed");
    assert!(engine.is_recording());
    thread::sleep(Duration::from_millis(1200));
    let _fin = engine
        .stop_recording()
        .expect("stop recording after handoff");
    assert!(!engine.is_recording());
    assert!(
        engine.is_replay_active(),
        "Instant Replay should automatically re-arm after manual recording stops"
    );

    engine.stop_replay();
    assert!(!engine.is_replay_active());
    println!(
        "E2E Instant Replay + Handoff PASS: saved {:.1}s ({} bytes)",
        saved.duration_sec, rsize
    );

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn real_hardware_screenshot_saves_valid_png() {
    let _guard = HW_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = temp_test_dir("shot_e2e");

    let mut settings = AppSettings::default();
    settings.output_dir = dir.to_string_lossy().into_owned();

    let engine = RecordingEngine::new();
    let shot_path = engine
        .take_screenshot(&settings)
        .expect("capture real PNG screenshot");
    let img = image::open(&shot_path).expect("decode saved PNG screenshot");
    assert!(img.width() >= 640 && img.height() >= 360);
    println!("E2E Screenshot PASS: {}x{} PNG", img.width(), img.height());

    let _ = fs::remove_dir_all(&dir);
}
