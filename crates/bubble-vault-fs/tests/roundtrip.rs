//! The library on a throwaway vault: snapshot, plan, apply.

use std::fs;
use std::path::PathBuf;

use bubble_vault_core::date::Date;
use bubble_vault_core::rules::{EntryKind, check_all};
use bubble_vault_core::{Change, Profile, WriteSet};

fn vault(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-fs-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn snapshot_reads_tree_and_notes() {
    let v = vault("snap");
    fs::create_dir_all(v.join("dossiers/house")).unwrap();
    fs::write(v.join("dossiers/house/house.md"), "# House\n").unwrap();
    fs::create_dir_all(v.join(".obsidian")).unwrap();
    fs::write(v.join(".obsidian/app.json"), "{}").unwrap();
    let today = Date::parse("2026-12-02").unwrap();
    let snap = bubble_vault_fs::snapshot(&v, &Profile::default(), today).unwrap();
    assert_eq!(
        snap.notes.get("dossiers/house/house.md").unwrap(),
        "# House\n"
    );
    assert!(
        snap.entries
            .iter()
            .any(|e| e.path == ".obsidian" && e.kind == EntryKind::Folder)
    );
    assert!(!snap.entries.iter().any(|e| e.path == ".obsidian/app.json"));
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn applies_a_fix_and_refuses_drift() {
    let v = vault("apply");
    fs::create_dir_all(v.join("dossiers/house")).unwrap();
    fs::write(v.join("dossiers/house/README.md"), "x\n").unwrap();
    let profile = Profile::default();
    let today = Date::parse("2026-12-02").unwrap();
    let snap = bubble_vault_fs::snapshot(&v, &profile, today).unwrap();
    let fix = check_all(&profile, &snap)
        .into_iter()
        .find_map(|f| f.fix)
        .unwrap();
    bubble_vault_fs::apply(&v, &fix).unwrap();
    assert!(v.join("dossiers/house/house.md").exists());

    let stale = WriteSet::single(Change::Replace {
        path: "dossiers/house/house.md".into(),
        before: "something else\n".into(),
        after: "y\n".into(),
    });
    assert!(bubble_vault_fs::apply(&v, &stale).is_err());
    assert_eq!(
        fs::read_to_string(v.join("dossiers/house/house.md")).unwrap(),
        "x\n"
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn refuses_paths_outside_the_vault() {
    let v = vault("escape");
    let plan = WriteSet::single(Change::Create {
        path: "../outside.md".into(),
        content: "x".into(),
    });
    assert!(bubble_vault_fs::apply(&v, &plan).is_err());
    fs::remove_dir_all(&v).unwrap();
}
