//! End-to-end tests for `--expect-sha256`: a write is refused with
//! `changed_since_read` when the note changed since it was read.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

fn vault(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-expect-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for (path, text) in files {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    dir
}

fn bvault_in(v: &Path, args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_bvault"))
        .args(args)
        .args(["--vault", v.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn bvault(v: &Path, args: &[&str]) -> Output {
    bvault_in(v, args, "")
}

fn json(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {out:?}"))
}

fn sha(text: &str) -> String {
    bubble_vault_fs::digest_bytes(text.as_bytes()).1
}

fn read(v: &Path, rel: &str) -> String {
    fs::read_to_string(v.join(rel)).unwrap()
}

const TASK: &str = "---\ntype: task\nstatus: \"🔴 to-do\"\n---\n\n# Roof\n";
const TASK_PATH: &str = "inbox/20261201-roof/20261201-roof.md";
const HOUSE: (&str, &str) = (
    "dossiers/house/house.md",
    "---\ncategory: dossier\n---\n\n# House\n",
);
const DOSSIERS: (&str, &str) = (
    "dossiers/dossiers.md",
    "# Dossiers\n\n> [!navigation]\n> - [[house]]\n",
);
const STALE: &str = "0000000000000000000000000000000000000000000000000000000000000000";

fn refused(out: &Output) {
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let report = json(out);
    assert_eq!(report["schema"], "bubble-vault.error.v1");
    assert_eq!(report["code"], "changed_since_read");
}

#[test]
fn bubble_checks_the_hash_and_reports_the_new_one() {
    let v = vault("bubble", &[(TASK_PATH, TASK)]);
    let base = [
        "bubble",
        "--note",
        TASK_PATH,
        "--text",
        "hi",
        "--at",
        "2026-12-02T10:00",
        "--json",
    ];
    let mut args = base.to_vec();
    args.extend(["--expect-sha256", STALE]);
    refused(&bvault(&v, &args));
    assert_eq!(read(&v, TASK_PATH), TASK, "nothing written");

    let good = sha(TASK);
    let mut args = base.to_vec();
    args.extend(["--expect-sha256", &good]);
    let out = bvault(&v, &args);
    assert!(out.status.success(), "{out:?}");
    let report = json(&out);
    assert_eq!(report["applied"], true);
    let now = read(&v, TASK_PATH);
    assert_eq!(report["sha256"][TASK_PATH], sha(&now));

    // The old hash no longer holds: the next writer reads again.
    refused(&bvault(&v, &args));
    // Upper case and a path form are accepted too.
    let upper = format!("{TASK_PATH}={}", sha(&now).to_uppercase());
    let mut args = base.to_vec();
    args.extend(["--expect-sha256", &upper, "--invocation", "x"]);
    assert!(bvault(&v, &args).status.success());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn task_status_and_assign_check_the_hash() {
    let v = vault("assign", &[(TASK_PATH, TASK), HOUSE, DOSSIERS]);
    let status = |hash: &str| {
        bvault(
            &v,
            &[
                "task",
                "status",
                "done",
                "--note",
                TASK_PATH,
                "--at",
                "2026-12-02T10:00",
                "--expect-sha256",
                hash,
                "--json",
            ],
        )
    };
    refused(&status(STALE));
    let out = status(&sha(TASK));
    assert!(out.status.success(), "{out:?}");
    let after = read(&v, TASK_PATH);
    assert_eq!(json(&out)["sha256"][TASK_PATH], sha(&after));

    let assign = |hash: &str| {
        let args = [
            "assign",
            TASK_PATH,
            "dossiers/house",
            "--at",
            "2026-12-02T11:00",
            "--allow-findings",
            "--expect-sha256",
            hash,
            "--json",
        ];
        bvault(&v, &args)
    };
    refused(&assign(&sha(TASK)));
    assert!(v.join(TASK_PATH).exists(), "nothing moved");
    let out = assign(&sha(&after));
    assert!(out.status.success(), "{out:?}");
    let moved = "dossiers/house/20261201-roof/20261201-roof.md";
    let report = json(&out);
    assert_eq!(report["schema"], "bubble-vault.apply.v1");
    assert_eq!(report["sha256"][moved], sha(&read(&v, moved)));
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn package_reports_the_moved_note_and_a_missing_note_is_refused() {
    let v = vault("package", &[("inbox/idea.md", "idea\n")]);
    let args = |hash: &str| {
        vec![
            "package".to_string(),
            "inbox/idea.md".into(),
            "--allow-findings".into(),
            "--expect-sha256".into(),
            hash.to_string(),
            "--json".into(),
        ]
    };
    let run = |a: Vec<String>| {
        let a: Vec<&str> = a.iter().map(String::as_str).collect();
        bvault(&v, &a)
    };
    refused(&run(args(STALE)));
    let out = run(args(&sha("idea\n")));
    assert!(out.status.success(), "{out:?}");
    assert_eq!(json(&out)["sha256"]["inbox/idea/idea.md"], sha("idea\n"));
    // The note is gone from its old place.
    let out = run(args(&sha("idea\n")));
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    assert!(
        json(&out)["error"]
            .as_str()
            .unwrap()
            .contains("no longer exists")
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn apply_checks_the_before_text_of_the_one_edited_note() {
    let v = vault("apply", &[HOUSE]);
    let set = format!(
        r#"{{"schema":"bubble-vault.write-set.v1","changes":[
          {{"op":"replace","path":"{}","before":{},"after":{}}}]}}"#,
        HOUSE.0,
        serde_json::to_string(HOUSE.1).unwrap(),
        serde_json::to_string(&format!("{}more\n", HOUSE.1)).unwrap()
    );
    let out = bvault_in(
        &v,
        &[
            "apply",
            "--allow-findings",
            "--expect-sha256",
            STALE,
            "--json",
        ],
        &set,
    );
    refused(&out);
    // The file changed after it was read: the disk is checked, not stdin.
    let good = sha(HOUSE.1);
    fs::write(v.join(HOUSE.0), format!("{}edit\n", HOUSE.1)).unwrap();
    refused(&bvault_in(
        &v,
        &[
            "apply",
            "--allow-findings",
            "--expect-sha256",
            &good,
            "--json",
        ],
        &set,
    ));
    // Without --expect-sha256 the drift check refuses it as before (exit 2).
    let out = bvault_in(&v, &["apply", "--allow-findings", "--json"], &set);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    fs::write(v.join(HOUSE.0), HOUSE.1).unwrap();
    let out = bvault_in(
        &v,
        &[
            "apply",
            "--allow-findings",
            "--expect-sha256",
            &good,
            "--json",
        ],
        &set,
    );
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        json(&out)["sha256"][HOUSE.0],
        sha(&format!("{}more\n", HOUSE.1))
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn bad_values_and_unsupported_commands_are_errors() {
    let v = vault("bad", &[(TASK_PATH, TASK)]);
    let out = bvault(
        &v,
        &[
            "bubble",
            "--note",
            TASK_PATH,
            "--text",
            "x",
            "--expect-sha256",
            "abc",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let out = bvault(
        &v,
        &["capture", "note", "--text", "x", "--expect-sha256", STALE],
    );
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("not supported"));
    assert_eq!(read(&v, TASK_PATH), TASK);
    fs::remove_dir_all(&v).unwrap();
}
