//! End-to-end tests for `bvault adopt plan|apply|recover`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn vault(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-adopt-{}-{name}", std::process::id()));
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

fn ok(out: &Output) -> String {
    assert!(out.status.success(), "{out:?}");
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn read(v: &Path, rel: &str) -> String {
    fs::read_to_string(v.join(rel)).unwrap()
}

/// Write a plan next to the vault, not inside it.
fn save_plan(v: &Path) -> (serde_json::Value, PathBuf) {
    let text = ok(&bvault(v, &["adopt", "plan"]));
    let file = v.with_extension("plan.json");
    fs::write(&file, &text).unwrap();
    (serde_json::from_str(&text).unwrap(), file)
}

const FILES: [(&str, &str); 4] = [
    ("00-inbox/00-inbox.md", "# Inbox\n"),
    ("00-inbox/idea.md", "---\nid: 1\n---\nidea\n"),
    ("10 Dossiers/house/house.md", "[[00-inbox/idea]]\n"),
    ("HOME.md", "[[00-inbox]] [[10 Dossiers/house/house]]\n"),
];

#[test]
fn plan_apply_and_recover() {
    let v = vault("round-trip", &FILES);
    fs::create_dir_all(v.join("20-daily")).unwrap();
    fs::create_dir_all(v.join("daily")).unwrap();
    let (plan, file) = save_plan(&v);
    assert_eq!(plan["schema"], "bubble-vault.adopt-plan.v1");
    assert_eq!(
        plan["renames"][0],
        serde_json::json!({"from": "00-inbox", "to": "inbox"})
    );
    assert_eq!(plan["conflicts"][0]["path"], "20-daily");
    assert_eq!(plan["links"].as_array().unwrap().len(), 2);
    assert_eq!(plan["write_set"]["schema"], "bubble-vault.write-set.v1");
    // Planning writes nothing.
    assert!(v.join("00-inbox/idea.md").exists());

    let f = file.to_str().unwrap();
    // Rules that now apply to the profile folders are new findings, like
    // in `apply`.
    let dry = bvault(&v, &["adopt", "apply", f, "--dry-run", "--json"]);
    assert_eq!(dry.status.code(), Some(1), "{dry:?}");
    let dry: serde_json::Value = serde_json::from_slice(&dry.stdout).unwrap();
    assert_eq!(dry["applied"], false);
    assert_eq!(dry["findings"][0]["rule"], "stray-file-in-area-root");
    assert!(!v.join(".bubble-vault").exists());

    ok(&bvault(&v, &["adopt", "apply", f, "--allow-findings"]));
    assert_eq!(read(&v, "inbox/idea.md"), "---\nid: 1\n---\nidea\n");
    assert_eq!(read(&v, "inbox/inbox.md"), "# Inbox\n");
    assert_eq!(read(&v, "dossiers/house/house.md"), "[[inbox/idea]]\n");
    assert_eq!(read(&v, "HOME.md"), "[[inbox]] [[dossiers/house/house]]\n");
    assert!(v.join("20-daily").is_dir(), "conflicts stay as they are");
    assert!(v.join(".bubble-vault/adopt-recovery.json").exists());
    // A second apply is refused while the recovery file exists.
    let again = bvault(&v, &["adopt", "apply", f]);
    assert_eq!(again.status.code(), Some(2), "{again:?}");

    ok(&bvault(&v, &["adopt", "recover"]));
    for (path, text) in FILES {
        assert_eq!(read(&v, path), text, "{path}");
    }
    assert!(!v.join("inbox").exists());
    assert!(!v.join(".bubble-vault/adopt-recovery.json").exists());
    assert!(v.join(".bubble-vault/adopt-recovered-1.json").exists());
    // Adopting and recovering again works too.
    ok(&bvault(&v, &["adopt", "apply", f, "--allow-findings"]));
    ok(&bvault(&v, &["adopt", "recover", "--json"]));
    assert!(v.join(".bubble-vault/adopt-recovered-2.json").exists());
    assert_eq!(read(&v, "HOME.md"), FILES[3].1);
    let none = bvault(&v, &["adopt", "recover"]);
    assert_eq!(none.status.code(), Some(2), "{none:?}");
    fs::remove_file(file).unwrap();
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn a_changed_vault_refuses_the_plan() {
    let v = vault("changed", &FILES);
    let (_, file) = save_plan(&v);
    fs::write(v.join("HOME.md"), "edited\n").unwrap();
    let out = bvault(&v, &["adopt", "apply", file.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("changed since the plan"));
    assert!(v.join("00-inbox").is_dir());
    assert!(!v.join(".bubble-vault").exists());
    fs::remove_file(file).unwrap();
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn adopt_updates_bases_and_keeps_its_ignored_choice() {
    let mut files = FILES.to_vec();
    files.push((
        "10 Dossiers/house/tasks.base",
        "filters: file.inFolder(\"10 Dossiers/house\")\n",
    ));
    files.push(("archive/old.md", "[[00-inbox/idea]]\n"));
    let v = vault("scope", &files);
    let (plan, file) = save_plan(&v);
    assert_eq!(plan["include_ignored"], false);
    assert_eq!(plan["skipped_links"], serde_json::json!(["archive/old.md"]));
    let f = file.to_str().unwrap();
    ok(&bvault(&v, &["adopt", "apply", f, "--allow-findings"]));
    assert_eq!(
        read(&v, "dossiers/house/tasks.base"),
        "filters: file.inFolder(\"dossiers/house\")\n"
    );
    assert_eq!(read(&v, "archive/old.md"), "[[00-inbox/idea]]\n");
    fs::remove_dir_all(&v).unwrap();
    let _ = fs::remove_file(&file);

    let v = vault("scope-ignored", &files);
    let text = ok(&bvault(&v, &["adopt", "plan", "--include-ignored"]));
    let file = v.with_extension("plan.json");
    fs::write(&file, &text).unwrap();
    // apply follows the plan's own choice, without the flag.
    ok(&bvault(
        &v,
        &["adopt", "apply", file.to_str().unwrap(), "--allow-findings"],
    ));
    assert_eq!(read(&v, "archive/old.md"), "[[inbox/idea]]\n");
    fs::remove_dir_all(&v).unwrap();
    let _ = fs::remove_file(&file);
}
