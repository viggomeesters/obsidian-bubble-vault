//! `check --changed-since <rev>`: the vault-relative files that git sees as
//! changed or added since a revision, including uncommitted and untracked
//! files. Deleted files are left out.

use std::path::Path;
use std::process::Command;

/// The files in `vault` changed or added since `rev`, relative to the
/// vault root and sorted. Fails when `vault` is not in a git work tree or
/// `rev` is not a revision.
pub(crate) fn changed_since(vault: &Path, rev: &str) -> Result<Vec<String>, String> {
    if rev.starts_with('-') {
        return Err(format!("--changed-since needs a git revision, not {rev:?}"));
    }
    let inside = git(vault, &["rev-parse", "--is-inside-work-tree"])
        .map_err(|e| format!("--changed-since needs a git repository: {e}"))?;
    if inside.trim() != "true" {
        return Err("--changed-since needs a git work tree".into());
    }
    let commit = format!("{rev}^{{commit}}");
    git(vault, &["rev-parse", "--verify", "--quiet", &commit])
        .map_err(|_| format!("--changed-since: unknown git revision {rev:?}"))?;
    // Paths relative to the vault (`--relative`), renames as delete plus
    // add, deletions left out.
    let diff = git(
        vault,
        &[
            "diff",
            "--name-only",
            "-z",
            "--relative",
            "--no-renames",
            "--diff-filter=d",
            rev,
            "--",
        ],
    )?;
    let untracked = git(
        vault,
        &[
            "ls-files",
            "-z",
            "--others",
            "--exclude-standard",
            "--",
            ".",
        ],
    )?;
    let mut paths: Vec<String> = diff
        .split('\0')
        .chain(untracked.split('\0'))
        .filter(|p| !p.is_empty())
        .filter(|p| std::fs::symlink_metadata(vault.join(p)).is_ok())
        .map(str::to_string)
        .collect();
    paths.sort();
    paths.dedup();
    Ok(paths)
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "core.quotePath=false"])
        .args(args)
        .output()
        .map_err(|e| format!("could not run git: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(err.trim().to_string());
    }
    String::from_utf8(out.stdout).map_err(|_| "git printed a path that is not UTF-8".to_string())
}
