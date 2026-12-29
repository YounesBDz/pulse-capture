//! 100% Native Windows Media Foundation "< 10 MB Discord Compressor" (zero external ffmpeg.exe).
//!
//! Computes the exact target H.264 bitrate and resolution to guarantee the exported `.mp4` fits
//! comfortably under Discord's 10 MB free upload limit, transcoding via `IMFSourceReader` ->
//! `IMFSinkWriter`.

use std::path::{Path, PathBuf};

use crate::error::{CaptureError, Result};

/// Computed target encoding plan to hit a desired file size budget (e.g. 9.2 MB for Discord).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscordEncodePlan {
    pub width: u32,
    pub height: u32,
    pub video_bitrate_bps: u32,
    pub audio_bitrate_bps: u32,
}

/// Calculates optimal resolution and H.264/AAC bitrates to stay safely under `target_mb` (default 9.2 MB).
pub fn compute_discord_encoding_plan(
    duration_sec: f64,
    src_w: u32,
    src_h: u32,
    target_mb: f64,
) -> DiscordEncodePlan {
    let dur = duration_sec.max(1.0);
    // Reserve ~4% container overhead so final MP4 stays strictly below 10.0 MB.
    let usable_bits = (target_mb.clamp(2.0, 9.5) * 1024.0 * 1024.0 * 8.0) * 0.96;
    let total_bps = usable_bits / dur;

    // Windows Media Foundation's native AAC encoder supports 96/128/160/192 kbps (12000/16000 B/s).
    let audio_bitrate_bps = if total_bps < 2_000_000.0 {
        96_000
    } else {
        128_000
    };
    let video_bitrate_bps =
        (total_bps - audio_bitrate_bps as f64).clamp(250_000.0, 12_000_000.0) as u32;

    let max_h = if video_bitrate_bps >= 3_500_000 {
        1080u32
    } else if video_bitrate_bps >= 1_200_000 {
        720u32
    } else if video_bitrate_bps >= 550_000 {
        540u32
    } else {
        480u32
    };

    let (w, h) = if src_h > max_h && src_h > 0 && src_w > 0 {
        let scaled_w = ((src_w as f64 * max_h as f64) / src_h as f64).round() as u32;
        (scaled_w, max_h)
    } else {
        (src_w.max(320), src_h.max(240))
    };

    DiscordEncodePlan {
        width: ((w / 2) * 2).max(64),
        height: ((h / 2) * 2).max(64),
        video_bitrate_bps,
        audio_bitrate_bps,
    }
}

/// Compresses `input_path` into `<stem>_discord.mp4` strictly under ~9.5 MB using native Windows
/// Media Foundation (`IMFSourceReader` -> `IMFSinkWriter`) with zero external binaries.
#[cfg(windows)]
pub fn compress_mp4_for_discord(input_path: &Path, target_mb: f64) -> Result<PathBuf> {
    use windows::Win32::Media::MediaFoundation::{
        IMFAttributes, IMFMediaType, IMFSinkWriter, IMFSourceReader,
        MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT,
        MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_AVG_BITRATE,
        MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE,
        MF_MT_MPEG2_PROFILE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_PD_DURATION,
        MF_SINK_WRITER_DISABLE_THROTTLING, MF_SOURCE_READER_ALL_STREAMS,
        MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, MF_SOURCE_READERF_ENDOFSTREAM,
        MF_SOURCE_READERF_ERROR, MF_VERSION, MFAudioFormat_AAC, MFAudioFormat_PCM,
        MFCreateAttributes, MFCreateMediaType, MFCreateSinkWriterFromURL,
        MFCreateSourceReaderFromURL, MFMediaType_Audio, MFMediaType_Video, MFSTARTUP_NOSOCKET,
        MFShutdown, MFStartup, MFVideoFormat_H264, MFVideoFormat_NV12,
        MFVideoInterlace_Progressive,
    };
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    use windows_core::PCWSTR;

    if !input_path.exists() {
        return Err(CaptureError::InvalidConfig(
            "Input video file does not exist".into(),
        ));
    }

    let parent = input_path
        .parent()
        .ok_or_else(|| CaptureError::InvalidConfig("Invalid input path".into()))?;
    let stem = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("clip");
    let out_path = parent.join(format!("{stem}_discord.mp4"));

    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET)? };

    let res = (|| -> Result<PathBuf> {
        let in_w: Vec<u16> = input_path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let out_w: Vec<u16> = out_path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        let mut reader_attrs: Option<IMFAttributes> = None;
        unsafe {
            MFCreateAttributes(&mut reader_attrs, 1)?;
            if let Some(ref a) = reader_attrs {
                let _ = a.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1);
            }
        }
        let reader: IMFSourceReader =
            unsafe { MFCreateSourceReaderFromURL(PCWSTR(in_w.as_ptr()), reader_attrs.as_ref())? };

        // Discover the exact stream indices for the first Video and first Audio streams
        // (supports arbitrary track ordering and 2/3-track multi-audio recordings).
        let mut v_stream_idx: Option<u32> = None;
        let mut a_stream_idx: Option<u32> = None;
        for idx in 0..8u32 {
            let Ok(mt) = (unsafe { reader.GetNativeMediaType(idx, 0) }) else {
                break;
            };
            if let Ok(major) = unsafe { mt.GetGUID(&MF_MT_MAJOR_TYPE) } {
                if major == MFMediaType_Video && v_stream_idx.is_none() {
                    v_stream_idx = Some(idx);
                } else if major == MFMediaType_Audio && a_stream_idx.is_none() {
                    a_stream_idx = Some(idx);
                }
            }
        }
        let v_stream_idx = v_stream_idx
            .ok_or_else(|| CaptureError::Pipeline("Input MP4 has no video stream".into()))?;

        // Deselect all extra streams (e.g., extra audio tracks) so ReadSample only returns
        // the exact streams we route to the SinkWriter.
        unsafe {
            let _ = reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
            reader.SetStreamSelection(v_stream_idx, true)?;
            if let Some(a_idx) = a_stream_idx {
                let _ = reader.SetStreamSelection(a_idx, true);
            }
        }

        // Query source video dimensions, FPS, and duration.
        let native_v: IMFMediaType = unsafe { reader.GetNativeMediaType(v_stream_idx, 0)? };
        let frame_size = unsafe { native_v.GetUINT64(&MF_MT_FRAME_SIZE)? };
        let src_w = (frame_size >> 32) as u32;
        let src_h = (frame_size & 0xFFFF_FFFF) as u32;
        let fps_packed =
            unsafe { native_v.GetUINT64(&MF_MT_FRAME_RATE) }.unwrap_or(((30u64) << 32) | 1);
        let raw_fps_num = (fps_packed >> 32) as u32;
        let raw_fps_den = ((fps_packed & 0xFFFF_FFFF) as u32).max(1);
        let fps_num = if raw_fps_num > 0 {
            ((raw_fps_num as f64 / raw_fps_den as f64).round() as u32).clamp(15, 60)
        } else {
            30
        };
        let fps_den = 1u32;

        let dur_hns = unsafe {
            reader
                .GetPresentationAttribute(
                    windows::Win32::Media::MediaFoundation::MF_SOURCE_READER_MEDIASOURCE.0 as u32,
                    &MF_PD_DURATION,
                )
                .ok()
                .and_then(|pv| u64::try_from(&pv).ok())
                .unwrap_or(150_000_000)
        };
        let duration_sec = (dur_hns as f64 / 10_000_000.0).max(1.0);

        let plan = compute_discord_encoding_plan(duration_sec, src_w, src_h, target_mb);

        // Configure decoded NV12 video output from SourceReader (with scaling if plan downscales).
        let dec_v: IMFMediaType = unsafe { MFCreateMediaType()? };
        unsafe {
            dec_v.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            dec_v.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
            if plan.width != src_w || plan.height != src_h {
                let _ = dec_v.SetUINT64(
                    &MF_MT_FRAME_SIZE,
                    ((plan.width as u64) << 32) | (plan.height as u64),
                );
            }
            reader.SetCurrentMediaType(v_stream_idx, None, &dec_v)?;
        }
        let actual_in_v: IMFMediaType = unsafe { reader.GetCurrentMediaType(v_stream_idx)? };
        let actual_size = unsafe { actual_in_v.GetUINT64(&MF_MT_FRAME_SIZE) }
            .unwrap_or(((plan.width as u64) << 32) | (plan.height as u64));
        let enc_w = ((actual_size >> 32) as u32).max(64);
        let enc_h = ((actual_size & 0xFFFF_FFFF) as u32).max(64);

        // Check if an audio stream is present and request 48 kHz 16-bit stereo PCM.
        let active_a_stream = a_stream_idx.filter(|&a_idx| unsafe {
            let Ok(dec_a) = MFCreateMediaType() else {
                return false;
            };
            let ok = dec_a.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).is_ok()
                && dec_a.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).is_ok()
                && dec_a
                    .SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)
                    .is_ok()
                && dec_a.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).is_ok()
                && dec_a.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).is_ok()
                && reader.SetCurrentMediaType(a_idx, None, &dec_a).is_ok();
            if !ok {
                let _ = reader.SetStreamSelection(a_idx, false);
            }
            ok
        });

        let mut writer_attrs: Option<IMFAttributes> = None;
        unsafe {
            MFCreateAttributes(&mut writer_attrs, 1)?;
            if let Some(ref a) = writer_attrs {
                let _ = a.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1);
            }
        }
        let writer: IMFSinkWriter = unsafe {
            MFCreateSinkWriterFromURL(PCWSTR(out_w.as_ptr()), None, writer_attrs.as_ref())?
        };

        // Output H.264 video stream (Main Profile = 77 for universal Discord/browser playback)
        let out_v: IMFMediaType = unsafe { MFCreateMediaType()? };
        unsafe {
            out_v.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            out_v.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            out_v.SetUINT32(&MF_MT_AVG_BITRATE, plan.video_bitrate_bps)?;
            out_v.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            out_v.SetUINT32(&MF_MT_MPEG2_PROFILE, 77)?;
            out_v.SetUINT64(&MF_MT_FRAME_SIZE, ((enc_w as u64) << 32) | (enc_h as u64))?;
            out_v.SetUINT64(
                &MF_MT_FRAME_RATE,
                ((fps_num as u64) << 32) | (fps_den as u64),
            )?;
            out_v.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
        }
        let out_v_idx = unsafe {
            writer
                .AddStream(&out_v)
                .map_err(|e| CaptureError::Pipeline(format!("AddStream(H264) failed: {e}")))?
        };
        let in_v: IMFMediaType = unsafe { MFCreateMediaType()? };
        unsafe {
            in_v.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            in_v.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
            in_v.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            in_v.SetUINT64(&MF_MT_FRAME_SIZE, ((enc_w as u64) << 32) | (enc_h as u64))?;
            in_v.SetUINT64(
                &MF_MT_FRAME_RATE,
                ((fps_num as u64) << 32) | (fps_den as u64),
            )?;
            in_v.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
            writer
                .SetInputMediaType(out_v_idx, &in_v, None)
                .map_err(|e| {
                    CaptureError::Pipeline(format!("SetInputMediaType(NV12) failed: {e}"))
                })?;
        }

        // Output AAC audio stream (if source has audio)
        let out_a_idx = if active_a_stream.is_some() {
            let out_a: IMFMediaType = unsafe { MFCreateMediaType()? };
            unsafe {
                out_a.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                out_a.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
                out_a.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
                out_a.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                out_a.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                out_a.SetUINT32(
                    &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
                    plan.audio_bitrate_bps / 8,
                )?;
            }
            let idx = unsafe {
                writer
                    .AddStream(&out_a)
                    .map_err(|e| CaptureError::Pipeline(format!("AddStream(AAC) failed: {e}")))?
            };
            let in_a: IMFMediaType = unsafe { MFCreateMediaType()? };
            unsafe {
                in_a.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                in_a.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
                in_a.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
                in_a.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                in_a.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                in_a.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
                in_a.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 192_000)?;
                writer.SetInputMediaType(idx, &in_a, None).map_err(|e| {
                    CaptureError::Pipeline(format!("SetInputMediaType(PCM) failed: {e}"))
                })?;
            }
            Some(idx)
        } else {
            None
        };

        unsafe {
            writer
                .BeginWriting()
                .map_err(|e| CaptureError::Pipeline(format!("BeginWriting failed: {e}")))?
        };

        // Interleave explicit per-stream reads by timestamp so neither stream can starve
        // and EOF on one stream can never spin on MF_SOURCE_READER_ALL_STREAMS.
        let mut v_done = false;
        let mut a_done = active_a_stream.is_none();
        let mut v_ts = 0i64;
        let mut a_ts = 0i64;
        let mut v_written = 0u64;
        let mut a_written = 0u64;
        let mut empty_ticks = 0u32;

        while !v_done || !a_done {
            let read_video = if v_done {
                false
            } else if a_done {
                true
            } else {
                v_ts <= a_ts
            };
            let target_stream = if read_video {
                v_stream_idx
            } else {
                active_a_stream.unwrap_or(v_stream_idx)
            };

            let mut actual_idx = 0u32;
            let mut flags = 0u32;
            let mut ts = 0i64;
            let mut sample = None;
            unsafe {
                reader
                    .ReadSample(
                        target_stream,
                        0,
                        Some(&mut actual_idx),
                        Some(&mut flags),
                        Some(&mut ts),
                        Some(&mut sample),
                    )
                    .map_err(|e| {
                        CaptureError::Pipeline(format!("ReadSample({target_stream}) failed: {e}"))
                    })?;
            }

            let eof = (flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32)) != 0;
            let err = (flags & (MF_SOURCE_READERF_ERROR.0 as u32)) != 0;
            if eof || err {
                if read_video {
                    v_done = true;
                } else {
                    a_done = true;
                }
            }

            if let Some(s) = sample {
                empty_ticks = 0;
                if read_video {
                    v_ts = ts;
                    v_written += 1;
                    unsafe {
                        writer.WriteSample(out_v_idx, &s).map_err(|e| {
                            CaptureError::Pipeline(format!(
                                "WriteSample(video #{v_written}) failed: {e}"
                            ))
                        })?;
                    }
                } else if let Some(a_idx) = out_a_idx {
                    a_ts = ts;
                    a_written += 1;
                    unsafe {
                        writer.WriteSample(a_idx, &s).map_err(|e| {
                            CaptureError::Pipeline(format!(
                                "WriteSample(audio #{a_written}) failed: {e}"
                            ))
                        })?;
                    }
                }
            } else if !eof && !err {
                empty_ticks += 1;
                if empty_ticks > 64 {
                    break;
                }
            }
        }

        if v_written == 0 {
            return Err(CaptureError::Pipeline(
                "SourceReader produced 0 video frames during Discord compression".into(),
            ));
        }

        unsafe {
            writer.Finalize().map_err(|e| {
                CaptureError::Pipeline(format!(
                    "Finalize failed (v={v_written}, a={a_written}): {e}"
                ))
            })?;
        }
        Ok(out_path)
    })();

    unsafe {
        let _ = MFShutdown();
    }
    if com_ok {
        unsafe { CoUninitialize() };
    }
    res
}

#[cfg(not(windows))]
pub fn compress_mp4_for_discord(_input_path: &Path, _target_mb: f64) -> Result<PathBuf> {
    Err(CaptureError::Pipeline(
        "Native Discord compression is currently supported on Windows".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discord_plan_scales_bitrate_and_resolution_to_fit_under_10mb() {
        let short = compute_discord_encoding_plan(12.0, 1920, 1080, 9.2);
        assert_eq!(short.height, 1080);
        assert!(short.video_bitrate_bps >= 3_500_000);

        let med = compute_discord_encoding_plan(40.0, 1920, 1080, 9.2);
        assert_eq!(med.height, 720);
        assert_eq!(med.width, 1280);

        let long = compute_discord_encoding_plan(180.0, 1920, 1080, 9.2);
        assert_eq!(long.height, 480);
        let est_bytes =
            ((long.video_bitrate_bps as f64 + long.audio_bitrate_bps as f64) / 8.0) * 180.0;
        assert!(
            est_bytes < 10.0 * 1024.0 * 1024.0,
            "estimated size must stay under 10 MB"
        );
    }

    #[test]
    #[ignore = "requires live desktop display, GPU encoder, and Windows Media Foundation"]
    fn live_v070_record_bookmark_and_discord_compress_end_to_end() {
        let tmp_dir = std::env::temp_dir().join("pulse_v070_e2e_test");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let _ = std::fs::create_dir_all(&tmp_dir);

        let cfg = crate::settings::AppSettings {
            output_dir: tmp_dir.to_string_lossy().into_owned(),
            video_codec: "h264".into(),
            crash_safe_fmp4: true,
            per_game_subfolders: true,
            audio_loopback: true,
            audio_mic: false,
            fps: 30,
            resolution: "720p".into(),
            ..Default::default()
        };

        let engine = crate::engine::RecordingEngine::new();
        let rec_path = engine
            .start_recording(&cfg)
            .expect("start v0.7.0 recording");
        std::thread::sleep(std::time::Duration::from_millis(800));
        let bm = engine.add_bookmark().expect("drop live highlight bookmark");
        assert!(bm >= 0.05, "bookmark timestamp expected >= 0.05s, got {bm}");
        std::thread::sleep(std::time::Duration::from_millis(900));
        let info = engine.stop_recording().expect("stop v0.7.0 recording");
        assert!(
            info.video_frames >= 10,
            "expected >=10 frames, got {}",
            info.video_frames
        );

        // Verify per-game subfolder & bookmark sidecar
        let rec_pb = PathBuf::from(&rec_path);
        assert!(rec_pb.exists(), "recorded clip must exist");
        let loaded_markers = crate::gallery::load_markers(&rec_pb);
        assert_eq!(loaded_markers.len(), 1, "expected 1 saved bookmark marker");

        // Verify 1-click native Windows Media Foundation Discord <10 MB compressor
        let compressed = compress_mp4_for_discord(&rec_pb, 9.2)
            .expect("native MF Discord compression must succeed");
        let meta = std::fs::metadata(&compressed).expect("compressed mp4 exists");
        assert!(meta.len() > 2_000 && meta.len() < 10 * 1024 * 1024);
        println!(
            "v0.7.0 E2E OK: raw={} ({} B) -> discord={} ({} B), bookmark={:.2}s",
            rec_pb.display(),
            std::fs::metadata(&rec_pb).map(|m| m.len()).unwrap_or(0),
            compressed.display(),
            meta.len(),
            loaded_markers[0]
        );

        if let Ok(out) = std::process::Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_name,width,height",
                "-of",
                "csv=p=0",
            ])
            .arg(&compressed)
            .output()
            && out.status.success()
        {
            let probe = String::from_utf8_lossy(&out.stdout);
            println!("ffprobe compressed output:\n{probe}");
            assert!(
                probe.contains("h264"),
                "compressed MP4 must contain valid h264 stream"
            );
        }

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
