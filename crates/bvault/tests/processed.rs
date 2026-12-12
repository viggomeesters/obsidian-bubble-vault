//! End-to-end tests for `bvault processed`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn vault(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-processed-{}-{name}", std::process::id()));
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
        .args(["--vault", v.to_str().unwrap()])
        .output()
        .unwrap()
}

fn json(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {out:?}"))
}

fn read(v: &Path, rel: &str) -> String {
    fs::read_to_string(v.join(rel)).unwrap()
}

const SRC: (&str, &str) = (
    "inbox/20261201-call/20261201-call.md",
    "---\ntype: event\nwiki_status: pending\n---\n\n# Call\n",
);
const HOUSE: (&str, &str) = (
    "dossiers/house/house.md",
    "---\ncategory: dossier\n---\n\n# House\n",
);

fn run(v: &Path, target: &str, at: &str) -> Output {
    bvault(
        v,
        &[
            "processed",
            SRC.0,
            "--target",
            target,
            "--at",
            at,
            "--allow-findings",
            "--json",
        ],
    )
}

#[test]
fn marks_the_source_and_leaves_the_wiki_alone() {
    let v = vault("once", &[SRC, HOUSE]);
    let out = run(&v, "dossiers/house#Roof", "2026-12-05T10:00");
    assert!(out.status.success(), "{out:?}");
    let report = json(&out);
    assert_eq!(report["schema"], "bubble-vault.apply.v1");
    assert_eq!(report["applied"], true);
    let src = read(&v, SRC.0);
    assert!(src.contains("wiki_status: \"processed\""), "{src}");
    assert!(src.contains("wiki_processed_on: \"2026-12-05\""), "{src}");
    assert!(src.contains("wiki_target: \"[[house#Roof]]\""), "{src}");
    let wiki = read(&v, HOUSE.0);
    assert_eq!(wiki, HOUSE.1, "the wiki gets no bubble");
    assert_eq!(report["changes"].as_array().unwrap().len(), 1);

    // Again, a day later and via the wiki note: nothing changes.
    let out = run(&v, "dossiers/house/house.md#Roof", "2026-12-06T09:00");
    assert!(out.status.success(), "{out:?}");
    assert_eq!(json(&out)["changes"].as_array().unwrap().len(), 0);
    assert_eq!(read(&v, SRC.0), src);
    assert_eq!(read(&v, HOUSE.0), wiki);
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn on_sets_the_day_and_dry_run_writes_nothing() {
    let v = vault("dry", &[SRC, HOUSE]);
    let out = bvault(
        &v,
        &[
            "processed",
            SRC.0,
            "--target",
            "dossiers/house",
            "--on",
            "2026-11-30",
            "--at",
            "2026-12-05T10:00",
            "--dry-run",
            "--json",
        ],
    );
    assert!(out.status.success(), "{out:?}");
    let report = json(&out);
    assert_eq!(report["applied"], false);
    assert_eq!(report["changes"].as_array().unwrap().len(), 1);
    assert_eq!(read(&v, SRC.0), SRC.1);
    let out = bvault(
        &v,
        &[
            "processed",
            SRC.0,
            "--target",
            "dossiers/house",
            "--on",
            "2026-11-30",
            "--at",
            "2026-12-05T10:00",
            "--allow-findings",
        ],
    );
    assert!(out.status.success(), "{out:?}");
    assert!(read(&v, SRC.0).contains("wiki_processed_on: \"2026-11-30\""));
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn refuses_a_target_that_is_no_wiki_and_a_stale_hash() {
    let v = vault("refuse", &[SRC, HOUSE]);
    let out = run(&v, "inbox", "2026-12-05T10:00");
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let out = bvault(
        &v,
        &[
            "processed",
            SRC.0,
            "--target",
            "dossiers/house",
            "--expect-sha256",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    assert_eq!(read(&v, SRC.0), SRC.1);
    assert_eq!(read(&v, HOUSE.0), HOUSE.1);
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn a_repeat_adds_nothing_and_a_missing_wiki_is_named() {
    // --author is still accepted (every command takes any --name value) and has no effect.
    let v = vault("author", &[SRC, HOUSE]);
    assert!(
        run(&v, "dossiers/house", "2026-12-05T10:00")
            .status
            .success()
    );
    let wiki = read(&v, HOUSE.0);
    let out = bvault(
        &v,
        &[
            "processed",
            SRC.0,
            "--target",
            "dossiers/house",
            "--author",
            "Other",
        ],
    );
    assert!(out.status.success(), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("nothing to do"));
    assert_eq!(read(&v, HOUSE.0), wiki);
    let out = run(&v, "dossiers/nope", "2026-12-05T10:00");
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("dossiers/nope is no dossier"));
    let out = bvault(&v, &["processed", HOUSE.0, "--target", "dossiers/house"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    fs::remove_dir_all(&v).unwrap();
}
