//! Windows.Graphics.Capture (WGC) monitor capture delivering D3D11 textures directly on GPU.

use crossbeam_channel::{Receiver, Sender, TrySendError};
use serde::{Deserialize, Serialize};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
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

/// A captured GPU frame with its QPC-based SystemRelativeTime (in 100 ns units).
pub struct CapturedFrame {
    pub texture: ID3D11Texture2D,
    pub width: u32,
    pub height: u32,
    /// QPC timestamp in 100-nanosecond units (`Direct3D11CaptureFrame::SystemRelativeTime`).
    pub system_relative_time_hns: i64,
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

/// Live Windows.Graphics.Capture session producing GPU-resident D3D11 textures.
pub struct WgcCaptureSession {
    frame_pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    _item: GraphicsCaptureItem,
    frame_rx: Receiver<CapturedFrame>,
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

        // Free-threaded frame pool does not require a DispatcherQueue on the calling thread.
        let frame_pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &d3d.winrt_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            4,
            size,
        )?;

        let session = frame_pool.CreateCaptureSession(&item)?;
        // Best-effort: disable yellow capture border on Windows 11 21H2+ when supported.
        let _ = session.SetIsBorderRequired(false);
        let _ = session.SetIsCursorCaptureEnabled(true);

        // Bounded channel keeps backpressure tight so WGC surfaces are recycled promptly.
        let (tx, rx): (Sender<CapturedFrame>, Receiver<CapturedFrame>) =
            crossbeam_channel::bounded(4);

        let handler = TypedEventHandler::<Direct3D11CaptureFramePool, windows_core::IInspectable>::new(
            move |pool, _| {
                if let Some(pool) = pool.as_ref()
                    && let Ok(frame) = pool.TryGetNextFrame()
                {
                    if let (Ok(surface), Ok(rel_time), Ok(content_size)) = (
                        frame.Surface(),
                        frame.SystemRelativeTime(),
                        frame.ContentSize(),
                    ) && let Ok(access) = surface.cast::<IDirect3DDxgiInterfaceAccess>()
                    {
                        // SAFETY: `IDirect3DDxgiInterfaceAccess::GetInterface` returns an AddRef'd
                        // `ID3D11Texture2D` backed by the capture frame pool.
                        if let Ok(texture) = unsafe { access.GetInterface::<ID3D11Texture2D>() } {
                            let captured = CapturedFrame {
                                texture,
                                width: content_size.Width.max(0) as u32,
                                height: content_size.Height.max(0) as u32,
                                system_relative_time_hns: rel_time.duration,
                            };
                            match tx.try_send(captured) {
                                Ok(()) => {}
                                Err(TrySendError::Full(_)) => {
                                    // Drop frame if encoder is saturated so we never stall WGC.
                                }
                                Err(TrySendError::Disconnected(_)) => {}
                            }
                        }
                    }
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
            frame_rx: rx,
            width,
            height,
        })
    }

    /// Returns a reference to the channel receiving captured GPU frames.
    pub fn frames(&self) -> &Receiver<CapturedFrame> {
        &self.frame_rx
    }

    /// Explicitly stops capture and closes the frame pool.
    pub fn stop(&self) {
        let _ = self.session.Close();
        let _ = self.frame_pool.Close();
    }
}

impl Drop for WgcCaptureSession {
    fn drop(&mut self) {
        self.stop();
    }
}
