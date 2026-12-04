//! Which detected cards can run a ComfyUI portable, and which vendor setup should use.
//!
//! Names are the only signal every probe gives (WMI, DXGI and nvidia-smi all report one), so
//! the checks read the adapter name, plus the compute capability for NVIDIA. Only hardware we
//! *know* a build can't run is flagged; an unknown name is let through.

use super::portable::{parse_f32, primary_adapter};
use super::types::{GpuAdapter, GpuVendor};

/// Vendors in the order setup prefers them: NVIDIA is the tested path, AMD and Intel are
/// experimental.
pub(crate) const VENDOR_PREFERENCE: [GpuVendor; 3] =
    [GpuVendor::Nvidia, GpuVendor::Amd, GpuVendor::Intel];

/// Lower-case alphanumeric words of an adapter name (`"Intel(R) Arc(TM) A770"` →
/// `intel r arc tm a770`).
fn words(name: &str) -> Vec<String> {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

/// Leading digits of a word as a number (`"7900xtx"` → 7900, `"780m"` → 780).
fn leading_number(word: &str) -> Option<u32> {
    let digits: String = word.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// An Intel Arc discrete model word: `a380`, `a770m`, `b580`, `a60` (Arc Pro).
fn is_arc_discrete_model(word: &str) -> bool {
    let mut chars = word.chars();
    matches!(chars.next(), Some('a' | 'b'))
        && chars.as_str().len() >= 2
        && leading_number(chars.as_str()).is_some_and(|n| n >= 10)
}

/// True for a GPU built into the CPU (shares system memory). Setup prefers a discrete card
/// over these, so an Intel iGPU never makes an NVIDIA laptop ask which GPU to use.
pub(crate) fn is_integrated(adapter: &GpuAdapter) -> bool {
    let w = words(&adapter.name);
    let has = |t: &str| w.iter().any(|x| x == t);
    match adapter.vendor {
        GpuVendor::Nvidia => false,
        // "AMD Radeon(TM) Graphics", "Radeon 780M Graphics", "Radeon RX Vega 11 Graphics" are
        // APUs; discrete cards carry RX / Pro / FirePro / Instinct / VII and no "Graphics".
        GpuVendor::Amd => {
            let discrete_marker = ["rx", "pro", "firepro", "instinct", "vii"]
                .iter()
                .any(|t| has(t));
            w.last().is_some_and(|t| t == "graphics") || !discrete_marker
        }
        // Discrete Arc names carry an A/B model (A770, B580, Pro A60); the Core Ultra iGPU is
        // "Arc(TM) Graphics" or "Arc(TM) 140V GPU", and older ones are UHD / Iris.
        GpuVendor::Intel => !(has("arc") && w.iter().any(|t| is_arc_discrete_model(t))),
    }
}

/// Why no ComfyUI build can run on this card, or `None` when one can (or the name is unknown).
///
/// - NVIDIA: compute capability below 5.0 (Kepler and older; the cu126 build needs Maxwell+).
/// - AMD: the ROCm build needs RDNA 3 or newer (RX 7000 / 9000, Radeon 780M / 890M / 8060S).
/// - Intel: the XPU build needs Arc graphics (discrete Arc or Core Ultra), not UHD / Iris.
pub(crate) fn unsupported_reason(adapter: &GpuAdapter) -> Option<String> {
    let name = &adapter.name;
    match adapter.vendor {
        GpuVendor::Nvidia => {
            let cap = adapter.compute_cap.as_deref().and_then(parse_f32)?;
            (cap < 5.0).then(|| {
                format!(
                    "{name} is too old for ComfyUI's NVIDIA builds, which need a GeForce GTX 750 Ti / 900-series card or newer."
                )
            })
        }
        GpuVendor::Amd => amd_is_pre_rdna3(&words(name)).then(|| {
            format!(
                "{name} is too old for ComfyUI's AMD build, which needs a Radeon RX 7000-series card or newer (RDNA 3)."
            )
        }),
        GpuVendor::Intel => (!words(name).iter().any(|t| t == "arc")).then(|| {
            format!("{name} can't run ComfyUI's Intel build, which needs Intel Arc graphics.")
        }),
    }
}

/// Radeon generations before RDNA 3, read from the name. Unknown names (plain "Radeon(TM)
/// Graphics") are not flagged.
fn amd_is_pre_rdna3(w: &[String]) -> bool {
    let has = |t: &str| w.iter().any(|x| x == t);
    let after = |t: &str| {
        w.iter()
            .position(|x| x == t)
            .and_then(|i| w.get(i + 1))
            .map(String::as_str)
    };
    // Vega (discrete and APU), Radeon VII, FirePro, Radeon HD / R5-R9: all GCN.
    if has("vega") || has("vii") || has("firepro") || has("hd") {
        return true;
    }
    if ["r5", "r7", "r9"].iter().any(|t| has(t)) {
        return true;
    }
    // RX 480 / 580 / 5700 / 6800 → before 7000; RX 7600 / 9070 are RDNA 3 / 4.
    if let Some(n) = after("rx").and_then(leading_number) {
        return n < 7000;
    }
    // Radeon Pro W5700 / W6800 (RDNA 1 / 2); W7900 is RDNA 3.
    if let Some(n) = w
        .iter()
        .filter_map(|t| t.strip_prefix('w'))
        .find_map(|rest| leading_number(rest).filter(|n| *n >= 1000))
    {
        return n < 7000;
    }
    // APU graphics like "Radeon 680M" / "610M" (RDNA 2); 740M-890M are RDNA 3 / 3.5.
    if let Some(n) = w
        .iter()
        .filter(|t| t.ends_with('m'))
        .find_map(|t| leading_number(t).filter(|n| (100..1000).contains(n)))
    {
        return n < 700;
    }
    false
}

/// What setup should do with the detected cards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VendorPick {
    /// The vendor setup uses without asking (or pre-selects when it asks).
    pub vendor: GpuVendor,
    /// Ask the user: two or more vendors have a usable discrete card.
    pub needs_choice: bool,
    /// Set when no card of `vendor` can run its build, so setup can warn before downloading.
    pub unsupported: Option<String>,
}

/// Pick the vendor to use: a usable discrete card beats an iGPU, NVIDIA beats AMD beats Intel,
/// and the user is only asked when two vendors each have a usable discrete card.
///
/// Returns `None` for an empty adapter list.
pub(crate) fn pick_vendor(adapters: &[GpuAdapter]) -> Option<VendorPick> {
    let present = |pred: &dyn Fn(&GpuAdapter) -> bool| -> Vec<GpuVendor> {
        VENDOR_PREFERENCE
            .into_iter()
            .filter(|v| adapters.iter().any(|a| a.vendor == *v && pred(a)))
            .collect()
    };
    let usable = |a: &GpuAdapter| unsupported_reason(a).is_none();
    let discrete = present(&|a| usable(a) && !is_integrated(a));
    let any_usable = present(&usable);
    let any = present(&|_| true);

    let vendor = *discrete.first().or(any_usable.first()).or(any.first())?;
    let unsupported = if any_usable.contains(&vendor) {
        None
    } else {
        primary_adapter(adapters, vendor).and_then(unsupported_reason)
    };
    Some(VendorPick {
        vendor,
        needs_choice: discrete.len() >= 2,
        unsupported,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(vendor: GpuVendor, name: &str) -> GpuAdapter {
        GpuAdapter {
            vendor,
            name: name.into(),
            memory_total: None,
            driver_version: None,
            compute_cap: None,
            cuda_version: None,
            integrated: false,
            cuda_index: None,
            unsupported_reason: None,
        }
    }

    fn nvidia(name: &str, cap: &str) -> GpuAdapter {
        GpuAdapter {
            compute_cap: Some(cap.into()),
            ..card(GpuVendor::Nvidia, name)
        }
    }

    #[test]
    fn integrated_cards_are_told_apart_from_discrete_ones() {
        let integrated = [
            (GpuVendor::Intel, "Intel(R) UHD Graphics 620"),
            (GpuVendor::Intel, "Intel(R) Iris(R) Xe Graphics"),
            (GpuVendor::Intel, "Intel(R) Arc(TM) Graphics"),
            (GpuVendor::Intel, "Intel(R) Arc(TM) 140V GPU (16GB)"),
            (GpuVendor::Amd, "AMD Radeon(TM) Graphics"),
            (GpuVendor::Amd, "AMD Radeon 780M Graphics"),
            (GpuVendor::Amd, "AMD Radeon(TM) RX Vega 11 Graphics"),
            (GpuVendor::Amd, "AMD Radeon 890M"),
        ];
        for (vendor, name) in integrated {
            assert!(is_integrated(&card(vendor, name)), "{name} is integrated");
        }
        let discrete = [
            (GpuVendor::Intel, "Intel(R) Arc(TM) A770 Graphics"),
            (GpuVendor::Intel, "Intel(R) Arc(TM) B580 Graphics"),
            (GpuVendor::Intel, "Intel(R) Arc(TM) A370M Graphics"),
            (GpuVendor::Intel, "Intel(R) Arc(TM) Pro A60"),
            (GpuVendor::Amd, "AMD Radeon RX 7900 XTX"),
            (GpuVendor::Amd, "Radeon RX 580 Series"),
            (GpuVendor::Amd, "AMD Radeon PRO W7900"),
            (GpuVendor::Nvidia, "NVIDIA GeForce RTX 4060 Laptop GPU"),
        ];
        for (vendor, name) in discrete {
            assert!(!is_integrated(&card(vendor, name)), "{name} is discrete");
        }
    }

    #[test]
    fn known_unsupported_cards_are_flagged() {
        let unsupported = [
            card(GpuVendor::Intel, "Intel(R) UHD Graphics 770"),
            card(GpuVendor::Intel, "Intel(R) HD Graphics 530"),
            card(GpuVendor::Intel, "Intel(R) Iris(R) Xe Graphics"),
            card(GpuVendor::Amd, "AMD Radeon RX 6800 XT"),
            card(GpuVendor::Amd, "Radeon RX 580 Series"),
            card(GpuVendor::Amd, "AMD Radeon RX Vega 64"),
            card(GpuVendor::Amd, "AMD Radeon(TM) Vega 8 Graphics"),
            card(GpuVendor::Amd, "AMD Radeon 680M"),
            card(GpuVendor::Amd, "AMD Radeon Pro W6800"),
            card(GpuVendor::Amd, "AMD Radeon R9 290"),
            nvidia("NVIDIA GeForce GTX 780", "3.5"),
        ];
        for a in &unsupported {
            assert!(unsupported_reason(a).is_some(), "{} is unsupported", a.name);
        }
        let usable = [
            card(GpuVendor::Intel, "Intel(R) Arc(TM) A770 Graphics"),
            card(GpuVendor::Intel, "Intel(R) Arc(TM) Graphics"),
            card(GpuVendor::Amd, "AMD Radeon RX 7900 XTX"),
            card(GpuVendor::Amd, "AMD Radeon RX 9070 XT"),
            card(GpuVendor::Amd, "AMD Radeon 780M Graphics"),
            card(GpuVendor::Amd, "AMD Radeon(TM) 8060S Graphics"),
            card(GpuVendor::Amd, "AMD Radeon PRO W7900"),
            card(GpuVendor::Amd, "AMD Radeon AI PRO R9700"),
            // Unknown APU name: not flagged.
            card(GpuVendor::Amd, "AMD Radeon(TM) Graphics"),
            nvidia("NVIDIA GeForce GTX 1080", "6.1"),
            nvidia("NVIDIA GeForce GTX 750 Ti", "5.0"),
            // No compute capability (nvidia-smi failed): not flagged.
            card(GpuVendor::Nvidia, "NVIDIA GeForce RTX 4090"),
        ];
        for a in &usable {
            assert_eq!(unsupported_reason(a), None, "{} is usable", a.name);
        }
    }

    #[test]
    fn a_discrete_card_beats_an_igpu_without_asking() {
        let laptop = [
            card(GpuVendor::Intel, "Intel(R) UHD Graphics"),
            nvidia("NVIDIA GeForce RTX 4060 Laptop GPU", "8.9"),
        ];
        let pick = pick_vendor(&laptop).unwrap();
        assert_eq!(pick.vendor, GpuVendor::Nvidia);
        assert!(!pick.needs_choice);
        assert_eq!(pick.unsupported, None);

        // A Ryzen desktop iGPU next to an Arc card: Intel's discrete card wins.
        let arc_desktop = [
            card(GpuVendor::Amd, "AMD Radeon(TM) Graphics"),
            card(GpuVendor::Intel, "Intel(R) Arc(TM) B580 Graphics"),
        ];
        let pick = pick_vendor(&arc_desktop).unwrap();
        assert_eq!(pick.vendor, GpuVendor::Intel);
        assert!(!pick.needs_choice);
    }

    #[test]
    fn two_discrete_vendors_ask_and_prefer_nvidia() {
        let mixed = [
            card(GpuVendor::Amd, "AMD Radeon RX 7900 XTX"),
            nvidia("NVIDIA GeForce RTX 3060", "8.6"),
            card(GpuVendor::Intel, "Intel(R) UHD Graphics 770"),
        ];
        let pick = pick_vendor(&mixed).unwrap();
        assert_eq!(pick.vendor, GpuVendor::Nvidia);
        assert!(pick.needs_choice);

        // An unusable discrete card doesn't count as a second choice.
        let old_amd = [
            card(GpuVendor::Amd, "Radeon RX 580 Series"),
            nvidia("NVIDIA GeForce RTX 3060", "8.6"),
        ];
        assert!(!pick_vendor(&old_amd).unwrap().needs_choice);
    }

    #[test]
    fn unsupported_only_pcs_are_flagged() {
        let uhd = [card(GpuVendor::Intel, "Intel(R) UHD Graphics 620")];
        let pick = pick_vendor(&uhd).unwrap();
        assert_eq!(pick.vendor, GpuVendor::Intel);
        assert!(pick.unsupported.unwrap().contains("Intel Arc"));

        // The usable iGPU is picked over an unusable discrete card.
        let old_dgpu = [
            card(GpuVendor::Amd, "Radeon RX 580 Series"),
            card(GpuVendor::Intel, "Intel(R) Arc(TM) Graphics"),
        ];
        let pick = pick_vendor(&old_dgpu).unwrap();
        assert_eq!(pick.vendor, GpuVendor::Intel);
        assert_eq!(pick.unsupported, None);

        assert_eq!(pick_vendor(&[]), None);
    }
}
