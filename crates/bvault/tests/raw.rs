//! End-to-end tests for `bvault task stage`, `bvault raw adopt` and
//! `bvault resolve`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn vault(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-raw-{}-{name}", std::process::id()));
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

fn json(out: &Output) -> serde_json::Value {
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

const PROFILE: &str = "[layers]\nraw = \"raw\"\nwiki = \"wiki\"\n";
const PROJECT: &str = "---\ncode: HOUSE\n---\n\n# House\n";

fn house(name: &str, extra: &str) -> PathBuf {
    vault(
        name,
        &[
            (".bubble-vault/profile.toml", &format!("{PROFILE}{extra}")),
            ("dossiers/house/house.md", PROJECT),
            ("inbox/Offer.txt", "offer\n"),
            ("inbox/keep.txt", "keep\n"),
            ("archive/old/old.md", "---\nid: HOUSE-T04\n---\n"),
        ],
    )
}

#[test]
fn stage_makes_a_task_package_with_the_next_id() {
    let v = house("stage", "[folders]\nignore = [\"archive\"]\n");
    let dry = json(&bvault(
        &v,
        &[
            "task",
            "stage",
            "inbox/Offer.txt",
            "--project",
            "dossiers/house",
            "--dry-run",
            "--json",
        ],
    ));
    assert_eq!(dry["applied"], false);
    assert!(v.join("inbox/Offer.txt").is_file());
    assert!(!v.join("dossiers/house/raw").exists());

    let out = json(&bvault(
        &v,
        &[
            "task",
            "stage",
            "inbox/Offer.txt",
            "--project",
            "dossiers/house",
            "--json",
        ],
    ));
    assert_eq!(out["schema"], "bubble-vault.package.v1");
    // The id in the ignored archive still counts.
    assert_eq!(out["id"], "HOUSE-T05");
    assert_eq!(out["path"], "dossiers/house/raw/offer/offer.md");
    assert_eq!(out["source"], "inbox/Offer.txt");
    assert_eq!(out["applied"], true);
    assert!(!v.join("inbox/Offer.txt").exists());
    assert_eq!(
        fs::read_to_string(v.join("dossiers/house/raw/offer/Offer.txt")).unwrap(),
        "offer\n"
    );
    let note = fs::read_to_string(v.join("dossiers/house/raw/offer/offer.md")).unwrap();
    assert!(note.contains("id: HOUSE-T05\ntype: task\n"), "{note}");

    // The id survives a move of the package.
    let moved = bvault(
        &v,
        &[
            "move",
            "--note",
            "dossiers/house/raw/offer/offer.md",
            "--to",
            "dossiers",
        ],
    );
    assert!(moved.status.success(), "{moved:?}");
    let found = json(&bvault(&v, &["resolve", "HOUSE-T05", "--json"]));
    assert_eq!(found["schema"], "bubble-vault.resolve.v1");
    assert_eq!(found["path"], "dossiers/offer/offer.md");
    let note = fs::read_to_string(v.join("dossiers/offer/offer.md")).unwrap();
    assert!(note.contains("source: \"inbox/Offer.txt\""), "{note}");
    assert!(!bvault(&v, &["resolve", "HOUSE-T99"]).status.success());

    // A folder move (move_note::plan_folder_move) keeps id and source too.
    let back = bvault(&v, &["move", "dossiers/offer", "dossiers/house/raw"]);
    assert!(back.status.success(), "{back:?}");
    let found = json(&bvault(&v, &["resolve", "HOUSE-T05", "--json"]));
    assert_eq!(found["path"], "dossiers/house/raw/offer/offer.md");
    let note = fs::read_to_string(v.join("dossiers/house/raw/offer/offer.md")).unwrap();
    assert!(note.contains("id: HOUSE-T05\n"), "{note}");
    assert!(note.contains("source: \"inbox/Offer.txt\""), "{note}");
    let _ = fs::remove_dir_all(&v);
}

#[test]
fn stage_explains_what_is_missing() {
    let v = house("missing", "");
    fs::write(v.join("dossiers/house/house.md"), "# House\n").unwrap();
    let out = bvault(
        &v,
        &[
            "task",
            "stage",
            "inbox/Offer.txt",
            "--project",
            "dossiers/house",
        ],
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("needs a `code`"));
    assert!(v.join("inbox/Offer.txt").is_file());
    let _ = fs::remove_dir_all(&v);
}

#[test]
fn adopt_copies_a_file_from_outside_byte_for_byte() {
    let v = house("adopt", "adopt_bubble = true\n");
    let outside = std::env::temp_dir().join(format!("bvault-raw-{}-mail.eml", std::process::id()));
    let mail = "\u{feff}From: a\r\nSubject: offer\r\n\r\nHi\r\n";
    fs::write(&outside, mail).unwrap();
    let out = json(&bvault(
        &v,
        &[
            "raw",
            "adopt",
            outside.to_str().unwrap(),
            "--into",
            "dossiers/house/raw",
            "--source",
            "https://example.com/mail/1",
            "--json",
        ],
    ));
    assert_eq!(out["id"], "HOUSE-R01");
    assert_eq!(out["source"], "https://example.com/mail/1");
    let file = out["file"].as_str().unwrap();
    assert_eq!(fs::read(v.join(file)).unwrap(), mail.as_bytes());
    assert!(outside.is_file(), "the original stays where it was");
    let note = fs::read_to_string(v.join(out["path"].as_str().unwrap())).unwrap();
    assert!(
        note.contains(
            "id: HOUSE-R01\nsource: \"https://example.com/mail/1\"\nadopted: 2026-12-02\n"
        ),
        "{note}"
    );
    let topic = fs::read_to_string(v.join("dossiers/house/house.md")).unwrap();
    assert!(topic.contains("Adopted [["), "{topic}");

    // A binary file from outside the vault is copied too, checked by size
    // and SHA-256; the bubble's source is the original path.
    let binary = outside.with_extension("bin");
    let bytes = [0xff, 0xfe, 0x00, 0x81];
    fs::write(&binary, bytes).unwrap();
    let out = json(&bvault(
        &v,
        &[
            "raw",
            "adopt",
            binary.to_str().unwrap(),
            "--into",
            "dossiers/house",
            "--json",
        ],
    ));
    assert_eq!(out["id"], "HOUSE-R02");
    let file = out["file"].as_str().unwrap();
    assert_eq!(fs::read(v.join(file)).unwrap(), bytes);
    assert_eq!(
        fs::read(&binary).unwrap(),
        bytes,
        "the original is unchanged"
    );
    assert_eq!(out["changes"][1]["op"], "copy");
    let absolute = binary.canonicalize().unwrap();
    assert_eq!(out["changes"][1]["from"], absolute.to_str().unwrap());
    let topic = fs::read_to_string(v.join("dossiers/house/house.md")).unwrap();
    assert!(
        topic.contains(&format!(" · {}*", absolute.display())),
        "{topic}"
    );
    let _ = fs::remove_file(&outside);
    let _ = fs::remove_file(&binary);
    let _ = fs::remove_dir_all(&v);
}

#[test]
fn adopt_moves_a_vault_file_unchanged() {
    let v = house("adopt-move", "");
    let bytes = [0x25, 0x50, 0x44, 0x46, 0x00, 0xff, 0x0a];
    fs::write(v.join("inbox/scan.pdf"), bytes).unwrap();
    let out = json(&bvault(
        &v,
        &[
            "raw",
            "adopt",
            "inbox/scan.pdf",
            "--into",
            "dossiers/house",
            "--json",
        ],
    ));
    assert_eq!(out["source"], "inbox/scan.pdf");
    assert_eq!(
        fs::read(v.join("dossiers/house/raw/scan/scan.pdf")).unwrap(),
        bytes
    );
    // Without adopt_bubble the topic note is untouched.
    assert_eq!(
        fs::read_to_string(v.join("dossiers/house/house.md")).unwrap(),
        PROJECT
    );
    let _ = fs::remove_dir_all(&v);
}

#[test]
fn prompt_lists_the_unprocessed_events_of_a_wiki() {
    let v = vault(
        "prompt",
        &[
            ("dossiers/house/house.md", "# House\n"),
            (
                "dossiers/house/20261201-offer/20261201-offer.md",
                "# Offer\n",
            ),
            (
                "dossiers/house/20261130-old/20261130-old.md",
                "---\nprocessed: 2026-12-01\n---\n",
            ),
        ],
    );
    let out = json(&bvault(
        &v,
        &["prompt", "dossiers/house/house.md", "--json"],
    ));
    assert_eq!(out["schema"], "bubble-vault.prompt.v1");
    assert_eq!(
        out["events"],
        serde_json::json!(["dossiers/house/20261201-offer/20261201-offer.md"])
    );
    let text = out["prompt"].as_str().unwrap();
    assert!(text.contains("([[20261201-offer]])"), "{text}");
    assert!(text.contains("processed: 2026-12-02"), "{text}");
    let none = bvault(
        &v,
        &["prompt", "dossiers/house/20261130-old/20261130-old.md"],
    );
    assert_eq!(none.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&none.stderr).contains("no unprocessed events"));
    let _ = fs::remove_dir_all(&v);
}
