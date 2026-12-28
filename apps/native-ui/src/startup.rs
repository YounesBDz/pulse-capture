//! Startup diagnostics, dual-destination logging, panic hook, native error dialogs,
//! and single-instance mutex guard for Pulse Capture.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const SINGLE_INSTANCE_MUTEX_NAME: &str = "Local\\PulseCapture_SingleInstance_Mutex";

struct StartupLogger {
    started: Instant,
    exe_log_path: Option<PathBuf>,
    exe_log_error: Option<String>,
    appdata_log_path: PathBuf,
    files: Vec<File>,
}

static LOGGER: OnceLock<Mutex<StartupLogger>> = OnceLock::new();
static PROBE_SUPPRESS_DIALOG: AtomicBool = AtomicBool::new(false);
static LAST_PROBE_PANIC: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn appdata_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let dir = PathBuf::from(local).join("PulseCapture");
            let _ = fs::create_dir_all(&dir);
            return dir;
        }
    }
    let dir = std::env::temp_dir().join("PulseCapture");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Startup log next to the executable (`<exe_dir>\pulse-capture-startup.log`).
pub fn exe_log_path() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("pulse-capture-startup.log")))
}

/// Startup log in AppData (`%LOCALAPPDATA%\PulseCapture\startup.log`).
pub fn appdata_log_path() -> PathBuf {
    appdata_dir().join("startup.log")
}

/// Human-readable summary of both log locations for error dialogs.
pub fn log_paths_summary() -> String {
    let appdata = appdata_log_path();
    match exe_log_path() {
        Some(exe) => format!("{}\n{}", exe.display(), appdata.display()),
        None => appdata.display().to_string(),
    }
}

/// Initializes dual startup logging (next to `.exe` AND in `%LOCALAPPDATA%\PulseCapture\startup.log`)
/// and writes version, Windows build, GPU/driver inventory, and CLI arguments.
pub fn init_startup_logging(args: &[String]) {
    let started = Instant::now();
    let exe_path = exe_log_path();
    let appdata_path = appdata_log_path();

    let mut files = Vec::new();
    let mut exe_log_error = None;

    if let Some(ref p) = exe_path {
        match OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(p)
        {
            Ok(f) => files.push(f),
            Err(e) => exe_log_error = Some(format!("{} ({e})", p.display())),
        }
    }

    if let Ok(f) = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&appdata_path)
    {
        files.push(f);
    }

    let logger = StartupLogger {
        started,
        exe_log_path: exe_path,
        exe_log_error,
        appdata_log_path: appdata_path,
        files,
    };

    let _ = LOGGER.set(Mutex::new(logger));

    let epoch_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let exe_display = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "<unknown>".into());

    write_raw_line("==================================================================");
    write_raw_line(&format!(
        "Pulse Capture v{} ({}-{}) — Startup Log",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH,
        std::env::consts::OS
    ));
    write_raw_line(&format!(
        "PID: {} | Unix Epoch: {}s",
        std::process::id(),
        epoch_secs
    ));
    write_raw_line(&format!("Executable: {exe_display}"));
    write_raw_line(&format!("Arguments: {:?}", args));
    write_raw_line(&format!("Windows Build: {}", query_os_build_info()));

    let gpus = query_gpu_driver_info();
    if gpus.is_empty() {
        write_raw_line("GPU / Driver: (no display class entries detected)");
    } else {
        for (idx, gpu) in gpus.iter().enumerate() {
            write_raw_line(&format!("GPU[{idx}]: {gpu}"));
        }
    }

    if let Some(lock) = LOGGER.get()
        && let Ok(guard) = lock.lock()
    {
        if let Some(ref p) = guard.exe_log_path {
            if let Some(ref err) = guard.exe_log_error {
                let _ = write_to_files(
                    &guard.files,
                    &format!("Exe-adjacent log unavailable (read-only dir?): {err}\n"),
                );
            } else {
                let _ = write_to_files(&guard.files, &format!("Exe log: {}\n", p.display()));
            }
        }
        let _ = write_to_files(
            &guard.files,
            &format!("AppData log: {}\n", guard.appdata_log_path.display()),
        );
    }

    write_raw_line("------------------------------------------------------------------");
}

fn write_to_files(files: &[File], text: &str) -> std::io::Result<()> {
    for mut f in files {
        let _ = f.write_all(text.as_bytes());
        let _ = f.flush();
    }
    Ok(())
}

fn write_raw_line(line: &str) {
    if let Some(lock) = LOGGER.get()
        && let Ok(guard) = lock.lock()
    {
        let _ = write_to_files(&guard.files, &format!("{line}\n"));
    }
}

/// Logs a timestamped startup step to both log files and flushes immediately.
pub fn log_step(step: &str) {
    if let Some(lock) = LOGGER.get()
        && let Ok(guard) = lock.lock()
    {
        let ms = guard.started.elapsed().as_millis();
        let _ = write_to_files(&guard.files, &format!("[+{ms:>6}ms] {step}\n"));
    }
}

/// Enables/disables panic dialog suppression during automatic renderer probing (`catch_unwind`).
pub fn set_renderer_probe_mode(active: bool) {
    PROBE_SUPPRESS_DIALOG.store(active, Ordering::SeqCst);
    if active {
        clear_last_probe_panic();
    }
}

pub fn clear_last_probe_panic() {
    let cell = LAST_PROBE_PANIC.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = cell.lock() {
        *guard = None;
    }
}

pub fn take_last_probe_panic() -> Option<String> {
    let cell = LAST_PROBE_PANIC.get_or_init(|| Mutex::new(None));
    cell.lock().ok().and_then(|mut g| g.take())
}

/// Writes a fatal crash record into both startup logs and `%LOCALAPPDATA%\PulseCapture\crash.log`.
pub fn write_crash_record(title: &str, details: &str) {
    log_step(&format!("FATAL: {title}\n{details}"));
    let crash_path = appdata_dir().join("crash.log");
    let entry = format!(
        "=== Pulse Capture {} — {title} ===\n{details}\n\n",
        env!("CARGO_PKG_VERSION")
    );
    let _ = fs::write(&crash_path, entry);
}

/// Shows a native Windows error dialog (`MessageBoxW`) because release builds have no console.
#[cfg(windows)]
pub fn show_fatal_error_dialog(title: &str, message: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{
        MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MessageBoxW,
    };
    use windows::core::PCWSTR;
    let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let msg_w: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR::from_raw(msg_w.as_ptr()),
            PCWSTR::from_raw(title_w.as_ptr()),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND | MB_TOPMOST,
        );
    }
}

#[cfg(not(windows))]
pub fn show_fatal_error_dialog(title: &str, message: &str) {
    eprintln!("{title}: {message}");
}

/// Shows a native Windows warning dialog (`MessageBoxW`).
#[cfg(windows)]
pub fn show_warning_dialog(title: &str, message: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{
        MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MessageBoxW,
    };
    use windows::core::PCWSTR;
    let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let msg_w: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR::from_raw(msg_w.as_ptr()),
            PCWSTR::from_raw(title_w.as_ptr()),
            MB_OK | MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST,
        );
    }
}

#[cfg(not(windows))]
pub fn show_warning_dialog(title: &str, message: &str) {
    eprintln!("{title}: {message}");
}

/// Installs the global panic hook.
/// - During automatic renderer fallback probing (`set_renderer_probe_mode(true)`), records the
///   panic in the startup logs without showing a modal dialog so the next renderer can be tried.
/// - For all real fatal panics, writes full backtraces to both startup logs + `crash.log` and
///   pops a native `MessageBoxW` so the user is never left with silent failure.
pub fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown location".into());
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "Unexpected panic".into()
        };

        if PROBE_SUPPRESS_DIALOG.load(Ordering::SeqCst) {
            let summary = format!("Panic at {loc}: {payload}");
            log_step(&format!("Renderer probe panic (will fall back): {summary}"));
            let cell = LAST_PROBE_PANIC.get_or_init(|| Mutex::new(None));
            if let Ok(mut guard) = cell.lock() {
                *guard = Some(summary);
            }
            return;
        }

        let bt = std::backtrace::Backtrace::force_capture();
        let details = format!("Panic at {loc}: {payload}\n\nBacktrace:\n{bt}");
        write_crash_record("Startup / Runtime Panic", &details);
        let msg = format!(
            "Pulse Capture encountered an unexpected error and had to close.\n\n\
             Error: {payload}\nLocation: {loc}\n\n\
             Startup logs saved to:\n{}",
            log_paths_summary()
        );
        show_fatal_error_dialog("Pulse Capture — Error", &msg);
        prev(info);
    }));
}

/// Single-instance mutex guard preventing silent invisible double-launches or stuck locks.
pub struct SingleInstanceGuard {
    #[cfg(windows)]
    handle: windows::Win32::Foundation::HANDLE,
}

pub enum SingleInstanceOutcome {
    Acquired(SingleInstanceGuard),
    FocusedExisting,
    StuckLock(String),
}

impl SingleInstanceGuard {
    pub fn acquire(allow_multiple: bool) -> SingleInstanceOutcome {
        if allow_multiple {
            log_step("Single-instance check skipped (--allow-multiple)");
            #[cfg(windows)]
            return SingleInstanceOutcome::Acquired(Self {
                handle: windows::Win32::Foundation::HANDLE::default(),
            });
            #[cfg(not(windows))]
            return SingleInstanceOutcome::Acquired(Self {});
        }

        #[cfg(windows)]
        {
            use windows::Win32::Foundation::{
                CloseHandle, ERROR_ALREADY_EXISTS, GetLastError,
            };
            use windows::Win32::System::Threading::CreateMutexW;
            use windows::Win32::UI::WindowsAndMessaging::{
                FindWindowW, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow,
            };
            use windows::core::PCWSTR;

            let name_w: Vec<u16> = SINGLE_INSTANCE_MUTEX_NAME
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();

            let handle = match unsafe { CreateMutexW(None, false, PCWSTR::from_raw(name_w.as_ptr())) }
            {
                Ok(h) => h,
                Err(e) => {
                    log_step(&format!(
                        "Warning: CreateMutexW failed ({e}); continuing without single-instance lock"
                    ));
                    return SingleInstanceOutcome::Acquired(Self {
                        handle: windows::Win32::Foundation::HANDLE::default(),
                    });
                }
            };

            let last_err = unsafe { GetLastError() };
            if last_err == ERROR_ALREADY_EXISTS {
                unsafe {
                    let _ = CloseHandle(handle);
                }
                let title_w: Vec<u16> = "Pulse Capture"
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                if let Ok(hwnd) =
                    unsafe { FindWindowW(PCWSTR::null(), PCWSTR::from_raw(title_w.as_ptr())) }
                    && !hwnd.0.is_null()
                {
                    unsafe {
                        let _ = ShowWindow(hwnd, SW_SHOW);
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                        let _ = SetForegroundWindow(hwnd);
                    }
                    log_step(
                        "Single-instance mutex already held; restored and focused existing Pulse Capture window",
                    );
                    return SingleInstanceOutcome::FocusedExisting;
                }

                let detail = format!(
                    "Single-instance lock ({SINGLE_INSTANCE_MUTEX_NAME}) is already held, \
                     but no active Pulse Capture window was found."
                );
                log_step(&format!("STUCK SINGLE-INSTANCE LOCK: {detail}"));
                return SingleInstanceOutcome::StuckLock(detail);
            }

            log_step(&format!(
                "Single-instance mutex acquired ({SINGLE_INSTANCE_MUTEX_NAME})"
            ));
            SingleInstanceOutcome::Acquired(Self { handle })
        }

        #[cfg(not(windows))]
        {
            log_step("Single-instance check passed (non-Windows)");
            SingleInstanceOutcome::Acquired(Self {})
        }
    }
}

#[cfg(windows)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.0.is_null() {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(self.handle);
            }
        }
    }
}

/// Reads Windows version & build directly from Registry (no manifest lie, no subprocess).
#[cfg(windows)]
fn query_os_build_info() -> String {
    let subkey = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    let product = reg_read_string(HKEY_LOCAL_MACHINE_WRAP, subkey, "ProductName")
        .unwrap_or_else(|| "Windows".into());
    let display_ver = reg_read_string(HKEY_LOCAL_MACHINE_WRAP, subkey, "DisplayVersion")
        .or_else(|| reg_read_string(HKEY_LOCAL_MACHINE_WRAP, subkey, "ReleaseId"))
        .unwrap_or_default();
    let build = reg_read_string(HKEY_LOCAL_MACHINE_WRAP, subkey, "CurrentBuild")
        .or_else(|| reg_read_string(HKEY_LOCAL_MACHINE_WRAP, subkey, "CurrentBuildNumber"))
        .unwrap_or_else(|| "unknown".into());
    let ubr = reg_read_u32(HKEY_LOCAL_MACHINE_WRAP, subkey, "UBR");

    // Windows 11 builds (>= 22000) still report "Windows 10 ..." in ProductName registry key.
    let build_num: u32 = build.parse().unwrap_or(0);
    let normalized_product = if build_num >= 22000 && product.contains("Windows 10") {
        product.replace("Windows 10", "Windows 11")
    } else {
        product
    };

    match (display_ver.is_empty(), ubr) {
        (false, Some(u)) => format!("{normalized_product} {display_ver} (Build {build}.{u})"),
        (false, None) => format!("{normalized_product} {display_ver} (Build {build})"),
        (true, Some(u)) => format!("{normalized_product} (Build {build}.{u})"),
        (true, None) => format!("{normalized_product} (Build {build})"),
    }
}

#[cfg(not(windows))]
fn query_os_build_info() -> String {
    format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
}

/// Safely reads GPU adapter names & driver versions from Windows Display Class Registry
/// without loading any GPU driver DLLs (so even broken drivers are logged cleanly).
#[cfg(windows)]
fn query_gpu_driver_info() -> Vec<String> {
    let base = "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let mut out = Vec::new();
    for i in 0..16u32 {
        let subkey = format!("{base}\\{i:04}");
        let Some(desc) = reg_read_string(HKEY_LOCAL_MACHINE_WRAP, &subkey, "DriverDesc") else {
            continue;
        };
        let ver = reg_read_string(HKEY_LOCAL_MACHINE_WRAP, &subkey, "DriverVersion")
            .unwrap_or_else(|| "unknown".into());
        let date = reg_read_string(HKEY_LOCAL_MACHINE_WRAP, &subkey, "DriverDate")
            .unwrap_or_else(|| "unknown".into());
        out.push(format!("{desc} | Driver {ver} ({date})"));
    }
    out
}

#[cfg(not(windows))]
fn query_gpu_driver_info() -> Vec<String> {
    Vec::new()
}

#[cfg(windows)]
const HKEY_LOCAL_MACHINE_WRAP: windows::Win32::System::Registry::HKEY =
    windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

#[cfg(windows)]
fn reg_read_string(
    root: windows::Win32::System::Registry::HKEY,
    subkey: &str,
    value: &str,
) -> Option<String> {
    use windows::Win32::System::Registry::{
        HKEY, KEY_READ, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    let subkey_w: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let value_w: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let mut hkey = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR::from_raw(subkey_w.as_ptr()),
            Some(0),
            KEY_READ,
            &mut hkey,
        )
    }
    .is_err()
    {
        return None;
    }

    let mut reg_type = REG_VALUE_TYPE::default();
    let mut byte_len = 0u32;
    let res = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR::from_raw(value_w.as_ptr()),
            None,
            Some(&mut reg_type),
            None,
            Some(&mut byte_len),
        )
    };
    if res.is_err() || reg_type != REG_SZ || byte_len < 2 {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        return None;
    }

    let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
    let res2 = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR::from_raw(value_w.as_ptr()),
            None,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut byte_len),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if res2.is_err() {
        return None;
    }

    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

#[cfg(windows)]
fn reg_read_u32(
    root: windows::Win32::System::Registry::HKEY,
    subkey: &str,
    value: &str,
) -> Option<u32> {
    use windows::Win32::System::Registry::{
        HKEY, KEY_READ, REG_DWORD, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    let subkey_w: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let value_w: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let mut hkey = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR::from_raw(subkey_w.as_ptr()),
            Some(0),
            KEY_READ,
            &mut hkey,
        )
    }
    .is_err()
    {
        return None;
    }

    let mut reg_type = REG_VALUE_TYPE::default();
    let mut data = 0u32;
    let mut byte_len = std::mem::size_of::<u32>() as u32;
    let res = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR::from_raw(value_w.as_ptr()),
            None,
            Some(&mut reg_type),
            Some((&mut data as *mut u32) as *mut u8),
            Some(&mut byte_len),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if res.is_ok() && reg_type == REG_DWORD {
        Some(data)
    } else {
        None
    }
}
