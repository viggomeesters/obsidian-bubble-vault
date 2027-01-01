//! End-to-end tests for `bvault task create` and for who a task command
//! says is writing, against throwaway vaults with invented data.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};

const PROFILE: &str = r#"
author = "Alex"
[tasks.create]
id_pattern = "T-{n}"
required = ["dossier", "kind", "priority", "assignee", "done_when", "request|source"]
[[schema.rules]]
match = { type = "task" }
values = { priority = ["low", "normal", "high"], kind = ["action", "decision"] }
"#;

fn vault(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("bvault-create-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for (path, text) in [
        (".bubble-vault/profile.toml", PROFILE),
        ("inbox/inbox.md", "# Inbox\n"),
        ("dossiers/dossiers.md", "# Dossiers\n"),
        (
            "dossiers/bikes/bikes.md",
            "---\ntype: collection\ncategory: dossier\n---\n\n# Bikes\n",
        ),
    ] {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    dir
}

fn input(title: &str) -> String {
    format!(
        "title: {title}\ndossier: bikes\nkind: action\npriority: low\nassignee: Alex\nrequest: patch | that tyre\ndone when: the tyre holds | air\n"
    )
}

fn spawn(vault: &Path, text: &str, extra: &[&str]) -> Child {
    let mut child = Command::new(env!("CARGO_BIN_EXE_bvault"))
        .args(["task", "create", "--vault", vault.to_str().unwrap()])
        .args(["--at", "2030-01-02T09:00", "--today", "2030-01-02"])
        .args(extra)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A command that refuses its flags does not read stdin.
    let _ = child.stdin.take().unwrap().write_all(text.as_bytes());
    child
}

fn create(vault: &Path, text: &str, extra: &[&str]) -> Output {
    let mut args = vec!["--author", "Robot"];
    args.extend(extra);
    spawn(vault, text, &args).wait_with_output().unwrap()
}

fn bvault(vault: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bvault"))
        .args(args)
        .args(["--vault", vault.to_str().unwrap()])
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).to_string()
}

fn json(out: &Output) -> serde_json::Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {out:?}"))
}

/// Every folder in the dossier: the packages made there.
fn packages(vault: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(vault.join("dossiers/bikes"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n != "bikes.md")
        .collect();
    out.sort();
    out
}

#[test]
fn creates_a_task_that_passes_the_check() {
    let v = vault("full");
    let out = create(&v, &input("Patch the tyre"), &[]);
    assert!(out.status.success(), "{out:?}");
    let path = "dossiers/bikes/20300102-patch-the-tyre/20300102-patch-the-tyre.md";
    assert_eq!(
        stdout(&out),
        format!(
            "{path}\nno similar task found\n\n| Number | Task | Priority | Date | Done when |\n|---|---|---|---|---|\n| T-1 | Patch the tyre | low | - | the tyre holds \\| air |\n"
        )
    );
    let note = fs::read_to_string(v.join(path)).unwrap();
    assert!(
        note.contains("|human] Alex\n> patch | that tyre\n"),
        "{note}"
    );
    assert!(
        note.contains("|assistant] Robot\n> **T-1** · action"),
        "{note}"
    );
    let check = bvault(&v, &["check", "--paths", path]);
    assert!(check.status.success(), "{}", stdout(&check));
    let found = bvault(&v, &["resolve", "T-1"]);
    assert_eq!(stdout(&found).trim(), path);
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn problems_come_together_and_nothing_is_written() {
    let v = vault("errors");
    let out = spawn(&v, "kind: chore\ndepends on: T-9\nnonsense\n", &["--json"])
        .wait_with_output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let message = json(&out)["error"].as_str().unwrap().to_string();
    for part in [
        "--author <name> is missing",
        "title is missing",
        "priority is missing",
        "`kind: chore` is not allowed",
        "depends on T-9",
        "line 3 is not",
    ] {
        assert!(message.contains(part), "{part}: {message}");
    }
    let out = create(&v, &input("X"), &["--priority", "high"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(stderr(&out).contains("takes no --priority"), "{out:?}");
    assert_eq!(packages(&v), Vec::<String>::new());
    assert!(!v.join("inbox/20300102-task").exists());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn a_probable_duplicate_needs_a_flag() {
    let v = vault("similar");
    let old = v.join("system/old/old.md");
    fs::create_dir_all(old.parent().unwrap()).unwrap();
    fs::write(
        &old,
        "---\ntype: task\nid: T-40\nstatus: \"⚫ cancelled\"\n---\n\n# Patch bike tyre\n",
    )
    .unwrap();
    let text = input("Patch the bike tyre");
    let out = create(&v, &text, &[]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        stdout(&out).starts_with(
            "probably the same: T-40  ⚫ cancelled  Patch bike tyre  (system/old/old.md)\nnothing written"
        ),
        "{out:?}"
    );
    let out = create(&v, &text, &["--json"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let j = json(&out);
    assert_eq!(j["applied"], false);
    assert_eq!(j["refused"], "similar");
    assert_eq!(j["path"], serde_json::Value::Null);
    assert_eq!(j["duplicates"][0]["id"], "T-40");
    assert_eq!(j["duplicates"][0]["closed"], true);
    assert_eq!(packages(&v), Vec::<String>::new());

    let out = create(&v, &text, &["--json", "--allow-similar", "--dry-run"]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(packages(&v), Vec::<String>::new());
    let out = create(&v, &text, &["--json", "--allow-similar"]);
    let j = json(&out);
    assert_eq!(j["applied"], true);
    assert_eq!(j["refused"], serde_json::Value::Null);
    assert_eq!(j["task"]["id"], "T-41");
    assert_eq!(j["task"]["owner"], "dossiers/bikes");
    assert_eq!(j["duplicates"][0]["id"], "T-40");
    assert!(v.join(j["path"].as_str().unwrap()).is_file());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn creates_at_the_same_time_get_their_own_number() {
    let v = vault("parallel");
    let titles = [
        "Repair kitchen tap",
        "Renew passport",
        "Insulate attic",
        "Walk neighbours dog",
        "Pay taxes",
        "Order firewood",
        "Paint garden fence",
        "Return library books",
    ];
    let children: Vec<Child> = titles
        .iter()
        .map(|t| spawn(&v, &input(t), &["--author", "Robot", "--json"]))
        .collect();
    let mut ids: Vec<String> = children
        .into_iter()
        .map(|c| {
            let out = c.wait_with_output().unwrap();
            assert!(out.status.success(), "{out:?}");
            json(&out)["task"]["id"].as_str().unwrap().to_string()
        })
        .collect();
    ids.sort();
    let want: Vec<String> = (1..=titles.len()).map(|n| format!("T-{n}")).collect();
    assert_eq!(ids, want);
    assert_eq!(packages(&v).len(), titles.len());
    fs::remove_dir_all(&v).unwrap();
}

#[cfg(unix)]
#[test]
fn a_failed_write_leaves_nothing_behind() {
    use std::os::unix::fs::PermissionsExt;
    let v = vault("failed");
    let dossier = v.join("dossiers/bikes");
    let mode = |m| fs::set_permissions(&dossier, fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    // Root may write anywhere; then there is no failure to test.
    let blocked = fs::write(dossier.join("probe"), "").is_err();
    let out = create(&v, &input("Patch the tyre"), &[]);
    mode(0o755);
    if blocked {
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert_eq!(packages(&v), Vec::<String>::new());
        let left: Vec<_> = fs::read_dir(v.join(".bubble-vault")).unwrap().collect();
        assert_eq!(left.len(), 1, "only the profile: {left:?}");
    }
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn help_shows_an_example_that_works() {
    let out = Command::new(env!("CARGO_BIN_EXE_bvault"))
        .args(["task", "create", "--help"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let help = stdout(&out);
    let example = help.split("<<'TASK'\n").nth(1).unwrap();
    let example: String = example
        .split("  TASK\n")
        .next()
        .unwrap()
        .lines()
        .map(|l| format!("{}\n", l.strip_prefix("  ").unwrap_or(l)))
        .collect();
    let v = vault("help");
    let other = v.join("inbox/glue.md");
    fs::write(&other, "---\ntype: task\nid: T-12\n---\n\n# Buy glue\n").unwrap();
    let out = create(&v, &example, &["--json"]);
    assert!(out.status.success(), "{out:?}");
    let j = json(&out);
    assert_eq!(j["task"]["id"], "T-13");
    let note = fs::read_to_string(v.join(j["path"].as_str().unwrap())).unwrap();
    assert!(
        note.contains("> the brakes squeal again,\n> can you put that on the list?\n"),
        "{note}"
    );
    // Other commands answer --help too.
    let out = Command::new(env!("CARGO_BIN_EXE_bvault"))
        .args(["capture", "task", "--help"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(stdout(&out).contains("USAGE:"));
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn task_commands_record_an_agent_as_an_agent() {
    let v = vault("author");
    let at = ["--at", "2030-01-02T09:00"];
    let capture = |extra: &[&str]| -> String {
        let mut args = vec![
            "capture",
            "task",
            "--text",
            "Oil the chain",
            "--into",
            "dossiers/bikes",
        ];
        args.extend(at);
        args.extend(extra);
        let out = bvault(&v, &args);
        assert!(out.status.success(), "{out:?}");
        stdout(&out).trim().to_string()
    };
    let read = |path: &str| fs::read_to_string(v.join(path)).unwrap();

    // Who places a task wrote it, unless --author says otherwise.
    let path = capture(&["--placed-by", "Robot"]);
    assert!(read(&path).contains("|assistant] Robot\n> Oil the chain\n"));
    assert!(!read(&path).contains("|human]"), "{}", read(&path));
    let path = capture(&["--placed-by", "Robot", "--author", "Alex"]);
    assert!(read(&path).contains("|human] Alex\n> Oil the chain\n"));
    let path = capture(&[]);
    assert!(read(&path).contains("|human] Alex\n> Oil the chain\n"));
    assert!(!read(&path).contains("|assistant]"));

    for (args, text) in [
        (&["task", "status", "done"][..], "Status: "),
        (&["task", "plan", "--date", "2030-01-05"][..], "Plan: "),
        (&["task", "wait"][..], "Plan: 2030-01-05 → "),
    ] {
        let mut args = args.to_vec();
        args.extend(["--note", &path, "--reason", "Asked", "--author", "Robot"]);
        args.extend(at);
        args.extend(["--today", "2030-01-10"]);
        let out = bvault(&v, &args);
        assert!(out.status.success(), "{out:?}");
        let note = read(&path);
        assert!(
            note.contains(&format!("|assistant] Robot\n> {text}")),
            "{note}"
        );
    }
    let out = bvault(
        &v,
        &[
            "task",
            "status",
            "todo",
            "--note",
            &path,
            "--at",
            "2030-01-02T09:00",
        ],
    );
    assert!(out.status.success(), "{out:?}");
    assert!(read(&path).contains("|human] Alex\n> Status: "));

    // Without --note the plugin would write it in the owner's name.
    let out = bvault(
        &v,
        &["task", "status", "done", "--author", "Robot", "--print"],
    );
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(stderr(&out).contains("needs --note"), "{out:?}");
    let out = bvault(
        &v,
        &["task", "status", "done", "--author", "Alex", "--print"],
    );
    assert!(out.status.success(), "{out:?}");
    fs::remove_dir_all(&v).unwrap();
}
