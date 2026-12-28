//! Zero-DLL-injection Windows ETW DXGI Present FPS Monitor (PresentMon-style).
//!
//! Subscribes to `Microsoft-Windows-DXGI` (`CA11C036-0102-4A2D-A6AD-F03CFED5D3C9`) present events
//! for the focused game PID without injecting any DLL into games.
//!
//! If the current process does not have ETW trace permissions (Administrator or membership in
//! "Performance Log Users"), it reports `EtwFpsState::NeedsPermission` honestly and never fakes FPS.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EtwFpsState {
    Inactive,
    Active,
    NeedsPermission,
    Unavailable(String),
}

pub struct EtwFpsMonitor {
    target_pid: Arc<AtomicU32>,
    latest_fps_tenths: Arc<AtomicU32>,
    stop_flag: Arc<AtomicBool>,
    state: EtwFpsState,
    #[cfg(windows)]
    session_name: String,
    #[cfg(windows)]
    worker: Option<std::thread::JoinHandle<()>>,
}

impl EtwFpsMonitor {
    fn with_state(state: EtwFpsState) -> Self {
        Self {
            target_pid: Arc::new(AtomicU32::new(0)),
            latest_fps_tenths: Arc::new(AtomicU32::new(0)),
            stop_flag: Arc::new(AtomicBool::new(false)),
            state,
            #[cfg(windows)]
            session_name: String::new(),
            #[cfg(windows)]
            worker: None,
        }
    }

    pub fn inactive() -> Self {
        Self::with_state(EtwFpsState::Inactive)
    }

    pub fn state(&self) -> &EtwFpsState {
        &self.state
    }

    pub fn set_target_pid(&self, pid: u32) {
        let prev = self.target_pid.swap(pid, Ordering::Relaxed);
        if prev != pid {
            self.latest_fps_tenths.store(0, Ordering::Relaxed);
        }
    }

    pub fn current_fps(&self) -> Option<f32> {
        if self.state != EtwFpsState::Active {
            return None;
        }
        let tenths = self.latest_fps_tenths.load(Ordering::Relaxed);
        if tenths == 0 {
            None
        } else {
            Some(tenths as f32 / 10.0)
        }
    }

    #[cfg(not(windows))]
    pub fn start() -> Self {
        Self::with_state(EtwFpsState::Unavailable(
            "ETW FPS monitoring is Windows-only".into(),
        ))
    }

    #[cfg(windows)]
    pub fn start() -> Self {
        use std::collections::VecDeque;
        use std::sync::Mutex;
        use std::time::{Duration, Instant};

        use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS};
        use windows::Win32::System::Diagnostics::Etw::{
            CONTROLTRACE_HANDLE, ControlTraceW, EVENT_CONTROL_CODE_ENABLE_PROVIDER, EVENT_RECORD,
            EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_LOGFILEW, EVENT_TRACE_PROPERTIES,
            EVENT_TRACE_REAL_TIME_MODE, EnableTraceEx2, OpenTraceW, PROCESS_TRACE_MODE_EVENT_RECORD,
            PROCESS_TRACE_MODE_REAL_TIME, ProcessTrace, StartTraceW, TRACE_LEVEL_INFORMATION,
            WNODE_FLAG_TRACED_GUID,
        };
        use windows::core::{GUID, PCWSTR, PWSTR};

        // Microsoft-Windows-DXGI provider GUID: {CA11C036-0102-4A2D-A6AD-F03CFED5D3C9}
        const DXGI_PROVIDER: GUID = GUID::from_u128(0xCA11C036_0102_4A2D_A6AD_F03CFED5D3C9);
        const DXGI_PRESENT_START_EVENT_ID: u16 = 42;

        struct TraceContext {
            target_pid: Arc<AtomicU32>,
            latest_fps_tenths: Arc<AtomicU32>,
            stop_flag: Arc<AtomicBool>,
            timestamps: Mutex<VecDeque<Instant>>,
        }

        unsafe extern "system" fn on_event_record(record: *mut EVENT_RECORD) {
            if record.is_null() {
                return;
            }
            let rec = unsafe { &*record };
            if rec.UserContext.is_null() {
                return;
            }
            let ctx = unsafe { &*(rec.UserContext as *const TraceContext) };
            if ctx.stop_flag.load(Ordering::Relaxed) {
                return;
            }
            if rec.EventHeader.EventDescriptor.Id != DXGI_PRESENT_START_EVENT_ID {
                return;
            }
            let pid = rec.EventHeader.ProcessId;
            let wanted = ctx.target_pid.load(Ordering::Relaxed);
            if wanted != 0 && pid != wanted {
                return;
            }
            let now = Instant::now();
            if let Ok(mut q) = ctx.timestamps.lock() {
                q.push_back(now);
                let cutoff = now - Duration::from_secs(1);
                while q.front().is_some_and(|&t| t < cutoff) {
                    q.pop_front();
                }
                let fps_tenths = (q.len() as u32).saturating_mul(10);
                ctx.latest_fps_tenths.store(fps_tenths, Ordering::Relaxed);
            }
        }

        let session_name = format!("PulseCapture_DXGI_FPS_{}", std::process::id());
        let session_w: Vec<u16> = session_name
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        let props_size =
            std::mem::size_of::<EVENT_TRACE_PROPERTIES>() + session_w.len() * 2 + 64;
        let mut props_buf = vec![0u8; props_size];
        let props = unsafe { &mut *(props_buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES) };
        props.Wnode.BufferSize = props_size as u32;
        props.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        props.Wnode.ClientContext = 1; // QPC clock
        props.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
        props.LoggerNameOffset = std::mem::size_of::<EVENT_TRACE_PROPERTIES>() as u32;

        let mut trace_handle = CONTROLTRACE_HANDLE::default();
        let start_err = unsafe {
            StartTraceW(
                &mut trace_handle,
                PCWSTR::from_raw(session_w.as_ptr()),
                props,
            )
        };

        if start_err == ERROR_ACCESS_DENIED {
            return Self::with_state(EtwFpsState::NeedsPermission);
        }
        if start_err == ERROR_ALREADY_EXISTS {
            // Stop stale session and retry once.
            unsafe {
                let _ = ControlTraceW(
                    CONTROLTRACE_HANDLE::default(),
                    PCWSTR::from_raw(session_w.as_ptr()),
                    props,
                    EVENT_TRACE_CONTROL_STOP,
                );
            }
            let retry = unsafe {
                StartTraceW(
                    &mut trace_handle,
                    PCWSTR::from_raw(session_w.as_ptr()),
                    props,
                )
            };
            if retry.is_err() {
                return Self::with_state(if retry == ERROR_ACCESS_DENIED {
                    EtwFpsState::NeedsPermission
                } else {
                    EtwFpsState::Unavailable(format!("StartTraceW retry failed: {retry:?}"))
                });
            }
        } else if start_err.is_err() {
            return Self::with_state(EtwFpsState::Unavailable(format!(
                "StartTraceW failed: {start_err:?}"
            )));
        }

        let enable_err = unsafe {
            EnableTraceEx2(
                trace_handle,
                &DXGI_PROVIDER,
                EVENT_CONTROL_CODE_ENABLE_PROVIDER.0,
                TRACE_LEVEL_INFORMATION as u8,
                0,
                0,
                0,
                None,
            )
        };
        if enable_err.is_err() {
            unsafe {
                let _ = ControlTraceW(
                    trace_handle,
                    PCWSTR::from_raw(session_w.as_ptr()),
                    props,
                    EVENT_TRACE_CONTROL_STOP,
                );
            }
            return Self::with_state(EtwFpsState::Unavailable(format!(
                "EnableTraceEx2 failed: {enable_err:?}"
            )));
        }

        let target_pid = Arc::new(AtomicU32::new(0));
        let latest_fps_tenths = Arc::new(AtomicU32::new(0));
        let stop_flag = Arc::new(AtomicBool::new(false));

        let ctx_box = Box::new(TraceContext {
            target_pid: Arc::clone(&target_pid),
            latest_fps_tenths: Arc::clone(&latest_fps_tenths),
            stop_flag: Arc::clone(&stop_flag),
            timestamps: Mutex::new(VecDeque::with_capacity(512)),
        });
        let ctx_ptr = Box::into_raw(ctx_box) as usize;
        let worker_session_name = session_name.clone();

        let worker = std::thread::Builder::new()
            .name("pulse-etw-fps".into())
            .spawn(move || {
                let mut name_w: Vec<u16> = worker_session_name
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                let mut logfile = EVENT_TRACE_LOGFILEW {
                    LoggerName: PWSTR::from_raw(name_w.as_mut_ptr()),
                    Context: ctx_ptr as *mut std::ffi::c_void,
                    ..Default::default()
                };
                logfile.Anonymous1.ProcessTraceMode =
                    PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
                logfile.Anonymous2.EventRecordCallback = Some(on_event_record);

                let consumer = unsafe { OpenTraceW(&mut logfile) };
                if consumer.Value != u64::MAX {
                    let handles = [consumer];
                    unsafe {
                        let _ = ProcessTrace(&handles, None, None);
                    }
                }

                // SAFETY: `ProcessTrace` has exited so no further callbacks can access `ctx_ptr`.
                unsafe {
                    drop(Box::from_raw(ctx_ptr as *mut TraceContext));
                }
            })
            .ok();

        Self {
            target_pid,
            latest_fps_tenths,
            stop_flag,
            state: EtwFpsState::Active,
            session_name,
            worker,
        }
    }
}

impl Drop for EtwFpsMonitor {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        #[cfg(windows)]
        if !self.session_name.is_empty() {
            use windows::Win32::System::Diagnostics::Etw::{
                CONTROLTRACE_HANDLE, ControlTraceW, EVENT_TRACE_CONTROL_STOP,
                EVENT_TRACE_PROPERTIES,
            };
            use windows::core::PCWSTR;

            let session_w: Vec<u16> = self
                .session_name
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let props_size =
                std::mem::size_of::<EVENT_TRACE_PROPERTIES>() + session_w.len() * 2 + 64;
            let mut props_buf = vec![0u8; props_size];
            let props = unsafe { &mut *(props_buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES) };
            props.Wnode.BufferSize = props_size as u32;
            props.LoggerNameOffset = std::mem::size_of::<EVENT_TRACE_PROPERTIES>() as u32;
            unsafe {
                let _ = ControlTraceW(
                    CONTROLTRACE_HANDLE::default(),
                    PCWSTR::from_raw(session_w.as_ptr()),
                    props,
                    EVENT_TRACE_CONTROL_STOP,
                );
            }
            if let Some(handle) = self.worker.take() {
                let _ = handle.join();
            }
        }
    }
}
