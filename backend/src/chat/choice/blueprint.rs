//! Which Blueprint an Edit runs on when the thread's own can't edit, without quietly moving
//! the user's picture onto stricter licence terms, and which Blueprint to offer for install
//! when none installed can do the job ([`recommend_blueprint`], #476).

use crate::blueprints::{Blueprint, CommercialUse};
use crate::ipc::CatalogOrigin;
use crate::media::MediaCategory;

use super::edit::{edit_blueprints, edit_supported, is_installed};
use super::missing::{ModelPurpose, NeedsModel};

/// What `edit_image` says when no installed Blueprint can edit and the Catalog lists none
/// to install. The agent passes it on as it is; it never falls back to Vary.
pub(crate) const NO_EDIT_BLUEPRINT: &str =
    "No installed Blueprint can edit pictures. Install one that can, such as Flux.2 [klein] 4B.";

/// Slack when comparing the detected VRAM with a Blueprint's `minimumVramGb`: Windows and
/// drivers report a little under the size on the box. The same as `MEMORY_TOLERANCE` in
/// `frontend/lib/hardware-fit.ts`.
const VRAM_TOLERANCE: f64 = 0.05;

/// A Blueprint's commercial terms, as Chat compares them when it switches Blueprint.
///
/// **The user's own rule:** a Mine Blueprint carries no licence (the app drops it from
/// every Blueprint the user adds), and its model is the user's to answer for, like any
/// model they add. Chat counts it as [`Terms::UsersOwn`], which ranks with
/// [`CommercialUse::Yes`]: switching to it never asks, and switching from it to an Official
/// Blueprint whose terms are stricter than "yes" asks first. An Official Blueprint missing
/// its licence counts as [`CommercialUse::Unclear`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Terms {
    /// A Mine Blueprint with no licence: the user's own model.
    UsersOwn,
    /// The licence's commercial terms.
    Licensed(CommercialUse),
}

impl Terms {
    /// The terms of `blueprint` (see the user's own rule on [`Terms`]).
    pub(crate) fn of(blueprint: &Blueprint) -> Self {
        match (&blueprint.license, blueprint.source) {
            (Some(license), _) => Terms::Licensed(license.commercial_use),
            (None, CatalogOrigin::Mine) => Terms::UsersOwn,
            (None, CatalogOrigin::Official) => Terms::Licensed(CommercialUse::Unclear),
        }
    }

    /// How strict the terms are: yes (and the user's own) < revenue cap < unclear < no.
    fn strictness(self) -> u8 {
        match self {
            Terms::UsersOwn | Terms::Licensed(CommercialUse::Yes) => 0,
            Terms::Licensed(CommercialUse::RevenueCap) => 1,
            Terms::Licensed(CommercialUse::Unclear) => 2,
            Terms::Licensed(CommercialUse::No) => 3,
        }
    }
}

/// Which Blueprint an Edit runs on ([`choose_edit_blueprint`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Choice {
    /// Run on this Blueprint id: the thread's own, or one whose terms are no stricter.
    Use(String),
    /// The only Blueprints that can edit have stricter terms than the thread's: ask the
    /// user before switching `from` → `to` (Blueprint ids).
    NeedsConfirmation {
        /// The thread's Blueprint.
        from: String,
        /// The Blueprint the Edit would run on.
        to: String,
        /// The thread's Blueprint's terms.
        from_terms: Terms,
        /// The stricter terms of `to`.
        to_terms: Terms,
    },
    /// No installed Blueprint can edit: install this one ([`recommend_blueprint`]), which
    /// the chat offers with its Install card.
    Install(NeedsModel),
    /// No installed Blueprint can edit and the Catalog lists none that could: the plain
    /// message to pass on ([`NO_EDIT_BLUEPRINT`]).
    NoneInstalled(String),
}

/// True when `vram_gb` meets `minimum_vram_gb` with [`VRAM_TOLERANCE`] slack. When either is
/// unknown the Blueprint isn't held back: Chat can't tell, so it doesn't guess.
fn fits_vram(minimum_vram_gb: Option<u32>, vram_gb: Option<f64>) -> bool {
    match (minimum_vram_gb, vram_gb) {
        (Some(minimum), Some(vram)) if vram.is_finite() => {
            vram >= f64::from(minimum) * (1.0 - VRAM_TOLERANCE)
        }
        _ => true,
    }
}

/// The Blueprint an Edit runs on, from the thread's Blueprint `current` (`None` when the
/// thread has none yet), the Blueprints the app lists (`candidates`, in Catalog order) and
/// the detected VRAM in GB (`None` when unknown).
///
/// Only installed image Blueprints that can edit are picked
/// ([`super::edit::edit_blueprints`], Mine ones included). Then, in order:
/// 1. `current` itself, when it can edit.
/// 2. Terms the same as `current`'s or looser ([`Terms`]).
/// 3. A Blueprint whose `minimumVramGb` fits the card, with the same 5% slack as
///    `frontend/lib/hardware-fit.ts`.
/// 4. Among stricter terms, the least strict; with no `current`, the loosest.
/// 5. Catalog order.
///
/// A pick with stricter terms than `current`'s is [`Choice::NeedsConfirmation`]. With none
/// installed that can edit, the answer is the one to install ([`recommend_blueprint`]) as
/// [`Choice::Install`], or [`Choice::NoneInstalled`] when the Catalog lists none.
pub(crate) fn choose_edit_blueprint(
    current: Option<&Blueprint>,
    candidates: &[Blueprint],
    vram_gb: Option<f64>,
) -> Choice {
    let capable = edit_blueprints(candidates);
    if let Some(current) = current {
        if capable.iter().any(|bp| bp.id == current.id) {
            return Choice::Use(current.id.clone());
        }
    }
    let current_strictness = current.map(|bp| Terms::of(bp).strictness());
    let chosen = capable.iter().enumerate().min_by_key(|(index, bp)| {
        let strictness = Terms::of(bp).strictness();
        let stricter = current_strictness.is_some_and(|from| strictness > from);
        // Same-or-looser picks don't rank by terms: none of them needs asking.
        let terms_rank = if stricter || current.is_none() {
            strictness
        } else {
            0
        };
        (
            stricter,
            !fits_vram(bp.minimum_vram_gb, vram_gb),
            terms_rank,
            *index,
        )
    });
    let Some((_, chosen)) = chosen else {
        return match recommend_blueprint(current, candidates, vram_gb, true) {
            Some(bp) => Choice::Install(NeedsModel::blueprint(bp, ModelPurpose::Edit)),
            None => Choice::NoneInstalled(NO_EDIT_BLUEPRINT.into()),
        };
    };
    match current {
        Some(current) if Terms::of(chosen).strictness() > Terms::of(current).strictness() => {
            Choice::NeedsConfirmation {
                from: current.id.clone(),
                to: chosen.id.clone(),
                from_terms: Terms::of(current),
                to_terms: Terms::of(chosen),
            }
        }
        _ => Choice::Use(chosen.id.clone()),
    }
}

/// The Blueprint the chat offers to install when none installed can do the job (#476), for
/// a thread on `current` (`None` when it has none yet), from the Blueprints the app lists
/// (`candidates`, in Catalog order) and the detected VRAM in GB (`None` when unknown).
///
/// Only Official image Blueprints that aren't fully installed are offered: the app
/// recommends from its own Catalog, never a Blueprint the user added. With `must_edit`,
/// only ones that can edit ([`edit_supported`]). Then, in order:
/// 1. Terms the same as `current`'s or looser ([`Terms`]), so installing it never needs the
///    licence question an Edit asks before moving onto stricter terms.
/// 2. A Blueprint whose `minimumVramGb` fits the card, with the same slack as
///    [`choose_edit_blueprint`].
/// 3. The loosest terms.
/// 4. Without `must_edit`, one that can also edit, so the one install does both.
/// 5. Catalog order.
///
/// `None` when the Catalog lists none that would do.
pub(crate) fn recommend_blueprint<'a>(
    current: Option<&Blueprint>,
    candidates: &'a [Blueprint],
    vram_gb: Option<f64>,
    must_edit: bool,
) -> Option<&'a Blueprint> {
    let current_strictness = current.map(|bp| Terms::of(bp).strictness());
    candidates
        .iter()
        .enumerate()
        .filter(|(_, bp)| {
            bp.source == CatalogOrigin::Official
                && bp.category == MediaCategory::Image
                && !is_installed(bp)
        })
        .map(|(index, bp)| (index, bp, edit_supported(&bp.arch, &bp.flow_type)))
        .filter(|(_, _, edits)| *edits || !must_edit)
        .min_by_key(|(index, bp, edits)| {
            let strictness = Terms::of(bp).strictness();
            (
                current_strictness.is_some_and(|from| strictness > from),
                !fits_vram(bp.minimum_vram_gb, vram_gb),
                strictness,
                !edits,
                *index,
            )
        })
        .map(|(_, bp, _)| bp)
}

#[cfg(test)]
mod tests {
    use super::super::test_blueprint;
    use super::*;
    use crate::blueprints::ModelLicense;

    const ALL_TERMS: [CommercialUse; 4] = [
        CommercialUse::Yes,
        CommercialUse::RevenueCap,
        CommercialUse::Unclear,
        CommercialUse::No,
    ];

    fn licensed(mut bp: Blueprint, commercial_use: CommercialUse) -> Blueprint {
        bp.license = Some(ModelLicense {
            name: "Test".into(),
            url: "https://example.com/license".into(),
            commercial_use,
            terms: String::new(),
        });
        bp
    }

    fn mine(mut bp: Blueprint) -> Blueprint {
        bp.source = CatalogOrigin::Mine;
        bp.license = None;
        bp
    }

    /// An Official Blueprint of `arch` (`flux2` edits, `z-image` doesn't) with `terms`.
    fn official(id: &str, arch: &str, terms: CommercialUse) -> Blueprint {
        licensed(test_blueprint(id, arch, "txt2img"), terms)
    }

    fn needing_vram(mut bp: Blueprint, gb: u32) -> Blueprint {
        bp.minimum_vram_gb = Some(gb);
        bp
    }

    #[test]
    fn the_strictness_order_is_yes_revenue_cap_unclear_no() {
        let ranks: Vec<_> = ALL_TERMS
            .iter()
            .map(|t| Terms::Licensed(*t).strictness())
            .collect();
        assert!(ranks.windows(2).all(|w| w[0] < w[1]), "{ranks:?}");
        assert_eq!(
            Terms::UsersOwn.strictness(),
            Terms::Licensed(CommercialUse::Yes).strictness()
        );
    }

    #[test]
    fn the_thread_blueprint_is_kept_when_it_can_edit() {
        let current = needing_vram(official("flux2-dev", "flux2", CommercialUse::Unclear), 24);
        let looser = licensed(
            test_blueprint("qwen-image-edit-2511", "qwen-image", "edit"),
            CommercialUse::Yes,
        );
        let candidates = [looser, current.clone()];
        assert_eq!(
            choose_edit_blueprint(Some(&current), &candidates, Some(8.0)),
            Choice::Use("flux2-dev".into())
        );
    }

    #[test]
    fn an_ideogram46_thread_edits_on_ideogram46() {
        // Ideogram 4.6 edits with its own model (`Ideogram46Snapback`), so a thread on it
        // keeps it rather than moving onto another Blueprint.
        let current = needing_vram(
            official("ideogram4-6", "ideogram4.6", CommercialUse::RevenueCap),
            16,
        );
        let candidates = [
            official("flux2-klein-4b", "flux2", CommercialUse::Yes),
            current.clone(),
        ];
        assert_eq!(
            choose_edit_blueprint(Some(&current), &candidates, Some(16.0)),
            Choice::Use("ideogram4-6".into())
        );

        // Ideogram 4 can't edit: its thread moves onto Ideogram 4.6, whose revenue cap is
        // looser than Ideogram 4's non-commercial terms, without asking.
        let ideogram4 = official("ideogram4", "ideogram4", CommercialUse::No);
        let candidates = [ideogram4.clone(), current.clone()];
        assert_eq!(
            choose_edit_blueprint(Some(&ideogram4), &candidates, Some(16.0)),
            Choice::Use("ideogram4-6".into())
        );

        // Not installed: it is the one offered to install for an Edit.
        let mut missing = current;
        missing.models_ready = 0;
        let candidates = [ideogram4.clone(), missing];
        assert_eq!(
            recommend_blueprint(Some(&ideogram4), &candidates, Some(16.0), true)
                .map(|bp| bp.id.as_str()),
            Some("ideogram4-6")
        );
    }

    #[test]
    fn every_licence_pair_switches_freely_only_to_same_or_looser_terms() {
        for from in ALL_TERMS {
            for to in ALL_TERMS {
                let current = official("z-image-turbo", "z-image", from);
                let candidates = [current.clone(), official("flux2-x", "flux2", to)];
                let choice = choose_edit_blueprint(Some(&current), &candidates, None);
                if Terms::Licensed(to).strictness() > Terms::Licensed(from).strictness() {
                    assert_eq!(
                        choice,
                        Choice::NeedsConfirmation {
                            from: "z-image-turbo".into(),
                            to: "flux2-x".into(),
                            from_terms: Terms::Licensed(from),
                            to_terms: Terms::Licensed(to),
                        },
                        "{from:?} -> {to:?}"
                    );
                } else {
                    assert_eq!(choice, Choice::Use("flux2-x".into()), "{from:?} -> {to:?}");
                }
            }
        }
    }

    #[test]
    fn same_or_looser_terms_beat_stricter_ones_that_fit_better() {
        let current = official("z-image-turbo", "z-image", CommercialUse::RevenueCap);
        let candidates = [
            official("stricter", "flux2", CommercialUse::No),
            needing_vram(official("looser", "flux2", CommercialUse::Yes), 24),
        ];
        assert_eq!(
            choose_edit_blueprint(Some(&current), &candidates, Some(8.0)),
            Choice::Use("looser".into())
        );
    }

    #[test]
    fn among_equal_terms_a_blueprint_that_fits_the_card_wins() {
        let current = official("z-image-turbo", "z-image", CommercialUse::Yes);
        let candidates = [
            needing_vram(official("big", "flux2", CommercialUse::Yes), 24),
            needing_vram(official("fits", "flux2", CommercialUse::Yes), 16),
        ];
        // 15.3 GB reads as a 16 GB card: within the 5% slack.
        assert_eq!(
            choose_edit_blueprint(Some(&current), &candidates, Some(15.3)),
            Choice::Use("fits".into())
        );
        // Neither fits 12 GB, so Catalog order decides.
        assert_eq!(
            choose_edit_blueprint(Some(&current), &candidates, Some(12.0)),
            Choice::Use("big".into())
        );
        // Unknown VRAM holds nothing back.
        assert_eq!(
            choose_edit_blueprint(Some(&current), &candidates, None),
            Choice::Use("big".into())
        );
    }

    #[test]
    fn the_vram_slack_is_five_percent() {
        assert!(fits_vram(Some(16), Some(15.2)));
        assert!(!fits_vram(Some(16), Some(15.1)));
        assert!(fits_vram(None, Some(4.0)));
        assert!(fits_vram(Some(16), None));
        assert!(fits_vram(Some(16), Some(f64::NAN)));
    }

    #[test]
    fn when_only_stricter_terms_can_edit_the_least_strict_that_fits_is_asked_about() {
        let current = official("z-image-turbo", "z-image", CommercialUse::Yes);
        let candidates = [
            official("no", "flux2", CommercialUse::No),
            needing_vram(official("cap-big", "flux2", CommercialUse::RevenueCap), 24),
            official("unclear", "flux2", CommercialUse::Unclear),
            official("cap", "flux2", CommercialUse::RevenueCap),
        ];
        assert_eq!(
            choose_edit_blueprint(Some(&current), &candidates, Some(16.0)),
            Choice::NeedsConfirmation {
                from: "z-image-turbo".into(),
                to: "cap".into(),
                from_terms: Terms::Licensed(CommercialUse::Yes),
                to_terms: Terms::Licensed(CommercialUse::RevenueCap),
            }
        );
    }

    #[test]
    fn a_mine_blueprint_counts_as_the_users_own() {
        let own = mine(test_blueprint("my-z-image", "z-image", "txt2img"));
        assert_eq!(Terms::of(&own), Terms::UsersOwn);
        // From the user's own model to "yes" terms: no question.
        let candidates = [
            own.clone(),
            official("flux2-yes", "flux2", CommercialUse::Yes),
        ];
        assert_eq!(
            choose_edit_blueprint(Some(&own), &candidates, None),
            Choice::Use("flux2-yes".into())
        );
        // To a revenue cap: ask.
        let candidates = [
            own.clone(),
            official("flux3-cap", "flux3", CommercialUse::RevenueCap),
        ];
        assert_eq!(
            choose_edit_blueprint(Some(&own), &candidates, None),
            Choice::NeedsConfirmation {
                from: "my-z-image".into(),
                to: "flux3-cap".into(),
                from_terms: Terms::UsersOwn,
                to_terms: Terms::Licensed(CommercialUse::RevenueCap),
            }
        );
        // From non-commercial terms to a Mine Flux.2 Blueprint: no question.
        let current = official("z-image-nc", "z-image", CommercialUse::No);
        let candidates = [mine(test_blueprint("my-flux2", "flux2", "txt2img"))];
        assert_eq!(
            choose_edit_blueprint(Some(&current), &candidates, None),
            Choice::Use("my-flux2".into())
        );
    }

    #[test]
    fn an_official_blueprint_missing_its_licence_counts_as_unclear() {
        let bp = test_blueprint("flux2-unlabelled", "flux2", "txt2img");
        assert_eq!(bp.license, None);
        assert_eq!(Terms::of(&bp), Terms::Licensed(CommercialUse::Unclear));
    }

    #[test]
    fn with_no_thread_blueprint_the_loosest_that_fits_is_used() {
        let candidates = [
            official("unclear", "flux2", CommercialUse::Unclear),
            needing_vram(official("yes-big", "flux2", CommercialUse::Yes), 24),
            official("cap", "flux2", CommercialUse::RevenueCap),
        ];
        assert_eq!(
            choose_edit_blueprint(None, &candidates, Some(12.0)),
            Choice::Use("cap".into())
        );
    }

    /// `bp` with none of its models downloaded yet.
    fn not_installed(mut bp: Blueprint) -> Blueprint {
        bp.models_ready = 0;
        bp
    }

    #[test]
    fn with_no_blueprint_that_can_edit_one_to_install_is_offered() {
        let current = official("z-image-turbo", "z-image", CommercialUse::Yes);
        let mut downloading = official("flux2-klein-4b", "flux2", CommercialUse::Yes);
        downloading.model_count = 2;
        downloading.models_ready = 1;
        downloading.total_size_bytes = Some(8_000_000_000);
        let candidates = [
            current.clone(),
            official("qwen-image-2512", "qwen-image", CommercialUse::Yes),
            downloading.clone(),
        ];
        assert_eq!(
            choose_edit_blueprint(Some(&current), &candidates, None),
            Choice::Install(NeedsModel {
                kind: super::super::missing::ModelKind::Blueprint,
                id: "flux2-klein-4b".into(),
                name: "flux2-klein-4b".into(),
                size_bytes: Some(8_000_000_000),
                purpose: ModelPurpose::Edit,
            })
        );
        // Nothing listed that could edit: the plain message.
        let want = Choice::NoneInstalled(
            "No installed Blueprint can edit pictures. Install one that can, such as Flux.2 [klein] 4B."
                .into(),
        );
        assert_eq!(
            choose_edit_blueprint(Some(&current), &candidates[..2], None),
            want
        );
        assert_eq!(choose_edit_blueprint(None, &[], None), want);
    }

    #[test]
    fn the_recommended_install_keeps_the_terms_then_fits_the_card() {
        let current = official("z-image-turbo", "z-image", CommercialUse::Yes);
        let candidates = [
            current.clone(),
            not_installed(official("flux2-dev", "flux2", CommercialUse::Unclear)),
            not_installed(needing_vram(
                licensed(
                    test_blueprint("qwen-image-edit-2511", "qwen-image", "edit"),
                    CommercialUse::Yes,
                ),
                16,
            )),
            // Can't edit: only offered when making new pictures.
            not_installed(official("sdxl-base", "sdxl", CommercialUse::Yes)),
            not_installed(needing_vram(
                official("flux2-klein-4b", "flux2", CommercialUse::Yes),
                12,
            )),
        ];
        let pick = |current: Option<&Blueprint>, vram: Option<f64>, must_edit: bool| {
            recommend_blueprint(current, &candidates, vram, must_edit).map(|bp| bp.id.as_str())
        };
        // Unknown VRAM: the same terms, then Catalog order.
        assert_eq!(
            pick(Some(&current), None, true),
            Some("qwen-image-edit-2511")
        );
        // A 12 GB card: the one that fits.
        assert_eq!(
            pick(Some(&current), Some(12.0), true),
            Some("flux2-klein-4b")
        );
        // For new pictures, one that can also edit beats one that can't.
        assert_eq!(pick(None, Some(12.0), false), Some("flux2-klein-4b"));
        assert_eq!(pick(None, None, false), Some("qwen-image-edit-2511"));
        // Installed ones, Mine ones and other media are never offered.
        let mut mine = not_installed(official("my-flux2", "flux2", CommercialUse::Yes));
        mine.source = CatalogOrigin::Mine;
        let mut video = not_installed(official("flux2-video", "flux2", CommercialUse::Yes));
        video.category = MediaCategory::Video;
        let others = [current.clone(), mine, video];
        assert!(recommend_blueprint(None, &others, None, false).is_none());
    }

    #[test]
    fn stricter_terms_are_recommended_only_when_nothing_else_would_do() {
        let current = official("z-image-turbo", "z-image", CommercialUse::RevenueCap);
        let candidates = [
            not_installed(official("flux2-dev", "flux2", CommercialUse::Unclear)),
            not_installed(needing_vram(
                official("flux3-image-klein", "flux3", CommercialUse::RevenueCap),
                24,
            )),
        ];
        // The same terms, even though it doesn't fit the card.
        assert_eq!(
            recommend_blueprint(Some(&current), &candidates, Some(8.0), true)
                .map(|bp| bp.id.as_str()),
            Some("flux3-image-klein")
        );
        assert_eq!(
            recommend_blueprint(Some(&current), &candidates[..1], Some(8.0), true)
                .map(|bp| bp.id.as_str()),
            Some("flux2-dev")
        );
    }
}
