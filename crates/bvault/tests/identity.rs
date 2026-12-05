//! End-to-end tests for `[identity] keys`, `--source-id` and
//! `bvault resolve --key`: an importer finds the note it made before.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn vault(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-identity-{}-{name}", std::process::id()));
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

fn json(out: &Output) -> Value {
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {out:?}"))
}

fn failed(out: &Output, needle: &str) {
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains(needle), "{err}");
}

/// Every Markdown file under `v`, hidden folders left out.
fn notes(v: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![v.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "md") {
                out.push(path.strip_prefix(v).unwrap().to_string_lossy().to_string());
            }
        }
    }
    out.sort();
    out
}

const PROFILE: &str = "[layers]\nraw = \"raw\"\nwiki = \"wiki\"\n\n[folders]\nignore = [\"archive\"]\n\n[identity]\nkeys = [\"mail_id\", \"url\"]\n";

fn base(name: &str) -> PathBuf {
    vault(
        name,
        &[
            (".bubble-vault/profile.toml", PROFILE),
            (
                "dossiers/house/house.md",
                "---\ncode: HOUSE\n---\n\n# House\n",
            ),
            // An ignored folder never counts as the existing note.
            ("archive/old/old.md", "---\nmail_id: m-1\n---\n"),
            ("inbox/offer.txt", "offer\n"),
        ],
    )
}

#[test]
fn capture_stamps_the_id_and_a_repeat_gives_the_note_back() {
    let v = base("capture");
    let args = [
        "capture",
        "note",
        "--text",
        "Roof offer",
        "--source-id",
        "mail_id=m-1",
        "--json",
    ];
    let first = json(&bvault(&v, &args));
    assert_eq!(first["applied"], true);
    let path = first["path"].as_str().unwrap().to_string();
    let text = fs::read_to_string(v.join(&path)).unwrap();
    assert!(text.contains("mail_id: \"m-1\"\n"), "{text}");
    let before = notes(&v);

    let again = json(&bvault(&v, &args));
    assert_eq!(again["existing"], true);
    assert_eq!(again["applied"], false);
    assert_eq!(again["path"], path.as_str());
    assert_eq!(notes(&v), before, "nothing written");

    // Found from anywhere: moved into a dossier, it is still the one.
    let moved = "dossiers/house/roof.md";
    fs::rename(v.join(&path), v.join(moved)).unwrap();
    let again = json(&bvault(&v, &args));
    assert_eq!(again["path"], moved);

    let found = json(&bvault(&v, &["resolve", "--key", "mail_id=m-1", "--json"]));
    assert_eq!(found["schema"], "bubble-vault.resolve.v1");
    assert_eq!(found["key"], "mail_id");
    assert_eq!(found["value"], "m-1");
    assert_eq!(found["path"], moved);
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn raw_adopt_and_task_stage_find_the_package_they_made() {
    let v = base("raw");
    let adopt = [
        "raw",
        "adopt",
        "inbox/offer.txt",
        "--into",
        "dossiers/house/raw",
        "--source-id",
        "mail_id=m-2",
        "--allow-findings",
        "--json",
    ];
    let first = json(&bvault(&v, &adopt));
    assert_eq!(first["applied"], true);
    let path = first["path"].as_str().unwrap().to_string();
    let text = fs::read_to_string(v.join(&path)).unwrap();
    assert!(text.contains("mail_id: \"m-2\"\n"), "{text}");

    // The source file is gone now, but the id is found first.
    let again = json(&bvault(&v, &adopt));
    assert_eq!(again["existing"], true);
    assert_eq!(again["path"], path.as_str());
    assert_eq!(again["id"], first["id"]);

    fs::write(v.join("inbox/task.txt"), "do it\n").unwrap();
    let stage = [
        "task",
        "stage",
        "inbox/task.txt",
        "--project",
        "dossiers/house",
        "--source-id",
        "mail_id=m-2",
        "--json",
    ];
    let staged = json(&bvault(&v, &stage));
    assert_eq!(staged["existing"], true);
    assert!(v.join("inbox/task.txt").is_file(), "nothing moved");
    let mut dry = stage.to_vec();
    dry.push("--dry-run");
    let dry = json(&bvault(&v, &dry));
    assert_eq!(
        (dry["existing"].clone(), dry["dry_run"].clone()),
        (true.into(), true.into())
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn a_mail_export_gets_the_id_on_its_package_note() {
    let v = base("mail");
    let mail = "Message-ID: <m3.test@example.test>\r\n\
Date: Mon, 30 Nov 2026 14:05:00 +0100\r\n\
From: Sender <sender@example.test>\r\n\
Subject: Roof\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Hi\r\n";
    fs::write(v.join("inbox/roof.eml"), mail).unwrap();
    let args = [
        "raw",
        "adopt",
        "inbox/roof.eml",
        "--into",
        "dossiers/house/raw",
        "--source-id",
        "mail_id=m-3",
        "--allow-findings",
        "--json",
    ];
    let first = json(&bvault(&v, &args));
    assert!(first["mail"].is_object(), "{first}");
    let path = first["path"].as_str().unwrap().to_string();
    let text = fs::read_to_string(v.join(&path)).unwrap();
    assert!(text.contains("mail_id: \"m-3\"\n"), "{text}");
    let again = json(&bvault(&v, &args));
    assert_eq!(again["existing"], true);
    assert_eq!(again["path"], path.as_str());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn the_source_note_itself_is_no_existing_package() {
    let v = base("own");
    fs::write(v.join("inbox/x.md"), "---\nmail_id: m-5\n---\n\n# X\n").unwrap();
    let adopt = [
        "raw",
        "adopt",
        "inbox/x.md",
        "--into",
        "dossiers/house/raw",
        "--source-id",
        "mail_id=m-5",
        "--allow-findings",
        "--json",
    ];
    let first = json(&bvault(&v, &adopt));
    assert_eq!(first["applied"], true, "{first}");
    assert!(first.get("existing").is_none());

    // A plain note with the value is no package: refuse, write nothing.
    fs::write(
        v.join("dossiers/house/plain.md"),
        "---\nmail_id: m-6\n---\n",
    )
    .unwrap();
    fs::write(v.join("inbox/y.txt"), "y\n").unwrap();
    let before = notes(&v);
    failed(
        &bvault(
            &v,
            &[
                "task",
                "stage",
                "inbox/y.txt",
                "--project",
                "dossiers/house",
                "--source-id",
                "mail_id=m-6",
            ],
        ),
        "no raw package",
    );
    assert_eq!(notes(&v), before);
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn bookmark_finds_the_id_outside_its_folder() {
    let v = base("bookmark");
    fs::write(
        v.join("dossiers/house/link.md"),
        "---\nurl: \"https://example.com/a\"\n---\n",
    )
    .unwrap();
    let out = json(&bvault(
        &v,
        &[
            "capture",
            "bookmark",
            "https://example.com/a",
            "--source-id",
            "url=https://example.com/a",
            "--json",
        ],
    ));
    assert_eq!(out["existing"], true);
    assert_eq!(out["path"], "dossiers/house/link.md");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn bad_keys_doubles_and_unsupported_commands_are_errors() {
    let v = base("bad");
    let capture = |id: &str| bvault(&v, &["capture", "note", "--text", "x", "--source-id", id]);
    failed(&capture("other=1"), "no identity key");
    failed(&capture("mail_id="), "empty");
    failed(&capture("mail_id"), "key=value");
    failed(
        &bvault(&v, &["resolve", "--key", "mail_id=m-1"]),
        "no note has mail_id=m-1",
    );

    for name in ["a", "b"] {
        fs::write(
            v.join(format!("dossiers/house/{name}.md")),
            "---\nmail_id: m-9\n---\n",
        )
        .unwrap();
    }
    let before = notes(&v);
    failed(&capture("mail_id=m-9"), "more than one note");
    failed(
        &bvault(&v, &["resolve", "--key", "mail_id=m-9"]),
        "dossiers/house/a.md, dossiers/house/b.md",
    );
    assert_eq!(notes(&v), before, "nothing written");

    failed(
        &bvault(&v, &["package", "inbox/x.md", "--source-id", "mail_id=1"]),
        "not supported",
    );

    failed(
        &bvault(&v, &["resolve", "HOUSE-R01", "--key", "mail_id=m-1"]),
        "not both",
    );
    // A value the planner set itself is never overwritten.
    failed(
        &bvault(
            &v,
            &[
                "capture",
                "bookmark",
                "https://example.com/b",
                "--source-id",
                "url=https://other.test/",
            ],
        ),
        "would change it",
    );
    fs::write(
        v.join(".bubble-vault/profile.toml"),
        "[identity]\nkeys = [\"id\"]\n",
    )
    .unwrap();
    failed(&capture("id=1"), "package id");

    // A profile without [identity] says so.
    fs::write(v.join(".bubble-vault/profile.toml"), "").unwrap();
    failed(&capture("mail_id=1"), "lists none");
    fs::remove_dir_all(&v).unwrap();
}
