//! End-to-end tests for `bvault capture note|task` with `--into`,
//! `--route auto` and `--placed-by`, against throwaway vaults.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A vault with two dossiers and a contact wiki.
fn vault(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-route-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let files = [
        ("inbox/inbox.md", "# Inbox\n"),
        ("dossiers/dossiers.md", "# Dossiers\n"),
        ("dossiers/gardening/gardening.md", "# Gardening\n"),
        (
            "dossiers/garden-party/garden-party.md",
            "---\nroute_keywords: [summer party]\n---\n\n# Garden party\n",
        ),
        ("contacts/people/people.md", "# People\n"),
        (
            "contacts/people/alex-example/alex-example.md",
            "---\nname: Alex Example\naliases: [Lex]\n---\n\n# Alex Example\n",
        ),
        (
            "dossiers/gardening/20261101-compost/20261101-compost.md",
            "# Compost\n\nTurn the compost heap and check the worm bin.\n",
        ),
        ("notes/loose.md", "# Loose\n"),
    ];
    for (path, text) in files {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    dir
}

fn capture(vault: &Path, kind: &str, text: &str, extra: &[&str]) -> Output {
    let mut args = vec![
        "capture".to_string(),
        kind.to_string(),
        "--vault".to_string(),
        vault.to_str().unwrap().to_string(),
        format!("--text={text}"),
        "--at".to_string(),
        "2026-12-02T09:00".to_string(),
    ];
    args.extend(extra.iter().map(|a| a.to_string()));
    Command::new(env!("CARGO_BIN_EXE_bvault"))
        .args(&args)
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn json(out: &Output) -> serde_json::Value {
    serde_json::from_str(&stdout(out)).unwrap_or_else(|e| panic!("{e}: {out:?}"))
}

#[test]
fn into_puts_the_capture_in_the_owner() {
    let v = vault("into");
    let out = capture(&v, "task", "Buy seeds", &["--into", "dossiers/gardening/"]);
    assert!(out.status.success(), "{out:?}");
    let path = stdout(&out);
    assert_eq!(
        path,
        "dossiers/gardening/20261202-buy-seeds/20261202-buy-seeds.md"
    );
    let note = fs::read_to_string(v.join(&path)).unwrap();
    assert!(note.contains("> **[[gardening]]**\n"), "{note}");
    assert!(!note.contains("route_reason"), "{note}");
    assert!(!note.contains("placed_by"), "{note}");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn into_refuses_a_folder_that_is_no_owner() {
    let v = vault("into-refused");
    for folder in [
        "notes",
        "dossiers",
        "dossiers/missing",
        "inbox",
        "dossiers/gardening/20261101-compost",
    ] {
        let out = capture(&v, "note", "Buy seeds", &["--into", folder]);
        assert_eq!(out.status.code(), Some(2), "{folder}: {out:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("is not an owner"), "{folder}: {err}");
    }
    let out = capture(&v, "note", "Buy seeds", &["--into", "../elsewhere"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(!v.join("notes/20261202-buy-seeds").exists());
    assert!(!v.join("inbox/20261202-buy-seeds").exists());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn route_auto_routes_to_the_one_named_owner() {
    let v = vault("routed");
    let out = capture(
        &v,
        "note",
        "Invitations for the summer party",
        &["--route", "auto", "--json"],
    );
    assert!(out.status.success(), "{out:?}");
    let j = json(&out);
    assert_eq!(j["schema"], "bubble-vault.result.v1");
    assert_eq!(j["applied"], true);
    assert_eq!(j["owner"], "dossiers/garden-party");
    assert_eq!(j["routed"], true);
    assert_eq!(j["suggested"], serde_json::Value::Null);
    assert_eq!(j["matches"][0]["owner"], "dossiers/garden-party");
    assert_eq!(j["matches"][0]["field"], "route_keyword");
    assert_eq!(j["matches"][0]["term"], "summer party");
    let path = j["path"].as_str().unwrap();
    assert!(path.starts_with("dossiers/garden-party/"), "{path}");
    let note = fs::read_to_string(v.join(path)).unwrap();
    assert!(note.contains("route_reason: \"the text names"), "{note}");
    assert!(note.contains("> **[[garden-party]]**\n"), "{note}");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn route_auto_keeps_unclear_captures_in_the_inbox() {
    let v = vault("fallback");
    // Two owners named: inbox, with the stronger one suggested.
    let out = capture(
        &v,
        "note",
        "Ask Alex Example (Lex) about gardening",
        &["--route", "auto", "--json"],
    );
    assert!(out.status.success(), "{out:?}");
    let j = json(&out);
    assert_eq!(j["routed"], false);
    assert_eq!(j["owner"], serde_json::Value::Null);
    assert_eq!(j["suggested"], "contacts/people/alex-example");
    let path = j["path"].as_str().unwrap();
    assert!(path.starts_with("inbox/"), "{path}");
    let note = fs::read_to_string(v.join(path)).unwrap();
    assert!(
        note.contains("suggested_owner: \"contacts/people/alex-example\"\n"),
        "{note}"
    );
    assert!(
        note.contains("route_reason: \"the text names several owners"),
        "{note}"
    );

    // No owner named: inbox; the full-text hit (an event in gardening)
    // only suggests.
    let out = capture(
        &v,
        "note",
        "Order a worm bin for the compost",
        &["--route", "auto", "--json"],
    );
    assert!(out.status.success(), "{out:?}");
    let j = json(&out);
    assert_eq!(j["routed"], false);
    assert!(j["path"].as_str().unwrap().starts_with("inbox/"), "{j}");
    assert_eq!(j["suggested"], "dossiers/gardening");
    assert!(j["reason"].as_str().unwrap().contains("full-text"), "{j}");
    assert_eq!(j["matches"], serde_json::json!([]));

    // Text mode: the path on stdout, the reason on stderr.
    let out = capture(&v, "note", "Renew the passport", &["--route", "auto"]);
    assert!(out.status.success(), "{out:?}");
    assert!(stdout(&out).starts_with("inbox/"), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("kept in the inbox"), "{err}");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn placed_by_writes_who_and_why_with_a_bubble() {
    let v = vault("placed-by");
    let out = capture(
        &v,
        "note",
        "Call Lex tomorrow",
        &["--route", "auto", "--placed-by", "Sorter"],
    );
    assert!(out.status.success(), "{out:?}");
    let path = stdout(&out);
    assert!(path.starts_with("contacts/people/alex-example/"), "{path}");
    let note = fs::read_to_string(v.join(&path)).unwrap();
    assert!(note.contains("placed_by: \"Sorter\"\n"), "{note}");
    assert!(note.contains("route_reason: "), "{note}");
    assert!(
        note.contains("> Placed in [[alex-example]] by Sorter: the text names contacts/people/alex-example: \"Lex\" (alias)\n"),
        "{note}"
    );
    assert!(note.contains("Sorter · Capture route*"), "{note}");

    let out = capture(
        &v,
        "note",
        "Prune the roses",
        &["--into", "dossiers/gardening", "--placed-by", "Sorter"],
    );
    assert!(out.status.success(), "{out:?}");
    let note = fs::read_to_string(v.join(stdout(&out))).unwrap();
    assert!(
        note.contains("route_reason: \"placed with --into\"\n"),
        "{note}"
    );
    assert!(
        note.contains("> Placed in [[gardening]] by Sorter: placed with --into\n"),
        "{note}"
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn dry_run_writes_nothing() {
    let v = vault("dry-run");
    let out = capture(
        &v,
        "note",
        "Buy seeds for gardening",
        &["--route", "auto", "--dry-run", "--json"],
    );
    assert!(out.status.success(), "{out:?}");
    let j = json(&out);
    assert_eq!(j["applied"], false);
    assert_eq!(j["dry_run"], true);
    assert_eq!(j["routed"], true);
    let path = j["path"].as_str().unwrap();
    assert!(!v.join(path).exists(), "{path}");
    assert!(!v.join(path).parent().unwrap().exists());

    let out = capture(
        &v,
        "note",
        "Buy seeds",
        &["--into", "dossiers/gardening", "--dry-run"],
    );
    assert!(out.status.success(), "{out:?}");
    let text = stdout(&out);
    let path = text.lines().next().unwrap();
    assert!(path.starts_with("dossiers/gardening/"), "{text}");
    assert!(text.contains("# Buy seeds"), "{text}");
    assert!(!v.join(path).exists());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn bad_flag_combinations_are_refused() {
    let v = vault("flags");
    for extra in [
        &["--route", "smart"][..],
        &["--route", "auto", "--into", "dossiers/gardening"][..],
        &["--placed-by", "Sorter"][..],
        &["--route", "auto", "--placed-by="][..],
    ] {
        let out = capture(&v, "note", "Buy seeds", extra);
        assert_eq!(out.status.code(), Some(2), "{extra:?}: {out:?}");
    }
    assert!(!v.join("inbox/20261202-buy-seeds").exists());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn without_the_new_flags_capture_is_unchanged() {
    let v = vault("plain");
    let out = capture(&v, "note", "Buy seeds for gardening", &["--json"]);
    assert!(out.status.success(), "{out:?}");
    let j = json(&out);
    assert!(j["path"].as_str().unwrap().starts_with("inbox/"), "{j}");
    for key in ["owner", "routed", "reason", "matches", "suggested"] {
        assert!(j.get(key).is_none(), "{key} in {j}");
    }
    let note = fs::read_to_string(v.join(j["path"].as_str().unwrap())).unwrap();
    assert!(!note.contains("route_reason"), "{note}");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn a_task_takes_the_task_category_of_its_owner() {
    let v = vault("category");
    fs::write(
        v.join("dossiers/gardening/gardening.md"),
        "---\ncategory: dossier\n---\n\n# Gardening\n",
    )
    .unwrap();
    for (text, extra) in [
        ("Buy seeds", vec!["--into", "dossiers/gardening"]),
        ("Plan the gardening year", vec!["--route", "auto"]),
    ] {
        let out = capture(&v, "task", text, &extra);
        assert!(out.status.success(), "{out:?}");
        let note = fs::read_to_string(v.join(stdout(&out))).unwrap();
        assert!(note.contains("category: \"dossier-task\""), "{note}");
    }
    // In the inbox a task keeps the plain task category.
    let out = capture(&v, "task", "Renew the passport", &["--route", "auto"]);
    let note = fs::read_to_string(v.join(stdout(&out))).unwrap();
    assert!(note.contains("category: \"task\""), "{note}");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn route_false_keeps_the_capture_in_the_inbox_with_a_suggestion() {
    let v = vault("route-false");
    fs::write(
        v.join("dossiers/gardening/gardening.md"),
        "---\nroute: false\n---\n\n# Gardening\n",
    )
    .unwrap();
    let out = capture(&v, "note", "Gardening idea", &["--route", "auto", "--json"]);
    assert!(out.status.success(), "{out:?}");
    let j = json(&out);
    assert_eq!(j["routed"], false, "{j}");
    assert_eq!(j["suggested"], "dossiers/gardening", "{j}");
    assert!(j["path"].as_str().unwrap().starts_with("inbox/"), "{j}");
    // --into still places it there.
    let out = capture(
        &v,
        "note",
        "Gardening idea",
        &["--into", "dossiers/gardening"],
    );
    assert!(stdout(&out).starts_with("dossiers/gardening/"), "{out:?}");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn a_url_does_not_route() {
    let v = vault("url");
    let out = capture(
        &v,
        "note",
        "Read https://x.example/gardening later",
        &["--route", "auto", "--json"],
    );
    let j = json(&out);
    assert_eq!(j["routed"], false, "{j}");
    assert_eq!(j["matches"], serde_json::json!([]), "{j}");
    fs::remove_dir_all(&v).unwrap();
}
