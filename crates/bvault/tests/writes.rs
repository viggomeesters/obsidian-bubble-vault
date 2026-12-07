//! End-to-end tests for `bvault write-check` and `bvault apply`.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

fn vault(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-writes-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("dossiers/house")).unwrap();
    fs::write(dir.join("dossiers/house/house.md"), "# House\n").unwrap();
    dir
}

fn bvault(vault: &Path, args: &[&str], stdin: &str) -> Output {
    let mut all = args.to_vec();
    all.extend(["--vault", vault.to_str().unwrap()]);
    run(&all, stdin)
}

fn run(args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_bvault"))
        .args(args)
        .args(["--today", "2026-12-02"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn json(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {out:?}"))
}

const LOOSE_NOTE: &str = r#"{"schema":"bubble-vault.write-set.v1","changes":[
  {"op":"create","path":"dossiers/garden/notes.md","content":"hi\n"}]}"#;

const FOLDER_NOTE: &str = r##"{"schema":"bubble-vault.write-set.v1","changes":[
  {"op":"create","path":"dossiers/garden/garden.md","content":"# Garden\n"}]}"##;

#[test]
fn write_check_reports_only_new_findings() {
    let v = vault("check");
    let out = bvault(&v, &["write-check", "--json"], LOOSE_NOTE);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report = json(&out);
    assert_eq!(report["schema"], "bubble-vault.write-check.v1");
    assert_eq!(report["ok"], false);
    let rules: Vec<&str> = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["rule"].as_str().unwrap())
        .collect();
    // Only the new finding: the house note already misses its navigation,
    // so its `shortcuts` finding is not new and not reported.
    assert_eq!(rules, ["folder-note-missing"]);
    assert_eq!(report["findings"][0]["severity"], "error");
    assert_eq!(report["findings"][0]["target"], "dossiers/garden/garden.md");
    assert!(!v.join("dossiers/garden").exists());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn apply_refuses_new_findings_unless_allowed() {
    let v = vault("refuse");
    let out = bvault(&v, &["apply"], LOOSE_NOTE);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(!v.join("dossiers/garden").exists());
    let out = bvault(&v, &["apply", "--allow-findings", "--json"], LOOSE_NOTE);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(json(&out)["applied"], true);
    assert_eq!(
        fs::read_to_string(v.join("dossiers/garden/notes.md")).unwrap(),
        "hi\n"
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn apply_dry_run_writes_nothing() {
    let v = vault("dry");
    let set = FOLDER_NOTE.replace(
        "# Garden\\n",
        "# Garden\\n\\n> [!navigation|shortcuts]\\n> - [[dossiers/dossiers|Back]]\\n",
    );
    let out = bvault(&v, &["apply", "--dry-run", "--json"], &set);
    let report = json(&out);
    assert_eq!(report["schema"], "bubble-vault.apply.v1");
    assert_eq!(report["applied"], false);
    assert_eq!(report["dry_run"], true);
    assert!(!v.join("dossiers/garden").exists());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn apply_refuses_conflicts_and_bad_input() {
    let v = vault("bad");
    let twice = r#"{"schema":"bubble-vault.write-set.v1","changes":[
      {"op":"create","path":"dossiers/a/a.md","content":"x"},
      {"op":"create","path":"dossiers/a/a.md","content":"y"}]}"#;
    let drift = r##"{"schema":"bubble-vault.write-set.v1","changes":[
      {"op":"replace","path":"dossiers/house/house.md","before":"# Old\n","after":"# New\n"}]}"##;
    let escape = r#"{"schema":"bubble-vault.write-set.v1","changes":[
      {"op":"create","path":"../outside.md","content":"x"}]}"#;
    for (set, why) in [
        (twice, "already exists"),
        (drift, "changed since planning"),
        (escape, "inside the vault"),
        (r#"{"changes":[]}"#, "schema"),
        (
            r#"{"schema":"bubble-vault.write-set.v1","changes":[{"op":"move"}]}"#,
            "write set",
        ),
    ] {
        let out = bvault(&v, &["apply", "--allow-findings"], set);
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{set}");
        assert!(error.contains(why), "{why}: {error}");
    }
    assert!(!v.join("dossiers/a").exists());
    assert_eq!(
        fs::read_to_string(v.join("dossiers/house/house.md")).unwrap(),
        "# House\n"
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn fix_stdin_cleans_a_note_without_writing() {
    let v = vault("stdin");
    let path = "inbox/20261202-x/20261202-x.md";
    let note = "# X\n\nSee [[dossiers/house/house|House]].\n";
    let out = bvault(&v, &["fix", "--stdin", "--path", path, "--json"], note);
    // `source` comes from the bubble footer; what is left is the dossier an
    // inbox note lacks until Assign to dossier.
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report = json(&out);
    assert_eq!(report["schema"], "bubble-vault.note-fix.v1");
    let after = report["after"].as_str().unwrap();
    assert!(after.contains("See [[house]]."), "{after}");
    assert!(after.starts_with("---\n"), "{after}");
    let applied: Vec<&str> = report["applied"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["rule"].as_str().unwrap())
        .collect();
    assert!(applied.contains(&"link-style"), "{applied:?}");
    assert!(applied.contains(&"event-source"), "{applied:?}");
    assert!(after.contains("source: \"Note to Bubbles\""), "{after}");
    let remaining: Vec<&str> = report["remaining"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["rule"].as_str().unwrap())
        .collect();
    assert_eq!(remaining, ["event-unassigned"]);
    assert!(!v.join("inbox").exists());

    // Without a vault, and as plain text: the cleaned note on stdout. A
    // second pass changes nothing.
    let first = run(&["fix", "--stdin", "--path", path], note);
    let text = String::from_utf8(first.stdout).unwrap();
    let second = run(&["fix", "--stdin", "--path", path], &text);
    assert_eq!(String::from_utf8(second.stdout).unwrap(), text);

    let bad = run(&["fix", "--stdin", "--path", "../x.md"], note);
    assert_eq!(bad.status.code(), Some(2));
    fs::remove_dir_all(&v).unwrap();
}

const GLUED: &str = "# House\n\nintro\n\n## Activity\n\n> quote\n> [!note] Call\n> body\n";

fn replace(after: &str) -> String {
    serde_json::json!({"schema": "bubble-vault.write-set.v1", "changes": [
        {"op": "replace", "path": "dossiers/house/house.md", "before": GLUED, "after": after}
    ]})
    .to_string()
}

#[test]
fn apply_sees_a_finding_that_only_moved_lines_as_the_same() {
    let v = vault("moved");
    fs::write(v.join("dossiers/house/house.md"), GLUED).unwrap();
    // The glued callout moves from line 8 to line 9: still the same finding.
    let moved = GLUED.replace("intro\n", "intro\nmore\n");
    let out = bvault(&v, &["apply", "--json"], &replace(&moved));
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(json(&out)["applied"], true);
    assert_eq!(
        fs::read_to_string(v.join("dossiers/house/house.md")).unwrap(),
        moved
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn apply_still_refuses_a_finding_that_grew() {
    let v = vault("grew");
    fs::write(v.join("dossiers/house/house.md"), GLUED).unwrap();
    // A second glued callout changes the line list itself: a new finding.
    let grew = format!("{GLUED}> quote\n> [!note] Two\n");
    let out = bvault(&v, &["apply", "--json"], &replace(&grew));
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert_eq!(
        fs::read_to_string(v.join("dossiers/house/house.md")).unwrap(),
        GLUED
    );
    fs::remove_dir_all(&v).unwrap();
}
