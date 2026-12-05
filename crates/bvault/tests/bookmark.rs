//! End-to-end tests for `bvault capture bookmark` against throwaway vaults.
//! Every URL is synthetic; nothing touches the network.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn vault(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-bookmark-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn bookmark(vault: &Path, url: &str, more: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bvault"))
        .args([
            "capture",
            "bookmark",
            url,
            "--vault",
            vault.to_str().unwrap(),
        ])
        .args(["--at", "2026-12-02T09:00"])
        .args(more)
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn json(out: &Output) -> serde_json::Value {
    serde_json::from_str(&stdout(out)).unwrap()
}

#[test]
fn creates_a_note_and_returns_it_for_the_same_url() {
    let v = vault("dup");
    let url = "https://www.example.com/news/item-42?ref=feed&utm=x#comments";
    let first = bookmark(&v, url, &["--json"]);
    assert!(first.status.success(), "{first:?}");
    let first = json(&first);
    let path = "inbox/20261202-example-com-news-item-42/20261202-example-com-news-item-42.md";
    assert_eq!(first["path"], path);
    assert_eq!(first["applied"], true);
    assert_eq!(first["existing"], false);
    let text = fs::read_to_string(v.join(path)).unwrap();
    assert!(text.contains(&format!("\nurl: \"{url}\"\n")), "{text}");
    assert!(
        text.contains("\ncaptured: \"2026-12-02T09:00\"\n"),
        "{text}"
    );
    assert!(text.contains("*09:00 · "), "{text}");
    assert!(text.contains(" · Quick Bookmark*"), "{text}");

    // Same URL (case of scheme and host aside): no second note.
    let again = bookmark(
        &v,
        "HTTPS://WWW.EXAMPLE.COM/news/item-42?ref=feed&utm=x#comments",
        &["--json"],
    );
    assert!(again.status.success(), "{again:?}");
    let again = json(&again);
    assert_eq!(again["path"], path);
    assert_eq!(again["existing"], true);
    assert_eq!(again["applied"], false);
    assert_eq!(again["changes"].as_array().unwrap().len(), 0);
    assert_eq!(fs::read_dir(v.join("inbox")).unwrap().count(), 1);

    // Without --json the existing path is printed too.
    let plain = bookmark(&v, url, &[]);
    assert!(plain.status.success());
    assert_eq!(stdout(&plain), path);

    // Another fragment is another bookmark, with a numbered name.
    let other = bookmark(&v, "https://www.example.com/news/item-42#top", &[]);
    assert_eq!(
        stdout(&other),
        "inbox/20261202-example-com-news-item-42-2/20261202-example-com-news-item-42-2.md"
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn title_into_and_non_ascii() {
    let v = vault("into");
    fs::create_dir_all(v.join("dossiers/garden")).unwrap();
    let out = bookmark(
        &v,
        "https://example.org/x",
        &["--title", "Zoë's plant guide", "--into", "dossiers/garden"],
    );
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        stdout(&out),
        "dossiers/garden/20261202-zoes-plant-guide/20261202-zoes-plant-guide.md"
    );
    let out = bookmark(&v, "https://bücher.example/caf%C3%A9/Straße", &[]);
    assert_eq!(
        stdout(&out),
        "inbox/20261202-bucher-example-cafe-strasse/20261202-bucher-example-cafe-strasse.md"
    );
    // The duplicate check is per folder: the inbox does not see the dossier.
    let out = bookmark(&v, "https://example.org/x", &[]);
    assert_eq!(
        stdout(&out),
        "inbox/20261202-example-org-x/20261202-example-org-x.md"
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn dry_run_and_bad_input() {
    let v = vault("bad");
    let dry = bookmark(&v, "https://example.com", &["--dry-run", "--json"]);
    assert!(dry.status.success(), "{dry:?}");
    assert_eq!(json(&dry)["applied"], false);
    assert!(!v.join("inbox").exists());
    assert_eq!(bookmark(&v, "not a url", &[]).status.code(), Some(2));
    assert_eq!(bookmark(&v, "example.com", &[]).status.code(), Some(2));
    let missing = bookmark(&v, "https://example.com", &["--into", "nowhere"]);
    assert_eq!(missing.status.code(), Some(2), "{missing:?}");
    let escape = bookmark(&v, "https://example.com", &["--into", "../x"]);
    assert_eq!(escape.status.code(), Some(2), "{escape:?}");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn anywhere_finds_a_moved_bookmark_in_the_whole_vault() {
    let v = vault("anywhere");
    let url = "https://example.com/guide";
    let first = json(&bookmark(&v, url, &["--json"]));
    let path = first["path"].as_str().unwrap().to_string();
    let folder = path.rsplit_once('/').unwrap().0.to_string();
    fs::create_dir_all(v.join("dossiers/house")).unwrap();
    let moved = "dossiers/house/guide";
    fs::rename(v.join(&folder), v.join(moved)).unwrap();
    let moved_note = format!("{moved}/{}", path.rsplit('/').next().unwrap());

    // Without --anywhere the inbox alone is searched: a second note.
    let plain = json(&bookmark(&v, url, &["--json", "--dry-run"]));
    assert_eq!(plain["existing"], false);

    let found = json(&bookmark(
        &v,
        "HTTPS://Example.com/guide",
        &["--json", "--anywhere"],
    ));
    assert_eq!(found["existing"], true);
    assert_eq!(found["applied"], false);
    assert_eq!(found["path"], moved_note.as_str());

    // With url as an identity key it searches the whole vault by itself.
    fs::create_dir_all(v.join(".bubble-vault")).unwrap();
    fs::write(
        v.join(".bubble-vault/profile.toml"),
        "[folders]\nignore = [\"archive\"]\n\n[identity]\nkeys = [\"url\"]\n",
    )
    .unwrap();
    let found = json(&bookmark(&v, url, &["--json"]));
    assert_eq!(found["path"], moved_note.as_str());

    // Ignored folders never count; two live notes are an error.
    fs::create_dir_all(v.join("archive")).unwrap();
    fs::write(
        v.join("archive/old.md"),
        "---\nurl: https://example.com/guide\n---\n",
    )
    .unwrap();
    assert_eq!(
        json(&bookmark(&v, url, &["--json"]))["path"],
        moved_note.as_str()
    );
    fs::write(
        v.join("dossiers/house/copy.md"),
        "---\nurl: https://example.com/guide\n---\n",
    )
    .unwrap();
    let two = bookmark(&v, url, &[]);
    assert_eq!(two.status.code(), Some(2), "{two:?}");
    assert!(String::from_utf8_lossy(&two.stderr).contains("more than one note"));
    fs::remove_dir_all(&v).unwrap();
}
