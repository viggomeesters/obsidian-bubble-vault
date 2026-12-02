//! `bvault open --print`: the Route B link, without launching Obsidian.

use std::fs;
use std::process::Command;

#[test]
fn prints_link_and_guards_paths() {
    let dir = std::env::temp_dir().join(format!("bvault-open-{}", std::process::id()));
    let vault = dir.join("My Vault");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(vault.join("dossiers")).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_bvault"))
            .args(["open"])
            .args(args)
            .args(["--vault", vault.to_str().unwrap(), "--print"])
            .output()
            .unwrap()
    };

    let out = run(&[
        "bubble.add",
        "--note",
        "dossiers/a.md",
        "--text",
        "Hi there",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "obsidian://bubble-vault?vault=My%20Vault&do=bubble.add&file=dossiers%2Fa.md&text=Hi%20there"
    );

    assert!(
        !run(&["bubble.add", "--text", "x", "--note", "../x.md"])
            .status
            .success()
    );
    assert!(!run(&["bubble.add"]).status.success());
    assert!(!run(&["rm"]).status.success());
    assert!(run(&["capture.note"]).status.success());
    fs::remove_dir_all(&dir).unwrap();
}
