//! End-to-end tests for `bvault task stage`, `bvault raw adopt` and
//! `bvault resolve`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn vault(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-raw-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for (path, text) in files {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    dir
}

fn bvault(v: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bvault"))
        .args(args)
        .args(["--vault", v.to_str().unwrap(), "--at", "2026-12-02T09:30"])
        .args(["--today", "2026-12-02"])
        .output()
        .unwrap()
}

fn json(out: &Output) -> serde_json::Value {
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

const PROFILE: &str = "[layers]\nraw = \"raw\"\nwiki = \"wiki\"\n";
const PROJECT: &str = "---\ncode: HOUSE\n---\n\n# House\n";

fn house(name: &str, extra: &str) -> PathBuf {
    vault(
        name,
        &[
            (".bubble-vault/profile.toml", &format!("{PROFILE}{extra}")),
            ("dossiers/house/house.md", PROJECT),
            ("inbox/Offer.txt", "offer\n"),
            ("inbox/keep.txt", "keep\n"),
            ("archive/old/old.md", "---\nid: HOUSE-T04\n---\n"),
        ],
    )
}

#[test]
fn stage_makes_a_task_package_with_the_next_id() {
    let v = house("stage", "[folders]\nignore = [\"archive\"]\n");
    let dry = json(&bvault(
        &v,
        &[
            "task",
            "stage",
            "inbox/Offer.txt",
            "--project",
            "dossiers/house",
            "--dry-run",
            "--json",
        ],
    ));
    assert_eq!(dry["applied"], false);
    assert!(v.join("inbox/Offer.txt").is_file());
    assert!(!v.join("dossiers/house/raw").exists());

    let out = json(&bvault(
        &v,
        &[
            "task",
            "stage",
            "inbox/Offer.txt",
            "--project",
            "dossiers/house",
            "--json",
        ],
    ));
    assert_eq!(out["schema"], "bubble-vault.package.v1");
    // The id in the ignored archive still counts.
    assert_eq!(out["id"], "HOUSE-T05");
    assert_eq!(out["path"], "dossiers/house/raw/offer/offer.md");
    assert_eq!(out["source"], "inbox/Offer.txt");
    assert_eq!(out["applied"], true);
    assert!(!v.join("inbox/Offer.txt").exists());
    assert_eq!(
        fs::read_to_string(v.join("dossiers/house/raw/offer/Offer.txt")).unwrap(),
        "offer\n"
    );
    let note = fs::read_to_string(v.join("dossiers/house/raw/offer/offer.md")).unwrap();
    assert!(note.contains("id: HOUSE-T05\ntype: task\n"), "{note}");

    // The id survives a move of the package.
    let moved = bvault(
        &v,
        &[
            "move",
            "--note",
            "dossiers/house/raw/offer/offer.md",
            "--to",
            "dossiers",
        ],
    );
    assert!(moved.status.success(), "{moved:?}");
    let found = json(&bvault(&v, &["resolve", "HOUSE-T05", "--json"]));
    assert_eq!(found["schema"], "bubble-vault.resolve.v1");
    assert_eq!(found["path"], "dossiers/offer/offer.md");
    let note = fs::read_to_string(v.join("dossiers/offer/offer.md")).unwrap();
    assert!(note.contains("source: \"inbox/Offer.txt\""), "{note}");
    assert!(!bvault(&v, &["resolve", "HOUSE-T99"]).status.success());
    let _ = fs::remove_dir_all(&v);
}

#[test]
fn stage_explains_what_is_missing() {
    let v = house("missing", "");
    fs::write(v.join("dossiers/house/house.md"), "# House\n").unwrap();
    let out = bvault(
        &v,
        &[
            "task",
            "stage",
            "inbox/Offer.txt",
            "--project",
            "dossiers/house",
        ],
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("needs a `code`"));
    assert!(v.join("inbox/Offer.txt").is_file());
    let _ = fs::remove_dir_all(&v);
}
