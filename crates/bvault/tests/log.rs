//! End-to-end tests for `bvault log`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn vault(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-log-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for (path, text) in files {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    dir
}

fn bvault(v: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bvault"))
        .arg("log")
        .args(args)
        .args(["--vault", v.to_str().unwrap()])
        .output()
        .unwrap()
}

const OLD: &str =
    "{\"at\":\"2026-12-05T09:00:00.000Z\",\"action\":\"apply\",\"result\":\"1 applied\"}\n";
const NEW: &str = "{\"at\":\"2026-12-05T10:00:00.000Z\",\"action\":\"fix-note\",\"path\":\"a.md\",\"result\":\"by-hand\",\"messages\":[\"left: fix the bar\"]}\nnot json\n{\"at\":\"2026-12-05T11:00:00.000Z\",\"action\":\"error\",\"error\":\"boom\",\"stack\":\"Error: boom\\n    at fixNote (main.js:1:2)\"}\n";

#[test]
fn shows_the_rotated_and_current_log_oldest_first() {
    let v = vault(
        "text",
        &[
            (".bubble-vault/log.1.jsonl", OLD),
            (".bubble-vault/log.jsonl", NEW),
        ],
    );
    let out = bvault(&v, &[]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    let apply = text.find("apply  1 applied").unwrap();
    let fix = text
        .find("fix-note  a.md  by-hand\n    left: fix the bar")
        .unwrap();
    let error = text
        .find("error\n    error: boom\n      at fixNote (main.js:1:2)")
        .unwrap();
    assert!(apply < fix && fix < error, "{text}");
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("skipped 1 unreadable")
    );
}

#[test]
fn json_keeps_the_last_lines_of_one_action() {
    let v = vault(
        "json",
        &[
            (".bubble-vault/log.1.jsonl", OLD),
            (".bubble-vault/log.jsonl", NEW),
        ],
    );
    let out = bvault(&v, &["--json", "--lines", "1"]);
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["schema"], "bubble-vault.log.v1");
    assert_eq!(json["total"], 3);
    assert_eq!(json["unreadable"], 1);
    assert_eq!(json["entries"][0]["action"], "error");
    let out = bvault(&v, &["--json", "--action", "fix-note"]);
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["total"], 1);
    assert_eq!(json["entries"][0]["path"], "a.md");
}

#[test]
fn an_empty_vault_has_no_entries_and_bad_lines_refuse() {
    let v = vault("empty", &[]);
    let out = bvault(&v, &[]);
    assert!(out.status.success());
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("No log entries")
    );
    let out = bvault(&v, &["--lines", "many"]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn a_bad_byte_skips_one_line_and_a_missing_action_says_so() {
    let v = vault("bytes", &[]);
    let mut bytes = NEW.as_bytes().to_vec();
    bytes.extend_from_slice(b"{\"at\":\"x\",\xff}\n");
    fs::create_dir_all(v.join(".bubble-vault")).unwrap();
    fs::write(v.join(".bubble-vault/log.jsonl"), bytes).unwrap();
    let out = bvault(&v, &["--json"]);
    assert!(out.status.success());
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["total"], 2);
    assert_eq!(json["unreadable"], 2);
    let out = bvault(&v, &["--action", "nope"]);
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("No log entries for action 'nope'")
    );
}

#[test]
fn a_webkit_stack_keeps_its_first_frame() {
    let line = "{\"at\":\"t\",\"action\":\"error\",\"error\":\"boom\",\"stack\":\"fixNote@app://main.js:1:2\\nrun@app://main.js:3:4\"}\n";
    let v = vault("webkit", &[(".bubble-vault/log.jsonl", line)]);
    let text = String::from_utf8(bvault(&v, &[]).stdout).unwrap();
    assert!(text.contains("      fixNote@app://main.js:1:2"), "{text}");
}
