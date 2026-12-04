//! Authenticode signature checks for downloaded Windows programs, run before the app
//! starts one (the VC++ installer). Windows only.
//!
//! The pinned SHA-256 already fixes the exact bytes; the signature check adds that Windows
//! trusts the file's signature and that it names the expected publisher, so a wrong pin
//! (or a pin bumped to a file nobody checked) still can't run someone else's program.

use std::path::Path;

/// Check that `path` carries a valid Authenticode signature that Windows trusts, from a
/// certificate whose organization (`O=`) is exactly `publisher`, e.g.
/// `"Microsoft Corporation"`.
///
/// Revocation is not checked online: the file's bytes are pinned by hash, and this must
/// work while the network is flaky.
///
/// # Errors
/// The file is unsigned, its signature doesn't match its contents or isn't trusted, or
/// the signer is someone else. Each message names the file.
pub(crate) fn check_publisher(path: &Path, publisher: &str) -> Result<(), String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let signer = imp::verified_signer_org(path).map_err(|e| format!("{name} {e}"))?;
    if signer == publisher {
        Ok(())
    } else {
        Err(format!(
            "{name} is signed by {signer:?}, not {publisher:?}, so it was not run"
        ))
    }
}

mod imp {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HANDLE, HWND};
    use windows::Win32::Security::Cryptography::{
        szOID_ORGANIZATION_NAME, CertGetNameStringW, CERT_NAME_ATTR_TYPE,
    };
    use windows::Win32::Security::WinTrust::{
        WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
        WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
        WTD_CHOICE_FILE, WTD_REVOCATION_CHECK_NONE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE,
        WTD_STATEACTION_VERIFY, WTD_UI_NONE,
    };

    /// `TRUST_E_NOSIGNATURE`: no signature at all.
    const TRUST_E_NOSIGNATURE: i32 = 0x800B_0100_u32 as i32;
    /// `TRUST_E_BAD_DIGEST`: signed, but the bytes changed after signing.
    const TRUST_E_BAD_DIGEST: i32 = 0x8009_6010_u32 as i32;

    /// The organization named by the leaf certificate of `path`'s verified signature.
    /// Errors read as a sentence after the file name.
    pub(super) fn verified_signer_org(path: &Path) -> Result<String, String> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut file = WINTRUST_FILE_INFO {
            cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
            pcwszFilePath: PCWSTR(wide.as_ptr()),
            ..Default::default()
        };
        let mut data = WINTRUST_DATA {
            cbStruct: size_of::<WINTRUST_DATA>() as u32,
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
            dwStateAction: WTD_STATEACTION_VERIFY,
            dwProvFlags: WTD_REVOCATION_CHECK_NONE,
            ..Default::default()
        };
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        // SAFETY: `data` and the `file` / `wide` buffers it points at outlive both calls;
        // the state the verify call opens is closed below whatever the outcome.
        let status = unsafe {
            WinVerifyTrust(
                HWND::default(),
                &mut action,
                (&mut data as *mut WINTRUST_DATA).cast::<c_void>(),
            )
        };
        let result = match status {
            0 => signer_org(data.hWVTStateData),
            TRUST_E_NOSIGNATURE => Err("is not signed, so it was not run".into()),
            TRUST_E_BAD_DIGEST => Err(
                "doesn't match its signature (it was changed after signing), so it was not run"
                    .into(),
            ),
            code => Err(format!(
                "has a signature Windows doesn't trust (error 0x{:08X}), so it was not run",
                code as u32
            )),
        };
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        // SAFETY: as above; closing releases the state the verify call allocated.
        unsafe {
            WinVerifyTrust(
                HWND::default(),
                &mut action,
                (&mut data as *mut WINTRUST_DATA).cast::<c_void>(),
            );
        }
        result
    }

    /// Organization (`O=`) of the signing certificate held by a successful verify's state.
    fn signer_org(state: HANDLE) -> Result<String, String> {
        const NO_SIGNER: &str = "has no signer certificate, so it was not run";
        // SAFETY: `state` comes from a successful `WTD_STATEACTION_VERIFY` and is still open;
        // every pointer is null-checked before it is read.
        unsafe {
            let prov = WTHelperProvDataFromStateData(state);
            if prov.is_null() {
                return Err(NO_SIGNER.into());
            }
            let signer = WTHelperGetProvSignerFromChain(prov, 0, false, 0);
            if signer.is_null() || (*signer).csCertChain == 0 || (*signer).pasCertChain.is_null() {
                return Err(NO_SIGNER.into());
            }
            let cert = (*(*signer).pasCertChain).pCert;
            if cert.is_null() {
                return Err(NO_SIGNER.into());
            }
            let mut buf = [0u16; 256];
            let len = CertGetNameStringW(
                cert,
                CERT_NAME_ATTR_TYPE,
                0,
                Some(szOID_ORGANIZATION_NAME.0.cast::<c_void>()),
                Some(&mut buf),
            ) as usize;
            // `len` counts the trailing NUL; 1 means the certificate names no organization.
            Ok(String::from_utf16_lossy(&buf[..len.saturating_sub(1)]))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// A Microsoft-signed DLL the repo already ships (see `resources/vc140/README.md`).
    fn signed_dll() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/vc140/vcruntime140.dll")
    }

    fn temp_copy(tag: &str, bytes: &[u8]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ogs-authenticode-{tag}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vc_redist.x64.exe");
        fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn microsoft_signed_file_passes() {
        check_publisher(&signed_dll(), "Microsoft Corporation").unwrap();
    }

    #[test]
    fn another_publisher_is_refused() {
        let err = check_publisher(&signed_dll(), "Someone Else").unwrap_err();
        assert!(
            err.contains("is signed by \"Microsoft Corporation\", not \"Someone Else\""),
            "{err}"
        );
    }

    #[test]
    fn unsigned_file_is_refused() {
        let path = temp_copy("unsigned", b"MZ not really a program");
        let err = check_publisher(&path, "Microsoft Corporation").unwrap_err();
        assert!(err.starts_with("vc_redist.x64.exe "), "{err}");
        assert!(err.contains("not run"), "{err}");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn changed_signed_file_is_refused() {
        let mut bytes = fs::read(signed_dll()).unwrap();
        // A byte in the code, well inside what the signature covers.
        let mid = bytes.len() / 3;
        bytes[mid] ^= 0xFF;
        let path = temp_copy("tampered", &bytes);
        let err = check_publisher(&path, "Microsoft Corporation").unwrap_err();
        assert!(err.contains("not run"), "{err}");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
