//! Zip download helpers (GitHub codeload archives, Manager wheels).

use crate::download::{self, StepError};
use crate::safe_path;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use tauri::AppHandle;
use zip::ZipArchive;

/// Parse `https://github.com/{owner}/{repo}.git` (or without `.git`) → (owner, repo).
pub fn github_owner_repo(repo_url: &str) -> Result<(String, String), String> {
    let url = repo_url
        .trim()
        .trim_end_matches('/')
        .trim_end_matches(".git");
    let rest = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("http://github.com/"))
        .or_else(|| url.strip_prefix("git@github.com:"))
        .ok_or_else(|| format!("not a GitHub repo URL: {repo_url}"))?;
    let mut parts = rest.split('/');
    let owner = parts
        .next()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("missing GitHub owner in {repo_url}"))?;
    let repo = parts
        .next()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("missing GitHub repo in {repo_url}"))?;
    if parts.next().is_some() {
        return Err(format!("unexpected GitHub URL shape: {repo_url}"));
    }
    Ok((owner.to_string(), repo.to_string()))
}

/// Codeload zip for an exact commit SHA.
pub fn github_commit_zip_url(repo_url: &str, commit: &str) -> Result<String, String> {
    let (owner, repo) = github_owner_repo(repo_url)?;
    Ok(format!(
        "https://codeload.github.com/{owner}/{repo}/zip/{commit}"
    ))
}

/// Extract a zip file into `dest_dir` (created if needed). Stops between entries when the
/// current job is paused or cancelled.
///
/// The whole zip is refused, before anything is written, when its two copies of the entry
/// list disagree (each entry's local header against the central directory: the "zip
/// cloaking" trick, where one reader sees different files from another). An entry is
/// refused when its name could land outside `dest_dir` (the same check as the ComfyUI 7z,
/// [`safe_path::safe_relative_path`]) or when it is a symlink. The pinned GitHub zips have
/// none of these.
///
/// # Errors
/// [`StepError::Paused`] / [`StepError::Cancelled`] when the job is stopped, otherwise a
/// failed read or write, or a zip refused for one of the reasons above.
pub fn extract_zip(zip_path: &Path, dest_dir: &Path) -> Result<(), StepError> {
    let control = download::current_control();
    fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let file = File::open(zip_path).map_err(|e| format!("open zip {}: {e}", zip_path.display()))?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| format!("read zip {}: {e}", zip_path.display()))?;
    // `by_index` reads names and sizes from the central directory only; zip checks them
    // against each local header only when asked.
    archive
        .validate_header_consistency()
        .map_err(|e| format!("zip {}: {e}", zip_path.display()))?;
    for i in 0..archive.len() {
        control.check()?;
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("zip entry {i}: {e}"))?;
        let name = entry.name().map_err(|e| format!("zip entry {i}: {e}"))?;
        let rel = safe_path::safe_relative_path(name.trim_end_matches(['/', '\\']))
            .map_err(|_| format!("zip entry would land outside the install folder: {name:?}"))?;
        if entry.is_symlink() {
            return Err(format!("zip entry is a symlink: {name:?}").into());
        }
        let out = dest_dir.join(&rel);
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut outfile = File::create(&out).map_err(|e| e.to_string())?;
        io::copy(&mut entry, &mut outfile).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// First top-level directory inside `dir` (GitHub zip root).
pub fn single_top_level_dir(dir: &Path) -> Result<PathBuf, String> {
    let mut dirs = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.is_dir() {
            dirs.push(path);
        }
    }
    match dirs.len() {
        1 => Ok(dirs.remove(0)),
        0 => Err(format!("zip extract empty: {}", dir.display())),
        _ => Err(format!(
            "zip extract has multiple roots under {}",
            dir.display()
        )),
    }
}

/// Download a zip URL, check it against `sha256`, and extract into `extract_to`.
///
/// # Errors
/// [`StepError::Paused`] / [`StepError::Cancelled`] when the job is stopped during the
/// download or the unpack; [`StepError::Failed`] otherwise, including a zip whose hash
/// doesn't match (it is deleted, never unpacked).
pub fn download_and_extract_zip(
    app: &AppHandle,
    url: &str,
    sha256: &str,
    zip_dest: &Path,
    extract_to: &Path,
) -> Result<(), StepError> {
    if let Some(parent) = zip_dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    if extract_to.exists() {
        fs::remove_dir_all(extract_to).map_err(|e| e.to_string())?;
    }
    fs::create_dir_all(extract_to).map_err(|e| e.to_string())?;
    download::download_file(app, url, zip_dest, Some(sha256))?;
    extract_zip(zip_dest, extract_to)?;
    let _ = fs::remove_file(zip_dest);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_github_https_and_ssh() {
        assert_eq!(
            github_owner_repo("https://github.com/ssitu/ComfyUI_UltimateSDUpscale.git").unwrap(),
            ("ssitu".into(), "ComfyUI_UltimateSDUpscale".into())
        );
        assert_eq!(
            github_owner_repo("https://github.com/cubiq/ComfyUI_IPAdapter_plus").unwrap(),
            ("cubiq".into(), "ComfyUI_IPAdapter_plus".into())
        );
        assert_eq!(
            github_owner_repo("git@github.com:1038lab/ComfyUI-QwenVL.git").unwrap(),
            ("1038lab".into(), "ComfyUI-QwenVL".into())
        );
    }

    fn write_zip(path: &Path, files: &[(&str, &[u8])]) {
        use std::io::Write;
        use zip::write::SimpleFileOptions;
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, body) in files {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(body).unwrap();
        }
        zip.finish().unwrap();
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ogs-zip-{tag}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Byte offset of the first central directory header (`PK\x01\x02`).
    fn central_header(bytes: &[u8]) -> usize {
        bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap()
    }

    #[test]
    fn extracts_deflated_entries() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;
        let dir = temp_dir("deflate");
        let zip_path = dir.join("node.zip");
        let body = "print('hello')\n".repeat(200);
        let mut zip = zip::ZipWriter::new(File::create(&zip_path).unwrap());
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.add_directory("node/", opts).unwrap();
        zip.start_file("node/a.py", opts).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
        zip.finish().unwrap();
        assert!(
            fs::metadata(&zip_path).unwrap().len() < body.len() as u64,
            "the entry really is compressed"
        );

        let out = dir.join("out");
        extract_zip(&zip_path, &out).unwrap();
        assert_eq!(
            fs::read_to_string(out.join("node").join("a.py")).unwrap(),
            body
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_a_zip_whose_local_and_central_names_differ() {
        let dir = temp_dir("cloak");
        let zip_path = dir.join("node.zip");
        write_zip(&zip_path, &[("node/a.py", b"a"), ("node/b.py", b"b")]);
        // The central directory lists `node/c.py`; the local header still says `node/a.py`.
        let mut bytes = fs::read(&zip_path).unwrap();
        let name = central_header(&bytes) + 46;
        assert_eq!(&bytes[name..name + 9], b"node/a.py");
        bytes[name..name + 9].copy_from_slice(b"node/c.py");
        fs::write(&zip_path, bytes).unwrap();

        let out = dir.join("out");
        let err = extract_zip(&zip_path, &out).unwrap_err();
        assert!(
            err.to_string().contains("header inconsistency"),
            "unexpected error: {err}"
        );
        assert!(!out.join("node").exists(), "nothing unpacked");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_an_entry_that_would_land_outside_the_folder() {
        let dir = temp_dir("traversal");
        let zip_path = dir.join("node.zip");
        write_zip(&zip_path, &[("aa/evil.py", b"evil")]);
        // Rename the entry in both headers, so the zip is consistent but escapes `out`.
        let mut bytes = fs::read(&zip_path).unwrap();
        let mut renamed = 0;
        while let Some(at) = bytes.windows(10).position(|w| w == b"aa/evil.py") {
            bytes[at..at + 10].copy_from_slice(b"../evil.py");
            renamed += 1;
        }
        assert_eq!(renamed, 2, "local header and central directory");
        fs::write(&zip_path, bytes).unwrap();

        let out = dir.join("out");
        let err = extract_zip(&zip_path, &out).unwrap_err();
        assert!(
            err.to_string().contains("outside the install folder"),
            "unexpected error: {err}"
        );
        assert!(!dir.join("evil.py").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_a_symlink_entry() {
        use zip::write::SimpleFileOptions;
        let dir = temp_dir("symlink");
        let zip_path = dir.join("node.zip");
        let mut zip = zip::ZipWriter::new(File::create(&zip_path).unwrap());
        zip.add_symlink("node/link", "../../outside", SimpleFileOptions::default())
            .unwrap();
        zip.finish().unwrap();

        let out = dir.join("out");
        let err = extract_zip(&zip_path, &out).unwrap_err();
        assert!(
            err.to_string().contains("symlink"),
            "unexpected error: {err}"
        );
        assert!(!out.join("node").join("link").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_stops_when_the_job_is_paused_or_cancelled() {
        let dir = temp_dir("stop");
        let zip_path = dir.join("node.zip");
        write_zip(&zip_path, &[("node/a.py", b"a"), ("node/b.py", b"b")]);

        let out = dir.join("out");
        extract_zip(&zip_path, &out).unwrap();
        assert_eq!(fs::read(out.join("node").join("b.py")).unwrap(), b"b");

        for (stop, want) in [
            (
                download::JobControl::pause as fn(&download::JobControl),
                StepError::Paused,
            ),
            (download::JobControl::cancel, StepError::Cancelled),
        ] {
            let control = download::JobControl::new();
            stop(&control);
            let out = dir.join(format!("stopped-{want}"));
            let err = download::with_control(&control, || extract_zip(&zip_path, &out));
            assert_eq!(err, Err(want));
            assert!(
                !out.join("node").exists(),
                "nothing unpacked after the stop"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn codeload_url() {
        let url = github_commit_zip_url(
            "https://github.com/ssitu/ComfyUI_UltimateSDUpscale.git",
            "a5547db9e1d07d3318bb21e9e9c474f4c1e9c8df",
        )
        .unwrap();
        assert_eq!(
            url,
            "https://codeload.github.com/ssitu/ComfyUI_UltimateSDUpscale/zip/a5547db9e1d07d3318bb21e9e9c474f4c1e9c8df"
        );
    }
}
