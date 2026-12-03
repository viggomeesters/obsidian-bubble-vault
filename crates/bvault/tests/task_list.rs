//! End-to-end tests for `bvault task list`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn vault(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-task-list-{}-{name}", std::process::id()));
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

fn json(out: &Output) -> serde_json::Value {
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

fn task(status: &str, dates: &str, title: &str) -> String {
    format!("---\ntype: task\nstatus: \"{status}\"\n{dates}---\n\n# {title}\n")
}

fn home(name: &str) -> PathBuf {
    vault(
        name,
        &[
            (
                ".bubble-vault/profile.toml",
                "[folders]\ntemplates = \"templates\"\n",
            ),
            (
                "dossiers/garden/hedge/hedge.md",
                &task("🔴 to-do", "work_date: 2026-12-10\n", "Trim the hedge"),
            ),
            (
                "dossiers/garden/tiles/tiles.md",
                &task("🔵 waiting", "due: 2026-12-01\n", "Order tiles"),
            ),
            (
                "dossiers/bike/tyre/tyre.md",
                &task("🟠 in progress", "work_date: 2026-12-03\n", "Fix the tyre"),
            ),
            (
                "inbox/call/call.md",
                &task("🟣 backlog", "", "Call the plumber"),
            ),
            (
                "dossiers/bike/chain/chain.md",
                &task("🟢 done", "work_date: 2026-11-20\n", "Oil the chain"),
            ),
            (
                "dossiers/garden/garden.md",
                "---\ntype: wiki\n---\n\n# Garden\n",
            ),
            ("templates/task.md", &task("🔴 to-do", "", "{{title}}")),
            ("archive/old/old.md", &task("🔴 to-do", "", "Old")),
        ],
    )
}

#[test]
fn open_tasks_come_in_buckets() {
    let v = home("open");
    let out = json(&bvault(&v, &["task", "list", "--json"]));
    assert_eq!(out["schema"], "bubble-vault.tasks.v1");
    assert_eq!(out["today"], "2026-12-03");
    assert_eq!(out["scope"], serde_json::Value::Null);
    let tasks = out["tasks"].as_array().unwrap();
    let rows: Vec<_> = tasks
        .iter()
        .map(|t| (t["path"].as_str().unwrap(), t["bucket"].as_str().unwrap()))
        .collect();
    assert_eq!(
        rows,
        [
            ("dossiers/garden/tiles/tiles.md", "overdue"),
            ("dossiers/bike/tyre/tyre.md", "today"),
            ("dossiers/garden/hedge/hedge.md", "scheduled"),
            ("inbox/call/call.md", "unplanned"),
        ]
    );
    let tyre = &tasks[1];
    assert_eq!(tyre["title"], "Fix the tyre");
    assert_eq!(tyre["state"], "in-progress");
    assert_eq!(tyre["status"], "🟠 in progress");
    assert_eq!(tyre["plan"], "2026-12-03");
    assert_eq!(tyre["deadline"], serde_json::Value::Null);
    assert_eq!(tyre["closed"], false);
}

#[test]
fn all_adds_closed_tasks_and_scope_limits_the_folder() {
    let v = home("all");
    let out = json(&bvault(
        &v,
        &[
            "task",
            "list",
            "--all",
            "--scope",
            "dossiers/bike/",
            "--json",
        ],
    ));
    assert_eq!(out["scope"], "dossiers/bike");
    let tasks = out["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 2, "{out}");
    assert_eq!(tasks[1]["path"], "dossiers/bike/chain/chain.md");
    assert_eq!(tasks[1]["closed"], true);
    assert_eq!(tasks[1]["bucket"], serde_json::Value::Null);
}

#[test]
fn text_output_and_writes_nothing() {
    let v = home("text");
    let before = fs::read_to_string(v.join("inbox/call/call.md")).unwrap();
    let out = bvault(&v, &["task", "list"]);
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines.len(), 4, "{text}");
    assert!(
        lines[0].starts_with("overdue    dossiers/garden/tiles/tiles.md  Order tiles  🔵 waiting"),
        "{text}"
    );
    assert!(lines[0].ends_with("deadline 2026-12-01"), "{text}");
    assert_eq!(
        fs::read_to_string(v.join("inbox/call/call.md")).unwrap(),
        before
    );
}

#[test]
fn a_scope_that_is_no_folder_is_an_error() {
    let v = home("scope");
    let out = bvault(&v, &["task", "list", "--scope", "nowhere"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
}
