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

/// Every file and folder under `dir`, relative and sorted.
fn tree(dir: &std::path::Path) -> Vec<String> {
    fn walk(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<String>) {
        for item in fs::read_dir(dir).unwrap() {
            let path = item.unwrap().path();
            out.push(path.strip_prefix(root).unwrap().display().to_string());
            if path.is_dir() {
                walk(root, &path, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

#[test]
fn applies_a_mixed_plan_as_one_transaction() {
    let v = vault("mixed");
    fs::create_dir_all(v.join("dossiers/house")).unwrap();
    fs::create_dir_all(v.join("empty/inner")).unwrap();
    fs::write(v.join("dossiers/house/house.md"), "# H\n").unwrap();
    let plan = WriteSet {
        changes: vec![
            Change::Rename {
                from: "dossiers/house".into(),
                to: "dossiers/home".into(),
            },
            Change::Replace {
                path: "dossiers/home/house.md".into(),
                before: "# H\n".into(),
                after: "# Home\n".into(),
            },
            Change::Create {
                path: "inbox/new/new.md".into(),
                content: "n\n".into(),
            },
            Change::DeleteEmptyFolder {
                path: "empty".into(),
            },
        ],
    };
    bubble_vault_fs::apply(&v, &plan).unwrap();
    assert_eq!(
        fs::read_to_string(v.join("dossiers/home/house.md")).unwrap(),
        "# Home\n"
    );
    assert_eq!(
        tree(&v),
        [
            "dossiers",
            "dossiers/home",
            "dossiers/home/house.md",
            "inbox",
            "inbox/new",
            "inbox/new/new.md"
        ]
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn a_failing_step_undoes_the_earlier_ones() {
    let v = vault("rollback");
    fs::create_dir_all(v.join("dossiers/house")).unwrap();
    fs::write(v.join("dossiers/house/house.md"), "# H\n").unwrap();
    let before = tree(&v);
    // The second create finds the file the first one made: the whole plan
    // is undone, including the replace and the new folders.
    let plan = WriteSet {
        changes: vec![
            Change::Replace {
                path: "dossiers/house/house.md".into(),
                before: "# H\n".into(),
                after: "# Changed\n".into(),
            },
            Change::Create {
                path: "inbox/new/new.md".into(),
                content: "one".into(),
            },
            Change::Create {
                path: "inbox/new/new.md".into(),
                content: "two".into(),
            },
        ],
    };
    let error = bubble_vault_fs::apply(&v, &plan).unwrap_err().to_string();
    assert!(error.contains("nothing written"), "{error}");
    assert_eq!(tree(&v), before);
    assert_eq!(
        fs::read_to_string(v.join("dossiers/house/house.md")).unwrap(),
        "# H\n"
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn later_changes_see_the_earlier_ones() {
    let v = vault("ordered");
    fs::write(v.join("a.md"), "a\n").unwrap();
    let plan = WriteSet {
        changes: vec![
            Change::Rename {
                from: "a.md".into(),
                to: "b.md".into(),
            },
            Change::Create {
                path: "a.md".into(),
                content: "new\n".into(),
            },
            Change::Create {
                path: "x.md".into(),
                content: "x\n".into(),
            },
            Change::Replace {
                path: "x.md".into(),
                before: "x\n".into(),
                after: "y\n".into(),
            },
            Change::Rename {
                from: "x.md".into(),
                to: "y.md".into(),
            },
        ],
    };
    bubble_vault_fs::validate(&v, &plan).unwrap();
    bubble_vault_fs::apply(&v, &plan).unwrap();
    assert_eq!(fs::read_to_string(v.join("a.md")).unwrap(), "new\n");
    assert_eq!(fs::read_to_string(v.join("b.md")).unwrap(), "a\n");
    assert_eq!(fs::read_to_string(v.join("y.md")).unwrap(), "y\n");
    assert!(!v.join("x.md").exists());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn staging_stays_in_the_profile_folder_and_stale_runs_are_removed() {
    let plan = WriteSet::single(Change::Create {
        path: "inbox/new.md".into(),
        content: "n\n".into(),
    });
    // Without a profile folder nothing is left behind.
    let v = vault("staging-clean");
    bubble_vault_fs::apply(&v, &plan).unwrap();
    let mut names: Vec<String> = fs::read_dir(&v)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    assert_eq!(names, ["inbox"]);
    fs::remove_dir_all(&v).unwrap();

    // Leftovers older than an hour with our prefix go; others stay.
    let v = vault("staging-stale");
    let dir = v.join(".bubble-vault");
    let hours_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 3600);
    for name in ["staging-1-0", "keep-me"] {
        fs::create_dir_all(dir.join(name)).unwrap();
        fs::write(dir.join(name).join("0"), "old").unwrap();
        fs::File::open(dir.join(name))
            .unwrap()
            .set_modified(hours_ago)
            .unwrap();
    }
    fs::create_dir_all(dir.join("staging-2-0")).unwrap();
    bubble_vault_fs::apply(&v, &plan).unwrap();
    assert!(!dir.join("staging-1-0").exists());
    assert!(dir.join("staging-2-0").exists());
    assert!(dir.join("keep-me").exists());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn snapshot_reads_enabled_snippets_only_in_the_snippets_folder() {
    let v = vault("snippets");
    fs::create_dir_all(v.join(".obsidian/snippets")).unwrap();
    fs::write(
        v.join(".obsidian/appearance.json"),
        r#"{"enabledCssSnippets": ["tiles", "off-list", "../app", "a/b"]}"#,
    )
    .unwrap();
    fs::write(v.join(".obsidian/snippets/tiles.css"), ".a {}\n").unwrap();
    fs::write(v.join(".obsidian/app.css"), ".x {}\n").unwrap();
    let today = Date::parse("2026-12-02").unwrap();
    let snap = bubble_vault_fs::snapshot(&v, &Profile::default(), today).unwrap();
    assert_eq!(
        snap.snippets.keys().collect::<Vec<_>>(),
        vec![".obsidian/snippets/tiles.css"]
    );
    fs::remove_dir_all(&v).unwrap();
}
