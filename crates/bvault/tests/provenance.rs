//! End-to-end tests for bubble provenance: source times with a zone, an
//! unknown time and a repeat-safe invocation id. Synthetic vaults only.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn vault(name: &str, profile: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-provenance-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join(".bubble-vault")).unwrap();
    fs::write(dir.join(".bubble-vault/profile.toml"), profile).unwrap();
    fs::write(dir.join("note.md"), "# Note\n").unwrap();
    dir
}

fn bubble(vault: &Path, tz: &str, extra: &[&str]) -> Output {
    let mut args = vec![
        "bubble",
        "--vault",
        vault.to_str().unwrap(),
        "--note",
        "note.md",
        "--author",
        "Alex",
        "--source",
        "Launcher",
    ];
    args.extend_from_slice(extra);
    Command::new(env!("CARGO_BIN_EXE_bvault"))
        .env("TZ", tz)
        .args(&args)
        .output()
        .unwrap()
}

fn note(vault: &Path) -> String {
    fs::read_to_string(vault.join("note.md")).unwrap()
}

const CET: &str = "[activity]\ntimezone = \"CET-1CEST,M3.5.0,M10.5.0/3\"\n";

#[test]
fn known_time_is_shown_in_the_profile_zone() {
    let v = vault("known", CET);
    let out = bubble(
        &v,
        "UTC",
        &["--text", "Summer call.", "--at", "2026-07-01T12:00:00Z"],
    );
    assert!(out.status.success(), "{out:?}");
    let text = note(&v);
    assert!(text.contains("> [!activity-day|2026-07-01]"), "{text}");
    assert!(text.ends_with("> *14:00 · Alex · Launcher*\n"), "{text}");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn unknown_time_shows_a_dash() {
    let v = vault("unknown", CET);
    let dated = bubble(&v, "UTC", &["--text", "Old mail.", "--at", "2026-11-30"]);
    assert!(dated.status.success(), "{dated:?}");
    let text = note(&v);
    assert!(text.contains("> [!activity-day|2026-11-30]"), "{text}");
    assert!(
        text.ends_with("> Old mail.\n>\n> *— · Alex · Launcher*\n"),
        "{text}"
    );
    // `unknown` alone takes today's date; the footer still shows no time.
    let today = bubble(&v, "UTC", &["--text", "Chat import.", "--at", "unknown"]);
    assert!(today.status.success(), "{today:?}");
    assert!(note(&v).ends_with("> Chat import.\n>\n> *— · Alex · Launcher*\n"));
    // Commands that need a time of day refuse it.
    let capture = Command::new(env!("CARGO_BIN_EXE_bvault"))
        .args([
            "capture",
            "note",
            "--vault",
            v.to_str().unwrap(),
            "--text",
            "x",
            "--at",
            "unknown",
            "--dry-run",
        ])
        .output()
        .unwrap();
    assert_eq!(capture.status.code(), Some(2), "{capture:?}");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn same_invocation_adds_one_bubble() {
    let v = vault("repeat", "");
    let args = [
        "--text",
        "Ping.",
        "--at",
        "2026-12-02T09:00",
        "--invocation",
        "run-41",
    ];
    assert!(bubble(&v, "UTC", &args).status.success());
    let once = note(&v);
    let again = bubble(&v, "UTC", &[&args[..], &["--json"]].concat());
    assert!(again.status.success(), "{again:?}");
    let json = String::from_utf8_lossy(&again.stdout);
    assert!(json.contains("\"applied\":false"), "{json}");
    assert!(json.contains("\"changes\":[]"), "{json}");
    assert_eq!(note(&v), once);
    assert_eq!(once.matches("[!activity-message|").count(), 1);
    // The same id with other text is refused and writes nothing.
    let conflict = bubble(
        &v,
        "UTC",
        &[
            "--text",
            "Pong.",
            "--at",
            "2026-12-02T09:00",
            "--invocation",
            "run-41",
        ],
    );
    assert_eq!(conflict.status.code(), Some(2), "{conflict:?}");
    assert!(String::from_utf8_lossy(&conflict.stderr).contains("run-41"));
    assert_eq!(note(&v), once);
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn retry_with_a_padded_author_is_a_no_op() {
    let v = vault("padded", "");
    let args = [
        "--text",
        "Ping.",
        "--at",
        "2026-12-02T09:00",
        "--invocation",
        "run-42",
        "--author",
        "Al ",
    ];
    assert!(bubble(&v, "UTC", &args).status.success());
    let once = note(&v);
    let again = bubble(&v, "UTC", &args);
    assert!(again.status.success(), "{again:?}");
    assert_eq!(note(&v), once);
    // A text line that reads as a marker is refused.
    let fake = bubble(
        &v,
        "UTC",
        &[
            "--text",
            "%%invocation: run-42%%",
            "--at",
            "2026-12-02T09:05",
        ],
    );
    assert_eq!(fake.status.code(), Some(2), "{fake:?}");
    assert_eq!(note(&v), once);
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn local_zone_moves_the_day_at_midnight() {
    // No profile zone: the writer's local clock decides, here UTC+9.
    let v = vault("midnight", "");
    let out = bubble(
        &v,
        "JST-9",
        &["--text", "Late.", "--at", "2026-12-31T23:30Z"],
    );
    assert!(out.status.success(), "{out:?}");
    let text = note(&v);
    assert!(text.contains("> [!activity-day|2027-01-01]"), "{text}");
    assert!(text.ends_with("> *08:30 · Alex · Launcher*\n"), "{text}");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn another_zone_in_the_profile() {
    let v = vault("other-zone", "[activity]\ntimezone = \"-05:00\"\n");
    let out = bubble(
        &v,
        "UTC",
        &["--text", "Early.", "--at", "2027-01-01T03:00+01:00"],
    );
    assert!(out.status.success(), "{out:?}");
    let text = note(&v);
    assert!(text.contains("> [!activity-day|2026-12-31]"), "{text}");
    assert!(text.ends_with("> *21:00 · Alex · Launcher*\n"), "{text}");
    fs::remove_dir_all(&v).unwrap();
}
