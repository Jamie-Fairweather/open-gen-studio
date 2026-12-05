//! GPU detection (Windows WMI + nvidia-smi).

use crate::process_cmd;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::Duration;

use super::portable::{nvidia_variant_for, primary_adapter};
use super::support::{is_integrated, pick_vendor, unsupported_reason};
use super::types::{CudaCards, GpuAdapter, GpuInfo, GpuVendor};

/// Probes must not hang install/first-run (VMs / broken nvidia-smi are common).
const PROBE_TIMEOUT: Duration = Duration::from_secs(12);

/// This launch's detection result; GPUs don't change while the app runs.
static DETECTED: OnceLock<GpuInfo> = OnceLock::new();

/// Full detection for Settings / install.
///
/// The probes (PowerShell WMI, DXGI, nvidia-smi) run once per launch; later calls return the
/// saved result, and calls made while the first one is still probing wait for it instead of
/// starting their own.
pub fn detect_gpus() -> GpuInfo {
    DETECTED.get_or_init(probe_gpus).clone()
}

/// The NVIDIA cards this launch's detection found, for a ComfyUI start.
///
/// Waits for [`detect_gpus`]: the probes usually finished (or are already running) since the
/// app's start-up detection, and without them a ComfyUI started on a PC with two NVIDIA cards
/// could run on another card than the one the app's VRAM advice describes.
pub fn detected_cuda_cards() -> CudaCards {
    cuda_cards(&detect_gpus().adapters)
}

/// The NVIDIA cards among `adapters` that `--cuda-device` can name, and the primary one.
///
/// A primary card too old for ComfyUI's builds ([`unsupported_reason`]) is not named: forcing
/// ComfyUI onto it would break every job, while ComfyUI's own pick can still be a usable card.
pub fn cuda_cards(adapters: &[GpuAdapter]) -> CudaCards {
    CudaCards {
        indexes: adapters.iter().filter_map(|a| a.cuda_index).collect(),
        primary: primary_adapter(adapters, GpuVendor::Nvidia)
            .filter(|a| unsupported_reason(a).is_none())
            .and_then(|a| a.cuda_index),
    }
}

fn probe_gpus() -> GpuInfo {
    #[cfg(windows)]
    {
        detect_gpus_windows()
    }
    #[cfg(not(windows))]
    {
        GpuInfo {
            available: false,
            name: None,
            memory_total: None,
            driver_version: None,
            vendor: None,
            nvidia_variant: None,
            adapters: vec![],
            needs_vendor_choice: false,
            unsupported_reason: None,
            error: Some("GPU detection is Windows-only".into()),
        }
    }
}

#[cfg(windows)]
fn detect_gpus_windows() -> GpuInfo {
    let adapters = merge_adapters(
        detect_wmi_adapters(),
        detect_dxgi_adapters(),
        detect_nvidia_adapters(),
        probe_driver_cuda_version(),
    );
    summarize_adapters(adapters)
}

/// Combine the probes into one entry per physical card, in WMI order.
///
/// Each WMI / DXGI / nvidia-smi row describes one card, so a row fills in at most one earlier
/// entry: two identical cards stay two entries, and rows that match nothing are added.
fn merge_adapters(
    wmi: Vec<GpuAdapter>,
    dxgi: Vec<GpuAdapter>,
    nvidia: Vec<GpuAdapter>,
    driver_cuda: Option<String>,
) -> Vec<GpuAdapter> {
    let mut adapters = wmi;

    // DXGI DedicatedVideoMemory is what Task Manager uses — works for many
    // Hyper-V GPU-P guests where WMI AdapterRAM / registry VRAM are empty.
    let mut claimed = vec![false; adapters.len()];
    for dxgi in dxgi {
        match find_unclaimed(&adapters, &claimed, &dxgi) {
            Some(i) => {
                claimed[i] = true;
                if adapters[i].memory_total.is_none() {
                    adapters[i].memory_total = dxgi.memory_total;
                }
            }
            None => {
                adapters.push(dxgi);
                claimed.push(true);
            }
        }
    }

    let mut claimed = vec![false; adapters.len()];
    for mut nvidia in nvidia {
        if nvidia.cuda_version.is_none() {
            nvidia.cuda_version = driver_cuda.clone();
        }
        match find_unclaimed(&adapters, &claimed, &nvidia) {
            Some(i) => {
                claimed[i] = true;
                let existing = &mut adapters[i];
                existing.driver_version = nvidia
                    .driver_version
                    .or_else(|| existing.driver_version.take());
                existing.memory_total =
                    nvidia.memory_total.or_else(|| existing.memory_total.take());
                existing.compute_cap = nvidia.compute_cap;
                existing.cuda_version = nvidia.cuda_version;
                existing.cuda_index = nvidia.cuda_index;
            }
            None => {
                adapters.push(nvidia);
                claimed.push(true);
            }
        }
    }
    adapters
}

/// First entry not yet filled in by this probe that is the same vendor and model as `row`.
fn find_unclaimed(adapters: &[GpuAdapter], claimed: &[bool], row: &GpuAdapter) -> Option<usize> {
    adapters.iter().zip(claimed).position(|(a, &taken)| {
        !taken && a.vendor == row.vendor && names_loosely_match(&a.name, &row.name)
    })
}

/// Same card named by two probes: equal once case, punctuation and brand words are ignored
/// ("NVIDIA GeForce RTX 4080 SUPER" = "RTX 4080 SUPER"). Every model word counts, so
/// "RTX 4080" is not "RTX 4080 SUPER" and "RTX 3060" is not "RTX 3060 Ti".
pub(super) fn names_loosely_match(a: &str, b: &str) -> bool {
    let a = model_tokens(a);
    !a.is_empty() && a == model_tokens(b)
}

fn model_tokens(name: &str) -> Vec<String> {
    const BRAND: &[&str] = &["nvidia", "geforce", "amd", "radeon", "intel", "r", "tm"];
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_ascii_lowercase)
        .filter(|t| !BRAND.contains(&t.as_str()))
        .collect()
}

/// Fill in each card's integrated / unsupported flags and pick the vendor setup uses (see
/// [`pick_vendor`]): the user is only asked when two vendors each have a usable discrete card.
fn summarize_adapters(mut adapters: Vec<GpuAdapter>) -> GpuInfo {
    for a in &mut adapters {
        a.integrated = is_integrated(a);
        a.unsupported_reason = unsupported_reason(a);
    }
    let Some(pick) = pick_vendor(&adapters) else {
        return GpuInfo {
            available: false,
            name: None,
            memory_total: None,
            driver_version: None,
            vendor: None,
            nvidia_variant: None,
            adapters,
            needs_vendor_choice: false,
            unsupported_reason: None,
            error: Some("No supported GPU detected".into()),
        };
    };

    let rep = primary_adapter(&adapters, pick.vendor).unwrap_or(&adapters[0]);

    GpuInfo {
        available: true,
        name: Some(rep.name.clone()),
        memory_total: rep.memory_total.clone(),
        driver_version: rep.driver_version.clone(),
        vendor: Some(pick.vendor),
        nvidia_variant: nvidia_variant_for(&adapters),
        adapters,
        needs_vendor_choice: pick.needs_choice,
        unsupported_reason: pick.unsupported,
        error: None,
    }
}

fn detect_nvidia_adapters() -> Vec<GpuAdapter> {
    let mut cmd = process_cmd::new("nvidia-smi");
    cmd.args([
        "--query-gpu=index,name,memory.total,driver_version,compute_cap,pci.bus_id",
        "--format=csv,noheader,nounits",
    ]);
    let Ok(out) = process_cmd::output_timed(cmd, PROBE_TIMEOUT) else {
        return vec![];
    };
    if !out.status.success() {
        return vec![];
    }
    parse_nvidia_smi_rows(&String::from_utf8_lossy(&out.stdout))
}

/// One adapter per `index, name, memory.total, driver_version, compute_cap, pci.bus_id` CSV
/// row.
///
/// Each card's [`GpuAdapter::cuda_index`] is its place in PCI bus order, the order CUDA
/// numbers cards under `CUDA_DEVICE_ORDER=PCI_BUS_ID`. `nvidia-smi`'s own index follows the
/// same order in practice, but NVIDIA doesn't promise it, so it is only the fallback for rows
/// without a bus ID.
fn parse_nvidia_smi_rows(text: &str) -> Vec<GpuAdapter> {
    let rows: Vec<(GpuAdapter, Option<String>)> = text
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() {
                return None;
            }
            let parts: Vec<_> = line.split(',').map(|s| s.trim().to_string()).collect();
            let name = parts.get(1)?.clone();
            if name.is_empty() {
                return None;
            }
            let adapter = GpuAdapter {
                vendor: GpuVendor::Nvidia,
                name,
                memory_total: parts.get(2).map(|m| format!("{m} MiB")),
                driver_version: parts.get(3).cloned().filter(|s| !s.is_empty()),
                compute_cap: parts.get(4).cloned().filter(|s| !s.is_empty()),
                cuda_version: None,
                integrated: false,
                cuda_index: parts.first().and_then(|i| i.parse().ok()),
                unsupported_reason: None,
            };
            Some((adapter, parts.get(5).and_then(|b| pci_bus_key(b))))
        })
        .collect();

    // Every row has its own bus ID: number the cards by it, as CUDA does.
    let bus_ids: Option<Vec<&String>> = rows.iter().map(|(_, bus)| bus.as_ref()).collect();
    let distinct = |ids: &Vec<&String>| {
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        sorted.len() == ids.len()
    };
    let bus_order: Option<Vec<u32>> = bus_ids.filter(distinct).map(|ids| {
        ids.iter()
            .map(|id| ids.iter().filter(|&&other| other < *id).count() as u32)
            .collect()
    });
    rows.into_iter()
        .enumerate()
        .map(|(i, (mut adapter, _))| {
            if let Some(order) = &bus_order {
                adapter.cuda_index = Some(order[i]);
            }
            adapter
        })
        .collect()
}

/// A sortable key for an `nvidia-smi` `pci.bus_id` (`00000000:01:00.0`, hex, fixed width),
/// or `None` when the field is missing or not in that shape.
fn pci_bus_key(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let well_formed = raw.len() == 16
        && raw.chars().enumerate().all(|(i, c)| match i {
            8 | 11 => c == ':',
            14 => c == '.',
            _ => c.is_ascii_hexdigit(),
        });
    well_formed.then(|| raw.to_ascii_uppercase())
}

fn probe_driver_cuda_version() -> Option<String> {
    let output = process_cmd::output_timed(process_cmd::new("nvidia-smi"), PROBE_TIMEOUT).ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    parse_cuda_version_from_smi(&text)
}

/// True when the NVIDIA user-mode CUDA driver is present (`nvcuda.dll` or working `nvidia-smi`).
///
/// DXGI can list an RTX adapter on Hyper-V GPU-P even when the guest has no CUDA driver —
/// PyTorch then fails with WinError 126 loading `torch_python.dll`.
pub fn cuda_user_mode_driver_present() -> bool {
    #[cfg(windows)]
    {
        let windir = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        if std::path::Path::new(&windir)
            .join("System32")
            .join("nvcuda.dll")
            .is_file()
        {
            return true;
        }
    }
    process_cmd::output_timed(process_cmd::new("nvidia-smi"), PROBE_TIMEOUT)
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Parse `CUDA Version: 12.6` from nvidia-smi banner.
pub fn parse_cuda_version_from_smi(text: &str) -> Option<String> {
    for line in text.lines() {
        if let Some(idx) = line.find("CUDA Version:") {
            let rest = line[idx + "CUDA Version:".len()..].trim();
            let ver = rest
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(|c: char| !c.is_ascii_digit() && c != '.');
            if !ver.is_empty() {
                return Some(ver.to_string());
            }
        }
    }
    None
}

#[cfg(windows)]
fn detect_wmi_adapters() -> Vec<GpuAdapter> {
    // AdapterCompatibility + display-class registry help Hyper-V GPU-P / DDA guests
    // where PNP VEN_* is Microsoft but the Name is still "NVIDIA GeForce…".
    let script = r#"
$ErrorActionPreference = 'SilentlyContinue'
$controllers = @(Get-CimInstance Win32_VideoController |
  Select-Object Name, AdapterRAM, DriverVersion, PNPDeviceID, AdapterCompatibility)
$regs = @()
$class = 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}'
Get-ChildItem $class | ForEach-Object {
  $desc = $_.GetValue('DriverDesc')
  if (-not $desc) { return }
  $mem = $_.GetValue('HardwareInformation.qwMemorySize')
  if ($null -eq $mem) { $mem = $_.GetValue('HardwareInformation.MemorySize') }
  $regs += [pscustomobject]@{ Name = [string]$desc; MemoryBytes = $mem }
}
[pscustomobject]@{ Controllers = $controllers; Registry = $regs } | ConvertTo-Json -Compress -Depth 5
"#;
    let mut cmd = process_cmd::new("powershell");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        script,
    ]);
    let Ok(out) = process_cmd::output_timed(cmd, PROBE_TIMEOUT) else {
        return vec![];
    };
    if !out.status.success() {
        return vec![];
    }
    let text = String::from_utf8_lossy(&out.stdout);
    parse_wmi_json(&text)
}

fn parse_wmi_json(text: &str) -> Vec<GpuAdapter> {
    let text = text.trim();
    if text.is_empty() {
        return vec![];
    }
    let value: serde_json::Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => return vec![],
    };

    let (items, registry_mem) = match &value {
        // New shape: { Controllers: [...], Registry: [{ Name, MemoryBytes }] }
        serde_json::Value::Object(map) if map.contains_key("Controllers") => {
            let items = map
                .get("Controllers")
                .map(collect_json_objects)
                .unwrap_or_default();
            let reg = map
                .get("Registry")
                .map(registry_memory_by_name)
                .unwrap_or_default();
            (items, reg)
        }
        // Legacy: bare array / single controller object.
        other => (collect_json_objects(other), BTreeMap::new()),
    };

    let mut adapters = Vec::new();
    for item in items {
        let name = item
            .get("Name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if lower.contains("basic render")
            || lower.contains("microsoft basic")
            || lower.contains("remote display")
            || lower.contains("hyper-v video")
        {
            continue;
        }
        let pnp = item
            .get("PNPDeviceID")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let compat = item
            .get("AdapterCompatibility")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let Some(vendor) = vendor_from_pnp(pnp)
            .or_else(|| vendor_from_text(compat))
            .or_else(|| vendor_from_text(&name))
        else {
            continue;
        };

        let memory_total = lookup_memory_bytes(&registry_mem, &lower)
            .or_else(|| wmi_adapter_ram_bytes(item.get("AdapterRAM")))
            .filter(|&b| b > 0)
            .map(|bytes| format!("{} MiB", bytes / (1024 * 1024)));

        let driver_version = item
            .get("DriverVersion")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        adapters.push(GpuAdapter {
            vendor,
            name,
            memory_total,
            driver_version,
            compute_cap: None,
            cuda_version: None,
            integrated: false,
            cuda_index: None,
            unsupported_reason: None,
        });
    }
    adapters
}

fn collect_json_objects(value: &serde_json::Value) -> Vec<&serde_json::Value> {
    match value {
        serde_json::Value::Array(arr) => arr.iter().filter(|v| v.is_object()).collect(),
        serde_json::Value::Object(_) => vec![value],
        _ => vec![],
    }
}

fn registry_memory_by_name(value: &serde_json::Value) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    for item in collect_json_objects(value) {
        let name = item
            .get("Name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if name.is_empty() {
            continue;
        }
        let Some(bytes) = json_u64(item.get("MemoryBytes")).filter(|&b| b > 0) else {
            continue;
        };
        out.insert(name.to_ascii_lowercase(), bytes);
    }
    out
}

fn lookup_memory_bytes(map: &BTreeMap<String, u64>, name_lower: &str) -> Option<u64> {
    if let Some(b) = map.get(name_lower) {
        return Some(*b);
    }
    map.iter()
        .find(|(k, _)| names_loosely_match(k, name_lower))
        .map(|(_, b)| *b)
}

/// DXGI adapter list — preferred source for dedicated VRAM on Windows.
#[cfg(windows)]
fn detect_dxgi_adapters() -> Vec<GpuAdapter> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
    };

    let factory: IDXGIFactory1 = match unsafe { CreateDXGIFactory1() } {
        Ok(f) => f,
        Err(_) => return vec![],
    };

    let mut adapters = Vec::new();
    let mut index = 0u32;
    loop {
        let adapter = match unsafe { factory.EnumAdapters1(index) } {
            Ok(a) => a,
            Err(_) => break,
        };
        index += 1;
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        // Flags is a plain u32 in windows 0.61 (DXGI_ADAPTER_FLAG_SOFTWARE == 2).
        if (desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32)) != 0 {
            continue;
        }
        let end = desc
            .Description
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(desc.Description.len());
        let name = String::from_utf16_lossy(&desc.Description[..end])
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if lower.contains("basic render")
            || lower.contains("microsoft basic")
            || lower.contains("remote display")
            || lower.contains("hyper-v video")
        {
            continue;
        }
        let Some(vendor) = vendor_from_dxgi_id(desc.VendorId).or_else(|| vendor_from_text(&name))
        else {
            continue;
        };
        let dedicated = desc.DedicatedVideoMemory as u64;
        let memory_total = if dedicated > 0 {
            Some(format!("{} MiB", dedicated / (1024 * 1024)))
        } else {
            None
        };
        adapters.push(GpuAdapter {
            vendor,
            name,
            memory_total,
            driver_version: None,
            compute_cap: None,
            cuda_version: None,
            integrated: false,
            cuda_index: None,
            unsupported_reason: None,
        });
    }
    adapters
}

fn vendor_from_dxgi_id(vendor_id: u32) -> Option<GpuVendor> {
    match vendor_id {
        0x10DE => Some(GpuVendor::Nvidia),
        0x1002 => Some(GpuVendor::Amd),
        0x8086 => Some(GpuVendor::Intel),
        _ => None,
    }
}

/// WMI AdapterRAM is a broken uint32 for many 4GB+ cards (overflow placeholders).
fn wmi_adapter_ram_bytes(value: Option<&serde_json::Value>) -> Option<u64> {
    let bytes = json_u64(value)?;
    // Values in the top quarter of the uint32 range are almost never real.
    const UNRELIABLE: u64 = 3_840 * 1024 * 1024; // 3.75 GiB
    if bytes == 0 || bytes >= UNRELIABLE {
        return None;
    }
    Some(bytes)
}

fn json_u64(value: Option<&serde_json::Value>) -> Option<u64> {
    let value = value?;
    value
        .as_u64()
        .or_else(|| value.as_i64().and_then(|n| u64::try_from(n).ok()))
        .or_else(|| {
            value
                .as_f64()
                .filter(|n| n.is_finite() && *n >= 0.0)
                .map(|n| n as u64)
        })
}

fn vendor_from_pnp(pnp: &str) -> Option<GpuVendor> {
    // PCI\VEN_10DE&DEV_...
    let upper = pnp.to_ascii_uppercase();
    let idx = upper.find("VEN_")?;
    let ven = upper.get(idx + 4..idx + 8)?;
    GpuVendor::from_pnp_ven(ven)
}

/// Name / AdapterCompatibility fallback for VMs where PNP VEN is Microsoft.
fn vendor_from_text(text: &str) -> Option<GpuVendor> {
    let lower = text.to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if lower.contains("nvidia")
        || lower.contains("geforce")
        || lower.contains("quadro")
        || lower.contains("tesla")
        || lower.contains("rtx ")
        || lower.starts_with("rtx")
    {
        return Some(GpuVendor::Nvidia);
    }
    if lower.contains("amd")
        || lower.contains("radeon")
        || lower.contains("rx ")
        || lower.starts_with("rx")
    {
        return Some(GpuVendor::Amd);
    }
    if lower.contains("intel") {
        return Some(GpuVendor::Intel);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::NvidiaVariant;

    #[test]
    fn parse_cuda_banner() {
        let sample = "\
+-----------------------------------------------------------------------------------------+
| NVIDIA-SMI 560.94                 Driver Version: 560.94         CUDA Version: 12.6     |
+-----------------------------------------------------------------------------------------+
";
        assert_eq!(parse_cuda_version_from_smi(sample).as_deref(), Some("12.6"));
    }

    #[test]
    fn vendor_from_gpu_name_without_pnp() {
        assert_eq!(
            vendor_from_text("NVIDIA GeForce RTX 4080 SUPER"),
            Some(GpuVendor::Nvidia)
        );
        assert_eq!(
            vendor_from_text("AMD Radeon RX 7900 XTX"),
            Some(GpuVendor::Amd)
        );
        assert_eq!(vendor_from_text("Intel Arc A770"), Some(GpuVendor::Intel));
        assert_eq!(vendor_from_text("Generic PnP Monitor"), None);
    }

    #[test]
    fn parse_wmi_accepts_vm_style_nvidia_without_ven() {
        let json = r#"{
          "Controllers":[{
            "Name":"NVIDIA GeForce RTX 4080 SUPER",
            "AdapterRAM":4293918720,
            "DriverVersion":"10.0.26100.1150",
            "PNPDeviceID":"PCI\\VEN_1414&DEV_008E",
            "AdapterCompatibility":"NVIDIA"
          }],
          "Registry":[{
            "Name":"NVIDIA GeForce RTX 4080 SUPER",
            "MemoryBytes":17179869184
          }]
        }"#;
        let adapters = parse_wmi_json(json);
        assert_eq!(adapters.len(), 1);
        assert_eq!(adapters[0].vendor, GpuVendor::Nvidia);
        assert_eq!(adapters[0].memory_total.as_deref(), Some("16384 MiB"));
    }

    #[test]
    fn parse_wmi_skips_hyperv_and_basic_adapters() {
        let json = r#"[{
          "Name":"Microsoft Hyper-V Video",
          "PNPDeviceID":"PCI\\VEN_1414&DEV_5353"
        },{
          "Name":"Microsoft Basic Display Adapter",
          "PNPDeviceID":"ROOT\\BASICDISPLAY"
        }]"#;
        assert!(parse_wmi_json(json).is_empty());
    }

    #[test]
    fn loose_gpu_name_match() {
        assert!(names_loosely_match(
            "NVIDIA GeForce RTX 4080 SUPER",
            "nvidia geforce rtx 4080 super"
        ));
        assert!(names_loosely_match(
            "NVIDIA GeForce RTX 4080 SUPER",
            "RTX 4080 SUPER"
        ));
        assert!(!names_loosely_match(
            "NVIDIA GeForce RTX 4080 SUPER",
            "NVIDIA GeForce RTX 4090"
        ));
        assert!(!names_loosely_match(
            "NVIDIA GeForce RTX 4080",
            "NVIDIA GeForce RTX 4080 SUPER"
        ));
        assert!(!names_loosely_match(
            "NVIDIA GeForce RTX 3060",
            "NVIDIA GeForce RTX 3060 Ti"
        ));
        assert!(names_loosely_match(
            "Intel(R) UHD Graphics 770",
            "Intel UHD Graphics 770"
        ));
        assert!(!names_loosely_match("NVIDIA GeForce", "NVIDIA"));
    }

    fn adapter(vendor: GpuVendor, name: &str, memory_total: Option<&str>) -> GpuAdapter {
        GpuAdapter {
            vendor,
            name: name.into(),
            memory_total: memory_total.map(str::to_string),
            driver_version: None,
            compute_cap: None,
            cuda_version: None,
            integrated: false,
            cuda_index: None,
            unsupported_reason: None,
        }
    }

    fn smi(name: &str, memory: &str, compute_cap: &str) -> GpuAdapter {
        GpuAdapter {
            driver_version: Some("560.94".into()),
            compute_cap: Some(compute_cap.into()),
            ..adapter(GpuVendor::Nvidia, name, Some(memory))
        }
    }

    #[test]
    fn two_identical_cards_stay_two_entries() {
        let name = "NVIDIA GeForce RTX 3090";
        let adapters = merge_adapters(
            vec![
                adapter(GpuVendor::Nvidia, name, None),
                adapter(GpuVendor::Nvidia, name, None),
            ],
            vec![
                adapter(GpuVendor::Nvidia, name, Some("24576 MiB")),
                adapter(GpuVendor::Nvidia, name, Some("24576 MiB")),
            ],
            vec![smi(name, "24576 MiB", "8.6"), smi(name, "24576 MiB", "8.6")],
            Some("13.0".into()),
        );
        assert_eq!(adapters.len(), 2);
        for a in &adapters {
            assert_eq!(a.memory_total.as_deref(), Some("24576 MiB"));
            assert_eq!(a.compute_cap.as_deref(), Some("8.6"));
            assert_eq!(a.cuda_version.as_deref(), Some("13.0"));
            assert_eq!(a.driver_version.as_deref(), Some("560.94"));
        }
    }

    #[test]
    fn super_and_non_super_cards_are_not_merged() {
        let adapters = merge_adapters(
            vec![
                adapter(GpuVendor::Nvidia, "NVIDIA GeForce RTX 4080", None),
                adapter(GpuVendor::Nvidia, "NVIDIA GeForce RTX 4080 SUPER", None),
            ],
            vec![adapter(
                GpuVendor::Nvidia,
                "NVIDIA GeForce RTX 4080 SUPER",
                Some("16376 MiB"),
            )],
            vec![smi("NVIDIA GeForce RTX 4080 SUPER", "16376 MiB", "8.9")],
            None,
        );
        assert_eq!(adapters.len(), 2);
        assert_eq!(adapters[0].name, "NVIDIA GeForce RTX 4080");
        assert_eq!(adapters[0].memory_total, None);
        assert_eq!(adapters[0].compute_cap, None);
        assert_eq!(adapters[1].memory_total.as_deref(), Some("16376 MiB"));
        assert_eq!(adapters[1].compute_cap.as_deref(), Some("8.9"));
    }

    #[test]
    fn each_nvidia_card_keeps_its_smi_index_through_the_merge() {
        // nvidia-smi lists by PCI bus; WMI may list the same cards in another order.
        let rows = parse_nvidia_smi_rows(
            "0, NVIDIA GeForce RTX 4090, 24564, 560.94, 8.9\n\
             \n\
             1, NVIDIA GeForce RTX 3060, 12288, 560.94, 8.6\n",
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "NVIDIA GeForce RTX 4090");
        assert_eq!(rows[0].cuda_index, Some(0));
        assert_eq!(rows[0].memory_total.as_deref(), Some("24564 MiB"));
        assert_eq!(rows[0].compute_cap.as_deref(), Some("8.9"));
        assert_eq!(rows[1].cuda_index, Some(1));

        let adapters = merge_adapters(
            vec![
                adapter(GpuVendor::Intel, "Intel(R) UHD Graphics 770", None),
                adapter(GpuVendor::Nvidia, "NVIDIA GeForce RTX 3060", None),
                adapter(GpuVendor::Nvidia, "NVIDIA GeForce RTX 4090", None),
            ],
            vec![],
            rows,
            None,
        );
        let index_of = |name: &str| adapters.iter().find(|a| a.name == name).unwrap().cuda_index;
        assert_eq!(index_of("NVIDIA GeForce RTX 3060"), Some(1));
        assert_eq!(index_of("NVIDIA GeForce RTX 4090"), Some(0));
        assert_eq!(index_of("Intel(R) UHD Graphics 770"), None);
        assert_eq!(
            cuda_cards(&adapters),
            CudaCards {
                indexes: vec![1, 0],
                primary: Some(0),
            }
        );
    }

    #[test]
    fn cards_are_numbered_by_pci_bus_as_cuda_numbers_them() {
        // nvidia-smi's own index disagrees with the bus order here: the bus wins, since
        // `CUDA_DEVICE_ORDER=PCI_BUS_ID` is what `--cuda-device` is read under.
        let rows = parse_nvidia_smi_rows(
            "0, NVIDIA GeForce RTX 3060, 12288, 560.94, 8.6, 00000000:41:00.0\n\
             1, NVIDIA GeForce RTX 4090, 24564, 560.94, 8.9, 00000000:0a:00.0\n\
             2, NVIDIA GeForce RTX 3090, 24576, 560.94, 8.6, 00000001:01:00.0\n",
        );
        let indexes: Vec<_> = rows.iter().map(|r| r.cuda_index).collect();
        assert_eq!(indexes, [Some(1), Some(0), Some(2)]);

        // A row without a usable bus ID (older driver, odd output): nvidia-smi's index stays.
        let rows = parse_nvidia_smi_rows(
            "0, NVIDIA GeForce RTX 3060, 12288, 560.94, 8.6, 00000000:41:00.0\n\
             1, NVIDIA GeForce RTX 4090, 24564, 560.94, 8.9, [N/A]\n",
        );
        let indexes: Vec<_> = rows.iter().map(|r| r.cuda_index).collect();
        assert_eq!(indexes, [Some(0), Some(1)]);
        let rows = parse_nvidia_smi_rows(
            "0, NVIDIA GeForce RTX 3060, 12288, 560.94, 8.6, 00000000:41:00.0\n\
             1, NVIDIA GeForce RTX 4090, 24564, 560.94, 8.9, 00000000:41:00.0\n",
        );
        let indexes: Vec<_> = rows.iter().map(|r| r.cuda_index).collect();
        assert_eq!(indexes, [Some(0), Some(1)], "a repeated bus ID can't rank");
        assert_eq!(
            pci_bus_key(" 00000000:0a:00.0 "),
            Some("00000000:0A:00.0".into())
        );
        assert_eq!(pci_bus_key("0000:0a:00.0"), None);
    }

    #[test]
    fn the_primary_cuda_card_is_the_nvidia_card_with_most_vram() {
        let with_index = |a: GpuAdapter, i: u32| GpuAdapter {
            cuda_index: Some(i),
            ..a
        };
        // A bigger AMD card doesn't count: `--cuda-device` only names NVIDIA cards.
        let cards = cuda_cards(&[
            adapter(GpuVendor::Amd, "Radeon RX 7900 XTX", Some("24560 MiB")),
            with_index(smi("RTX 3060", "12288 MiB", "8.6"), 0),
            with_index(smi("RTX 4070", "12282 MiB", "8.9"), 1),
            with_index(smi("RTX 4080", "16376 MiB", "8.9"), 2),
        ]);
        assert_eq!(cards.indexes, [0, 1, 2]);
        assert_eq!(cards.primary, Some(2));

        // The primary card has no index (nvidia-smi didn't list it): nothing to name.
        let cards = cuda_cards(&[
            adapter(GpuVendor::Nvidia, "RTX 4090", Some("24564 MiB")),
            with_index(smi("RTX 3060", "12288 MiB", "8.6"), 0),
        ]);
        assert_eq!(cards.indexes, [0]);
        assert_eq!(cards.primary, None);
        assert_eq!(cuda_cards(&[]), CudaCards::default());

        // The biggest card is too old for ComfyUI (Kepler): don't force ComfyUI onto it.
        let cards = cuda_cards(&[
            with_index(smi("Tesla K80", "24576 MiB", "3.7"), 0),
            with_index(smi("RTX 3060", "12288 MiB", "8.6"), 1),
        ]);
        assert_eq!(cards.indexes, [0, 1]);
        assert_eq!(cards.primary, None);
    }

    #[test]
    fn probe_rows_that_match_nothing_are_added() {
        // WMI failed: DXGI and nvidia-smi still produce the card, once.
        let adapters = merge_adapters(
            vec![],
            vec![adapter(
                GpuVendor::Nvidia,
                "NVIDIA GeForce RTX 4090",
                Some("24564 MiB"),
            )],
            vec![smi("NVIDIA GeForce RTX 4090", "24564 MiB", "8.9")],
            None,
        );
        assert_eq!(adapters.len(), 1);
        assert_eq!(adapters[0].compute_cap.as_deref(), Some("8.9"));
    }

    #[test]
    fn build_comes_from_the_primary_card_not_the_first_name() {
        // "GTX 1080" sorts before "RTX 4090"; the 4090 (most VRAM) is the card that runs.
        let info = summarize_adapters(vec![
            GpuAdapter {
                cuda_version: Some("13.0".into()),
                ..smi("NVIDIA GeForce GTX 1080", "8192 MiB", "6.1")
            },
            GpuAdapter {
                cuda_version: Some("13.0".into()),
                ..smi("NVIDIA GeForce RTX 4090", "24564 MiB", "8.9")
            },
            adapter(
                GpuVendor::Intel,
                "Intel(R) UHD Graphics 770",
                Some("128 MiB"),
            ),
        ]);
        assert_eq!(info.name.as_deref(), Some("NVIDIA GeForce RTX 4090"));
        assert_eq!(info.nvidia_variant, Some(NvidiaVariant::Modern));

        let old_only = summarize_adapters(vec![GpuAdapter {
            cuda_version: Some("13.0".into()),
            ..smi("NVIDIA GeForce GTX 1080", "8192 MiB", "6.1")
        }]);
        assert_eq!(old_only.nvidia_variant, Some(NvidiaVariant::Cu126));
    }

    #[test]
    fn an_igpu_next_to_a_discrete_card_is_flagged_and_never_asks() {
        let info = summarize_adapters(vec![
            adapter(
                GpuVendor::Intel,
                "Intel(R) UHD Graphics 770",
                Some("128 MiB"),
            ),
            smi("NVIDIA GeForce RTX 4060 Laptop GPU", "8188 MiB", "8.9"),
        ]);
        assert_eq!(info.vendor, Some(GpuVendor::Nvidia));
        assert!(!info.needs_vendor_choice);
        assert_eq!(info.unsupported_reason, None);
        assert!(info.adapters[0].integrated);
        assert!(info.adapters[0].unsupported_reason.is_some());
        assert!(!info.adapters[1].integrated);
        assert_eq!(info.adapters[1].unsupported_reason, None);
    }

    #[test]
    fn an_intel_uhd_only_pc_is_flagged_before_download() {
        let info = summarize_adapters(vec![adapter(
            GpuVendor::Intel,
            "Intel(R) UHD Graphics 620",
            Some("128 MiB"),
        )]);
        assert!(info.available);
        assert_eq!(info.vendor, Some(GpuVendor::Intel));
        assert!(info.unsupported_reason.is_some());
    }
}
