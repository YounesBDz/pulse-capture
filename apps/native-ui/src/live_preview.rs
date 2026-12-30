//! Lightweight opt-in live capture monitor preview for Capture Studio.
//! - Windows: Uses Win32 GDI `StretchBlt` -> `GetDIBits` at 640x360 (~12 FPS) on a background
//!   thread so it never touches the WGC/D3D11 recording device and adds 0% overhead when disabled
//!   or when the user is on another screen.
//! - Non-Windows: Graceful stub reporting live preview unavailable.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(windows)]
use std::thread;
use std::thread::JoinHandle;
#[cfg(windows)]
use std::time::Duration;

use crossbeam_channel::Receiver;
#[cfg(windows)]
use crossbeam_channel::Sender;
use egui::{ColorImage, TextureHandle, TextureOptions};

struct PreviewFrame {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

pub struct LiveScreenPreview {
    enabled: bool,
    stop_flag: Arc<AtomicBool>,
    frame_rx: Option<Receiver<PreviewFrame>>,
    worker: Option<JoinHandle<()>>,
    texture: Option<TextureHandle>,
    active_rect: (i32, i32, i32, i32),
}

impl LiveScreenPreview {
    pub fn new() -> Self {
        Self {
            enabled: false,
            stop_flag: Arc::new(AtomicBool::new(true)),
            frame_rx: None,
            worker: None,
            texture: None,
            active_rect: (0, 0, 0, 0),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.stop_worker();
        }
    }

    /// Ensures the background preview worker is running when `visible && self.enabled`
    /// and cleanly stopped otherwise (zero overhead when away from Capture Studio).
    pub fn sync_and_update(
        &mut self,
        ctx: &egui::Context,
        visible: bool,
        target_rect: (i32, i32, i32, i32),
    ) -> Option<&TextureHandle> {
        if !self.enabled || !visible {
            if self.worker.is_some() {
                self.stop_worker();
            }
            return None;
        }

        if self.worker.is_none() || self.active_rect != target_rect {
            self.start_worker(ctx.clone(), target_rect);
        }

        let mut latest = None;
        if let Some(ref rx) = self.frame_rx {
            while let Ok(f) = rx.try_recv() {
                latest = Some(f);
            }
        }
        if let Some(frame) = latest {
            let img = ColorImage::from_rgba_unmultiplied([frame.width, frame.height], &frame.rgba);
            if let Some(ref mut tex) = self.texture {
                tex.set(img, TextureOptions::LINEAR);
            } else {
                self.texture =
                    Some(ctx.load_texture("live_studio_preview", img, TextureOptions::LINEAR));
            }
        }
        self.texture.as_ref()
    }

    fn stop_worker(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
        self.frame_rx = None;
    }

    fn start_worker(&mut self, ctx: egui::Context, target_rect: (i32, i32, i32, i32)) {
        self.stop_worker();
        self.active_rect = target_rect;
        let stop = Arc::new(AtomicBool::new(false));
        self.stop_flag = Arc::clone(&stop);
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.frame_rx = Some(rx);

        #[cfg(windows)]
        {
            self.worker = thread::Builder::new()
                .name("pulse-live-preview".into())
                .spawn(move || {
                    capture_gdi_preview_loop(target_rect, stop, tx, ctx);
                })
                .ok();
        }

        #[cfg(not(windows))]
        {
            let _ = (ctx, tx, stop);
        }
    }
}

impl Drop for LiveScreenPreview {
    fn drop(&mut self) {
        self.stop_worker();
    }
}

#[cfg(windows)]
fn capture_gdi_preview_loop(
    rect: (i32, i32, i32, i32),
    stop: Arc<AtomicBool>,
    tx: Sender<PreviewFrame>,
    ctx: egui::Context,
) {
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, HALFTONE, ReleaseDC, SRCCOPY,
        SelectObject, SetStretchBltMode, StretchBlt,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

    let (src_x, src_y, src_w, src_h) = if rect.2 > 16 && rect.3 > 16 {
        rect
    } else {
        let w = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(640);
        let h = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(360);
        (0, 0, w, h)
    };

    let dst_w: i32 = 640;
    let dst_h: i32 = ((dst_w as f64 * src_h as f64) / src_w.max(1) as f64)
        .round()
        .clamp(180.0, 480.0) as i32;

    let mut bgra = vec![0u8; (dst_w * dst_h * 4) as usize];

    while !stop.load(Ordering::Relaxed) {
        let captured = unsafe {
            let screen_dc = GetDC(None);
            if screen_dc.is_invalid() {
                false
            } else {
                let mem_dc = CreateCompatibleDC(Some(screen_dc));
                let bmp = CreateCompatibleBitmap(screen_dc, dst_w, dst_h);
                let ok = if !mem_dc.is_invalid() && !bmp.is_invalid() {
                    let old = SelectObject(mem_dc, bmp.into());
                    let _ = SetStretchBltMode(mem_dc, HALFTONE);
                    let blt_ok = StretchBlt(
                        mem_dc,
                        0,
                        0,
                        dst_w,
                        dst_h,
                        Some(screen_dc),
                        src_x,
                        src_y,
                        src_w,
                        src_h,
                        SRCCOPY,
                    )
                    .as_bool();

                    let mut bi = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: dst_w,
                            biHeight: -dst_h, // top-down DIB
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    };
                    let lines = if blt_ok {
                        GetDIBits(
                            mem_dc,
                            bmp,
                            0,
                            dst_h as u32,
                            Some(bgra.as_mut_ptr() as *mut _),
                            &mut bi,
                            DIB_RGB_COLORS,
                        )
                    } else {
                        0
                    };
                    let _ = SelectObject(mem_dc, old);
                    lines > 0
                } else {
                    false
                };

                if !bmp.is_invalid() {
                    let _ = DeleteObject(bmp.into());
                }
                if !mem_dc.is_invalid() {
                    let _ = DeleteDC(mem_dc);
                }
                let _ = ReleaseDC(None, screen_dc);
                ok
            }
        };

        if captured {
            let mut rgba = vec![0u8; bgra.len()];
            let (src_px, _) = bgra.as_chunks::<4>();
            let (dst_px, _) = rgba.as_chunks_mut::<4>();
            for (src, dst) in src_px.iter().zip(dst_px.iter_mut()) {
                dst[0] = src[2];
                dst[1] = src[1];
                dst[2] = src[0];
                dst[3] = 255;
            }
            let _ = tx.try_send(PreviewFrame {
                width: dst_w as usize,
                height: dst_h as usize,
                rgba,
            });
            ctx.request_repaint();
        }

        // ~12 FPS preview cadence: smooth visual feedback with tiny CPU cost.
        thread::sleep(Duration::from_millis(83));
    }
}
