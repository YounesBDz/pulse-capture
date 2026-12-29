//! Windows Media Foundation AAC-LC encoder (`CLSID_AACMFTEncoder`).
//!
//! Produces raw AAC-LC frames (1024 samples per frame, 48 kHz stereo, 192 kbps)
//! directly ready for MP4 muxing with zero external DLL dependencies.

use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Media::MediaFoundation::{
    AACMFTEncoder, IMFMediaBuffer, IMFSample, IMFTransform, MF_E_TRANSFORM_NEED_MORE_INPUT,
    MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, MF_MT_AAC_PAYLOAD_TYPE,
    MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT,
    MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_VERSION, MFAudioFormat_AAC, MFAudioFormat_PCM, MFCreateMediaType, MFCreateMemoryBuffer,
    MFCreateSample, MFMediaType_Audio, MFSTARTUP_NOSOCKET, MFShutdown, MFStartup,
    MFT_MESSAGE_COMMAND_DRAIN, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_OUTPUT_DATA_BUFFER,
    MFT_OUTPUT_STREAM_PROVIDES_SAMPLES,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};

use crate::error::{CaptureError, Result};

/// Standard AAC-LC frame length in samples per channel.
pub const AAC_FRAME_SAMPLES: usize = 1024;
/// Supported AAC bitrate in bits/sec (192 kbps = 24,000 bytes/sec).
pub const AAC_BITRATE_BPS: u32 = 192_000;

/// An encoded raw AAC-LC frame with its sample-domain presentation timestamp.
#[derive(Debug, Clone)]
pub struct EncodedAudioPacket {
    pub data: Vec<u8>,
    /// Presentation timestamp in 48 kHz sample ticks.
    pub pts_48k: u64,
    /// Duration in 48 kHz sample ticks (typically 1024).
    pub duration_48k: u32,
}

/// Media Foundation AAC-LC encoder wrapper.
pub struct MfAacEncoder {
    mft: IMFTransform,
    sample_rate: u32,
    channels: u32,
    out_buffer_size: u32,
    provides_samples: bool,
    emitted_frames: u64,
    mf_started: bool,
}

impl MfAacEncoder {
    /// Creates and initializes a 48 kHz stereo 192 kbps AAC-LC encoder using Media Foundation.
    pub fn new(sample_rate: u32, channels: u32, bitrate_bps: u32) -> Result<Self> {
        // SAFETY: Initialize Media Foundation platform.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET)? };

        let init = (|| -> Result<Self> {
            // SAFETY: Create Microsoft's built-in AAC encoder MFT.
            let mft: IMFTransform =
                unsafe { CoCreateInstance(&AACMFTEncoder, None, CLSCTX_INPROC_SERVER)? };

            // Snap bitrate to Microsoft AAC MFT supported byte rates (12000, 16000, 20000, 24000).
            let avg_bytes_per_sec = match bitrate_bps {
                0..=112_000 => 12_000,
                112_001..=144_000 => 16_000,
                144_001..=176_000 => 20_000,
                _ => 24_000,
            };

            // Output type MUST be set first on Microsoft's AAC MFT.
            let out_type = unsafe { MFCreateMediaType()? };
            unsafe {
                out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                out_type.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
                out_type.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                out_type.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, sample_rate)?;
                out_type.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels)?;
                out_type.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, avg_bytes_per_sec)?;
                // 0 = raw AAC frames (no ADTS header), suitable for MP4 `mp4a`.
                out_type.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
                out_type.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29)?;
                mft.SetOutputType(0, &out_type, 0)?;
            }

            let in_type = unsafe { MFCreateMediaType()? };
            let block_align = channels * 2;
            unsafe {
                in_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                in_type.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
                in_type.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                in_type.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, sample_rate)?;
                in_type.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels)?;
                in_type.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, block_align)?;
                in_type.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, sample_rate * block_align)?;
                mft.SetInputType(0, &in_type, 0)?;
            }

            let out_info = unsafe { mft.GetOutputStreamInfo(0)? };
            let provides_samples =
                (out_info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32)) != 0;
            let out_buffer_size = out_info.cbSize.max(8192);

            unsafe {
                mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
                mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            }

            Ok(Self {
                mft,
                sample_rate,
                channels,
                out_buffer_size,
                provides_samples,
                emitted_frames: 0,
                mf_started: true,
            })
        })();

        if init.is_err() {
            // SAFETY: Balance `MFStartup` on failure.
            unsafe {
                let _ = MFShutdown();
            }
        }
        init
    }

    /// Encodes a slice of interleaved stereo `f32` samples (expected length: `1024 * channels`).
    pub fn encode_f32(&mut self, pcm_f32: &[f32], pts_48k: u64) -> Result<Vec<EncodedAudioPacket>> {
        let mut pcm_i16 = Vec::with_capacity(pcm_f32.len());
        for &s in pcm_f32 {
            let clamped = s.clamp(-1.0, 1.0);
            pcm_i16.push((clamped * 32767.0) as i16);
        }
        let byte_len = (pcm_i16.len() * 2) as u32;

        // SAFETY: Create MF input sample and copy PCM bytes into it.
        let sample: IMFSample = unsafe { MFCreateSample()? };
        let buffer: IMFMediaBuffer = unsafe { MFCreateMemoryBuffer(byte_len)? };
        unsafe {
            let mut ptr = std::ptr::null_mut::<u8>();
            buffer.Lock(&mut ptr, None, None)?;
            std::ptr::copy_nonoverlapping(pcm_i16.as_ptr() as *const u8, ptr, byte_len as usize);
            buffer.Unlock()?;
            buffer.SetCurrentLength(byte_len)?;
            sample.AddBuffer(&buffer)?;

            let sample_time_hns =
                ((pts_48k as u128 * 10_000_000) / self.sample_rate as u128) as i64;
            let frame_count = (pcm_f32.len() / self.channels as usize) as u128;
            let dur_hns = ((frame_count * 10_000_000) / self.sample_rate as u128) as i64;
            sample.SetSampleTime(sample_time_hns)?;
            sample.SetSampleDuration(dur_hns)?;

            self.mft.ProcessInput(0, &sample, 0)?;
        }

        self.drain_output()
    }

    /// Drains any remaining buffered AAC frames at end of stream.
    pub fn finish(&mut self) -> Result<Vec<EncodedAudioPacket>> {
        unsafe {
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0);
        }
        self.drain_output()
    }

    fn drain_output(&mut self) -> Result<Vec<EncodedAudioPacket>> {
        let mut packets = Vec::new();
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

            // SAFETY: Standard MFT `ProcessOutput` call with valid `MFT_OUTPUT_DATA_BUFFER`.
            let hr = unsafe {
                self.mft
                    .ProcessOutput(0, std::slice::from_mut(&mut out_buf), &mut status)
            };

            let sample_opt = std::mem::ManuallyDrop::into_inner(out_buf.pSample);
            let _events_opt = std::mem::ManuallyDrop::into_inner(out_buf.pEvents);

            match hr {
                Ok(()) => {
                    if let Some(sample) = sample_opt {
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
                                let pts_48k = self.emitted_frames * AAC_FRAME_SAMPLES as u64;
                                self.emitted_frames += 1;
                                packets.push(EncodedAudioPacket {
                                    data,
                                    pts_48k,
                                    duration_48k: AAC_FRAME_SAMPLES as u32,
                                });
                            }
                        }
                    }
                }
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                Err(e) if e.code() == E_FAIL => break,
                Err(e) => return Err(CaptureError::Aac(format!("ProcessOutput failed: {e}"))),
            }
        }
        Ok(packets)
    }
}

impl Drop for MfAacEncoder {
    fn drop(&mut self) {
        if self.mf_started {
            // SAFETY: Matches `MFStartup` in `new()`.
            unsafe {
                let _ = MFShutdown();
            }
        }
    }
}
