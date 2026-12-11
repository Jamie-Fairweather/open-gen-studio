//! GPU memory as a number: the detected adapters' reported memory in bytes.

use super::types::GpuInfo;

/// Best-effort VRAM in bytes: the largest of the detected adapters, else the primary
/// GPU's reported total. `None` when no memory could be read.
pub fn vram_bytes(gpu: &GpuInfo) -> Option<u64> {
    gpu.adapters
        .iter()
        .filter_map(|a| parse_memory_to_bytes(a.memory_total.as_deref()))
        .max()
        .or_else(|| parse_memory_to_bytes(gpu.memory_total.as_deref()))
}

/// [`vram_bytes`] in GB (GiB, as the app's VRAM figures count them), for comparing with a
/// Blueprint's `minimumVramGb`. `None` when no memory could be read.
pub fn vram_gb(gpu: &GpuInfo) -> Option<f64> {
    vram_bytes(gpu).map(|bytes| bytes as f64 / (1024.0 * 1024.0 * 1024.0))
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
}
