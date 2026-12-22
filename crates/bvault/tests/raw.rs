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
                "---\nwiki_status: processed\nwiki_processed_on: 2026-12-01\n---\n",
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
    assert!(text.contains("wiki_processed_on: 2026-12-02"), "{text}");
    let none = bvault(
        &v,
        &["prompt", "dossiers/house/20261130-old/20261130-old.md"],
    );
    assert_eq!(none.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&none.stderr).contains("no unprocessed events"));
    let _ = fs::remove_dir_all(&v);
}

/// A synthetic mail export with a base64 attachment and a text attachment.
fn mail_export(body: &str) -> String {
    format!(
        "Message-ID: <m1.test@example.test>\r\n\
Date: Mon, 30 Nov 2026 14:05:00 +0100\r\n\
From: Sender <sender@example.test>\r\n\
Subject: =?utf-8?Q?Roof_offer_=E2=82=AC?=\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"b1\"\r\n\
\r\n\
--b1\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
{body}\r\n\
--b1\r\n\
Content-Type: application/octet-stream\r\n\
Content-Disposition: attachment; filename=\"scan.bin\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
//4AgQ==\r\n\
--b1\r\n\
Content-Type: text/plain\r\n\
Content-Disposition: attachment; filename=\"terms.txt\"\r\n\
\r\n\
Pay in 30 days.\r\n\
--b1\r\n\
Content-Type: text/markdown\r\n\
Content-Disposition: attachment; filename=\"notes.md\"\r\n\
\r\n\
---\r\nid: HOUSE-R01\r\n---\r\n\
--b1--\r\n"
    )
}

fn adopt_json(v: &Path, file: &str, into: &str) -> serde_json::Value {
    json(&bvault(
        v,
        &["raw", "adopt", file, "--into", into, "--json"],
    ))
}

fn files_under(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(format!("{} {}", p.display(), fs::read(&p).unwrap().len()));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn adopt_lands_a_mail_export_as_a_package_with_a_manifest() {
    let v = house(
        "mail",
        "adopt_bubble = true\n[mail]\nattachments = \"files\"\n",
    );
    let dir = std::env::temp_dir().join(format!("bvault-raw-{}-mail-src", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let outside = dir.join("Roof offer.eml");
    let mail = mail_export("Hello.");
    fs::write(&outside, &mail).unwrap();
    let out = adopt_json(&v, outside.to_str().unwrap(), "dossiers/house");
    assert_eq!(out["id"], "HOUSE-R01");
    assert_eq!(out["applied"], true);
    assert_eq!(out["unchanged"], false);
    assert_eq!(out["mail"]["message_id"], "<m1.test@example.test>");
    assert_eq!(out["mail"]["date"], "2026-11-30T14:05:00+01:00");
    assert_eq!(out["mail"]["subject"], "Roof offer €");
    let pkg = "dossiers/house/raw/roof-offer";
    assert_eq!(out["mail"]["manifest"], format!("{pkg}/manifest.toml"));
    assert_eq!(
        out["mail"]["attachments"],
        serde_json::json!([
            format!("{pkg}/files/scan.bin"),
            format!("{pkg}/files/terms.txt"),
            format!("{pkg}/files/notes.md.txt")
        ])
    );
    // A Markdown attachment is kept as a text file, not a note.
    assert!(v.join(pkg).join("files/notes.md.txt").is_file());
    assert!(!v.join(pkg).join("files/notes.md").exists());
    // The original byte for byte, the attachments decoded.
    let file = out["file"].as_str().unwrap();
    assert_eq!(fs::read(v.join(file)).unwrap(), mail.as_bytes());
    assert_eq!(
        fs::read(v.join(pkg).join("files/scan.bin")).unwrap(),
        [0xff, 0xfe, 0x00, 0x81]
    );
    assert_eq!(
        fs::read_to_string(v.join(pkg).join("files/terms.txt")).unwrap(),
        "Pay in 30 days."
    );
    let manifest = fs::read_to_string(v.join(pkg).join("manifest.toml")).unwrap();
    assert!(manifest.starts_with("schema = \"bubble-vault.mail-manifest.v1\"\n"));
    assert!(manifest.contains("name = \"files/scan.bin\"\nrole = \"attachment\"\nsize = 4\n"));
    let note = fs::read_to_string(v.join(out["path"].as_str().unwrap())).unwrap();
    assert!(
        note.contains("message_id: \"<m1.test@example.test>\"\n"),
        "{note}"
    );
    assert!(
        note.contains("mail_date: \"2026-11-30T14:05:00+01:00\"\n"),
        "{note}"
    );
    assert!(note.contains("subject: \"Roof offer €\"\n"), "{note}");

    // The vault checks clean.
    let check = bvault(&v, &["check", "--json"]);
    let report: serde_json::Value = serde_json::from_slice(&check.stdout).unwrap();
    assert!(
        !report["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["rule"] == "mail-manifest"),
        "{report}"
    );

    // The same mail again changes nothing.
    let before = files_under(&v);
    let again = adopt_json(&v, outside.to_str().unwrap(), "dossiers/house");
    assert_eq!(again["unchanged"], true);
    assert_eq!(again["applied"], false);
    assert_eq!(again["id"], "HOUSE-R01");
    assert_eq!(again["path"], out["path"]);
    assert_eq!(files_under(&v), before);

    // The same Message-ID with other bytes is refused.
    fs::write(&outside, mail_export("Changed.")).unwrap();
    let refused = bvault(
        &v,
        &[
            "raw",
            "adopt",
            outside.to_str().unwrap(),
            "--into",
            "dossiers/house",
        ],
    );
    assert_eq!(refused.status.code(), Some(2), "{refused:?}");
    assert!(String::from_utf8_lossy(&refused.stderr).contains("other bytes"));
    assert_eq!(files_under(&v), before);

    // A changed attachment is a mail-manifest finding.
    fs::write(v.join(pkg).join("files/terms.txt"), "Pay in 10 days.").unwrap();
    let check = bvault(&v, &["check", "--json"]);
    assert_eq!(check.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&check.stdout).unwrap();
    let found: Vec<_> = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["rule"] == "mail-manifest")
        .collect();
    assert_eq!(found.len(), 1, "{report}");
    assert_eq!(found[0]["path"], format!("{pkg}/manifest.toml"));
    assert!(
        found[0]["message"]
            .as_str()
            .unwrap()
            .contains("files/terms.txt differs from its SHA-256"),
        "{report}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn adopt_lands_a_mail_in_the_inbox_and_plain_keeps_it_a_file() {
    let v = house("mail-inbox", "");
    let mail = mail_export("Hello.");
    fs::write(v.join("inbox/offer.eml"), &mail).unwrap();
    let out = adopt_json(&v, "inbox/offer.eml", "inbox");
    assert_eq!(out["id"], "INBOX-R01");
    assert_eq!(out["file"], "inbox/raw/offer/offer.eml");
    assert_eq!(out["mail"]["manifest"], "inbox/raw/offer/manifest.toml");
    assert!(
        !v.join("inbox/offer.eml").exists(),
        "a file in the vault moves"
    );
    assert_eq!(
        fs::read(v.join("inbox/raw/offer/offer.eml")).unwrap(),
        mail.as_bytes()
    );
    assert!(v.join("inbox/raw/offer/scan.bin").is_file());

    // --plain adopts an .eml as a plain file, without a manifest.
    fs::write(v.join("inbox/other.eml"), mail_export("Other.")).unwrap();
    let plain = json(&bvault(
        &v,
        &[
            "raw",
            "adopt",
            "inbox/other.eml",
            "--into",
            "dossiers/house",
            "--plain",
            "--json",
        ],
    ));
    assert!(plain.get("mail").is_none());
    assert!(!v.join("dossiers/house/raw/other/manifest.toml").exists());
}

/// Without a raw layer a task is a dated event package in the project,
/// with its `{code}` from `tasks.code_field`.
#[test]
fn stage_without_a_raw_layer_makes_a_dated_package() {
    let v = vault(
        "dated",
        &[
            (
                ".bubble-vault/profile.toml",
                "[tasks]\ncode_field = \"project-code\"\nid_pattern = \"{code}-{nnn}\"\n",
            ),
            (
                "dossiers/house/house.md",
                "---\nproject-code: HS\n---\n\n# House\n",
            ),
            ("dossiers/house/20261202-offer/notes.txt", "taken\n"),
            ("inbox/Offer.pdf", "%PDF-1.4\n"),
            ("inbox/20261130-call.txt", "call\n"),
            ("inbox/later.txt", "later\n"),
        ],
    );
    let stage = |file: &str| {
        json(&bvault(
            &v,
            &[
                "task",
                "stage",
                file,
                "--project",
                "dossiers/house",
                "--json",
            ],
        ))
    };
    let out = stage("inbox/Offer.pdf");
    assert_eq!(out["id"], "HS-001");
    let package = "dossiers/house/20261202-offer-2";
    assert_eq!(out["path"], format!("{package}/20261202-offer-2.md"));
    assert!(v.join(package).join("Offer.pdf").is_file());
    let note = fs::read_to_string(v.join(package).join("20261202-offer-2.md")).unwrap();
    assert!(note.contains("type: task\n"), "{note}");
    assert!(note.contains("> ![[Offer.pdf]]\n"), "{note}");
    // A dated name keeps only the staging date.
    let out = stage("inbox/20261130-call.txt");
    assert_eq!(out["id"], "HS-002");
    assert_eq!(out["path"], "dossiers/house/20261202-call/20261202-call.md");
    let check = bvault(&v, &["check", "--paths", package]);
    assert!(
        String::from_utf8_lossy(&check.stdout).starts_with("0 finding"),
        "{check:?}"
    );
    fs::remove_dir_all(&v).unwrap();
}
