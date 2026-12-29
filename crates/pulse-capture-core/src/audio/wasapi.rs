//! WASAPI shared-mode audio capture for system loopback and microphone inputs.
//!
//! Each capture runs on a dedicated thread with COM initialized, converts incoming
//! device audio to 48 kHz stereo `f32`, and attaches the QPC timestamp reported by
//! `IAudioCaptureClient::GetBuffer`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, TrySendError};
use serde::Serialize;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
    AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
    ActivateAudioInterfaceAsync, DEVICE_STATE_ACTIVE, IActivateAudioInterfaceAsyncOperation,
    IActivateAudioInterfaceCompletionHandler, IActivateAudioInterfaceCompletionHandler_Impl,
    IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
    WAVEFORMATEX, WAVEFORMATEXTENSIBLE, eCapture, eConsole, eRender,
};
use windows::Win32::Media::KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE};
use windows::Win32::Media::Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    BLOB, CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, IAgileObject, STGM_READ,
};
use windows::Win32::System::Variant::VT_BLOB;
use windows_core::{Interface, PCWSTR, implement};

use crate::error::{CaptureError, Result};

/// Target internal audio sample rate for mixing and AAC encoding.
pub const TARGET_SAMPLE_RATE: u32 = 48_000;
/// Target internal audio channels (stereo).
pub const TARGET_CHANNELS: usize = 2;

const WAVE_FORMAT_PCM: u16 = 1;

/// Descriptor for an active Windows WASAPI audio endpoint.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// Enumerates active Windows audio playback (`is_mic = false`) or capture (`is_mic = true`) devices.
pub fn enumerate_audio_devices(is_mic: bool) -> Vec<AudioDeviceInfo> {
    let mut devices = Vec::new();
    // SAFETY: Initialize COM MTA for enumeration on this thread if not already initialized.
    let com_hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let should_uninit = com_hr.is_ok();

    let flow = if is_mic { eCapture } else { eRender };
    let _ = (|| -> Result<()> {
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let default_id = unsafe { enumerator.GetDefaultAudioEndpoint(flow, eConsole) }
            .ok()
            .and_then(|d| unsafe { d.GetId().ok() })
            .and_then(|p| {
                let s = unsafe { p.to_string().ok() };
                unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
                s
            });

        let collection = unsafe { enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)? };
        let count = unsafe { collection.GetCount()? };
        for i in 0..count {
            let Ok(dev) = (unsafe { collection.Item(i) }) else {
                continue;
            };
            let Ok(id_pwstr) = (unsafe { dev.GetId() }) else {
                continue;
            };
            let id = unsafe { id_pwstr.to_string().unwrap_or_default() };
            unsafe { CoTaskMemFree(Some(id_pwstr.0 as *const _)) };
            if id.is_empty() {
                continue;
            }
            let name = unsafe { dev.OpenPropertyStore(STGM_READ) }
                .ok()
                .and_then(|store| unsafe { store.GetValue(&PKEY_Device_FriendlyName).ok() })
                .map(|pv| pv.to_string())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| format!("Audio Device {}", i + 1));

            let is_default = default_id.as_deref() == Some(id.as_str());
            devices.push(AudioDeviceInfo {
                id,
                name,
                is_default,
            });
        }
        Ok(())
    })();

    if should_uninit {
        unsafe { CoUninitialize() };
    }
    devices
}

/// Finds the active Discord / TeamSpeak / Vesktop voice-chat process ID for 3-track audio capture.
pub fn find_voice_chat_pid() -> Option<u32> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };

    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()? };
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut best_pid: Option<u32> = None;
    if unsafe { Process32FirstW(snap, &mut entry) }.is_ok() {
        loop {
            let end = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let exe = String::from_utf16_lossy(&entry.szExeFile[..end]).to_ascii_lowercase();
            if matches!(
                exe.as_str(),
                "discord.exe"
                    | "discordptb.exe"
                    | "discordcanary.exe"
                    | "vesktop.exe"
                    | "ts3client_win64.exe"
            ) {
                // Prefer the process with lowest PID among same-name Electron children (main tree
                // root captures all audio child processes via INCLUDE_TARGET_PROCESS_TREE).
                best_pid = Some(match best_pid {
                    Some(prev) => prev.min(entry.th32ProcessID),
                    None => entry.th32ProcessID,
                });
            }
            if unsafe { Process32NextW(snap, &mut entry) }.is_err() {
                break;
            }
        }
    }
    unsafe {
        let _ = CloseHandle(snap);
    }
    best_pid
}

/// Which WASAPI endpoint role to capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WasapiSource {
    /// Default system playback device captured in loopback mode.
    SystemLoopback,
    /// Per-process loopback capture targeting ONLY a specific PID's process tree
    /// (Windows 10 2004+ / Windows 11 — excludes Discord, Spotify, browsers, etc.).
    ProcessLoopback(u32),
    /// Default microphone capture device.
    Microphone,
}

/// A chunk of 48 kHz stereo `f32` audio samples with its QPC start timestamp.
#[derive(Debug, Clone)]
pub struct AudioChunk {
    /// Interleaved stereo `f32` samples (`[L0, R0, L1, R1, ...]`) at 48 kHz.
    pub samples: Vec<f32>,
    /// QPC timestamp in 100-nanosecond units of the first frame in this chunk.
    pub qpc_hns: i64,
    /// True if WASAPI flagged this buffer as silent.
    pub is_silent: bool,
}

/// Handle to a running WASAPI capture thread.
pub struct WasapiCapture {
    stop_flag: Arc<AtomicBool>,
    rx: Receiver<AudioChunk>,
    handle: Option<JoinHandle<()>>,
    pub source: WasapiSource,
}

impl WasapiCapture {
    /// Starts capturing the default requested WASAPI endpoint on a background thread.
    pub fn start(source: WasapiSource) -> Result<Self> {
        Self::start_with_device(source, None)
    }

    /// Starts capturing a specific WASAPI device ID (or default if `None`) on a background thread.
    pub fn start_with_device(source: WasapiSource, device_id: Option<String>) -> Result<Self> {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = crossbeam_channel::bounded::<AudioChunk>(64);
        let (ready_tx, ready_rx) = crossbeam_channel::bounded::<Result<()>>(1);

        let stop_clone = Arc::clone(&stop_flag);
        let handle = thread::Builder::new()
            .name(match source {
                WasapiSource::SystemLoopback => "pulse-wasapi-loopback".into(),
                WasapiSource::ProcessLoopback(_) => "pulse-wasapi-game-audio".into(),
                WasapiSource::Microphone => "pulse-wasapi-mic".into(),
            })
            .spawn(move || {
                run_wasapi_thread(source, device_id, stop_clone, tx, ready_tx);
            })
            .map_err(|e| CaptureError::Audio(format!("failed to spawn WASAPI thread: {e}")))?;

        match ready_rx.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok(())) => Ok(Self {
                stop_flag,
                rx,
                handle: Some(handle),
                source,
            }),
            Ok(Err(e)) => {
                stop_flag.store(true, Ordering::Relaxed);
                let _ = handle.join();
                Err(e)
            }
            Err(_) => {
                stop_flag.store(true, Ordering::Relaxed);
                let _ = handle.join();
                Err(CaptureError::Audio(format!(
                    "timed out initializing WASAPI {source:?}"
                )))
            }
        }
    }

    /// Channel delivering captured 48 kHz stereo `f32` chunks.
    pub fn chunks(&self) -> &Receiver<AudioChunk> {
        &self.rx
    }

    /// Signals the capture thread to stop and joins it.
    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for WasapiCapture {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Debug, Clone, Copy)]
enum SampleEncoding {
    Float32,
    Int16,
    Int32,
}

fn run_wasapi_thread(
    source: WasapiSource,
    device_id: Option<String>,
    stop: Arc<AtomicBool>,
    tx: Sender<AudioChunk>,
    ready_tx: Sender<Result<()>>,
) {
    // SAFETY: Initialize COM MTA for this capture thread.
    let com_hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let should_uninit = com_hr.is_ok();

    let init_result = init_wasapi_client(source, device_id.as_deref());
    let (audio_client, capture_client, sample_rate, channels, encoding) = match init_result {
        Ok(v) => {
            let _ = ready_tx.send(Ok(()));
            v
        }
        Err(e) => {
            let _ = ready_tx.send(Err(e));
            if should_uninit {
                // SAFETY: Matches `CoInitializeEx` above.
                unsafe { CoUninitialize() };
            }
            return;
        }
    };

    // SAFETY: Valid started `IAudioClient`.
    let _ = unsafe { audio_client.Start() };

    while !stop.load(Ordering::Relaxed) {
        let mut drained_any = false;
        loop {
            // SAFETY: Valid `IAudioCaptureClient`.
            let packet_len = match unsafe { capture_client.GetNextPacketSize() } {
                Ok(n) => n,
                Err(_) => break,
            };
            if packet_len == 0 {
                break;
            }
            drained_any = true;

            let mut data_ptr = std::ptr::null_mut::<u8>();
            let mut num_frames = 0u32;
            let mut flags = 0u32;
            let mut qpc_pos = 0u64;

            // SAFETY: `GetBuffer` borrows WASAPI's ring buffer until `ReleaseBuffer`.
            let res = unsafe {
                capture_client.GetBuffer(
                    &mut data_ptr,
                    &mut num_frames,
                    &mut flags,
                    None,
                    Some(&mut qpc_pos),
                )
            };
            if res.is_err() {
                break;
            }

            let is_silent =
                (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || data_ptr.is_null();
            let stereo_48k = if is_silent || num_frames == 0 {
                let out_frames = if sample_rate == TARGET_SAMPLE_RATE {
                    num_frames as usize
                } else {
                    ((num_frames as u64 * TARGET_SAMPLE_RATE as u64) / sample_rate.max(1) as u64)
                        as usize
                };
                vec![0.0f32; out_frames * TARGET_CHANNELS]
            } else {
                // SAFETY: `data_ptr` is valid for `num_frames * channels * bytes_per_sample` bytes
                // until `ReleaseBuffer` is called below.
                let stereo_src = unsafe {
                    decode_to_stereo_f32(data_ptr, num_frames as usize, channels, encoding)
                };
                if sample_rate == TARGET_SAMPLE_RATE {
                    stereo_src
                } else {
                    resample_stereo_linear(&stereo_src, sample_rate, TARGET_SAMPLE_RATE)
                }
            };

            // SAFETY: Matches `GetBuffer` above.
            let _ = unsafe { capture_client.ReleaseBuffer(num_frames) };

            if !stereo_48k.is_empty() {
                let chunk = AudioChunk {
                    samples: stereo_48k,
                    qpc_hns: qpc_pos as i64,
                    is_silent,
                };
                match tx.try_send(chunk) {
                    Ok(()) => {}
                    Err(TrySendError::Full(_)) => {}
                    Err(TrySendError::Disconnected(_)) => {
                        stop.store(true, Ordering::Relaxed);
                        break;
                    }
                }
            }
        }

        if !drained_any {
            thread::sleep(Duration::from_millis(4));
        }
    }

    // SAFETY: Stop the audio client before dropping COM objects.
    let _ = unsafe { audio_client.Stop() };
    drop(capture_client);
    drop(audio_client);

    if should_uninit {
        // SAFETY: Matches `CoInitializeEx` above.
        unsafe { CoUninitialize() };
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler, IAgileObject)]
struct ProcessLoopbackCompletionHandler {
    tx: crossbeam_channel::Sender<()>,
}

impl windows::Win32::System::Com::IAgileObject_Impl for ProcessLoopbackCompletionHandler_Impl {}

impl IActivateAudioInterfaceCompletionHandler_Impl for ProcessLoopbackCompletionHandler_Impl {
    fn ActivateCompleted(
        &self,
        _activateoperation: windows_core::Ref<'_, IActivateAudioInterfaceAsyncOperation>,
    ) -> windows_core::Result<()> {
        let _ = self.tx.send(());
        Ok(())
    }
}

/// Initializes a Windows 10 2004+ / Windows 11 per-process WASAPI loopback client targeting `pid`
/// (capturing ONLY that process tree's audio and excluding Discord/Spotify/browsers).
fn init_process_loopback_client(
    pid: u32,
) -> Result<(
    IAudioClient,
    IAudioCaptureClient,
    u32,
    usize,
    SampleEncoding,
)> {
    let mut act_params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: pid,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };

    let mut pv = PROPVARIANT::default();
    unsafe {
        let raw = &mut *(&mut pv as *mut PROPVARIANT
            as *mut windows::Win32::System::Com::StructuredStorage::PROPVARIANT_0_0);
        raw.vt = VT_BLOB;
        raw.Anonymous.blob = BLOB {
            cbSize: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
            pBlobData: (&mut act_params as *mut AUDIOCLIENT_ACTIVATION_PARAMS) as *mut u8,
        };
    }

    let (done_tx, done_rx) = crossbeam_channel::bounded::<()>(1);
    let handler: IActivateAudioInterfaceCompletionHandler =
        ProcessLoopbackCompletionHandler { tx: done_tx }.into();

    let op = unsafe {
        ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&pv),
            &handler,
        )?
    };

    // Prevent PROPVARIANT Drop from trying to CoTaskMemFree our stack-allocated `act_params`!
    std::mem::forget(pv);

    done_rx
        .recv_timeout(Duration::from_secs(2))
        .map_err(|_| CaptureError::Audio("Timed out activating per-app audio loopback".into()))?;

    let mut activate_hr = windows_core::HRESULT(0);
    let mut unknown = None;
    unsafe {
        op.GetActivateResult(&mut activate_hr, &mut unknown)?;
    }
    activate_hr.ok()?;
    let audio_client: IAudioClient = unknown
        .ok_or_else(|| CaptureError::Audio("Process loopback returned null interface".into()))?
        .cast()?;

    // Process loopback does not implement `GetMixFormat`; request 48 kHz stereo float32 directly.
    let wf = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
        nChannels: TARGET_CHANNELS as u16,
        nSamplesPerSec: TARGET_SAMPLE_RATE,
        nAvgBytesPerSec: TARGET_SAMPLE_RATE * (TARGET_CHANNELS as u32) * 4,
        nBlockAlign: (TARGET_CHANNELS as u16) * 4,
        wBitsPerSample: 32,
        cbSize: 0,
    };

    unsafe {
        audio_client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            1_000_000,
            0,
            &wf,
            None,
        )?;
    }

    let capture_client: IAudioCaptureClient = unsafe { audio_client.GetService()? };
    Ok((
        audio_client,
        capture_client,
        TARGET_SAMPLE_RATE,
        TARGET_CHANNELS,
        SampleEncoding::Float32,
    ))
}

fn init_wasapi_client(
    source: WasapiSource,
    device_id: Option<&str>,
) -> Result<(
    IAudioClient,
    IAudioCaptureClient,
    u32,
    usize,
    SampleEncoding,
)> {
    if let WasapiSource::ProcessLoopback(pid) = source {
        return init_process_loopback_client(pid);
    }

    // SAFETY: COM is initialized on this thread.
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };

    let data_flow = match source {
        WasapiSource::SystemLoopback | WasapiSource::ProcessLoopback(_) => eRender,
        WasapiSource::Microphone => eCapture,
    };
    let device = if let Some(id_str) = device_id.filter(|s| !s.trim().is_empty()) {
        let wide: Vec<u16> = id_str.encode_utf16().chain(std::iter::once(0)).collect();
        match unsafe { enumerator.GetDevice(PCWSTR(wide.as_ptr())) } {
            Ok(d) => d,
            Err(_) => unsafe { enumerator.GetDefaultAudioEndpoint(data_flow, eConsole)? },
        }
    } else {
        unsafe { enumerator.GetDefaultAudioEndpoint(data_flow, eConsole)? }
    };
    let audio_client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None)? };

    // SAFETY: `GetMixFormat` returns a CoTaskMem-allocated `WAVEFORMATEX`.
    let format_ptr = unsafe { audio_client.GetMixFormat()? };
    if format_ptr.is_null() {
        return Err(CaptureError::Audio(
            "WASAPI GetMixFormat returned null".into(),
        ));
    }

    let (sample_rate, channels, encoding) = {
        // SAFETY: `format_ptr` is non-null and valid until `CoTaskMemFree`.
        let wf = unsafe { &*format_ptr };
        let sample_rate = wf.nSamplesPerSec;
        let channels = wf.nChannels as usize;
        let bits = wf.wBitsPerSample;
        let tag = wf.wFormatTag;

        let encoding = if tag == WAVE_FORMAT_IEEE_FLOAT as u16 {
            SampleEncoding::Float32
        } else if tag == WAVE_FORMAT_PCM && bits == 16 {
            SampleEncoding::Int16
        } else if tag == WAVE_FORMAT_PCM && bits == 32 {
            SampleEncoding::Int32
        } else if tag == WAVE_FORMAT_EXTENSIBLE as u16 {
            // SAFETY: `WAVE_FORMAT_EXTENSIBLE` starts with `WAVEFORMATEX`.
            let ext = unsafe { &*(format_ptr as *const WAVEFORMATEXTENSIBLE) };
            let sub = ext.SubFormat;
            if sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT {
                SampleEncoding::Float32
            } else if sub == KSDATAFORMAT_SUBTYPE_PCM && bits == 16 {
                SampleEncoding::Int16
            } else if sub == KSDATAFORMAT_SUBTYPE_PCM && bits == 32 {
                SampleEncoding::Int32
            } else {
                unsafe { CoTaskMemFree(Some(format_ptr as *const _)) };
                return Err(CaptureError::Audio(format!(
                    "unsupported WASAPI extensible format: bits={bits}"
                )));
            }
        } else {
            unsafe { CoTaskMemFree(Some(format_ptr as *const _)) };
            return Err(CaptureError::Audio(format!(
                "unsupported WASAPI wave format tag={tag}, bits={bits}"
            )));
        };
        (sample_rate, channels, encoding)
    };

    let stream_flags = match source {
        WasapiSource::SystemLoopback | WasapiSource::ProcessLoopback(_) => {
            AUDCLNT_STREAMFLAGS_LOOPBACK
        }
        WasapiSource::Microphone => 0,
    };

    // 100 ms buffer duration in 100-ns units.
    let buffer_duration_hns = 1_000_000i64;
    // SAFETY: `format_ptr` is the device's own mix format.
    let init_res = unsafe {
        audio_client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            stream_flags,
            buffer_duration_hns,
            0,
            format_ptr,
            None,
        )
    };
    // SAFETY: Always free `GetMixFormat` allocation.
    unsafe { CoTaskMemFree(Some(format_ptr as *const _)) };
    init_res?;

    let capture_client: IAudioCaptureClient = unsafe { audio_client.GetService()? };

    Ok((
        audio_client,
        capture_client,
        sample_rate,
        channels,
        encoding,
    ))
}

unsafe fn decode_to_stereo_f32(
    data_ptr: *const u8,
    frames: usize,
    channels: usize,
    encoding: SampleEncoding,
) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames * TARGET_CHANNELS);
    let ch = channels.max(1);
    match encoding {
        SampleEncoding::Float32 => {
            let slice = unsafe { std::slice::from_raw_parts(data_ptr as *const f32, frames * ch) };
            for f in 0..frames {
                let base = f * ch;
                let left = slice[base];
                let right = if ch >= 2 { slice[base + 1] } else { left };
                out.push(left);
                out.push(right);
            }
        }
        SampleEncoding::Int16 => {
            let slice = unsafe { std::slice::from_raw_parts(data_ptr as *const i16, frames * ch) };
            for f in 0..frames {
                let base = f * ch;
                let left = slice[base] as f32 / 32768.0;
                let right = if ch >= 2 {
                    slice[base + 1] as f32 / 32768.0
                } else {
                    left
                };
                out.push(left);
                out.push(right);
            }
        }
        SampleEncoding::Int32 => {
            let slice = unsafe { std::slice::from_raw_parts(data_ptr as *const i32, frames * ch) };
            for f in 0..frames {
                let base = f * ch;
                let left = slice[base] as f32 / 2_147_483_648.0;
                let right = if ch >= 2 {
                    slice[base + 1] as f32 / 2_147_483_648.0
                } else {
                    left
                };
                out.push(left);
                out.push(right);
            }
        }
    }
    out
}

/// Simple linear resampler for stereo interleaved f32 when a device runs at e.g. 44.1 kHz.
fn resample_stereo_linear(input: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
    let src_frames = input.len() / 2;
    if src_frames == 0 || src_rate == 0 || dst_rate == 0 {
        return Vec::new();
    }
    let dst_frames = ((src_frames as u64 * dst_rate as u64) / src_rate as u64).max(1) as usize;
    let mut out = Vec::with_capacity(dst_frames * 2);
    let ratio = src_rate as f64 / dst_rate as f64;
    for i in 0..dst_frames {
        let pos = i as f64 * ratio;
        let idx = (pos as usize).min(src_frames - 1);
        let next = (idx + 1).min(src_frames - 1);
        let frac = (pos - idx as f64) as f32;
        let l = input[idx * 2] * (1.0 - frac) + input[next * 2] * frac;
        let r = input[idx * 2 + 1] * (1.0 - frac) + input[next * 2 + 1] * frac;
        out.push(l);
        out.push(r);
    }
    out
}
