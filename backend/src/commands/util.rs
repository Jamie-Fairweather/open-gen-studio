use crate::gpu::{self, GpuInfo};
use crate::spellcheck;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::time::{SystemTime, UNIX_EPOCH};

/// Run a command's blocking work (disk, network, child processes, GPU probes) on the blocking
/// thread pool. A plain `#[tauri::command] fn` runs on the window's main thread, and slow work
/// there shows "Not Responding"; `reqwest::blocking` also panics on an async-runtime worker.
pub(crate) async fn run_blocking<T, F>(work: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| format!("background task failed: {e}"))?
}

pub(crate) fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SystemSpecs {
    /// Installed RAM in bytes (what the PC was sold with, not Windows' slightly smaller
    /// usable total), when detectable.
    pub ram_bytes: Option<u64>,
    /// Best-effort VRAM in bytes from the preferred GPU adapter.
    pub vram_bytes: Option<u64>,
    pub gpu_name: Option<String>,
}

/// GPU adapters and vendor. Slow on a cold PC (nvidia-smi + PowerShell WMI), so it runs off the
/// main thread.
#[tauri::command]
#[specta::specta]
pub async fn detect_gpu() -> Result<GpuInfo, String> {
    run_blocking(|| Ok(gpu::detect_gpus())).await
}

/// RAM + VRAM snapshot for first-run hardware gating.
#[tauri::command]
#[specta::specta]
pub async fn get_system_specs() -> Result<SystemSpecs, String> {
    run_blocking(|| Ok(system_specs())).await
}

fn system_specs() -> SystemSpecs {
    let gpu = gpu::detect_gpus();
    let vram_bytes = gpu
        .adapters
        .iter()
        .filter_map(|a| parse_memory_to_bytes(a.memory_total.as_deref()))
        .max()
        .or_else(|| parse_memory_to_bytes(gpu.memory_total.as_deref()));
    SystemSpecs {
        ram_bytes: system_ram_bytes(),
        vram_bytes,
        gpu_name: gpu.name,
    }
}

fn parse_memory_to_bytes(raw: Option<&str>) -> Option<u64> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    let mut parts = raw.split_whitespace();
    let n: f64 = parts.next()?.parse().ok()?;
    if !n.is_finite() || n <= 0.0 {
        return None;
    }
    let unit = parts
        .next()
        .unwrap_or("mib")
        .trim_end_matches('s')
        .to_ascii_lowercase();
    let bytes = if unit.starts_with('t') {
        n * 1024.0 * 1024.0 * 1024.0 * 1024.0
    } else if unit.starts_with('g') {
        n * 1024.0 * 1024.0 * 1024.0
    } else if unit.starts_with('k') {
        n * 1024.0
    } else {
        // MiB / bare number (nvidia-smi nounits)
        n * 1024.0 * 1024.0
    };
    Some(bytes as u64)
}

/// RAM the user bought: installed memory from the firmware tables. Windows' usable total
/// (`GlobalMemoryStatusEx`) leaves out what the firmware and an iGPU reserve, so a 16 GB PC
/// reads about 15.6 GiB there; it is only the fallback (some VMs have no firmware tables).
#[cfg(windows)]
fn system_ram_bytes() -> Option<u64> {
    use windows::Win32::System::SystemInformation::{
        GetPhysicallyInstalledSystemMemory, GlobalMemoryStatusEx, MEMORYSTATUSEX,
    };
    let mut installed_kib = 0u64;
    // SAFETY: the pointer is to a live local u64 the call writes once.
    if unsafe { GetPhysicallyInstalledSystemMemory(&mut installed_kib) }.is_ok()
        && installed_kib > 0
    {
        return Some(installed_kib * 1024);
    }
    // SAFETY: `dwLength` is set to the struct size the call expects; the struct is local.
    unsafe {
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..std::mem::zeroed()
        };
        GlobalMemoryStatusEx(&mut status).ok()?;
        if status.ullTotalPhys == 0 {
            return None;
        }
        Some(status.ullTotalPhys)
    }
}

#[cfg(not(windows))]
fn system_ram_bytes() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_memory_units() {
        assert_eq!(
            parse_memory_to_bytes(Some("8192 MiB")),
            Some(8192 * 1024 * 1024)
        );
        assert_eq!(
            parse_memory_to_bytes(Some("8 GiB")),
            Some(8 * 1024 * 1024 * 1024)
        );
        assert_eq!(
            parse_memory_to_bytes(Some("8192")),
            Some(8192 * 1024 * 1024)
        );
        assert_eq!(parse_memory_to_bytes(Some("0 MiB")), None);
        assert_eq!(parse_memory_to_bytes(None), None);
    }

    #[test]
    fn run_blocking_returns_the_work_result_and_reports_a_panic() {
        let main_thread = std::thread::current().id();
        let ran_on =
            tauri::async_runtime::block_on(run_blocking(move || Ok(std::thread::current().id())))
                .unwrap();
        assert_ne!(ran_on, main_thread, "work must leave the calling thread");

        let err: Result<(), String> = Err("nope".into());
        assert_eq!(
            tauri::async_runtime::block_on(run_blocking(move || err)),
            Err("nope".to_string())
        );

        let panicked = tauri::async_runtime::block_on(run_blocking(|| -> Result<(), String> {
            panic!("boom")
        }));
        assert!(panicked.unwrap_err().starts_with("background task failed"));
    }

    /// The string `open_url_with` hands to the OS opener, or its error.
    fn opened(url: &str) -> Result<String, String> {
        let mut seen = None;
        open_url_with(url, |u| {
            seen = Some(u.to_string());
            Ok(())
        })?;
        Ok(seen.expect("opener was called"))
    }

    #[test]
    fn url_with_ampersands_reaches_the_opener_unchanged() {
        // Under `cmd /C start` the first would run `calc`, the second would be cut at `&`.
        for url in [
            "https://huggingface.co/a&calc&/b/resolve/main/x.safetensors",
            "https://example.com/search?q=a&b=c|d^e",
        ] {
            assert_eq!(opened(url).as_deref(), Ok(url));
        }
        assert_eq!(
            opened("  https://huggingface.co/org/repo \n").as_deref(),
            Ok("https://huggingface.co/org/repo")
        );
    }

    #[test]
    fn only_absolute_http_urls_are_opened() {
        for bad in [
            "",
            "file:///C:/Windows/System32/calc.exe",
            "javascript:alert(1)",
            "ms-settings:",
            "C:\\Windows\\System32\\calc.exe",
            "https://",
            "https://example.com/a b",
            "https://example.com/\ncalc",
        ] {
            let called = std::cell::Cell::new(false);
            let result = open_url_with(bad, |_| {
                called.set(true);
                Ok(())
            });
            assert!(result.is_err(), "{bad:?} was accepted");
            assert!(!called.get(), "{bad:?} reached the opener");
        }
    }
}

/// OS spell suggestions for the custom editable context menu (empty if correct / unavailable).
#[tauri::command]
#[specta::specta]
pub async fn spellcheck_suggestions(word: String) -> Result<Vec<String>, String> {
    run_blocking(move || spellcheck::suggest(&word)).await
}

/// Open Windows 11's Snap Layouts flyout for the window, the way hovering a native
/// maximize button does. A no-op where Snap Layouts don't exist.
#[tauri::command]
#[specta::specta]
pub async fn show_snap_layouts(window: tauri::WebviewWindow) -> Result<(), String> {
    crate::snap_layouts::show(&window)
}

/// Open an http(s) URL in the user's default system browser.
#[tauri::command]
#[specta::specta]
pub async fn open_external_url(url: String) -> Result<(), String> {
    run_blocking(move || open_url_with(&url, open_url_in_browser)).await
}

/// Check that `raw` is an absolute http(s) URL, then hand it to `open` exactly as
/// given (trimmed). The URL never reaches a shell, so `&`, `|` or `^` in it are
/// only URL characters, never extra commands.
fn open_url_with(raw: &str, open: impl FnOnce(&str) -> Result<(), String>) -> Result<(), String> {
    let url = raw.trim();
    let only_http = || "only http(s) URLs can be opened".to_string();
    // Spaces and control characters are never part of a valid URL; refusing them
    // keeps the string the OS gets the same one that was checked.
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(only_http());
    }
    let parsed = url::Url::parse(url).map_err(|_| only_http())?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(only_http());
    }
    open(url)
}

/// Windows: `ShellExecuteW` passes the URL straight to the default browser's
/// URL handler. (`cmd /C start` would read `&` in the URL as a new command.)
#[cfg(windows)]
fn open_url_in_browser(url: &str) -> Result<(), String> {
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    // ShellExecute can hand off to COM shell extensions, so COM must be up on this
    // thread. SAFETY: no reserved pointer; balanced by `CoUninitialize` below.
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let file = HSTRING::from(url);
    // SAFETY: every string is a NUL-terminated wide string that outlives the call.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &file,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if com.is_ok() {
        // SAFETY: pairs with the successful `CoInitializeEx` on this thread.
        unsafe { CoUninitialize() };
    }
    // Values above 32 mean success; anything else is an error code.
    let code = result.0 as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(format!("failed to open browser (error {code})"))
    }
}

/// macOS / Linux: the URL is one argument to `open` / `xdg-open`; no shell is involved.
#[cfg(not(windows))]
fn open_url_in_browser(url: &str) -> Result<(), String> {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    crate::process_cmd::new(opener)
        .arg(url)
        .spawn()
        .map(drop)
        .map_err(|e| format!("failed to open browser: {e}"))
}
