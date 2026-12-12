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
fn fix_all_works_through_several_fixes_per_note_in_rounds() {
    let v = vault("rounds");
    write(
        &v,
        ".bubble-vault/profile.toml",
        "[rules]\nbubble-malformed = \"fix\"\n",
    );
    let day = "> [!activity-day|2026-12-02] Wednesday 2 December 2026";
    let bubble = "> [!activity-message|human] Alex\n> Hi.\n>\n> *14:05 · Alex · Add Bubble*";
    let note = format!(
        "# N\n\n## Activity\n\n{day}\n\n{bubble}\n\n{day}\n\n{bubble}\n\n{day}\n\n{bubble}\n"
    );
    let clean = format!("# N\n\n## Activity\n\n{day}\n\n{bubble}\n\n{bubble}\n\n{bubble}\n");
    for n in ["a", "b", "c"] {
        write(&v, &format!("inbox/{n}.md"), &note);
    }
    // Two repeats in a row: fixing the first moves the second onto its line.
    let twice = format!("# N\n\n## Activity\n\n{day}\n\n{bubble}\n\n{day}\n\n{day}\n\n{bubble}\n");
    write(&v, "inbox/d.md", &twice);
    let out = bvault(&v, &["fix", "--all"]);
    assert!(out.status.success(), "{out:?}");
    assert!(stdout(&out).contains("8 fixed, 0 skipped"), "{out:?}");
    for n in ["a", "b", "c"] {
        assert_eq!(
            fs::read_to_string(v.join(format!("inbox/{n}.md"))).unwrap(),
            clean
        );
    }
    assert_eq!(
        fs::read_to_string(v.join("inbox/d.md")).unwrap(),
        format!("# N\n\n## Activity\n\n{day}\n\n{bubble}\n\n{bubble}\n")
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn fix_all_with_a_rule_and_a_folder_applies_only_those() {
    let v = vault("rule");
    let note = "---\ntype: note\nrequest_sha256: ab\n---\n\n# N\n\n## Activity\n";
    for dir in ["dossiers/a", "dossiers/b"] {
        for n in ["20261201-x", "20261202-y"] {
            write(&v, &format!("{dir}/{n}/{n}.md"), note);
        }
    }
    write(&v, "dossiers/a/README.md", "x\n");
    // A rule in report mode, kept to one folder.
    let out = bvault(
        &v,
        &[
            "fix",
            "--all",
            "--rule",
            "event-legacy",
            "--folder",
            "dossiers/a",
        ],
    );
    assert!(out.status.success(), "{out:?}");
    assert!(stdout(&out).contains("2 fixed, 0 skipped"), "{out:?}");
    let read = |p: &str| fs::read_to_string(v.join(p)).unwrap();
    assert!(!read("dossiers/a/20261201-x/20261201-x.md").contains("request_sha256"));
    assert!(read("dossiers/b/20261201-x/20261201-x.md").contains("request_sha256"));
    // Other auto fixes stay out of it.
    assert!(v.join("dossiers/a/README.md").exists());
    let bad = bvault(&v, &["fix", "--all", "--rule", "no-such-rule"]);
    assert!(!bad.status.success());
    let mixed = bvault(&v, &["fix", "event-legacy:x", "--rule", "event-legacy"]);
    assert!(!mixed.status.success());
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
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["schema"], "bubble-vault.check.v1");
    let first = &report["findings"][0];
    assert_eq!(first["severity"], "warning");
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

/// The JSON in `docs/fixtures/check.json` is exactly what `check --json`
/// prints for this vault, so the documented schema cannot drift.
#[test]
fn json_matches_the_documented_fixture() {
    let v = vault("fixture");
    write(&v, "inbox/loose.md", "t\n");
    fs::create_dir_all(v.join("dossiers/old")).unwrap();
    let out = bvault(&v, &["check", "--json"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let got: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let fixture = include_str!("../../../docs/fixtures/check.json");
    let want: serde_json::Value = serde_json::from_str(fixture).unwrap();
    assert_eq!(got, want, "{}", serde_json::to_string_pretty(&got).unwrap());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn exit_codes_and_scope() {
    let v = vault("scope");
    write(&v, "inbox/loose.md", "t\n");
    fs::create_dir_all(v.join("dossiers/old")).unwrap();
    write(&v, "dossiers/house/house.md", "# House\n");
    write(
        &v,
        "dossiers/house/house",
        "an attachment without extension\n",
    );

    // Findings anywhere: exit 1.
    assert_eq!(bvault(&v, &["check"]).status.code(), Some(1));
    // Only the inbox: its finding counts, the empty folder does not.
    let out = bvault(&v, &["check", "--json", "--folder", "inbox"]);
    assert_eq!(out.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let rules: Vec<&str> = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["rule"].as_str().unwrap())
        .collect();
    assert_eq!(rules, ["stray-file-in-area-root"]);
    assert_eq!(report["checked"], 2);
    // Several paths, one of them clean, the other with a finding.
    let out = bvault(
        &v,
        &[
            "check",
            "--paths",
            "dossiers/old",
            "inbox/loose.md",
            "--json",
        ],
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["findings"].as_array().unwrap().len(), 2, "{report}");
    // A clean path: exit 0. `dossiers/house/house.md` has a finding and
    // starts with the same text, but is not inside the given path.
    let out = bvault(&v, &["check", "--paths", "dossiers/house/house"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    // Errors: exit 2, also with --json (then as JSON on stdout).
    let out = bvault(&v, &["check", "--paths", "nowhere", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    let error: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(error["schema"], "bubble-vault.error.v1");
    assert_eq!(
        bvault(&v, &["check", "--paths", "../x"]).status.code(),
        Some(2)
    );
    assert_eq!(bvault(&v, &["frobnicate"]).status.code(), Some(2));
    for whole in [".", "./"] {
        let out = bvault(&v, &["check", "--folder", whole]);
        assert_eq!(out.status.code(), Some(2), "{whole}: {out:?}");
    }
    let out = bvault(&v, &["fix", "empty-folder:dossiers/old", "--stdin"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(v.join("dossiers/old").exists());
    fs::remove_dir_all(&v).unwrap();
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

#[test]
fn changed_since_checks_only_changed_files() {
    let v = vault("changed");
    // No git repository yet: an error.
    let out = bvault(&v, &["check", "--changed-since", "HEAD"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("git repository"),
        "{out:?}"
    );

    write(&v, "inbox/old.md", "t\n");
    write(&v, "inbox/gone.md", "t\n");
    write(&v, "dossiers/house/house.md", "# House\n");
    git(&v, &["init", "-q"]);
    git(&v, &["add", "-A"]);
    git(&v, &["commit", "-q", "-m", "start"]);

    // Nothing changed: nothing checked, even though the vault has findings.
    let out = bvault(&v, &["check", "--changed-since", "HEAD", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["checked"], 0, "{report}");

    // A change, a new (untracked) file and a deleted file.
    write(
        &v,
        "dossiers/house/house.md",
        "# House\n\nSee [the note](../../inbox/gone.md).\n",
    );
    write(&v, "inbox/new.md", "t\n");
    fs::remove_file(v.join("inbox/gone.md")).unwrap();

    let out = bvault(&v, &["check", "--changed-since", "HEAD", "--json"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let found: Vec<(&str, &str)> = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["rule"].as_str().unwrap(), f["path"].as_str().unwrap()))
        .collect();
    // Only the changed and the new file; the link to the deleted file is
    // reported by the usual rule.
    assert!(
        found
            .iter()
            .all(|(_, p)| ["dossiers/house/house.md", "inbox/new.md"].contains(p)),
        "{report}"
    );
    assert!(
        found.contains(&("link-style", "dossiers/house/house.md")),
        "{report}"
    );
    assert!(
        found.contains(&("stray-file-in-area-root", "inbox/new.md")),
        "{report}"
    );
    assert_eq!(report["checked"], 2, "{report}");

    // The same as --paths with that list.
    let paths = bvault(
        &v,
        &[
            "check",
            "--paths",
            "dossiers/house/house.md",
            "inbox/new.md",
            "--json",
        ],
    );
    assert_eq!(paths.stdout, out.stdout);

    // Staged changes count too; a later commit narrows the range.
    git(&v, &["add", "-A"]);
    git(&v, &["commit", "-q", "-m", "second"]);
    let out = bvault(&v, &["check", "--changed-since", "HEAD~1", "--json"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let out = bvault(&v, &["check", "--changed-since", "HEAD", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");

    // Errors: an unknown revision, or combined with --paths.
    let out = bvault(&v, &["check", "--changed-since", "nope"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let out = bvault(
        &v,
        &["check", "--changed-since", "HEAD", "--paths", "inbox"],
    );
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    fs::remove_dir_all(&v).unwrap();
}

/// Rules and paths of the findings `check --changed-since` reports.
fn changed_findings(vault: &Path, rev: &str) -> Vec<(String, String)> {
    let out = bvault(vault, &["check", "--changed-since", rev, "--json"]);
    assert!(out.status.code() != Some(2), "{out:?}");
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["rule"].as_str().unwrap().to_string(),
                f["path"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

#[test]
fn changed_since_in_a_subfolder_with_renames_and_decomposed_names() {
    let repo = vault("changed-sub");
    let v = repo.join("notes");
    write(&repo, "outside.md", "t\n");
    write(&v, "inbox/a.md", "t\n");
    write(&v, "inbox/kept.md", "t\n");
    git(&repo, &["init", "-q"]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "start"]);

    // A change outside the vault is not checked.
    write(&repo, "outside.md", "u\n");
    assert!(changed_findings(&v, "HEAD").is_empty());

    // A rename counts as its new name.
    git(&repo, &["mv", "notes/inbox/a.md", "notes/inbox/b.md"]);
    let found = changed_findings(&v, "HEAD");
    assert_eq!(
        found,
        [(
            "stray-file-in-area-root".to_string(),
            "inbox/b.md".to_string()
        )]
    );

    // A name stored decomposed (NFD) is found, although git may print it
    // composed (NFC).
    let nfd = "inbox/de\u{301}ja\u{300}.md";
    write(&v, nfd, "t\n");
    let found = changed_findings(&v, "HEAD");
    let mut paths: Vec<&str> = found.iter().map(|(_, p)| p.as_str()).collect();
    paths.sort_unstable();
    paths.dedup();
    assert_eq!(paths.len(), 2, "{found:?}");
    assert!(paths.contains(&"inbox/b.md"), "{found:?}");
    let other = paths.iter().find(|p| **p != "inbox/b.md").unwrap();
    let on_disk: Vec<String> = fs::read_dir(v.join("inbox"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .map(|n| format!("inbox/{n}"))
        .collect();
    assert!(on_disk.contains(&other.to_string()), "{other} {on_disk:?}");

    // A revision that looks like a flag is refused.
    let out = bvault(&v, &["check", "--changed-since=-x"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    fs::remove_dir_all(&repo).unwrap();
}

#[test]
fn fix_and_version_print_json() {
    let v = vault("fixjson");
    fs::create_dir_all(v.join("empty")).unwrap();
    let out = bvault(&v, &["fix", "--all", "--dry-run", "--json"]);
    assert!(out.status.success(), "{out:?}");
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["schema"], "bubble-vault.fix.v1");
    assert_eq!(report["fixed"][0]["id"], "empty-folder:empty");
    assert_eq!(
        report["fixed"][0]["changes"][0]["op"],
        "delete-empty-folder"
    );
    assert!(v.join("empty").exists());
    let out = bvault(&v, &["version", "--json"]);
    let version: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(version["version"], env!("CARGO_PKG_VERSION"));
    assert!(version["commit"].as_str().is_some_and(|c| !c.is_empty()));
    assert_eq!(version["profile_version"], 1);
    let schemas = version["schemas"].as_array().unwrap();
    for schema in ["bubble-vault.check.v1", "bubble-vault.write-set.v1"] {
        assert!(schemas.iter().any(|s| s == schema), "{schema}");
    }
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn engine_ranges_are_enforced() {
    let v = vault("engine");
    let out = bvault(&v, &["version", "--require", ">=1, <99"]);
    assert!(out.status.success(), "{out:?}");
    let out = bvault(&v, &["version", "--require", "<1"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    fs::create_dir_all(v.join(".bubble-vault")).unwrap();
    fs::write(v.join(".bubble-vault/profile.toml"), "engine = \"<1\"\n").unwrap();
    let out = bvault(&v, &["check"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("needs engine"));
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn package_and_move_update_markdown_links() {
    let v = vault("mdlinks");
    write(
        &v,
        "dossiers/house/house.md",
        "# House\n\n[p](plan.md) [w](https://e.org/plan.md)\n",
    );
    write(
        &v,
        "dossiers/house/plan.md",
        "# Plan\n\n![m](<map one.png>) [h](house.md#Top)\n",
    );
    write(&v, "dossiers/house/map one.png", "png");
    let out = bvault(
        &v,
        &["package", "dossiers/house/plan.md", "--allow-findings"],
    );
    assert!(out.status.success(), "{out:?}");
    let plan = fs::read_to_string(v.join("dossiers/house/plan/plan.md")).unwrap();
    assert_eq!(
        plan,
        "# Plan\n\n![m](<../map one.png>) [h](../house.md#Top)\n"
    );
    let house = fs::read_to_string(v.join("dossiers/house/house.md")).unwrap();
    assert_eq!(
        house,
        "# House\n\n[p](plan/plan.md) [w](https://e.org/plan.md)\n"
    );

    // A broken Markdown link shows in check under link-style.
    write(&v, "dossiers/house/house.md", "# House\n\n[p](gone.md)\n");
    let check = stdout(&bvault(&v, &["check"]));
    assert!(check.contains("Markdown link points to nothing"), "{check}");
    fs::remove_dir_all(&v).unwrap();
}
