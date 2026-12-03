//! NVIDIA portable variant selection and GPU choice resolution.

use super::types::{
    GpuAdapter, GpuInfo, GpuVendor, NvidiaVariant, NVIDIA_MODERN_MIN_COMPUTE_CAP,
    NVIDIA_MODERN_MIN_DRIVER_CUDA,
};

/// Pick NVIDIA portable from compute capability and/or driver CUDA version.
pub fn select_nvidia_variant(
    compute_cap: Option<&str>,
    driver_cuda: Option<&str>,
) -> NvidiaVariant {
    if let Some(cap) = compute_cap.and_then(parse_f32) {
        if cap < NVIDIA_MODERN_MIN_COMPUTE_CAP {
            return NvidiaVariant::Cu126;
        }
    }
    if let Some(cuda) = driver_cuda.and_then(parse_f32) {
        if cuda < NVIDIA_MODERN_MIN_DRIVER_CUDA {
            return NvidiaVariant::Cu126;
        }
    }
    NvidiaVariant::Modern
}

pub(crate) fn parse_f32(s: &str) -> Option<f32> {
    s.trim().parse::<f32>().ok()
}

/// VRAM in MiB from a `"{n} MiB"` adapter field (what every probe writes); 0 when unknown.
fn memory_mib(adapter: &GpuAdapter) -> u64 {
    adapter
        .memory_total
        .as_deref()
        .and_then(|m| m.split_whitespace().next())
        .and_then(|n| n.parse::<f64>().ok())
        .filter(|n| n.is_finite() && *n > 0.0)
        .map(|n| n as u64)
        .unwrap_or(0)
}

/// The card of `vendor` the runtime will run on: the one with the most VRAM (the discrete card
/// on a laptop, the fastest one CUDA lists first), ties going to the earlier adapter.
pub fn primary_adapter(adapters: &[GpuAdapter], vendor: GpuVendor) -> Option<&GpuAdapter> {
    adapters
        .iter()
        .filter(|a| a.vendor == vendor)
        .fold(None, |best: Option<&GpuAdapter>, a| match best {
            Some(b) if memory_mib(b) >= memory_mib(a) => Some(b),
            _ => Some(a),
        })
}

/// NVIDIA build for the primary NVIDIA card, or `None` when no NVIDIA card was detected.
pub fn nvidia_variant_for(adapters: &[GpuAdapter]) -> Option<NvidiaVariant> {
    primary_adapter(adapters, GpuVendor::Nvidia)
        .map(|a| select_nvidia_variant(a.compute_cap.as_deref(), a.cuda_version.as_deref()))
}

/// Resolve vendor + NVIDIA variant from detection + settings map.
pub fn resolve_choice(
    info: &GpuInfo,
    gpu_vendor_setting: Option<&str>,
    nvidia_override: Option<&str>,
) -> Result<(GpuVendor, Option<NvidiaVariant>), String> {
    if !info.available || info.adapters.is_empty() {
        return Err(info
            .error
            .clone()
            .unwrap_or_else(|| "No supported GPU detected".into()));
    }

    let present: Vec<GpuVendor> = {
        let mut v = Vec::new();
        for a in &info.adapters {
            if !v.contains(&a.vendor) {
                v.push(a.vendor);
            }
        }
        v
    };

    let vendor = if let Some(raw) = gpu_vendor_setting {
        let parsed =
            GpuVendor::parse(raw).ok_or_else(|| format!("Invalid gpu_vendor setting: {raw}"))?;
        if !present.contains(&parsed) {
            return Err(format!(
                "Saved GPU vendor ({}) is not present. Pick a GPU in Settings.",
                parsed.as_str()
            ));
        }
        parsed
    } else if present.len() == 1 {
        present[0]
    } else {
        return Err(
            "Multiple GPU vendors detected - choose which GPU to use before installing the runtime"
                .into(),
        );
    };

    let nvidia = if vendor == GpuVendor::Nvidia {
        let override_v = nvidia_override.and_then(NvidiaVariant::parse);
        Some(
            override_v
                .or_else(|| nvidia_variant_for(&info.adapters))
                .unwrap_or(NvidiaVariant::Modern),
        )
    } else {
        None
    };

    Ok((vendor, nvidia))
}

/// The GPU build an install uses, and the detected NVIDIA build to save when it was unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuChoice {
    /// Vendor whose portable gets installed.
    pub vendor: GpuVendor,
    /// NVIDIA build (`None` for AMD / Intel).
    pub nvidia: Option<NvidiaVariant>,
    /// Freshly detected NVIDIA build the caller saves next to the vendor, so later installs
    /// don't probe again. `None` when nothing new was learned.
    pub save_variant: Option<NvidiaVariant>,
}

/// Pick the install's GPU build from saved settings, probing only when they don't say.
///
/// Order for NVIDIA: the user's override, then the saved detected build, then a fresh probe
/// (which the caller saves). Without a saved vendor, detection decides everything.
///
/// # Errors
/// Invalid saved vendor, or (without one) no GPU / several vendors to choose between.
pub fn choose_gpu(
    vendor_setting: Option<&str>,
    saved_variant: Option<&str>,
    nvidia_override: Option<&str>,
    detect: impl FnOnce() -> GpuInfo,
) -> Result<GpuChoice, String> {
    let saved_vendor = vendor_setting.map(str::trim).filter(|s| !s.is_empty());
    let Some(raw) = saved_vendor else {
        let (vendor, nvidia) = resolve_choice(&detect(), None, nvidia_override)?;
        return Ok(GpuChoice {
            vendor,
            nvidia,
            save_variant: None,
        });
    };
    let vendor =
        GpuVendor::parse(raw).ok_or_else(|| format!("Invalid gpu_vendor setting: {raw}"))?;
    if vendor != GpuVendor::Nvidia {
        return Ok(GpuChoice {
            vendor,
            nvidia: None,
            save_variant: None,
        });
    }
    if let Some(v) = nvidia_override
        .and_then(NvidiaVariant::parse)
        .or_else(|| saved_variant.and_then(NvidiaVariant::parse))
    {
        return Ok(GpuChoice {
            vendor,
            nvidia: Some(v),
            save_variant: None,
        });
    }
    // Unknown: probe. No NVIDIA card in the probe (driver missing, VM) → modern, unsaved, so
    // the next install probes again.
    let detected = nvidia_variant_for(&detect().adapters);
    Ok(GpuChoice {
        vendor,
        nvidia: Some(detected.unwrap_or(NvidiaVariant::Modern)),
        save_variant: detected,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::{GpuAdapter, GpuVendor, NvidiaVariant, PortableKind};

    #[test]
    fn nvidia_variant_by_compute_cap() {
        assert_eq!(
            select_nvidia_variant(Some("6.1"), Some("12.6")),
            NvidiaVariant::Cu126
        );
        assert_eq!(
            select_nvidia_variant(Some("7.5"), Some("12.8")),
            NvidiaVariant::Cu126
        );
        assert_eq!(
            select_nvidia_variant(Some("7.5"), Some("13.0")),
            NvidiaVariant::Modern
        );
        assert_eq!(
            select_nvidia_variant(Some("8.9"), Some("12.7")),
            NvidiaVariant::Cu126
        );
        assert_eq!(
            select_nvidia_variant(Some("8.9"), Some("13.0")),
            NvidiaVariant::Modern
        );
        assert_eq!(select_nvidia_variant(None, None), NvidiaVariant::Modern);
    }

    #[test]
    fn nvidia_variant_by_driver_version_alone() {
        // nvidia-smi query failed but the banner gave the driver's CUDA version.
        assert_eq!(
            select_nvidia_variant(None, Some("12.6")),
            NvidiaVariant::Cu126
        );
        assert_eq!(
            select_nvidia_variant(None, Some("12.9")),
            NvidiaVariant::Cu126
        );
        assert_eq!(
            select_nvidia_variant(None, Some("13.0")),
            NvidiaVariant::Modern
        );
        assert_eq!(
            select_nvidia_variant(None, Some("13.1")),
            NvidiaVariant::Modern
        );
        // Compute capability alone: GTX 10-series (6.1) and Volta (7.0) need cu126.
        assert_eq!(
            select_nvidia_variant(Some("6.1"), None),
            NvidiaVariant::Cu126
        );
        assert_eq!(
            select_nvidia_variant(Some("7.0"), None),
            NvidiaVariant::Cu126
        );
        assert_eq!(
            select_nvidia_variant(Some("12.0"), None),
            NvidiaVariant::Modern
        );
        // Unparseable values don't count either way.
        assert_eq!(
            select_nvidia_variant(Some("[N/A]"), Some("??")),
            NvidiaVariant::Modern
        );
    }

    fn nvidia(name: &str, memory: Option<&str>, cap: &str, cuda: &str) -> GpuAdapter {
        GpuAdapter {
            vendor: GpuVendor::Nvidia,
            name: name.into(),
            memory_total: memory.map(str::to_string),
            driver_version: None,
            compute_cap: Some(cap.into()),
            cuda_version: Some(cuda.into()),
        }
    }

    fn info_with(adapters: Vec<GpuAdapter>) -> GpuInfo {
        GpuInfo {
            available: !adapters.is_empty(),
            name: None,
            memory_total: None,
            driver_version: None,
            vendor: adapters.first().map(|a| a.vendor),
            nvidia_variant: nvidia_variant_for(&adapters),
            adapters,
            needs_vendor_choice: false,
            error: None,
        }
    }

    #[test]
    fn primary_adapter_is_the_one_with_most_vram() {
        let adapters = vec![
            nvidia("GTX 1080", Some("8192 MiB"), "6.1", "13.0"),
            nvidia("RTX 4090", Some("24564 MiB"), "8.9", "13.0"),
            nvidia("RTX 4090", Some("24564 MiB"), "8.9", "13.0"),
        ];
        let primary = primary_adapter(&adapters, GpuVendor::Nvidia).unwrap();
        assert!(std::ptr::eq(primary, &adapters[1]), "ties go to the first");
        assert_eq!(nvidia_variant_for(&adapters), Some(NvidiaVariant::Modern));
        assert!(primary_adapter(&adapters, GpuVendor::Amd).is_none());
        assert_eq!(nvidia_variant_for(&[]), None);

        // Unknown VRAM keeps the first card.
        let unknown = vec![
            nvidia("GTX 1080", None, "6.1", "13.0"),
            nvidia("RTX 4090", None, "8.9", "13.0"),
        ];
        assert_eq!(nvidia_variant_for(&unknown), Some(NvidiaVariant::Cu126));
    }

    fn never_detect() -> GpuInfo {
        panic!("a saved choice must not probe the GPU")
    }

    #[test]
    fn saved_nvidia_without_variant_probes_and_saves_it() {
        let gtx = || info_with(vec![nvidia("GTX 1080", Some("8192 MiB"), "6.1", "13.0")]);
        let choice = choose_gpu(Some("nvidia"), None, None, gtx).unwrap();
        assert_eq!(
            choice,
            GpuChoice {
                vendor: GpuVendor::Nvidia,
                nvidia: Some(NvidiaVariant::Cu126),
                save_variant: Some(NvidiaVariant::Cu126),
            }
        );

        let old_driver = || info_with(vec![nvidia("RTX 4090", Some("24564 MiB"), "8.9", "12.8")]);
        let choice = choose_gpu(Some("nvidia"), Some(""), None, old_driver).unwrap();
        assert_eq!(choice.nvidia, Some(NvidiaVariant::Cu126));
        assert_eq!(choice.save_variant, Some(NvidiaVariant::Cu126));
    }

    #[test]
    fn saved_variant_is_used_without_probing() {
        let choice = choose_gpu(Some("nvidia"), Some("cu126"), None, never_detect).unwrap();
        assert_eq!(choice.nvidia, Some(NvidiaVariant::Cu126));
        assert_eq!(choice.save_variant, None);
    }

    #[test]
    fn override_beats_saved_variant() {
        let choice =
            choose_gpu(Some("nvidia"), Some("cu126"), Some("modern"), never_detect).unwrap();
        assert_eq!(choice.nvidia, Some(NvidiaVariant::Modern));
        assert_eq!(choice.save_variant, None);
    }

    #[test]
    fn saved_non_nvidia_vendor_never_probes() {
        let choice = choose_gpu(Some(" amd "), Some("cu126"), None, never_detect).unwrap();
        assert_eq!(choice.vendor, GpuVendor::Amd);
        assert_eq!(choice.nvidia, None);
        assert!(choose_gpu(Some("voodoo"), None, None, never_detect).is_err());
    }

    #[test]
    fn probe_without_nvidia_card_falls_back_to_modern_unsaved() {
        let choice = choose_gpu(Some("nvidia"), None, None, || info_with(vec![])).unwrap();
        assert_eq!(choice.nvidia, Some(NvidiaVariant::Modern));
        assert_eq!(choice.save_variant, None);
    }

    #[test]
    fn no_saved_vendor_uses_detection() {
        let gtx = || info_with(vec![nvidia("GTX 1060", Some("6144 MiB"), "6.1", "12.4")]);
        let choice = choose_gpu(None, None, None, gtx).unwrap();
        assert_eq!(choice.vendor, GpuVendor::Nvidia);
        assert_eq!(choice.nvidia, Some(NvidiaVariant::Cu126));
        assert_eq!(choice.save_variant, None);
        assert!(choose_gpu(Some("  "), None, None, || info_with(vec![])).is_err());
    }

    #[test]
    fn resolve_single_vendor_auto() {
        let info = GpuInfo {
            available: true,
            name: Some("RTX 4090".into()),
            memory_total: Some("24576 MiB".into()),
            driver_version: Some("560.94".into()),
            vendor: Some(GpuVendor::Nvidia),
            nvidia_variant: Some(NvidiaVariant::Modern),
            adapters: vec![GpuAdapter {
                vendor: GpuVendor::Nvidia,
                name: "RTX 4090".into(),
                memory_total: Some("24576 MiB".into()),
                driver_version: Some("560.94".into()),
                compute_cap: Some("8.9".into()),
                cuda_version: Some("13.0".into()),
            }],
            needs_vendor_choice: false,
            error: None,
        };
        let (v, n) = resolve_choice(&info, None, None).unwrap();
        assert_eq!(v, GpuVendor::Nvidia);
        assert_eq!(n, Some(NvidiaVariant::Modern));
    }

    #[test]
    fn resolve_mixed_requires_setting() {
        let info = GpuInfo {
            available: true,
            name: Some("RTX 4070".into()),
            memory_total: None,
            driver_version: None,
            vendor: Some(GpuVendor::Nvidia),
            nvidia_variant: Some(NvidiaVariant::Modern),
            adapters: vec![
                GpuAdapter {
                    vendor: GpuVendor::Nvidia,
                    name: "RTX 4070".into(),
                    memory_total: None,
                    driver_version: None,
                    compute_cap: Some("8.9".into()),
                    cuda_version: Some("13.0".into()),
                },
                GpuAdapter {
                    vendor: GpuVendor::Intel,
                    name: "Intel UHD".into(),
                    memory_total: None,
                    driver_version: None,
                    compute_cap: None,
                    cuda_version: None,
                },
            ],
            needs_vendor_choice: true,
            error: None,
        };
        assert!(resolve_choice(&info, None, None).is_err());
        let (v, _) = resolve_choice(&info, Some("intel"), None).unwrap();
        assert_eq!(v, GpuVendor::Intel);
    }

    #[test]
    fn nvidia_override() {
        let info = GpuInfo {
            available: true,
            name: Some("RTX 4090".into()),
            memory_total: None,
            driver_version: None,
            vendor: Some(GpuVendor::Nvidia),
            nvidia_variant: Some(NvidiaVariant::Modern),
            adapters: vec![GpuAdapter {
                vendor: GpuVendor::Nvidia,
                name: "RTX 4090".into(),
                memory_total: None,
                driver_version: None,
                compute_cap: Some("8.9".into()),
                cuda_version: Some("13.0".into()),
            }],
            needs_vendor_choice: false,
            error: None,
        };
        let (_, n) = resolve_choice(&info, Some("nvidia"), Some("cu126")).unwrap();
        assert_eq!(n, Some(NvidiaVariant::Cu126));
    }

    #[test]
    fn portable_kind_ids() {
        assert_eq!(
            PortableKind::from_choice(GpuVendor::Nvidia, Some(NvidiaVariant::Cu126)).as_str(),
            "nvidia_cu126"
        );
        assert_eq!(
            PortableKind::from_choice(GpuVendor::Amd, None).as_str(),
            "amd"
        );
    }
}
