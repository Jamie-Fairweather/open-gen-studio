//! NVIDIA portable variant selection and GPU choice resolution.

use super::detect::names_loosely_match;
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

/// Lowest compute capability whose cards run int8 weights fast (RTX 20-series, Turing).
const NVIDIA_INT8_MIN_COMPUTE_CAP: f32 = 7.5;

/// True when this machine runs ComfyUI on an NVIDIA card that runs int8 weights (such as
/// SeedVR2's): setup picks NVIDIA, and its main card is an RTX 20-series or newer. False on
/// AMD, Intel, CPU, an older card, or one whose compute capability is unknown.
pub fn runs_int8_weights(gpu: &GpuInfo) -> bool {
    runtime_nvidia_compute_cap(gpu).is_some_and(|cap| cap >= NVIDIA_INT8_MIN_COMPUTE_CAP)
}

/// Lowest compute capability with hardware fp4 (Blackwell: RTX 50-series).
const NVIDIA_FP4_MIN_COMPUTE_CAP: f32 = 10.0;

/// True when this machine runs ComfyUI on an NVIDIA card with hardware fp4, the only cards
/// where nvfp4 weights are worth having: setup picks NVIDIA, and its main card is a
/// Blackwell card (RTX 50-series). False everywhere [`runs_int8_weights`] is, and on RTX 20
/// to 40-series cards.
pub fn runs_fp4_weights(gpu: &GpuInfo) -> bool {
    runtime_nvidia_compute_cap(gpu).is_some_and(|cap| cap >= NVIDIA_FP4_MIN_COMPUTE_CAP)
}

/// The compute capability of the NVIDIA card ComfyUI runs on, or `None` when setup picks
/// another vendor (or none) or the capability is unknown.
fn runtime_nvidia_compute_cap(gpu: &GpuInfo) -> Option<f32> {
    if gpu.vendor != Some(GpuVendor::Nvidia) {
        return None;
    }
    primary_adapter(&gpu.adapters, GpuVendor::Nvidia)
        .and_then(|a| a.compute_cap.as_deref())
        .and_then(parse_f32)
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
    } else if info.needs_vendor_choice {
        return Err(
            "Multiple GPU vendors detected - choose which GPU to use before installing the runtime"
                .into(),
        );
    } else {
        // Detection already picked the discrete card over an iGPU (see `pick_vendor`).
        info.vendor.unwrap_or(present[0])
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

/// An NVIDIA build detected on a card, saved next to the vendor so later installs reuse it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedBuild {
    /// The build that card needs.
    pub variant: NvidiaVariant,
    /// Name of the card it was detected on; a different card means probing again.
    pub card: String,
}

/// The GPU build an install uses, and the detected NVIDIA build to save when it is new.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuChoice {
    /// Vendor whose portable gets installed.
    pub vendor: GpuVendor,
    /// NVIDIA build (`None` for AMD / Intel).
    pub nvidia: Option<NvidiaVariant>,
    /// Detected NVIDIA build (and its card) the caller saves next to the vendor. `None` when
    /// nothing new was learned.
    pub save: Option<DetectedBuild>,
}

/// Pick the install's GPU build from saved settings, probing only when they don't say.
///
/// Order for NVIDIA: the user's override (no probe), then the saved detected build while the
/// primary NVIDIA card is still the one it was detected on, then a fresh pick from detection
/// (which the caller saves). Detection runs once per launch, so checking the card is cheap.
/// Without a saved vendor, detection decides everything.
///
/// # Errors
/// Invalid saved vendor, or (without one) no GPU / several vendors to choose between.
pub fn choose_gpu(
    vendor_setting: Option<&str>,
    saved_variant: Option<&str>,
    saved_card: Option<&str>,
    nvidia_override: Option<&str>,
    detect: impl FnOnce() -> GpuInfo,
) -> Result<GpuChoice, String> {
    let saved_vendor = vendor_setting.map(str::trim).filter(|s| !s.is_empty());
    let Some(raw) = saved_vendor else {
        let (vendor, nvidia) = resolve_choice(&detect(), None, nvidia_override)?;
        return Ok(GpuChoice {
            vendor,
            nvidia,
            save: None,
        });
    };
    let vendor =
        GpuVendor::parse(raw).ok_or_else(|| format!("Invalid gpu_vendor setting: {raw}"))?;
    if vendor != GpuVendor::Nvidia {
        return Ok(GpuChoice {
            vendor,
            nvidia: None,
            save: None,
        });
    }
    if let Some(v) = nvidia_override.and_then(NvidiaVariant::parse) {
        return Ok(GpuChoice {
            vendor,
            nvidia: Some(v),
            save: None,
        });
    }

    let info = detect();
    let card = primary_adapter(&info.adapters, GpuVendor::Nvidia);
    let saved = saved_variant.and_then(NvidiaVariant::parse);
    let saved_card = saved_card.map(str::trim).filter(|s| !s.is_empty());
    let (nvidia, save) = match (saved, card) {
        // No NVIDIA card in the probe (driver missing, VM): keep what was saved, else modern
        // unsaved so the next install probes again.
        (saved, None) => (saved.unwrap_or(NvidiaVariant::Modern), None),
        // Same card as when the build was saved (probes may spell it a little differently):
        // trust the saved build. A flaky nvidia-smi this launch must not flip an old card to
        // the modern build.
        (Some(v), Some(c)) if saved_card.is_some_and(|s| names_loosely_match(s, &c.name)) => {
            (v, None)
        }
        // Saved before cards were recorded: keep the build, record the card from now on.
        (Some(v), Some(c)) if saved_card.is_none() => (
            v,
            Some(DetectedBuild {
                variant: v,
                card: c.name.clone(),
            }),
        ),
        // The card looks different, but nvidia-smi gave no compute capability this launch,
        // so its build can't be told: keep the saved build and save nothing, so the next
        // install checks again instead of pinning a guess.
        (Some(v), Some(c)) if c.compute_cap.is_none() => (v, None),
        // Nothing saved, or the card changed (say a GTX 1080 swapped for an RTX 5090): use
        // this card's build and save it.
        (_, Some(c)) => {
            let v = select_nvidia_variant(c.compute_cap.as_deref(), c.cuda_version.as_deref());
            (
                v,
                Some(DetectedBuild {
                    variant: v,
                    card: c.name.clone(),
                }),
            )
        }
    };
    Ok(GpuChoice {
        vendor,
        nvidia: Some(nvidia),
        save,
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
            integrated: false,
            cuda_index: None,
            unsupported_reason: None,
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
            unsupported_reason: None,
            error: None,
        }
    }

    #[test]
    fn int8_weights_run_on_rtx_20_series_and_newer_only() {
        let rtx = |cap: &str| info_with(vec![nvidia("RTX", Some("8192 MiB"), cap, "13.0")]);
        assert!(runs_int8_weights(&rtx("7.5")), "RTX 20-series");
        assert!(runs_int8_weights(&rtx("8.9")));
        assert!(!runs_int8_weights(&rtx("6.1")), "GTX 10-series");
        // A card whose compute capability is unknown gets the plain default.
        let mut unknown = nvidia("RTX", None, "8.9", "13.0");
        unknown.compute_cap = None;
        assert!(!runs_int8_weights(&info_with(vec![unknown])));
        assert!(!runs_int8_weights(&info_with(Vec::new())), "CPU");

        // Setup runs on AMD here: SeedVR2 would not use the NVIDIA card.
        let mut amd = nvidia("Radeon RX 7900 XTX", Some("24560 MiB"), "", "");
        amd.vendor = GpuVendor::Amd;
        amd.compute_cap = None;
        let mut mixed = info_with(vec![amd, nvidia("RTX 3060", None, "8.6", "13.0")]);
        assert!(!runs_int8_weights(&mixed));
        mixed.vendor = Some(GpuVendor::Nvidia);
        assert!(runs_int8_weights(&mixed));
    }

    #[test]
    fn fp4_weights_run_on_rtx_50_series_only() {
        let rtx = |cap: &str| info_with(vec![nvidia("RTX", Some("16303 MiB"), cap, "13.0")]);
        assert!(runs_fp4_weights(&rtx("12.0")), "RTX 50-series");
        assert!(!runs_fp4_weights(&rtx("8.9")), "RTX 40-series");
        assert!(!runs_fp4_weights(&rtx("7.5")), "RTX 20-series");
        assert!(!runs_fp4_weights(&info_with(Vec::new())), "CPU");
        let mut on_amd = rtx("12.0");
        on_amd.vendor = Some(GpuVendor::Amd);
        assert!(!runs_fp4_weights(&on_amd), "setup runs on another vendor");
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
        panic!("this choice must not probe the GPU")
    }

    fn build(variant: NvidiaVariant, card: &str) -> Option<DetectedBuild> {
        Some(DetectedBuild {
            variant,
            card: card.into(),
        })
    }

    #[test]
    fn saved_nvidia_without_variant_probes_and_saves_it() {
        let gtx = || info_with(vec![nvidia("GTX 1080", Some("8192 MiB"), "6.1", "13.0")]);
        let choice = choose_gpu(Some("nvidia"), None, None, None, gtx).unwrap();
        assert_eq!(
            choice,
            GpuChoice {
                vendor: GpuVendor::Nvidia,
                nvidia: Some(NvidiaVariant::Cu126),
                save: build(NvidiaVariant::Cu126, "GTX 1080"),
            }
        );

        let old_driver = || info_with(vec![nvidia("RTX 4090", Some("24564 MiB"), "8.9", "12.8")]);
        let choice = choose_gpu(Some("nvidia"), Some(""), None, None, old_driver).unwrap();
        assert_eq!(choice.nvidia, Some(NvidiaVariant::Cu126));
        assert_eq!(choice.save, build(NvidiaVariant::Cu126, "RTX 4090"));
    }

    #[test]
    fn saved_variant_is_kept_while_the_card_is_the_same() {
        // nvidia-smi failed this launch (no compute cap / CUDA): the saved build still wins.
        let flaky = || {
            info_with(vec![GpuAdapter {
                compute_cap: None,
                cuda_version: None,
                ..nvidia("GTX 1080", Some("8192 MiB"), "", "")
            }])
        };
        let choice =
            choose_gpu(Some("nvidia"), Some("cu126"), Some("GTX 1080"), None, flaky).unwrap();
        assert_eq!(choice.nvidia, Some(NvidiaVariant::Cu126));
        assert_eq!(choice.save, None);
    }

    #[test]
    fn a_new_card_from_the_same_vendor_is_checked_again() {
        let swapped = || info_with(vec![nvidia("RTX 5090", Some("32607 MiB"), "12.0", "13.0")]);
        let choice = choose_gpu(
            Some("nvidia"),
            Some("cu126"),
            Some("GTX 1080"),
            None,
            swapped,
        )
        .unwrap();
        assert_eq!(choice.nvidia, Some(NvidiaVariant::Modern));
        assert_eq!(choice.save, build(NvidiaVariant::Modern, "RTX 5090"));
    }

    #[test]
    fn a_card_named_differently_by_another_probe_is_the_same_card() {
        // nvidia-smi failed: WMI spells the name without the brand words.
        let flaky = || {
            info_with(vec![GpuAdapter {
                compute_cap: None,
                cuda_version: None,
                ..nvidia("GeForce GTX 1080", Some("8192 MiB"), "", "")
            }])
        };
        let choice = choose_gpu(
            Some("nvidia"),
            Some("cu126"),
            Some("NVIDIA GeForce GTX 1080"),
            None,
            flaky,
        )
        .unwrap();
        assert_eq!(choice.nvidia, Some(NvidiaVariant::Cu126));
        assert_eq!(choice.save, None);
    }

    #[test]
    fn a_new_card_without_a_compute_capability_keeps_the_saved_build_unsaved() {
        let flaky = || {
            info_with(vec![GpuAdapter {
                compute_cap: None,
                cuda_version: Some("13.0".into()),
                ..nvidia("RTX 5090", Some("32607 MiB"), "", "")
            }])
        };
        let choice =
            choose_gpu(Some("nvidia"), Some("cu126"), Some("GTX 1080"), None, flaky).unwrap();
        assert_eq!(choice.nvidia, Some(NvidiaVariant::Cu126));
        assert_eq!(choice.save, None, "a guess is never saved");
    }

    #[test]
    fn a_variant_saved_without_a_card_records_the_card() {
        let rtx = || info_with(vec![nvidia("RTX 4090", Some("24564 MiB"), "8.9", "13.0")]);
        let choice = choose_gpu(Some("nvidia"), Some("cu126"), None, None, rtx).unwrap();
        assert_eq!(
            choice.nvidia,
            Some(NvidiaVariant::Cu126),
            "saved build kept"
        );
        assert_eq!(choice.save, build(NvidiaVariant::Cu126, "RTX 4090"));
    }

    #[test]
    fn override_beats_saved_variant_without_probing() {
        let choice = choose_gpu(
            Some("nvidia"),
            Some("cu126"),
            Some("GTX 1080"),
            Some("modern"),
            never_detect,
        )
        .unwrap();
        assert_eq!(choice.nvidia, Some(NvidiaVariant::Modern));
        assert_eq!(choice.save, None);
    }

    #[test]
    fn saved_non_nvidia_vendor_never_probes() {
        let choice = choose_gpu(Some(" amd "), Some("cu126"), None, None, never_detect).unwrap();
        assert_eq!(choice.vendor, GpuVendor::Amd);
        assert_eq!(choice.nvidia, None);
        assert!(choose_gpu(Some("voodoo"), None, None, None, never_detect).is_err());
    }

    #[test]
    fn probe_without_nvidia_card_keeps_the_saved_build_or_falls_back_to_modern() {
        let choice = choose_gpu(Some("nvidia"), None, None, None, || info_with(vec![])).unwrap();
        assert_eq!(choice.nvidia, Some(NvidiaVariant::Modern));
        assert_eq!(choice.save, None);

        let choice = choose_gpu(
            Some("nvidia"),
            Some("cu126"),
            Some("GTX 1080"),
            None,
            || info_with(vec![]),
        )
        .unwrap();
        assert_eq!(choice.nvidia, Some(NvidiaVariant::Cu126));
        assert_eq!(choice.save, None);
    }

    #[test]
    fn no_saved_vendor_uses_detection() {
        let gtx = || info_with(vec![nvidia("GTX 1060", Some("6144 MiB"), "6.1", "12.4")]);
        let choice = choose_gpu(None, None, None, None, gtx).unwrap();
        assert_eq!(choice.vendor, GpuVendor::Nvidia);
        assert_eq!(choice.nvidia, Some(NvidiaVariant::Cu126));
        assert_eq!(choice.save, None);
        assert!(choose_gpu(Some("  "), None, None, None, || info_with(vec![])).is_err());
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
                integrated: false,
                cuda_index: None,
                unsupported_reason: None,
            }],
            needs_vendor_choice: false,
            unsupported_reason: None,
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
                    integrated: false,
                    cuda_index: None,
                    unsupported_reason: None,
                },
                GpuAdapter {
                    vendor: GpuVendor::Amd,
                    name: "AMD Radeon RX 7900 XTX".into(),
                    memory_total: None,
                    driver_version: None,
                    compute_cap: None,
                    cuda_version: None,
                    integrated: false,
                    cuda_index: None,
                    unsupported_reason: None,
                },
            ],
            needs_vendor_choice: true,
            unsupported_reason: None,
            error: None,
        };
        assert!(resolve_choice(&info, None, None).is_err());
        let (v, _) = resolve_choice(&info, Some("amd"), None).unwrap();
        assert_eq!(v, GpuVendor::Amd);
    }

    #[test]
    fn resolve_without_a_choice_uses_the_detected_vendor() {
        // NVIDIA laptop with an Intel iGPU: detection picked NVIDIA and doesn't ask.
        let mut info = info_with(vec![
            GpuAdapter {
                vendor: GpuVendor::Intel,
                name: "Intel(R) UHD Graphics".into(),
                memory_total: None,
                driver_version: None,
                compute_cap: None,
                cuda_version: None,
                integrated: true,
                cuda_index: None,
                unsupported_reason: None,
            },
            nvidia("RTX 4060 Laptop GPU", Some("8188 MiB"), "8.9", "13.0"),
        ]);
        info.vendor = Some(GpuVendor::Nvidia);
        let (v, n) = resolve_choice(&info, None, None).unwrap();
        assert_eq!(v, GpuVendor::Nvidia);
        assert_eq!(n, Some(NvidiaVariant::Modern));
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
                integrated: false,
                cuda_index: None,
                unsupported_reason: None,
            }],
            needs_vendor_choice: false,
            unsupported_reason: None,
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
