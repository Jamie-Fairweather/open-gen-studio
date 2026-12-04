//! "Copy diagnostics": a plain-text report a user can paste into a bug report. It says which
//! app build, OS, GPU (and why it can't run ComfyUI, when that is known) and ComfyUI they run,
//! and ends with the last lines of the app log and of the current and previous ComfyUI logs,
//! which hold the full error (traceback, raw ComfyUI reply) the UI leaves out. The previous
//! log matters because each start moves the last one aside: after a crash and a restart, the
//! crash is only in the previous log.

use crate::comfy::{self, ProcessState};
use crate::db::{Db, RuntimeInstall};
use crate::gpu::GpuInfo;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::AppHandle;

/// Lines kept from the end of the app log.
const APP_LOG_LINES: usize = 80;
/// Lines kept from the end of ComfyUI's own log (stdout / stderr of the process), and from the
/// log of the start before it.
const COMFY_LOG_LINES: usize = 60;
/// Only this much of the end of a log file is read; the logs rotate at 5 MB.
const TAIL_BYTES: u64 = 64 * 1024;

/// The last `max_lines` lines of `text`, without a trailing newline.
pub(crate) fn last_lines(text: &str, max_lines: usize) -> &str {
    let text = text.trim_end();
    let mut start = text.len();
    for _ in 0..max_lines {
        match text[..start].rfind('\n') {
            Some(i) => start = i,
            None => return text,
        }
    }
    &text[start + 1..]
}

/// The last `max_lines` lines of the file at `path`, with secret URL parameters removed;
/// `None` when it cannot be read.
fn tail_file(path: &Path, max_lines: usize) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(TAIL_BYTES);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    // A read that starts mid-file starts mid-line: drop that partial first line.
    let text = if start > 0 {
        text.split_once('\n').map_or("", |(_, rest)| rest)
    } else {
        &text
    };
    Some(crate::providers::redact(last_lines(text, max_lines)))
}

fn gpu_line(gpu: &GpuInfo) -> String {
    let Some(name) = gpu.name.as_deref() else {
        return match gpu.error.as_deref() {
            Some(err) => format!("not detected ({err})"),
            None => "not detected".into(),
        };
    };
    let mut parts = vec![name.to_string()];
    if let Some(memory) = gpu.memory_total.as_deref() {
        parts.push(memory.to_string());
    }
    if let Some(driver) = gpu.driver_version.as_deref() {
        parts.push(format!("driver {driver}"));
    }
    if gpu.adapters.len() > 1 {
        parts.push(format!("{} adapters", gpu.adapters.len()));
    }
    parts.join(" · ")
}

/// Why no ComfyUI build can run on the GPU, one line per distinct reason: the chosen vendor's
/// reason first, then any other card's. Empty when every card can run one (or is unknown).
fn gpu_support_lines(gpu: &GpuInfo) -> Vec<String> {
    let mut reasons: Vec<&str> = Vec::new();
    let all = gpu.unsupported_reason.iter().chain(
        gpu.adapters
            .iter()
            .filter_map(|a| a.unsupported_reason.as_ref()),
    );
    for reason in all.map(|r| r.trim()).filter(|r| !r.is_empty()) {
        if !reasons.contains(&reason) {
            reasons.push(reason);
        }
    }
    reasons
        .into_iter()
        .map(|reason| format!("GPU not supported: {reason}"))
        .collect()
}

fn comfy_lines(runtime: Option<&RuntimeInstall>, live_port: Option<u16>) -> Vec<String> {
    let Some(rt) = runtime else {
        return vec!["ComfyUI: not installed".into()];
    };
    let mut out = vec![
        format!(
            "ComfyUI: {} · install {} · status {}",
            if rt.version.is_empty() {
                "unknown version"
            } else {
                &rt.version
            },
            rt.install_state.as_str(),
            rt.status.as_str()
        ),
        match live_port {
            Some(port) => format!("ComfyUI process: running on port {port}"),
            None => "ComfyUI process: not running".into(),
        },
    ];
    if !rt.install_path.is_empty() {
        out.push(format!("ComfyUI folder: {}", rt.install_path));
    }
    if let Some(err) = rt.error.as_deref() {
        out.push(format!("Last install error: {err}"));
    }
    if let Some(err) = rt.last_start_error.as_deref() {
        out.push(format!("Last start error: {err}"));
    }
    out
}

/// Everything the report shows, gathered first so [`render`] stays a pure function.
struct Facts {
    version: String,
    gpu: GpuInfo,
    runtime: Option<RuntimeInstall>,
    live_port: Option<u16>,
    logs_dir: Option<PathBuf>,
    app_log: Option<String>,
    comfy_log: Option<String>,
    /// The ComfyUI log of the start before the current one ([`comfy::PREVIOUS_LOG_FILE_NAME`]).
    comfy_previous_log: Option<String>,
}

fn render(facts: &Facts) -> String {
    let build = if cfg!(debug_assertions) {
        "dev build"
    } else {
        "release"
    };
    let mut lines = vec![
        "Open Gen Studio diagnostics".to_string(),
        format!("App: v{} ({build})", facts.version),
        format!(
            "OS: {} {} ({})",
            std::env::consts::OS,
            std::env::consts::ARCH,
            std::env::consts::FAMILY
        ),
        format!("GPU: {}", gpu_line(&facts.gpu)),
    ];
    lines.extend(gpu_support_lines(&facts.gpu));
    lines.extend(comfy_lines(facts.runtime.as_ref(), facts.live_port));
    if let Some(dir) = &facts.logs_dir {
        lines.push(format!("Log folder: {}", dir.display()));
    }
    let mut out = lines.join("\n");
    out.push_str(&format!(
        "\n\n--- App log (last {APP_LOG_LINES} lines) ---\n"
    ));
    out.push_str(facts.app_log.as_deref().unwrap_or("(no app log found)"));
    out.push_str(&format!(
        "\n\n--- ComfyUI log (last {COMFY_LOG_LINES} lines) ---\n"
    ));
    out.push_str(facts.comfy_log.as_deref().unwrap_or("(no ComfyUI log yet)"));
    out.push_str(&format!(
        "\n\n--- Previous ComfyUI log (last {COMFY_LOG_LINES} lines) ---\n"
    ));
    out.push_str(
        facts
            .comfy_previous_log
            .as_deref()
            .unwrap_or("(no previous ComfyUI log)"),
    );
    out
}

/// Build the diagnostics report. Never fails: a part that cannot be read says so instead.
pub fn report(app: &AppHandle, db: &Mutex<Db>, processes: &Mutex<ProcessState>) -> String {
    let runtime = db
        .lock()
        .ok()
        .and_then(|db| db.get_runtime_by_engine(comfy::ENGINE).ok().flatten());
    let logs_dir = crate::app_paths::logs_dir(app).ok();
    let app_log = logs_dir.as_ref().and_then(|dir| {
        tail_file(
            &dir.join(format!("{}.log", crate::LOG_FILE_NAME)),
            APP_LOG_LINES,
        )
    });
    let comfy_log_path = comfy::last_log_path(processes).or_else(|| {
        runtime
            .as_ref()
            .filter(|r| !r.install_path.is_empty())
            .map(|r| Path::new(&r.install_path).join(comfy::LOG_FILE_NAME))
    });
    let comfy_log = comfy_log_path
        .as_deref()
        .and_then(|path| tail_file(path, COMFY_LOG_LINES));
    // Kept next to the current log, so a crash before the last restart is still in the report.
    let comfy_previous_log = comfy_log_path
        .as_deref()
        .map(|path| path.with_file_name(comfy::PREVIOUS_LOG_FILE_NAME))
        .and_then(|path| tail_file(&path, COMFY_LOG_LINES));
    render(&Facts {
        version: app.package_info().version.to_string(),
        // Detected once per launch, so this is instant after the first call.
        gpu: crate::gpu::detect_gpus(),
        live_port: comfy::live_port(processes).ok().flatten(),
        runtime,
        logs_dir,
        app_log,
        comfy_log,
        comfy_previous_log,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{RuntimeInstallState, RuntimeStatus};
    use crate::gpu::{GpuAdapter, GpuVendor};
    use std::io::Write;
    use uuid::Uuid;

    #[test]
    fn last_lines_keeps_the_end() {
        assert_eq!(last_lines("a\nb\nc\n", 2), "b\nc");
        assert_eq!(last_lines("a\nb", 5), "a\nb");
        assert_eq!(last_lines("", 3), "");
        assert_eq!(last_lines("only", 1), "only");
    }

    #[test]
    fn a_log_tail_drops_the_partial_first_line_and_secrets() {
        let path = std::env::temp_dir().join(format!("ogs-diag-{}.log", Uuid::new_v4().simple()));
        let mut file = File::create(&path).unwrap();
        // More than TAIL_BYTES, so the read starts mid-line.
        let filler = "x".repeat(100);
        for i in 0..1000 {
            writeln!(file, "{i} {filler}").unwrap();
        }
        writeln!(
            file,
            "download failed: https://civitai.com/api/download/models/1?token=s3cret"
        )
        .unwrap();
        drop(file);

        let tail = tail_file(&path, 3).unwrap();
        let lines: Vec<&str> = tail.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("998 "));
        assert!(!tail.contains("s3cret"), "{tail}");
        assert!(tail.ends_with("models/1"), "{tail}");

        // Every line read back is a whole line, the first one included.
        let all = tail_file(&path, 10_000).unwrap();
        for line in all.lines().filter(|l| !l.starts_with("download")) {
            let n: usize = line.split(' ').next().unwrap().parse().unwrap();
            assert_eq!(line, format!("{n} {filler}"));
        }
        let _ = std::fs::remove_file(&path);
        assert!(tail_file(&path, 3).is_none());
    }

    #[test]
    fn the_report_names_the_build_gpu_runtime_and_logs() {
        let runtime = RuntimeInstall {
            id: "r1".into(),
            engine: "comfyui".into(),
            version: "0.3.40".into(),
            install_path: r"C:\ComfyUI_windows_portable".into(),
            port: Some(8190),
            install_state: RuntimeInstallState::Installed,
            status: RuntimeStatus::Running,
            error: None,
            last_start_error: Some("did not become healthy".into()),
            created_at: 0,
            updated_at: 0,
        };
        let report = render(&Facts {
            version: "0.4.0".into(),
            gpu: GpuInfo {
                available: true,
                name: Some("NVIDIA GeForce RTX 3060".into()),
                memory_total: Some("12288 MiB".into()),
                driver_version: Some("555.85".into()),
                vendor: None,
                nvidia_variant: None,
                adapters: Vec::new(),
                needs_vendor_choice: false,
                unsupported_reason: None,
                error: None,
            },
            runtime: Some(runtime),
            live_port: Some(8190),
            logs_dir: Some(PathBuf::from("C:/logs")),
            app_log: Some("[ERROR] generate job j1 failed: out of memory".into()),
            comfy_log: None,
            comfy_previous_log: Some("torch.OutOfMemoryError: Allocation on device".into()),
        });
        assert!(report.starts_with("Open Gen Studio diagnostics\nApp: v0.4.0 ("));
        assert!(report.contains("GPU: NVIDIA GeForce RTX 3060 · 12288 MiB · driver 555.85"));
        assert!(report.contains("ComfyUI: 0.3.40 · install installed · status running"));
        assert!(report.contains("ComfyUI process: running on port 8190"));
        assert!(report.contains("Last start error: did not become healthy"));
        assert!(report.contains("Log folder: C:/logs"));
        assert!(report.contains("generate job j1 failed: out of memory"));
        assert!(report.contains("(no ComfyUI log yet)"));
        // The log of the start before this one, where a crash before a restart is kept.
        let previous = report
            .split_once("--- Previous ComfyUI log (last 60 lines) ---\n")
            .map(|(_, rest)| rest);
        assert_eq!(
            previous,
            Some("torch.OutOfMemoryError: Allocation on device")
        );
        // A supported card adds no support line.
        assert!(!report.contains("GPU not supported"), "{report}");
    }

    fn adapter(vendor: GpuVendor, name: &str, reason: Option<&str>) -> GpuAdapter {
        GpuAdapter {
            vendor,
            name: name.into(),
            memory_total: None,
            driver_version: None,
            compute_cap: None,
            cuda_version: None,
            integrated: false,
            cuda_index: None,
            unsupported_reason: reason.map(Into::into),
        }
    }

    #[test]
    fn the_report_says_why_the_gpu_cannot_run_comfyui() {
        let old_amd = "Radeon RX 580 is too old for ComfyUI's AMD build, which needs a Radeon RX 7000-series card or newer (RDNA 3).";
        let uhd = "Intel UHD Graphics 630 can't run ComfyUI's Intel build, which needs Intel Arc graphics.";
        let gpu = GpuInfo {
            available: true,
            name: Some("Radeon RX 580".into()),
            memory_total: None,
            driver_version: None,
            vendor: Some(GpuVendor::Amd),
            nvidia_variant: None,
            adapters: vec![
                adapter(GpuVendor::Amd, "Radeon RX 580", Some(old_amd)),
                adapter(GpuVendor::Intel, "Intel UHD Graphics 630", Some(uhd)),
                adapter(GpuVendor::Nvidia, "RTX 4090", None),
            ],
            needs_vendor_choice: false,
            unsupported_reason: Some(old_amd.into()),
            error: None,
        };
        // The chosen vendor's reason first, each reason once.
        assert_eq!(
            gpu_support_lines(&gpu),
            vec![
                format!("GPU not supported: {old_amd}"),
                format!("GPU not supported: {uhd}"),
            ]
        );
        let report = render(&Facts {
            version: "0.4.0".into(),
            gpu,
            runtime: None,
            live_port: None,
            logs_dir: None,
            app_log: None,
            comfy_log: None,
            comfy_previous_log: None,
        });
        assert!(
            report.contains(&format!(
                "GPU: Radeon RX 580 · 3 adapters\nGPU not supported: {old_amd}\n"
            )),
            "{report}"
        );
        assert!(report.contains("(no previous ComfyUI log)"), "{report}");
    }

    #[test]
    fn a_missing_runtime_or_gpu_is_said_plainly() {
        assert_eq!(comfy_lines(None, None), vec!["ComfyUI: not installed"]);
        let gpu = GpuInfo {
            available: false,
            name: None,
            memory_total: None,
            driver_version: None,
            vendor: None,
            nvidia_variant: None,
            adapters: Vec::new(),
            needs_vendor_choice: false,
            unsupported_reason: None,
            error: Some("nvidia-smi timed out".into()),
        };
        assert_eq!(gpu_line(&gpu), "not detected (nvidia-smi timed out)");
    }
}
