//! Licenses and Hugging Face acceptance gates for the Official rows that are built into the
//! app rather than read from a manifest: the upscale catalog, the ControlNet and style
//! reference catalog, the Prompt Tools models and the image safety check's classifier.
//!
//! They carry the same [`ModelLicense`] and [`LicenseAcceptance`] as an Official
//! Blueprint manifest (see `content/blueprints/README.md`), written as `'static` constants
//! so a catalog row can hold one. The values are read from each model's own card.

use crate::blueprints::{CommercialUse, LicenseAcceptance, ModelLicense};

/// A [`ModelLicense`] a built-in catalog row states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CatalogLicense {
    /// License name, e.g. `Apache-2.0`.
    pub(crate) name: &'static str,
    /// Where to read the license (https).
    pub(crate) url: &'static str,
    /// The commercial terms in one word.
    pub(crate) commercial_use: CommercialUse,
    /// The commercial terms in one plain line.
    pub(crate) terms: &'static str,
}

impl CatalogLicense {
    /// The license as the screens get it.
    pub(crate) fn to_license(self) -> ModelLicense {
        ModelLicense {
            name: self.name.into(),
            url: self.url.into(),
            commercial_use: self.commercial_use,
            terms: self.terms.into(),
        }
    }
}

/// A [`LicenseAcceptance`] a built-in catalog file states: the maker's gated Hugging Face
/// repo whose license must be accepted before the file downloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CatalogAcceptance {
    /// The repo the license is accepted and checked in, e.g. `stabilityai/…`.
    pub(crate) check_repo: &'static str,
    /// Full commit id of `check_repo` the check asks at.
    pub(crate) check_revision: &'static str,
    /// A small file in `check_repo` that Hugging Face refuses without accepting.
    pub(crate) check_file: &'static str,
}

impl CatalogAcceptance {
    /// The gate in the form the install check and the dialogs use. The page to accept on
    /// is always the repo's own page.
    pub(crate) fn to_acceptance(self) -> LicenseAcceptance {
        LicenseAcceptance {
            hf_page: format!("https://huggingface.co/{}", self.check_repo),
            check_repo: self.check_repo.into(),
            check_revision: self.check_revision.into(),
            check_file: self.check_file.into(),
        }
    }
}

/// Apache-2.0, with the license's own page.
pub(crate) const APACHE_2_0: CatalogLicense = CatalogLicense {
    name: "Apache-2.0",
    url: "https://www.apache.org/licenses/LICENSE-2.0",
    commercial_use: CommercialUse::Yes,
    terms: "Free for any use, including commercial.",
};

/// The FLUX.1 [dev] Non-Commercial License, which Flux.1 Dev and the models built on it
/// (Redux, the Flux.1 ControlNets) come under. Same wording as the `flux-dev` Blueprint.
pub(crate) const FLUX_1_DEV_NON_COMMERCIAL: CatalogLicense = CatalogLicense {
    name: "FLUX.1 [dev] Non-Commercial License",
    url: "https://huggingface.co/black-forest-labs/FLUX.1-dev/blob/main/LICENSE.md",
    commercial_use: CommercialUse::No,
    terms: "Non-commercial license for the model. Read it before any commercial use.",
};

/// The Krea 2 Community License. Same wording as the Krea 2 Blueprints.
pub(crate) const KREA_2_COMMUNITY: CatalogLicense = CatalogLicense {
    name: "Krea 2 Community License",
    url: "https://krea.ai/krea-2-licensing",
    commercial_use: CommercialUse::RevenueCap,
    terms:
        "Free commercial use only while your company makes under US$1M a year. You own your images.",
};

/// Errors unless `license` is filled in: a name, an https link and a terms line. What
/// every Official row's license must pass (`cargo test` checks each catalog with it).
#[cfg(test)]
pub(crate) fn check_license(license: &ModelLicense) -> Result<(), String> {
    if license.name.trim().is_empty() {
        return Err("license has no name".into());
    }
    if license.terms.trim().is_empty() {
        return Err(format!("{}: license has no terms line", license.name));
    }
    if !license.url.starts_with("https://") {
        return Err(format!(
            "{}: license url {:?} must be https",
            license.name, license.url
        ));
    }
    Ok(())
}

/// Errors unless `gate` names a repo, a full commit and a plain file name in it, the way
/// `cargo test` checks a Blueprint manifest's `acceptance`.
#[cfg(test)]
pub(crate) fn check_acceptance(gate: &CatalogAcceptance) -> Result<(), String> {
    let mut parts = gate.check_repo.split('/');
    let repo_ok = matches!(
        (parts.next(), parts.next(), parts.next()),
        (Some(owner), Some(name), None) if !owner.is_empty() && !name.is_empty()
    );
    if !repo_ok {
        return Err(format!(
            "{:?} is not a Hugging Face repo id",
            gate.check_repo
        ));
    }
    if gate.check_revision.len() != 40
        || !gate.check_revision.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(format!(
            "{}: check revision {:?} is not a full commit id",
            gate.check_repo, gate.check_revision
        ));
    }
    crate::safe_path::safe_file_name(gate.check_file)
        .map_err(|_| format!("{}: check file {:?}", gate.check_repo, gate.check_file))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_licenses_are_filled_in() {
        for license in [APACHE_2_0, FLUX_1_DEV_NON_COMMERCIAL, KREA_2_COMMUNITY] {
            check_license(&license.to_license()).unwrap();
        }
    }

    #[test]
    fn a_license_needs_a_name_terms_and_an_https_link() {
        let good = APACHE_2_0.to_license();
        assert_eq!(good.name, "Apache-2.0");
        assert_eq!(good.commercial_use, CommercialUse::Yes);
        let mut bad = good.clone();
        bad.name = " ".into();
        assert!(check_license(&bad).is_err());
        let mut bad = good.clone();
        bad.terms = String::new();
        assert!(check_license(&bad).is_err());
        let mut bad = good;
        bad.url = "http://example.com".into();
        assert!(check_license(&bad).is_err());
    }

    #[test]
    fn an_acceptance_is_accepted_and_checked_on_its_repos_page() {
        let gate = CatalogAcceptance {
            check_repo: "stabilityai/stable-diffusion-3.5-controlnets",
            check_revision: "0ef9181e00e9577948d37b23b43f443015a8fc44",
            check_file: "config.json",
        };
        check_acceptance(&gate).unwrap();
        let acceptance = gate.to_acceptance();
        assert_eq!(
            acceptance.hf_page,
            "https://huggingface.co/stabilityai/stable-diffusion-3.5-controlnets"
        );
        assert_eq!(
            acceptance.check_url(),
            "https://huggingface.co/stabilityai/stable-diffusion-3.5-controlnets/resolve/0ef9181e00e9577948d37b23b43f443015a8fc44/config.json"
        );
        for bad in [
            CatalogAcceptance {
                check_repo: "no-owner",
                ..gate
            },
            CatalogAcceptance {
                check_revision: "main",
                ..gate
            },
            CatalogAcceptance {
                check_file: "../secret",
                ..gate
            },
        ] {
            assert!(check_acceptance(&bad).is_err(), "{bad:?}");
        }
    }
}
