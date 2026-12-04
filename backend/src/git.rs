//! Every git run the app makes: custom nodes (managed and Official Blueprint ones) cloned
//! at a pinned commit, and reading which commit a node folder is at.
//!
//! git is run so it can never wait on a person, or wait forever:
//! - no prompts: `GIT_TERMINAL_PROMPT=0`, an empty askpass, credential helpers turned off
//!   (Git for Windows ships a sign-in window as its helper) and Git Credential Manager
//!   told not to ask. A repo that wants a sign-in fails instead of popping one up;
//! - https only, also for anything git is redirected to;
//! - a transfer that stalls is dropped, and every run has a timeout on top of the job's
//!   own Pause / Cancel;
//! - `--` goes before every URL and path, so none of them can be read as an option.

use crate::download;
use crate::process_cmd;
use std::fs;
use std::io;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

/// Longest a clone or fetch may run. A stalled transfer is dropped much sooner (see
/// [`HARDENING`]); this caps a slow one.
const NETWORK_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// Longest a local command (checkout, reset) may run.
const LOCAL_TIMEOUT: Duration = Duration::from_secs(2 * 60);

/// Longest reading a folder's commit may take. It runs while listing pin status, outside
/// any job, so it cannot be cancelled and must stay short.
const HEAD_TIMEOUT: Duration = Duration::from_secs(30);

/// `-c` settings for every run (see the module docs).
const HARDENING: &[&str] = &[
    // An empty value clears the helper list, including the system one.
    "credential.helper=",
    "core.askPass=",
    "protocol.allow=never",
    "protocol.https.allow=always",
    // Give up when fewer than 1 KB/s arrives for a minute.
    "http.lowSpeedLimit=1000",
    "http.lowSpeedTime=60",
];

/// Environment for every run (see the module docs).
const HARDENING_ENV: &[(&str, &str)] = &[
    ("GIT_TERMINAL_PROMPT", "0"),
    // Empty: git skips askpass programs (also `SSH_ASKPASS`) instead of running one.
    ("GIT_ASKPASS", ""),
    ("GCM_INTERACTIVE", "never"),
];

/// A hardened `git` with `extra_config` (`key=value`) added to [`HARDENING`].
fn command(extra_config: &[&str]) -> Command {
    let mut cmd = process_cmd::new("git");
    for setting in HARDENING.iter().chain(extra_config) {
        cmd.args(["-c", setting]);
    }
    cmd.envs(HARDENING_ENV.iter().copied()).stdin(Stdio::null());
    cmd
}

/// Whether `commit` is a full 40-digit commit SHA. A branch, tag or short SHA is not a pin.
pub(crate) fn is_commit_sha(commit: &str) -> bool {
    commit.len() == 40 && commit.chars().all(|c| c.is_ascii_hexdigit())
}

/// Check that `repo` is a plain `https://` URL with a host.
///
/// # Errors
/// Any other scheme (`ssh`, `file`, git's `ext::` helper…), a URL that does not parse, one
/// carrying a user name or password, or one with spaces or control characters.
pub(crate) fn check_repo_url(repo: &str) -> Result<(), String> {
    let bad = || format!("custom node repo must be a plain https:// URL: {repo:?}");
    if repo.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(bad());
    }
    let url = url::Url::parse(repo).map_err(|_| bad())?;
    if url.scheme() != "https"
        || url.host_str().is_none_or(str::is_empty)
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(bad());
    }
    Ok(())
}

/// Run hardened git with `args` in `dir`, killed after `timeout` or when the current job
/// is paused or cancelled.
fn run(
    dir: Option<&Path>,
    args: &[&str],
    timeout: Duration,
    extra_config: &[&str],
) -> Result<Output, String> {
    let verb = args.first().copied().unwrap_or("git");
    let mut cmd = command(extra_config);
    if let Some(dir) = dir {
        cmd.current_dir(dir);
    }
    cmd.args(args);
    let out = download::run_output_timed(&mut cmd, timeout).map_err(|e| match e.kind() {
        // Stopped by the job's Pause or Cancel (or a data-folder move): say so, typed.
        io::ErrorKind::Interrupted if download::stop_reason(&e).is_some() => e.to_string(),
        io::ErrorKind::NotFound => "git is not installed".to_string(),
        io::ErrorKind::TimedOut => format!(
            "git {verb} timed out after {} minutes",
            timeout.as_secs().div_ceil(60)
        ),
        _ => format!("git {verb} failed: {e}"),
    })?;
    if !out.status.success() {
        return Err(format!("git {verb} failed: {}", last_line(&out.stderr)));
    }
    Ok(out)
}

/// The last non-empty line git printed (its error), or the exit code's stand-in.
fn last_line(stderr: &[u8]) -> String {
    String::from_utf8_lossy(stderr)
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .unwrap_or("no details")
        .to_string()
}

/// Clone `repo` into `dest` (replaced when it exists) and check out exactly `commit`.
/// git checks the files against the commit itself, so the SHA pins the bytes.
///
/// A failed or stopped clone is removed, so a retry starts clean and nothing half-done is
/// left for ComfyUI to import.
///
/// # Errors
/// When `repo` is not an https URL or `commit` not a full SHA, git is missing, times out,
/// fails, or the job is paused or cancelled.
pub(crate) fn clone_at_commit(repo: &str, commit: &str, dest: &Path) -> Result<(), String> {
    check_repo_url(repo)?;
    clone_at_commit_with(repo, commit, dest, &[])
}

/// [`clone_at_commit`] without the URL check, with extra `-c` settings (tests allow the
/// `file` protocol to clone a local fixture).
fn clone_at_commit_with(
    repo: &str,
    commit: &str,
    dest: &Path,
    extra_config: &[&str],
) -> Result<(), String> {
    if !is_commit_sha(commit) {
        return Err(format!("not a full commit SHA: {commit:?}"));
    }
    if dest.exists() {
        fs::remove_dir_all(dest).map_err(|e| e.to_string())?;
    }
    let dest_arg = dest
        .to_str()
        .ok_or("custom node folder path is not valid UTF-8")?;
    let result = (|| {
        run(
            None,
            &["clone", "--no-checkout", "--", repo, dest_arg],
            NETWORK_TIMEOUT,
            extra_config,
        )?;
        let shallow = ["fetch", "--depth", "1", "--", "origin", commit];
        if run(Some(dest), &shallow, NETWORK_TIMEOUT, extra_config).is_err() {
            let full = ["fetch", "--", "origin", commit];
            run(Some(dest), &full, NETWORK_TIMEOUT, extra_config)?;
        }
        // The trailing `--` makes git read `commit` as a revision, never a path.
        let checkout = ["checkout", "--force", commit, "--"];
        if run(Some(dest), &checkout, LOCAL_TIMEOUT, extra_config).is_err() {
            let reset = ["reset", "--hard", commit, "--"];
            run(Some(dest), &reset, LOCAL_TIMEOUT, extra_config)?;
        }
        Ok::<(), String>(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(dest);
    }
    result
}

/// The full commit SHA checked out in `repo`.
///
/// # Errors
/// When git is missing, times out, or `repo` is not a git checkout.
pub(crate) fn head_sha(repo: &Path) -> Result<String, String> {
    let mut cmd = command(&[]);
    cmd.current_dir(repo).args(["rev-parse", "HEAD"]);
    let out = process_cmd::output_timed(cmd, HEAD_TIMEOUT)
        .map_err(|e| format!("git rev-parse failed: {e}"))?;
    if !out.status.success() {
        return Err("git rev-parse failed".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;
    use std::path::PathBuf;

    #[test]
    fn only_full_shas_are_pins() {
        assert!(is_commit_sha(&"a".repeat(40)));
        assert!(is_commit_sha("C522C43B15618A4D5C92B2500105EE2A65527F95"));
        for not_a_pin in [
            "",
            "main",
            "HEAD",
            "c522c43",
            &"a".repeat(39),
            &"a".repeat(41),
            &"g".repeat(40),
            &format!("--{}", "a".repeat(38)),
        ] {
            assert!(!is_commit_sha(not_a_pin), "{not_a_pin:?}");
        }
    }

    #[test]
    fn only_plain_https_repos_are_accepted() {
        assert!(check_repo_url("https://github.com/ssitu/ComfyUI_UltimateSDUpscale.git").is_ok());
        assert!(check_repo_url("https://example.com/x").is_ok());
        for bad in [
            "",
            "http://github.com/a/b.git",
            "git@github.com:a/b.git",
            "ssh://git@github.com/a/b.git",
            "file:///C:/Users/me/repo",
            "ext::sh -c touch% /tmp/pwned",
            "--upload-pack=calc.exe",
            "-uhttps://github.com/a/b.git",
            "https://user:token@github.com/a/b.git",
            "https://github.com/a b.git",
            "https://github.com/a/b.git\n",
            "C:\\repos\\x",
        ] {
            assert!(check_repo_url(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn every_git_run_is_non_interactive_and_https_only() {
        let cmd = command(&[]);
        let args: Vec<&OsStr> = cmd.get_args().collect();
        for setting in HARDENING {
            assert!(
                args.windows(2)
                    .any(|w| w[0] == "-c" && w[1] == OsStr::new(setting)),
                "missing -c {setting}"
            );
        }
        for want in ["credential.helper=", "protocol.allow=never"] {
            assert!(HARDENING.contains(&want), "{want}");
        }
        let envs: Vec<(&OsStr, Option<&OsStr>)> = cmd.get_envs().collect();
        for (key, value) in [
            ("GIT_TERMINAL_PROMPT", "0"),
            ("GIT_ASKPASS", ""),
            ("GCM_INTERACTIVE", "never"),
        ] {
            assert!(
                envs.contains(&(OsStr::new(key), Some(OsStr::new(value)))),
                "missing {key}={value}"
            );
        }
    }

    #[test]
    fn a_bad_pin_never_runs_git() {
        let dest = std::env::temp_dir().join("ogs-git-never-created");
        let sha = "a".repeat(40);
        assert!(clone_at_commit("file:///tmp/x", &sha, &dest).is_err());
        assert!(clone_at_commit("https://example.com/x.git", "main", &dest).is_err());
        assert!(!dest.exists());
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("ogs-git-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Plain git for building fixtures (not the hardened runner under test).
    fn fixture_git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .current_dir(dir)
            .args([
                "-c",
                "user.name=OGS Test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            last_line(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    #[test]
    fn clones_exactly_the_pinned_commit_not_the_tip() {
        if Command::new("git").arg("--version").output().is_err() {
            eprintln!("git not installed; skipping");
            return;
        }
        let root = temp_dir("clone");
        let src = root.join("src");
        fs::create_dir_all(&src).unwrap();
        fixture_git(&src, &["init", "-q"]);
        fs::write(src.join("node.py"), "pinned = True\n").unwrap();
        fixture_git(&src, &["add", "node.py"]);
        fixture_git(&src, &["commit", "-q", "-m", "pinned"]);
        let pinned = fixture_git(&src, &["rev-parse", "HEAD"]);
        fs::write(src.join("node.py"), "pinned = False\n").unwrap();
        fixture_git(&src, &["commit", "-q", "-am", "tip"]);

        let dest = root.join("custom_nodes").join("node");
        let allow_file = ["protocol.file.allow=always"];
        clone_at_commit_with(src.to_str().unwrap(), &pinned, &dest, &allow_file).unwrap();
        assert_eq!(head_sha(&dest).unwrap(), pinned);
        // `trim_end`: git may check the file out with CRLF (core.autocrlf on Windows).
        assert_eq!(
            fs::read_to_string(dest.join("node.py")).unwrap().trim_end(),
            "pinned = True"
        );

        // A commit the repo doesn't have fails and leaves nothing behind.
        let missing = "0123456789abcdef0123456789abcdef01234567";
        assert!(clone_at_commit_with(src.to_str().unwrap(), missing, &dest, &allow_file).is_err());
        assert!(!dest.exists());

        // Without the test-only setting, https-only blocks the local repo.
        assert!(clone_at_commit_with(src.to_str().unwrap(), &pinned, &dest, &[]).is_err());
        assert!(!dest.exists());
        let _ = fs::remove_dir_all(&root);
    }
}
