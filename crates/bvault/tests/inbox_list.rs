//! End-to-end tests for `bvault inbox list`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn vault(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-inbox-list-{}-{name}", std::process::id()));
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
        .args(["--vault", v.to_str().unwrap(), "--today", "2026-12-03"])
        .output()
        .unwrap()
}

fn home(name: &str) -> PathBuf {
    vault(
        name,
        &[
            ("inbox/inbox.md", "# Inbox\n"),
            ("inbox/inbox.base", "views: []\n"),
            (
                "inbox/20261130-call-plumber/20261130-call-plumber.md",
                "---\ntype: task\ncreated: 2026-11-28\n---\n\n# Call the plumber\n",
            ),
            ("inbox/20261130-call-plumber/quote.txt", "42\n"),
            ("inbox/20261201-recording/audio.txt", "hum\n"),
            ("inbox/idea.md", "Just a thought\n"),
            (
                "inbox/20261202-seeds.md",
                "---\ntype: note\n---\n\n# Buy seeds\n",
            ),
            ("dossiers/garden/garden.md", "# Garden\n"),
        ],
    )
}

#[test]
fn json_lists_items_oldest_first() {
    let v = home("json");
    let out = bvault(&v, &["inbox", "list", "--json"]);
    assert!(out.status.success(), "{out:?}");
    let out: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(out["schema"], "bubble-vault.inbox.v1");
    assert_eq!(out["inbox"], "inbox");
    let items = out["items"].as_array().unwrap();
    let paths: Vec<_> = items.iter().map(|i| i["path"].as_str().unwrap()).collect();
    assert_eq!(
        paths,
        [
            "inbox/20261130-call-plumber/20261130-call-plumber.md",
            "inbox/20261201-recording",
            "inbox/20261202-seeds.md",
            "inbox/idea.md",
        ]
    );
    let first = &items[0];
    assert_eq!(first["title"], "Call the plumber");
    assert_eq!(first["type"], "task");
    assert_eq!(first["date"], "2026-11-28");
    assert_eq!(first["age"], 5);
    assert_eq!(first["files"], 1);
    assert_eq!(first["package"], true);
    assert_eq!(items[3]["date"], serde_json::Value::Null);
    assert_eq!(items[3]["package"], false);
}

#[test]
fn text_output_and_writes_nothing() {
    let v = home("text");
    let before = fs::read_to_string(v.join("inbox/idea.md")).unwrap();
    let out = bvault(&v, &["inbox", "list"]);
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(
        lines[0],
        "2026-11-28     5d  inbox/20261130-call-plumber/20261130-call-plumber.md  Call the plumber  [task]  +1 file"
    );
    assert_eq!(lines[3], "-               -  inbox/idea.md  idea");
    assert_eq!(fs::read_to_string(v.join("inbox/idea.md")).unwrap(), before);
    assert!(!v.join(".bubble-vault").exists());
}

#[test]
fn a_missing_inbox_folder_is_an_error() {
    let v = vault("missing", &[("notes/a.md", "# A\n")]);
    let out = bvault(&v, &["inbox", "list"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("inbox folder does not exist"));
}

#[test]
fn a_profile_inbox_folder_is_used() {
    let v = vault(
        "custom",
        &[
            (
                ".bubble-vault/profile.toml",
                "[folders]\ninbox = \"00-in\"\n",
            ),
            ("00-in/20261203-x.md", "# X\n"),
            ("inbox/other.md", "# Other\n"),
        ],
    );
    let out = bvault(&v, &["inbox", "list", "--json"]);
    assert!(out.status.success(), "{out:?}");
    let out: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(out["items"][0]["path"], "00-in/20261203-x.md");
    assert_eq!(out["items"][0]["age"], 0);
    assert_eq!(out["items"].as_array().unwrap().len(), 1);
}
