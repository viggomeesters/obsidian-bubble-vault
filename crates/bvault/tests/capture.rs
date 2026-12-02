//! End-to-end tests for `bvault capture` against throwaway vaults.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn vault(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn bvault(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bvault"))
        .args(args)
        .output()
        .unwrap()
}

fn capture(vault: &Path, kind: &str, text: &str) -> Output {
    bvault(&[
        "capture",
        kind,
        "--vault",
        vault.to_str().unwrap(),
        &format!("--text={text}"),
        "--at",
        "2026-12-02T09:00",
    ])
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn creates_note_and_never_overwrites() {
    let v = vault("create");
    let first = capture(&v, "note", "Call supplier");
    assert!(first.status.success(), "{first:?}");
    assert_eq!(
        stdout(&first),
        "inbox/20261202-call-supplier/20261202-call-supplier.md"
    );
    let second = capture(&v, "task", "Call supplier");
    assert_eq!(
        stdout(&second),
        "inbox/20261202-call-supplier-2/20261202-call-supplier-2.md"
    );
    let task = fs::read_to_string(v.join(stdout(&second))).unwrap();
    assert!(task.contains("status: \"🔴 to-do\"\n"), "{task}");
    let leftovers: Vec<_> = fs::read_dir(v.join("inbox/20261202-call-supplier"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(leftovers.len(), 1, "temp file left behind: {leftovers:?}");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn refuses_paths_outside_the_vault() {
    let v = vault("escape");
    let outside = vault("escape-outside");
    fs::create_dir_all(v.join(".bubble-vault")).unwrap();
    let profile = v.join(".bubble-vault/profile.toml");

    fs::write(&profile, "[folders]\ninbox = \"../x\"\n").unwrap();
    assert!(!capture(&v, "note", "a").status.success());

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, v.join("link")).unwrap();
        fs::write(&profile, "[folders]\ninbox = \"link/sub\"\n").unwrap();
        let out = capture(&v, "note", "b");
        assert!(!out.status.success(), "{out:?}");
        fs::write(&profile, "[folders]\ninbox = \"link\"\n").unwrap();
        assert!(!capture(&v, "note", "c").status.success());
    }
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    fs::remove_dir_all(&v).unwrap();
    fs::remove_dir_all(&outside).unwrap();
}

#[test]
fn reads_stdin_and_rejects_bad_input() {
    let v = vault("stdin");
    let mut child = Command::new(env!("CARGO_BIN_EXE_bvault"))
        .args(["capture", "note", "--vault", v.to_str().unwrap(), "--stdin"])
        .args(["--at", "2026-12-02T09:00"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"--looks like a flag\nsecond line")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        stdout(&out),
        "inbox/20261202-looks-like-a-flag/20261202-looks-like-a-flag.md"
    );
    assert!(!capture(&v, "note", "  ").status.success());
    assert!(
        !bvault(&["capture", "note", "--vault", v.to_str().unwrap()])
            .status
            .success()
    );
    fs::remove_dir_all(&v).unwrap();
}
