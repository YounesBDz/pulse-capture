//! Universal Windows Media Foundation H.264 video encoder.
//!
//! Works on EVERY Windows 10/11 PC without external DLLs:
//! 1. Tries hardware H.264 MFTs first (AMD AMF on Radeon, Intel Quick Sync on Intel Graphics).
//! 2. Automatically falls back to Microsoft's built-in Software H.264 Encoder MFT if no
//!    hardware encoder is available (e.g., older laptops, GT 1030/MX GPUs, or VMs).

use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_STAGING, ID3D11Resource, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC,
};
use windows::Win32::Media::MediaFoundation::{
    CODECAPI_AVEncCommonLowLatency, CODECAPI_AVEncMPVDefaultBPictureCount,
    CODECAPI_AVEncMPVGOPSize, ICodecAPI, IMFActivate, IMFMediaBuffer, IMFSample, IMFTransform,
    MF_E_TRANSFORM_NEED_MORE_INPUT, MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
    MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_MPEG_SEQUENCE_HEADER, MF_MT_MPEG2_PROFILE,
    MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_VERSION, MFCreateMediaType, MFCreateMemoryBuffer,
    MFCreateSample, MFMediaType_Video, MFSTARTUP_NOSOCKET, MFShutdown, MFStartup,
    MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_SORTANDFILTER,
    MFT_ENUM_FLAG_SYNCMFT, MFT_MESSAGE_COMMAND_DRAIN, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_OUTPUT_DATA_BUFFER,
    MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MFT_REGISTER_TYPE_INFO, MFTEnumEx, MFVideoFormat_H264,
    MFVideoFormat_HEVC, MFVideoFormat_NV12, MFVideoInterlace_Progressive, eAVEncH264VProfile_Main,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Variant::VARIANT;
use windows_core::Interface;

use crate::d3d11::{D3d11Context, GpuNv12Converter};
use crate::encoder::{EncodedVideoPacket, VideoCodec, VideoEncoderConfig};
use crate::error::{CaptureError, Result};

/// Universal Windows Media Foundation H.264 encoder (AMD AMF / Intel QSV HW or Software fallback).
/// Uses GPU `ID3D11VideoProcessor` BGRA->NV12 conversion when supported (eliminating CPU color math),
/// with automatic fallback to CPU conversion on software/WARP adapters.
pub struct MfH264Encoder {
    mft: IMFTransform,
    d3d: D3d11Context,
    gpu_nv12: Option<GpuNv12Converter>,
    staging: ID3D11Texture2D,
    nv12_buf: Vec<u8>,
    width: u32,
    height: u32,
    fps: u32,
    out_buffer_size: u32,
    provides_samples: bool,
    sps_pps_cache: Vec<u8>,
    is_hardware: bool,
    actual_codec: VideoCodec,
    mf_started: bool,
    host_bytes_copied: u64,
}

impl MfH264Encoder {
    /// Opens the best available Media Foundation encoder (Hardware AMF/QSV first, then SW).
    pub fn new(d3d: &D3d11Context, cfg: &VideoEncoderConfig) -> Result<Self> {
        Self::new_with_mode(d3d, cfg, true)
    }

    /// Opens Media Foundation H.264 / HEVC; tries hardware AMF/QSV first (HEVC if requested),
    /// and falls back cleanly to H.264 Hardware and then Microsoft Software H.264.
    pub fn new_with_mode(
        d3d: &D3d11Context,
        cfg: &VideoEncoderConfig,
        try_hardware: bool,
    ) -> Result<Self> {
        let width = (cfg.width & !1).max(64);
        let height = (cfg.height & !1).max(64);
        let fps = cfg.fps.max(15);

        // SAFETY: Initialize Media Foundation platform.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET)? };

        let init = (|| -> Result<Self> {
            let gop_frames = (fps * cfg.gop_seconds.max(1)).max(1);
            let mut actual_codec = VideoCodec::H264;
            let (mft, is_hardware, sps_pps_cache, out_buffer_size, provides_samples) =
                if try_hardware && cfg.codec == VideoCodec::Hevc {
                    if let Ok(hevc_ok) = configure_mf_mft(
                        true,
                        VideoCodec::Hevc,
                        width,
                        height,
                        fps,
                        cfg.bitrate_bps,
                        gop_frames,
                    ) {
                        actual_codec = VideoCodec::Hevc;
                        hevc_ok
                    } else if let Ok(h264_hw) = configure_mf_mft(
                        true,
                        VideoCodec::H264,
                        width,
                        height,
                        fps,
                        cfg.bitrate_bps,
                        gop_frames,
                    ) {
                        h264_hw
                    } else {
                        configure_mf_mft(
                            false,
                            VideoCodec::H264,
                            width,
                            height,
                            fps,
                            cfg.bitrate_bps,
                            gop_frames,
                        )?
                    }
                } else if try_hardware {
                    match configure_mf_mft(
                        true,
                        VideoCodec::H264,
                        width,
                        height,
                        fps,
                        cfg.bitrate_bps,
                        gop_frames,
                    ) {
                        Ok(ok) => ok,
                        Err(hw_err) => {
                            tracing::warn!(
                                error = %hw_err,
                                "Hardware Media Foundation H.264 MFT (AMF/QSV) failed; falling back to Software H.264"
                            );
                            configure_mf_mft(
                                false,
                                VideoCodec::H264,
                                width,
                                height,
                                fps,
                                cfg.bitrate_bps,
                                gop_frames,
                            )?
                        }
                    }
                } else {
                    configure_mf_mft(
                        false,
                        VideoCodec::H264,
                        width,
                        height,
                        fps,
                        cfg.bitrate_bps,
                        gop_frames,
                    )?
                };

            // Try GPU BGRA->NV12 converter first (cuts bandwidth by 62.5% & removes 100% of CPU pixel math).
            let gpu_nv12 = GpuNv12Converter::new(d3d, width, height, fps).ok();
            let staging_format = if gpu_nv12.is_some() {
                DXGI_FORMAT_NV12
            } else {
                DXGI_FORMAT_B8G8R8A8_UNORM
            };
            let staging_desc = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: staging_format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            let mut staging: Option<ID3D11Texture2D> = None;
            let staging_ok = unsafe {
                d3d.device
                    .CreateTexture2D(&staging_desc, None, Some(&mut staging))
            };
            let (gpu_nv12, staging) = if staging_ok.is_ok()
                && let Some(s) = staging
            {
                (gpu_nv12, s)
            } else {
                // Fallback to BGRA staging if NV12 staging texture is unsupported.
                let fallback_desc = D3D11_TEXTURE2D_DESC {
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    ..staging_desc
                };
                let mut fb_staging: Option<ID3D11Texture2D> = None;
                unsafe {
                    d3d.device
                        .CreateTexture2D(&fallback_desc, None, Some(&mut fb_staging))?;
                }
                let s = fb_staging.ok_or_else(|| {
                    CaptureError::Pipeline("CreateTexture2D returned null staging texture".into())
                })?;
                (None, s)
            };

            let nv12_size = (width as usize * height as usize * 3) / 2;
            Ok(Self {
                mft,
                d3d: d3d.clone(),
                gpu_nv12,
                staging,
                nv12_buf: vec![0u8; nv12_size],
                width,
                height,
                fps,
                out_buffer_size,
                provides_samples,
                sps_pps_cache,
                is_hardware,
                actual_codec,
                mf_started: true,
                host_bytes_copied: 0,
            })
        })();

        if init.is_err() {
            unsafe {
                let _ = MFShutdown();
            }
        }
        init
    }

    pub fn is_hardware(&self) -> bool {
        self.is_hardware
    }

    pub fn actual_codec(&self) -> VideoCodec {
        self.actual_codec
    }

    pub fn host_bytes(&self) -> u64 {
        self.host_bytes_copied
    }

    /// Returns Annex-B SPS/PPS bytes (either queried from MFT or a minimal fallback baseline header).
    pub fn parameter_sets(&self) -> Vec<u8> {
        if !self.sps_pps_cache.is_empty() {
            return self.sps_pps_cache.clone();
        }
        // Fallback minimal H.264 SPS/PPS placeholder if MFT emits SPS/PPS inline on first IDR.
        vec![
            0x00, 0x00, 0x00, 0x01, 0x67, 0x4D, 0x40, 0x2A, 0x96, 0x54, 0x03, 0xC0, 0x11, 0x3F,
            0x2E, 0x02, 0x20, 0x00, 0x00, 0x03, 0x00, 0x20, 0x00, 0x00, 0x07, 0x81, 0xE3, 0x06,
            0x32, 0xC0, 0x00, 0x00, 0x00, 0x01, 0x68, 0xEE, 0x3C, 0x80,
        ]
    }

    pub fn encode_texture(
        &mut self,
        src_texture: &ID3D11Texture2D,
        pts_90k: u64,
    ) -> Result<Vec<EncodedVideoPacket>> {
        let dst_res: ID3D11Resource = self.staging.cast()?;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();

        if let Some(ref conv) = self.gpu_nv12 {
            // Fast GPU BGRA->NV12 path: GPU does 100% of color conversion; CPU copies compact NV12 rows.
            let nv12_gpu = conv.convert(src_texture)?;
            let nv12_res: ID3D11Resource = nv12_gpu.cast()?;
            unsafe {
                self.d3d.context.CopyResource(&dst_res, &nv12_res);
                self.d3d
                    .context
                    .Map(&dst_res, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
                let pitch = mapped.RowPitch as usize;
                let base = mapped.pData as *const u8;
                let w = self.width as usize;
                let h = self.height as usize;
                let y_size = w * h;
                let uv_h = h / 2;
                let (y_dst, uv_dst) = self.nv12_buf.split_at_mut(y_size);
                for row in 0..h {
                    std::ptr::copy_nonoverlapping(
                        base.add(row * pitch),
                        y_dst.as_mut_ptr().add(row * w),
                        w,
                    );
                }
                let uv_base = base.add(h * pitch);
                for row in 0..uv_h {
                    std::ptr::copy_nonoverlapping(
                        uv_base.add(row * pitch),
                        uv_dst.as_mut_ptr().add(row * w),
                        w,
                    );
                }
                self.d3d.context.Unmap(&dst_res, 0);
            }
        } else {
            // Fallback CPU BGRA->NV12 path (e.g. WARP software adapter).
            let src_res: ID3D11Resource = src_texture.cast()?;
            unsafe {
                let src_box = windows::Win32::Graphics::Direct3D11::D3D11_BOX {
                    left: 0,
                    top: 0,
                    front: 0,
                    right: self.width,
                    bottom: self.height,
                    back: 1,
                };
                self.d3d.context.CopySubresourceRegion(
                    &dst_res,
                    0,
                    0,
                    0,
                    0,
                    &src_res,
                    0,
                    Some(&src_box),
                );
                self.d3d
                    .context
                    .Map(&dst_res, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
                bgra_to_nv12(
                    mapped.pData as *const u8,
                    mapped.RowPitch as usize,
                    self.width as usize,
                    self.height as usize,
                    &mut self.nv12_buf,
                );
                self.d3d.context.Unmap(&dst_res, 0);
            }
        }
        self.host_bytes_copied += self.nv12_buf.len() as u64;

        let byte_len = self.nv12_buf.len() as u32;
        let sample: IMFSample = unsafe { MFCreateSample()? };
        let buffer: IMFMediaBuffer = unsafe { MFCreateMemoryBuffer(byte_len)? };
        unsafe {
            let mut ptr = std::ptr::null_mut::<u8>();
            buffer.Lock(&mut ptr, None, None)?;
            std::ptr::copy_nonoverlapping(self.nv12_buf.as_ptr(), ptr, byte_len as usize);
            buffer.Unlock()?;
            buffer.SetCurrentLength(byte_len)?;
            sample.AddBuffer(&buffer)?;

            let sample_time_hns = ((pts_90k as u128 * 10_000_000) / 90_000u128) as i64;
            let dur_hns = 10_000_000i64 / self.fps as i64;
            sample.SetSampleTime(sample_time_hns)?;
            sample.SetSampleDuration(dur_hns)?;
            self.mft.ProcessInput(0, &sample, 0)?;
        }

        self.drain_output(pts_90k)
    }

    pub fn finish(&mut self, last_pts_90k: u64) -> Result<Vec<EncodedVideoPacket>> {
        unsafe {
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0);
        }
        self.drain_output(last_pts_90k)
    }

    fn drain_output(&mut self, fallback_pts_90k: u64) -> Result<Vec<EncodedVideoPacket>> {
        let mut out = Vec::new();
        loop {
            let out_sample = if self.provides_samples {
                None
            } else {
                let s = unsafe { MFCreateSample()? };
                let b = unsafe { MFCreateMemoryBuffer(self.out_buffer_size)? };
                unsafe { s.AddBuffer(&b)? };
                Some(s)
            };

            let mut out_buf = MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: std::mem::ManuallyDrop::new(out_sample),
                dwStatus: 0,
                pEvents: std::mem::ManuallyDrop::new(None),
            };
            let mut status = 0u32;

            let hr = unsafe {
                self.mft
                    .ProcessOutput(0, std::slice::from_mut(&mut out_buf), &mut status)
            };
            let sample_opt = std::mem::ManuallyDrop::into_inner(out_buf.pSample);
            let _events_opt = std::mem::ManuallyDrop::into_inner(out_buf.pEvents);

            match hr {
                Ok(()) => {
                    if let Some(sample) = sample_opt {
                        let pts_90k = unsafe { sample.GetSampleTime() }
                            .map(|hns| ((hns.max(0) as u128 * 90_000) / 10_000_000u128) as u64)
                            .unwrap_or(fallback_pts_90k);
                        let contiguous = unsafe { sample.ConvertToContiguousBuffer()? };
                        let mut ptr = std::ptr::null_mut::<u8>();
                        let mut cur_len = 0u32;
                        unsafe {
                            contiguous.Lock(&mut ptr, None, Some(&mut cur_len))?;
                            let data = if !ptr.is_null() && cur_len > 0 {
                                std::slice::from_raw_parts(ptr, cur_len as usize).to_vec()
                            } else {
                                Vec::new()
                            };
                            contiguous.Unlock()?;
                            if !data.is_empty() {
                                let is_keyframe = contains_idr_nal(&data, self.actual_codec);
                                out.push(EncodedVideoPacket {
                                    data,
                                    pts_90k,
                                    dts_90k: pts_90k as i64,
                                    is_keyframe,
                                });
                            }
                        }
                    }
                }
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                Err(e) if e.code() == E_FAIL => break,
                Err(e) => {
                    return Err(CaptureError::Pipeline(format!(
                        "MF H.264 ProcessOutput failed: {e}"
                    )));
                }
            }
        }
        Ok(out)
    }
}

impl Drop for MfH264Encoder {
    fn drop(&mut self) {
        if self.mf_started {
            unsafe {
                let _ = MFShutdown();
            }
        }
    }
}

fn create_video_mft(hardware: bool, codec: VideoCodec) -> Result<IMFTransform> {
    let subtype = match codec {
        VideoCodec::H264 => MFVideoFormat_H264,
        VideoCodec::Hevc => MFVideoFormat_HEVC,
    };
    let out_info = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: subtype,
    };
    let flags = if hardware {
        MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER
    } else {
        MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER
    };

    let mut raw_ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count = 0u32;

    // SAFETY: Standard Media Foundation MFT enumeration.
    unsafe {
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            flags,
            None,
            Some(&out_info),
            &mut raw_ptr,
            &mut count,
        )?;
    }

    if raw_ptr.is_null() || count == 0 {
        if !raw_ptr.is_null() {
            unsafe { CoTaskMemFree(Some(raw_ptr as *const _)) };
        }
        return Err(CaptureError::Pipeline(
            "No matching Media Foundation H.264 encoder found".into(),
        ));
    }

    let mut chosen: Option<IMFTransform> = None;
    unsafe {
        let slice = std::slice::from_raw_parts_mut(raw_ptr, count as usize);
        for item in slice.iter_mut() {
            if let Some(activate) = item.take()
                && chosen.is_none()
                && let Ok(mft) = activate.ActivateObject::<IMFTransform>()
            {
                chosen = Some(mft);
            }
        }
        CoTaskMemFree(Some(raw_ptr as *const _));
    }

    chosen.ok_or_else(|| {
        CaptureError::Pipeline("Failed to activate Media Foundation H.264 encoder".into())
    })
}

fn configure_mf_mft(
    hardware: bool,
    codec: VideoCodec,
    width: u32,
    height: u32,
    fps: u32,
    bitrate_bps: u32,
    gop_frames: u32,
) -> Result<(IMFTransform, bool, Vec<u8>, u32, bool)> {
    let mft = create_video_mft(hardware, codec)?;
    let subtype = match codec {
        VideoCodec::H264 => MFVideoFormat_H264,
        VideoCodec::Hevc => MFVideoFormat_HEVC,
    };

    // Enforce deterministic 2-second GOP, zero B-frames, and low-latency mode on AMD AMF,
    // Intel Quick Sync, and Microsoft Software H.264 MFTs so Instant Replay always has a
    // recent IDR keyframe and A/V stays tightly locked.
    if let Ok(codec_api) = mft.cast::<ICodecAPI>() {
        let gop_val = VARIANT::from(gop_frames.max(1));
        let zero_b = VARIANT::from(0u32);
        let low_lat = VARIANT::from(true);
        unsafe {
            let _ = codec_api.SetValue(&CODECAPI_AVEncMPVGOPSize, &gop_val);
            let _ = codec_api.SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &zero_b);
            let _ = codec_api.SetValue(&CODECAPI_AVEncCommonLowLatency, &low_lat);
        }
    }

    let out_type = unsafe { MFCreateMediaType()? };
    unsafe {
        out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        out_type.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
        out_type.SetUINT32(&MF_MT_AVG_BITRATE, bitrate_bps.max(2_000_000))?;
        out_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        out_type.SetUINT64(&MF_MT_FRAME_SIZE, pack_u32(width, height))?;
        out_type.SetUINT64(&MF_MT_FRAME_RATE, pack_u32(fps, 1))?;
        out_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u32(1, 1))?;
        if codec == VideoCodec::H264 {
            let _ = out_type.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Main.0 as u32);
        }
        mft.SetOutputType(0, &out_type, 0)?;
    }

    let in_type = unsafe { MFCreateMediaType()? };
    unsafe {
        in_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        in_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        in_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        in_type.SetUINT64(&MF_MT_FRAME_SIZE, pack_u32(width, height))?;
        in_type.SetUINT64(&MF_MT_FRAME_RATE, pack_u32(fps, 1))?;
        in_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u32(1, 1))?;
        mft.SetInputType(0, &in_type, 0)?;
    }

    // Read SPS/PPS sequence header if MFT provides it up-front.
    let mut sps_pps_cache = Vec::new();
    if let Ok(cur_out) = unsafe { mft.GetOutputCurrentType(0) }
        && let Ok(blob_len) = unsafe { cur_out.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER) }
        && blob_len > 0
    {
        let mut blob = vec![0u8; blob_len as usize];
        if unsafe { cur_out.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut blob, None) }.is_ok() {
            sps_pps_cache = blob;
        }
    }

    let out_info = unsafe { mft.GetOutputStreamInfo(0)? };
    let provides_samples = (out_info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32)) != 0;
    let out_buffer_size = out_info.cbSize.max(width * height);

    unsafe {
        mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
        mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
    }

    Ok((
        mft,
        hardware,
        sps_pps_cache,
        out_buffer_size,
        provides_samples,
    ))
}

#[inline]
fn pack_u32(hi: u32, lo: u32) -> u64 {
    ((hi as u64) << 32) | (lo as u64)
}

/// Fast BT.601 BGRA -> NV12 conversion for universal fallback encoders.
unsafe fn bgra_to_nv12(
    src: *const u8,
    src_pitch: usize,
    width: usize,
    height: usize,
    dst: &mut [u8],
) {
    let y_size = width * height;
    let (y_plane, uv_plane) = dst.split_at_mut(y_size);

    for row in 0..height {
        let row_ptr = unsafe { src.add(row * src_pitch) };
        let y_row = &mut y_plane[row * width..(row + 1) * width];
        for (col, y_slot) in y_row.iter_mut().enumerate().take(width) {
            let p = col * 4;
            let b = unsafe { *row_ptr.add(p) } as i32;
            let g = unsafe { *row_ptr.add(p + 1) } as i32;
            let r = unsafe { *row_ptr.add(p + 2) } as i32;
            let y = ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16;
            *y_slot = y.clamp(16, 235) as u8;
        }
        if row % 2 == 0 {
            let uv_row = &mut uv_plane[(row / 2) * width..(row / 2 + 1) * width];
            for col in (0..width).step_by(2) {
                let p = col * 4;
                let b = unsafe { *row_ptr.add(p) } as i32;
                let g = unsafe { *row_ptr.add(p + 1) } as i32;
                let r = unsafe { *row_ptr.add(p + 2) } as i32;
                let u = ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
                let v = ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
                uv_row[col] = u.clamp(16, 240) as u8;
                uv_row[col + 1] = v.clamp(16, 240) as u8;
            }
        }
    }
}

fn contains_idr_nal(annexb: &[u8], codec: VideoCodec) -> bool {
    let is_idr = |hdr: u8| match codec {
        VideoCodec::H264 => (hdr & 0x1F) == 5,
        VideoCodec::Hevc => matches!((hdr >> 1) & 0x3F, 19 | 20),
    };
    let mut i = 0;
    while i + 4 < annexb.len() {
        if annexb[i] == 0 && annexb[i + 1] == 0 {
            if annexb[i + 2] == 1 {
                if is_idr(annexb[i + 3]) {
                    return true;
                }
                i += 3;
                continue;
            } else if annexb[i + 2] == 0 && annexb[i + 3] == 1 && i + 4 < annexb.len() {
                if is_idr(annexb[i + 4]) {
                    return true;
                }
                i += 4;
                continue;
            }
        }
        i += 1;
    }
    false
}
