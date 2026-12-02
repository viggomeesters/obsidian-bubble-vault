//! End-to-end tests for `bvault check` and `bvault fix` on throwaway vaults.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn vault(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-check-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(vault: &Path, rel: &str, text: &str) {
    let path = vault.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn bvault(vault: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bvault"))
        .args(args)
        .args(["--vault", vault.to_str().unwrap(), "--today", "2026-12-02"])
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).to_string()
}

#[test]
fn fix_all_applies_only_auto_fixes() {
    let v = vault("all");
    write(&v, "dossiers/old-house/README.md", "x\n");
    fs::create_dir_all(v.join("empty/inner")).unwrap();
    write(&v, "empty/inner/.DS_Store", "");
    write(&v, "inbox/loose.md", "t\n");

    let check = stdout(&bvault(&v, &["check"]));
    assert!(check.contains("empty-folder:empty  "), "{check}");
    assert!(
        check.contains("stray-file-in-area-root:inbox/loose.md"),
        "{check}"
    );

    let out = bvault(&v, &["fix", "--all"]);
    assert!(out.status.success(), "{out:?}");
    assert!(v.join("dossiers/old-house/old-house.md").exists());
    assert!(!v.join("empty").exists());
    // A report-mode finding is left for the user.
    assert!(v.join("inbox/loose.md").exists());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn rename_with_links_needs_consent() {
    let v = vault("links");
    write(&v, "dossiers/Plan-B/Plan-B.md", "# P\n");
    write(
        &v,
        "inbox/inbox.md",
        "see [[dossiers/Plan-B/Plan-B|plan]]\n",
    );

    let refused = bvault(&v, &["fix", "name-case:dossiers/Plan-B"]);
    assert!(!refused.status.success());
    assert!(v.join("dossiers/Plan-B/Plan-B.md").exists());

    let out = bvault(&v, &["fix", "name-case:dossiers/Plan-B", "--with-links"]);
    assert!(out.status.success(), "{out:?}");
    assert!(v.join("dossiers/plan-b/plan-b.md").exists());
    let inbox = fs::read_to_string(v.join("inbox/inbox.md")).unwrap();
    assert_eq!(inbox, "see [[dossiers/plan-b/plan-b|plan]]\n");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn json_lists_findings_with_fixes() {
    let v = vault("json");
    write(&v, "inbox/loose.md", "t\n");
    let out = bvault(&v, &["check", "--json"]);
    let list: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let first = &list[0];
    assert_eq!(first["rule"], "stray-file-in-area-root");
    assert_eq!(first["auto"], false);
    assert_eq!(first["fix"][0]["op"], "rename");
    assert_eq!(
        first["fix"][0]["to"],
        "inbox/20261202-loose/20261202-loose.md"
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn folder_rename_updates_attachment_links() {
    let v = vault("attach");
    write(&v, "dossiers/Plan-C/Plan-C.md", "# P\n");
    write(&v, "dossiers/Plan-C/map.png", "png");
    write(
        &v,
        "inbox/inbox.md",
        "![[dossiers/Plan-C/map.png]] [[plan-c]]\n",
    );
    let out = bvault(&v, &["fix", "name-case:dossiers/Plan-C", "--with-links"]);
    assert!(out.status.success(), "{out:?}");
    let inbox = fs::read_to_string(v.join("inbox/inbox.md")).unwrap();
    assert_eq!(inbox, "![[dossiers/plan-c/map.png]] [[plan-c]]\n");
    fs::remove_dir_all(&v).unwrap();
}

#[cfg(unix)]
#[test]
fn symlinked_notes_are_not_read_or_written() {
    let v = vault("symlink");
    let outside = vault("symlink-outside");
    write(&outside, "secret.md", "[[a|b]]\n");
    fs::create_dir_all(v.join("dossiers/x")).unwrap();
    write(&v, "dossiers/x/x.md", "# X\n");
    std::os::unix::fs::symlink(outside.join("secret.md"), v.join("dossiers/x/link.md")).unwrap();
    let check = stdout(&bvault(&v, &["check"]));
    assert!(!check.contains("link-style:dossiers/x/link.md"), "{check}");
    fs::remove_dir_all(&v).unwrap();
    fs::remove_dir_all(&outside).unwrap();
}
