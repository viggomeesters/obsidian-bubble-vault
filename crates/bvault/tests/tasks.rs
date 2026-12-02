//! End-to-end tests for `bvault task …` and `bvault move`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn vault(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-tasks-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for (path, text) in files {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    fs::create_dir_all(&dir).unwrap();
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

const TASK: &str = "---\ntype: task\nstatus: \"🔴 to-do\"\n---\n\n# Roof\n";
const TASK_PATH: &str = "inbox/20261201-roof/20261201-roof.md";

#[test]
fn status_and_dates_edit_the_note() {
    let v = vault("status", &[(TASK_PATH, TASK)]);
    ok(&bvault(
        &v,
        &[
            "task",
            "status",
            "in-progress",
            "--note",
            TASK_PATH,
            "--reason",
            "Ladder found",
            "--at",
            "2026-12-02T10:00",
        ],
    ));
    let note = read(&v, TASK_PATH);
    assert!(note.contains("status: \"🟠 in progress\"\n"), "{note}");
    assert!(
        note.contains("> Status: 🔴 to-do → 🟠 in progress\n>\n> Ladder found\n"),
        "{note}"
    );
    // The same status again reconfirms it with a bubble.
    ok(&bvault(
        &v,
        &[
            "task",
            "status",
            "in-progress",
            "--note",
            TASK_PATH,
            "--at",
            "2026-12-02T11:00",
        ],
    ));
    let note = read(&v, TASK_PATH);
    assert!(note.contains("> Status stays 🟠 in progress\n"), "{note}");

    ok(&bvault(
        &v,
        &[
            "task",
            "today",
            "--note",
            TASK_PATH,
            "--today",
            "2026-12-02",
        ],
    ));
    ok(&bvault(
        &v,
        &[
            "task",
            "deadline",
            "--note",
            TASK_PATH,
            "--date",
            "2026-12-09",
        ],
    ));
    let note = read(&v, TASK_PATH);
    assert!(
        note.contains("work_date: 2026-12-02\ndue: 2026-12-09\n---"),
        "{note}"
    );
    ok(&bvault(
        &v,
        &["task", "plan", "--note", TASK_PATH, "--clear"],
    ));
    assert!(!read(&v, TASK_PATH).contains("work_date"));
    let both = bvault(
        &v,
        &[
            "task",
            "plan",
            "--note",
            TASK_PATH,
            "--clear",
            "--date",
            "2026-12-03",
        ],
    );
    assert!(!both.status.success());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn from_note_creates_a_task_next_to_the_package() {
    let source = "inbox/20261201-call/20261201-call.md";
    let v = vault(
        "from",
        &[(source, "# Call\n\n- [ ] Send the quote\nother\n")],
    );
    let out = ok(&bvault(
        &v,
        &[
            "task",
            "from-note",
            "--note",
            source,
            "--lines",
            "3-3",
            "--at",
            "2026-12-02T11:00",
        ],
    ));
    let task = out.trim();
    assert_eq!(
        task,
        "inbox/20261202-send-the-quote/20261202-send-the-quote.md"
    );
    let text = read(&v, task);
    assert!(
        text.contains("> Send the quote\n>\n> From [[20261201-call]]\n"),
        "{text}"
    );
    assert!(read(&v, source).contains("> Task created: [[20261202-send-the-quote]]\n"));
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn move_takes_the_package_folder_and_updates_links() {
    let pkg = "inbox/20261201-call/20261201-call.md";
    let v = vault(
        "move",
        &[
            (pkg, "# Call\n"),
            ("inbox/20261201-call/scan.pdf", "x"),
            (
                "dossiers/house/house.md",
                "# House\n\n[[inbox/20261201-call/20261201-call]]\n",
            ),
        ],
    );
    let dry = ok(&bvault(
        &v,
        &["move", "--note", pkg, "--to", "dossiers/house", "--dry-run"],
    ));
    assert!(dry.contains("would"), "{dry}");
    assert!(v.join(pkg).exists());
    ok(&bvault(
        &v,
        &["move", "--note", pkg, "--to", "dossiers/house"],
    ));
    assert!(v.join("dossiers/house/20261201-call/scan.pdf").exists());
    assert!(!v.join("inbox/20261201-call").exists());
    let house = read(&v, "dossiers/house/house.md");
    assert!(!house.contains("inbox/"), "{house}");
    let back = bvault(
        &v,
        &[
            "move",
            "--note",
            "dossiers/house/20261201-call/20261201-call.md",
            "--to",
            "dossiers/house",
        ],
    );
    assert!(!back.status.success());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn without_note_the_plugin_gets_a_link() {
    let v = vault("handoff", &[(TASK_PATH, TASK)]);
    let out = ok(&bvault(
        &v,
        &["task", "status", "done", "--reason", "ok", "--print"],
    ));
    assert!(out.contains("do=task.status&state=done&reason=ok"), "{out}");
    let out = ok(&bvault(&v, &["move", "--to", "dossiers", "--print"]));
    assert!(out.contains("do=note.move&to=dossiers"), "{out}");
    let out = ok(&bvault(&v, &["task", "deadline", "--clear", "--print"]));
    assert!(out.contains("do=task.deadline&clear=1"), "{out}");
    fs::remove_dir_all(&v).unwrap();
}
