//! End-to-end tests for the move journal and `bvault move recover`: a move
//! that stopped halfway is undone from `.bubble-vault/move-recovery.json`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

const JOURNAL: &str = ".bubble-vault/move-recovery.json";

fn vault(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-recover-{}-{name}", std::process::id()));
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
        .args(["--vault", v.to_str().unwrap(), "--today", "2026-12-05"])
        .output()
        .unwrap()
}

fn json_out(out: &Output) -> Value {
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {out:?}"))
}

fn failed(out: &Output, needle: &str) {
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains(needle), "{err}");
}

const NOTE: &str = "# Notes\n\nSee [[old]].\n";
const NOTE_AFTER: &str = "# Notes\n\nSee [[new]].\n";

fn base(name: &str) -> PathBuf {
    let v = vault(
        name,
        &[
            (".bubble-vault/profile.toml", ""),
            ("dossiers/old/old.md", "# Old\n"),
            ("dossiers/notes/notes.md", NOTE),
        ],
    );
    fs::create_dir_all(v.join("dossiers/empty")).unwrap();
    v
}

/// The journal of a move that renames the folder, edits a link, adds a
/// file and deletes an empty folder.
fn journal(v: &Path) {
    let changes = json!([
        {"op": "rename", "from": "dossiers/old", "to": "dossiers/new"},
        {"op": "replace", "path": "dossiers/notes/notes.md", "before": NOTE, "after": NOTE_AFTER},
        {"op": "create", "path": "dossiers/new/extra.md", "content": "extra\n"},
        {"op": "delete-empty-folder", "path": "dossiers/empty"},
    ]);
    let doc = json!({"schema": "bubble-vault.write-set.v1", "changes": changes});
    fs::write(v.join(JOURNAL), doc.to_string()).unwrap();
}

#[test]
fn recover_undoes_the_applied_part_and_keeps_new_files_aside() {
    let v = base("halfway");
    // Stopped after three of four changes.
    journal(&v);
    fs::rename(v.join("dossiers/old"), v.join("dossiers/new")).unwrap();
    fs::write(v.join("dossiers/notes/notes.md"), NOTE_AFTER).unwrap();
    fs::write(v.join("dossiers/new/extra.md"), "extra\n").unwrap();

    // The next move refuses while the journal is there.
    failed(
        &bvault(&v, &["move", "dossiers/notes", "dossiers/other"]),
        "move recover",
    );

    let dry = json_out(&bvault(&v, &["move", "recover", "--dry-run", "--json"]));
    assert_eq!(
        (dry["undone"].clone(), dry["dry_run"].clone()),
        (3.into(), true.into())
    );
    assert!(
        v.join("dossiers/new/extra.md").is_file(),
        "dry run writes nothing"
    );

    let out = json_out(&bvault(&v, &["move", "recover", "--json"]));
    assert_eq!(out["applied"], true);
    assert_eq!(out["journal_changes"], 4);
    assert_eq!(
        fs::read_to_string(v.join("dossiers/old/old.md")).unwrap(),
        "# Old\n"
    );
    assert_eq!(
        fs::read_to_string(v.join("dossiers/notes/notes.md")).unwrap(),
        NOTE
    );
    assert!(!v.join("dossiers/new").exists());
    assert_eq!(
        fs::read_to_string(v.join(".bubble-vault/move-recovered-1/dossiers/new/extra.md")).unwrap(),
        "extra\n"
    );
    assert!(!v.join(JOURNAL).exists());
    assert!(v.join(".bubble-vault/move-recovered-1.json").is_file());

    failed(&bvault(&v, &["move", "recover"]), "nothing to recover");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn a_deleted_folder_comes_back_and_nothing_applied_is_fine() {
    let v = base("all");
    journal(&v);
    fs::rename(v.join("dossiers/old"), v.join("dossiers/new")).unwrap();
    fs::write(v.join("dossiers/notes/notes.md"), NOTE_AFTER).unwrap();
    fs::write(v.join("dossiers/new/extra.md"), "extra\n").unwrap();
    // All four applied: dossiers/empty is gone.
    fs::remove_dir(v.join("dossiers/empty")).unwrap();
    let out = json_out(&bvault(&v, &["move", "recover", "--json"]));
    assert_eq!(out["undone"], 4);
    assert_eq!(out["recreated_folders"], json!(["dossiers/empty"]));
    assert!(v.join("dossiers/empty").is_dir());

    // A journal of which nothing was applied is only set aside.
    fs::create_dir_all(v.join("dossiers/empty")).unwrap();
    journal(&v);
    let out = json_out(&bvault(&v, &["move", "recover", "--json"]));
    assert_eq!(out["undone"], 0);
    assert!(v.join(".bubble-vault/move-recovered-2.json").is_file());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn a_file_edited_since_is_refused_and_nothing_is_written() {
    let v = base("edited");
    journal(&v);
    fs::rename(v.join("dossiers/old"), v.join("dossiers/new")).unwrap();
    fs::write(v.join("dossiers/notes/notes.md"), "edited by hand\n").unwrap();
    // The rename is the last change in place; it is undone, nothing else.
    let out = json_out(&bvault(&v, &["move", "recover", "--json"]));
    assert_eq!(out["undone"], 1);
    assert!(v.join("dossiers/old/old.md").is_file());

    // A renamed folder that got edited inside makes undoing it refuse.
    journal(&v);
    fs::rename(v.join("dossiers/old"), v.join("dossiers/new")).unwrap();
    fs::write(v.join("dossiers/notes/notes.md"), NOTE_AFTER).unwrap();
    fs::create_dir_all(v.join("dossiers/old")).unwrap();
    fs::write(v.join("dossiers/old/blocker.md"), "x\n").unwrap();
    failed(&bvault(&v, &["move", "recover"]), "no longer matches");
    assert!(v.join(JOURNAL).is_file(), "journal kept");
    assert_eq!(
        fs::read_to_string(v.join("dossiers/notes/notes.md")).unwrap(),
        NOTE_AFTER
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn a_finished_move_leaves_no_journal() {
    let v = base("clean");
    let out = json_out(&bvault(
        &v,
        &["move", "dossiers/old", "dossiers/new", "--json"],
    ));
    assert_eq!(out["applied"], true);
    assert_eq!(
        fs::read_to_string(v.join("dossiers/notes/notes.md")).unwrap(),
        NOTE_AFTER
    );
    assert!(!v.join(JOURNAL).exists());
    assert!(!v.join(".bubble-vault").read_dir().unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("move-recovery")
    }));
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn nested_deleted_folders_come_back_parents_first() {
    let v = base("nested");
    fs::create_dir_all(v.join("dossiers/a/b")).unwrap();
    let changes = json!([
        {"op": "rename", "from": "dossiers/old", "to": "dossiers/new"},
        {"op": "delete-empty-folder", "path": "dossiers/a/b"},
        {"op": "delete-empty-folder", "path": "dossiers/a"},
    ]);
    let doc = json!({"schema": "bubble-vault.write-set.v1", "changes": changes});
    fs::write(v.join(JOURNAL), doc.to_string()).unwrap();
    fs::rename(v.join("dossiers/old"), v.join("dossiers/new")).unwrap();
    fs::remove_dir_all(v.join("dossiers/a")).unwrap();
    let out = json_out(&bvault(&v, &["move", "recover", "--json"]));
    assert_eq!(
        out["recreated_folders"],
        json!(["dossiers/a", "dossiers/a/b"])
    );
    assert!(v.join("dossiers/a/b").is_dir());
    assert!(v.join("dossiers/old/old.md").is_file());
    assert!(!v.join(JOURNAL).exists());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn a_gap_from_a_failed_undo_is_undone_step_by_step() {
    let v = base("gap");
    journal(&v);
    // The rename and the new file are in place, the edit was undone.
    fs::rename(v.join("dossiers/old"), v.join("dossiers/new")).unwrap();
    fs::write(v.join("dossiers/new/extra.md"), "ext").unwrap();
    let out = json_out(&bvault(&v, &["move", "recover", "--json"]));
    assert_eq!(out["undone"], 2);
    assert!(v.join("dossiers/old/old.md").is_file());
    // A half-written new file goes aside too.
    assert_eq!(
        fs::read_to_string(v.join(".bubble-vault/move-recovered-1/dossiers/new/extra.md")).unwrap(),
        "ext"
    );
    assert_eq!(
        fs::read_to_string(v.join("dossiers/notes/notes.md")).unwrap(),
        NOTE
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn a_journal_path_outside_the_vault_is_refused() {
    let v = base("escape");
    let changes = json!([
        {"op": "create", "path": "../x.md", "content": "x"},
        {"op": "create", "path": "y.md", "content": "y"},
    ]);
    let doc = json!({"schema": "bubble-vault.write-set.v1", "changes": changes});
    fs::write(v.join(JOURNAL), doc.to_string()).unwrap();
    let out = bvault(&v, &["move", "recover"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(v.join(JOURNAL).is_file());
    fs::remove_dir_all(&v).unwrap();
}
