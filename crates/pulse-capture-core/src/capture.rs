//! Windows.Graphics.Capture (WGC) monitor capture delivering D3D11 textures directly on GPU.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use serde::{Deserialize, Serialize};
use tracing::warn;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BOX, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, ID3D11Resource, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::System::WinRT::Direct3D11::IDirect3DDxgiInterfaceAccess;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetWindowLongW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    IsIconic, IsWindowVisible, WS_EX_TOOLWINDOW,
};
use windows_core::{BOOL, Interface, factory};

use crate::d3d11::D3d11Context;
use crate::error::{CaptureError, Result};

/// A captured GPU frame copied into an owned D3D11 texture ring so WGC/DWM can NEVER overwrite
/// `texture` while it is queued or being encoded.
pub struct CapturedFrame {
    pub texture: ID3D11Texture2D,
    pub width: u32,
    pub height: u32,
    /// QPC timestamp in 100-nanosecond units (`Direct3D11CaptureFrame::SystemRelativeTime`).
    pub system_relative_time_hns: i64,
    /// Monotonically increasing sequence number assigned per unique WGC `FrameArrived` delivery.
    pub seq: u64,
}

/// Information about a display monitor.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    pub index: usize,
    pub hmonitor: isize,
    pub width: u32,
    pub height: u32,
    pub is_primary: bool,
}

/// Information about a capturable top-level desktop window.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub width: u32,
    pub height: u32,
}

/// Combined list of available capture targets (monitors + windows).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureSources {
    pub monitors: Vec<MonitorInfo>,
    pub windows: Vec<WindowInfo>,
}

/// Enumerates visible, non-minimized top-level windows with titles suitable for WGC capture.
pub fn enumerate_windows() -> Result<Vec<WindowInfo>> {
    let mut list: Vec<WindowInfo> = Vec::new();

    unsafe extern "system" fn enum_win_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: `lparam` points to `list` on `enumerate_windows`'s stack.
        let out = unsafe { &mut *(lparam.0 as *mut Vec<WindowInfo>) };
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return BOOL(1);
            }
            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
                return BOOL(1);
            }
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 {
                return BOOL(1);
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let copied = GetWindowTextW(hwnd, &mut buf);
            if copied <= 0 {
                return BOOL(1);
            }
            let title = String::from_utf16_lossy(&buf[..copied as usize])
                .trim()
                .to_string();
            if title.is_empty()
                || title == "Program Manager"
                || title == "Pulse Capture Overlay"
                || title == "Windows Input Experience"
            {
                return BOOL(1);
            }
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_ok() {
                let width = (rect.right - rect.left).max(0) as u32;
                let height = (rect.bottom - rect.top).max(0) as u32;
                if width >= 160 && height >= 120 {
                    out.push(WindowInfo {
                        hwnd: hwnd.0 as isize,
                        title,
                        width,
                        height,
                    });
                }
            }
        }
        BOOL(1)
    }

    // SAFETY: Standard Win32 `EnumWindows` with stack pointer.
    unsafe {
        let ptr = &mut list as *mut Vec<WindowInfo>;
        let _ = EnumWindows(Some(enum_win_proc), LPARAM(ptr as isize));
    }
    Ok(list)
}

/// Enumerates all monitors and capturable windows.
pub fn enumerate_sources() -> Result<CaptureSources> {
    Ok(CaptureSources {
        monitors: enumerate_monitors()?,
        windows: enumerate_windows()?,
    })
}

/// Enumerates connected display monitors (primary first).
pub fn enumerate_monitors() -> Result<Vec<MonitorInfo>> {
    let mut monitors: Vec<MonitorInfo> = Vec::new();

    unsafe extern "system" fn enum_proc(
        hmonitor: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        // SAFETY: `lparam` points to the `Vec<MonitorInfo>` alive on `enumerate_monitors`'s stack.
        let list = unsafe { &mut *(lparam.0 as *mut Vec<MonitorInfo>) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(hmonitor, &mut info).as_bool() } {
            let width = (info.rcMonitor.right - info.rcMonitor.left).max(0) as u32;
            let height = (info.rcMonitor.bottom - info.rcMonitor.top).max(0) as u32;
            let is_primary = (info.dwFlags & 1) != 0; // MONITORINFOF_PRIMARY = 1
            list.push(MonitorInfo {
                index: list.len(),
                hmonitor: hmonitor.0 as isize,
                width,
                height,
                is_primary,
            });
        }
        BOOL(1)
    }

    // SAFETY: Standard Win32 monitor enumeration with a valid callback and stack pointer.
    unsafe {
        let ptr = &mut monitors as *mut Vec<MonitorInfo>;
        let _ = EnumDisplayMonitors(None, None, Some(enum_proc), LPARAM(ptr as isize));
    }

    // Sort primary monitor to index 0 for predictable default behavior.
    monitors.sort_by_key(|m| !m.is_primary);
    for (i, m) in monitors.iter_mut().enumerate() {
        m.index = i;
    }
    Ok(monitors)
}

/// Maximum buffered frames kept in the capture FIFO jitter buffer before dropping oldest.
const CAPTURE_QUEUE_CAP: usize = 4;
/// Number of owned GPU-resident copy textures in the WGC ring (>= queue + in-flight encode + last).
const COPY_RING_LEN: usize = 8;

/// Live Windows.Graphics.Capture session producing owned GPU-resident D3D11 textures.
pub struct WgcCaptureSession {
    frame_pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    _item: GraphicsCaptureItem,
    frame_queue: Arc<Mutex<VecDeque<CapturedFrame>>>,
    dropped_before_consume: Arc<AtomicU64>,
    notify_rx: Receiver<()>,
    pub width: u32,
    pub height: u32,
}

impl WgcCaptureSession {
    /// Starts capturing the specified monitor index (0 = primary) onto `d3d`.
    pub fn start_monitor(d3d: &D3d11Context, monitor_index: usize) -> Result<Self> {
        let monitors = enumerate_monitors()?;
        let monitor = monitors
            .get(monitor_index)
            .ok_or(CaptureError::MonitorNotFound(monitor_index))?;

        let hmonitor = HMONITOR(monitor.hmonitor as *mut std::ffi::c_void);
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        // SAFETY: Valid `HMONITOR` from `EnumDisplayMonitors`.
        let item: GraphicsCaptureItem = unsafe { interop.CreateForMonitor(hmonitor)? };
        Self::start_item(d3d, item)
    }

    /// Starts capturing a specific top-level window (`HWND`) onto `d3d`.
    pub fn start_window(d3d: &D3d11Context, hwnd_raw: isize) -> Result<Self> {
        let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        // SAFETY: Caller supplies a live top-level `HWND` from `enumerate_windows`.
        let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(hwnd)? };
        Self::start_item(d3d, item)
    }

    fn start_item(d3d: &D3d11Context, item: GraphicsCaptureItem) -> Result<Self> {
        let size = item.Size()?;
        // NVENC requires even dimensions; crop by 1 pixel if an unusual display/window size is odd.
        let width = (size.Width as u32) & !1;
        let height = (size.Height as u32) & !1;
        if width < 64 || height < 64 {
            return Err(CaptureError::InvalidConfig(
                "Capture target is too small (minimum 64x64)".into(),
            ));
        }

        // Free-threaded frame pool with 6 buffers so 120+ FPS capture never stalls waiting on DWM.
        let frame_pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &d3d.winrt_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            6,
            size,
        )?;

        let session = frame_pool.CreateCaptureSession(&item)?;
        // Best-effort: disable yellow capture border on Windows 11 21H2+ when supported.
        let _ = session.SetIsBorderRequired(false);
        let _ = session.SetIsCursorCaptureEnabled(true);
        // Set MinUpdateInterval to 1 ms (10_000 × 100 ns) rather than 0, because 0 resets to the
        // platform default on Windows 11 and can throttle WGC below 120 FPS.
        if let Err(e) = session.SetMinUpdateInterval(TimeSpan { duration: 10_000 }) {
            warn!(
                error = %e,
                "GraphicsCaptureSession::SetMinUpdateInterval(1 ms) failed or unsupported on this Windows build"
            );
        }

        // Allocate an owned GPU-resident D3D11 texture ring so `FrameArrived` copies the WGC
        // surface on-GPU and immediately closes the WGC frame — preventing DWM overwrites AND
        // preventing WGC frame-pool starvation during 120 FPS capture.
        let tex_desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: 0,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut copy_ring = Vec::with_capacity(COPY_RING_LEN);
        for _ in 0..COPY_RING_LEN {
            let mut tex: Option<ID3D11Texture2D> = None;
            unsafe {
                d3d.device
                    .CreateTexture2D(&tex_desc, None, Some(&mut tex))?;
            }
            let tex = tex.ok_or_else(|| {
                CaptureError::Pipeline("CreateTexture2D returned null for WGC copy ring".into())
            })?;
            copy_ring.push(tex);
        }

        let frame_queue: Arc<Mutex<VecDeque<CapturedFrame>>> =
            Arc::new(Mutex::new(VecDeque::with_capacity(CAPTURE_QUEUE_CAP + 1)));
        let queue_for_cb = Arc::clone(&frame_queue);
        let dropped_before_consume = Arc::new(AtomicU64::new(0));
        let dropped_for_cb = Arc::clone(&dropped_before_consume);
        let seq_counter = Arc::new(AtomicU64::new(0));
        let ring_cursor = Arc::new(AtomicU64::new(0));
        let d3d_ctx = d3d.context.clone();
        let (notify_tx, notify_rx): (Sender<()>, Receiver<()>) = crossbeam_channel::bounded(1);

        let handler =
            TypedEventHandler::<Direct3D11CaptureFramePool, windows_core::IInspectable>::new(
                move |pool, _| {
                    if let Some(pool) = pool.as_ref()
                        && let Ok(frame) = pool.TryGetNextFrame()
                    {
                        if let (Ok(surface), Ok(rel_time), Ok(content_size)) = (
                            frame.Surface(),
                            frame.SystemRelativeTime(),
                            frame.ContentSize(),
                        ) && let Ok(access) = surface.cast::<IDirect3DDxgiInterfaceAccess>()
                            && let Ok(src_tex) = unsafe { access.GetInterface::<ID3D11Texture2D>() }
                            && let Ok(src_res) = src_tex.cast::<ID3D11Resource>()
                        {
                            let slot_idx = (ring_cursor.fetch_add(1, Ordering::Relaxed) as usize)
                                % copy_ring.len();
                            let dst_tex = copy_ring[slot_idx].clone();
                            if let Ok(dst_res) = dst_tex.cast::<ID3D11Resource>() {
                                let copy_w = (content_size.Width.max(0) as u32).min(width);
                                let copy_h = (content_size.Height.max(0) as u32).min(height);
                                if copy_w > 0 && copy_h > 0 {
                                    let src_box = D3D11_BOX {
                                        left: 0,
                                        top: 0,
                                        front: 0,
                                        right: copy_w,
                                        bottom: copy_h,
                                        back: 1,
                                    };
                                    // SAFETY: Both textures live on the multithread-protected D3D11 device.
                                    unsafe {
                                        d3d_ctx.CopySubresourceRegion(
                                            &dst_res,
                                            0,
                                            0,
                                            0,
                                            0,
                                            &src_res,
                                            0,
                                            Some(&src_box),
                                        );
                                    }
                                    let seq = seq_counter.fetch_add(1, Ordering::Relaxed) + 1;
                                    let captured = CapturedFrame {
                                        texture: dst_tex,
                                        width: copy_w,
                                        height: copy_h,
                                        system_relative_time_hns: rel_time.duration,
                                        seq,
                                    };
                                    if let Ok(mut q) = queue_for_cb.lock() {
                                        while q.len() >= CAPTURE_QUEUE_CAP {
                                            let _ = q.pop_front();
                                            dropped_for_cb.fetch_add(1, Ordering::Relaxed);
                                        }
                                        q.push_back(captured);
                                    }
                                    let _ = notify_tx.try_send(());
                                }
                            }
                        }
                        // Close WGC frame immediately after GPU copy so WGC recycles its pool buffer.
                        let _ = frame.Close();
                    }
                    Ok(())
                },
            );

        frame_pool.FrameArrived(&handler)?;
        session.StartCapture()?;

        Ok(Self {
            frame_pool,
            session,
            _item: item,
            frame_queue,
            dropped_before_consume,
            notify_rx,
            width,
            height,
        })
    }

    /// Number of unique WGC frames dropped because the capture FIFO queue filled up.
    pub fn dropped_frames(&self) -> u64 {
        self.dropped_before_consume.load(Ordering::Relaxed)
    }

    /// Drains all newly captured frames into `dst` in arrival (`system_relative_time_hns`) order.
    pub fn drain_into(&self, dst: &mut VecDeque<CapturedFrame>) {
        let _ = self.notify_rx.try_recv();
        if let Ok(mut q) = self.frame_queue.lock() {
            while let Some(f) = q.pop_front() {
                dst.push_back(f);
            }
        }
    }

    /// Waits up to `timeout` for a new GPU frame notification and drains into `dst`.
    pub fn wait_and_drain(&self, timeout: Duration, dst: &mut VecDeque<CapturedFrame>) {
        self.drain_into(dst);
        if dst.is_empty() {
            let _ = self.notify_rx.recv_timeout(timeout);
            self.drain_into(dst);
        }
    }

    /// Takes the freshest captured GPU frame if one has arrived since the last call (non-blocking).
    pub fn try_take_latest(&self) -> Option<CapturedFrame> {
        let _ = self.notify_rx.try_recv();
        self.frame_queue.lock().ok().and_then(|mut q| {
            let mut latest = None;
            while let Some(f) = q.pop_front() {
                latest = Some(f);
            }
            latest
        })
    }

    /// Waits up to `timeout` for a new GPU frame to arrive and returns the freshest one.
    pub fn recv_timeout(&self, timeout: Duration) -> Option<CapturedFrame> {
        if let Some(f) = self.try_take_latest() {
            return Some(f);
        }
        let _ = self.notify_rx.recv_timeout(timeout);
        self.try_take_latest()
    }

    /// Explicitly stops capture and closes the frame pool.
    pub fn stop(&self) {
        if let Ok(mut q) = self.frame_queue.lock() {
            q.clear();
        }
        let _ = self.session.Close();
        let _ = self.frame_pool.Close();
    }
}

impl Drop for WgcCaptureSession {
    fn drop(&mut self) {
        self.stop();
    }
}
