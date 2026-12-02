//! End-to-end tests for `bvault find`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn vault(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-find-{}-{name}", std::process::id()));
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
        .args(["--vault", v.to_str().unwrap(), "--today", "2026-12-02"])
        .output()
        .unwrap()
}

fn json(out: &Output) -> serde_json::Value {
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

const BOILER: &str = "---\ntype: wiki\ncategory: dossier\n---\n\n# Ketel\n\n## Stand van zaken\n\n- Monteur is langs geweest op 28 november.\n- Reparatie nog onbevestigd; wachten op de drukmeting.\n\n## Activity\n";
const GARDEN: &str = "---\ntype: wiki\n---\n\n# Tuin\n\nDe heg wordt in maart gesnoeid. Nieuwe tegels voor het terras besteld.\n";
const BIKE: &str = "---\ntype: wiki\n---\n\n# Fiets\n\nBand geplakt, ketting gesmeerd.\n";
const ROOF: &str = "# Dak\n\nDaklekkage boven de keuken gemeld bij de verhuurder.\n";

fn home(name: &str) -> PathBuf {
    vault(
        name,
        &[
            (".bubble-vault/profile.toml", "locale = \"nl\"\n"),
            ("dossiers/ketel/ketel.md", BOILER),
            ("dossiers/tuin/tuin.md", GARDEN),
            ("dossiers/fiets/fiets.md", BIKE),
            ("dossiers/dak/dak.md", ROOF),
            ("archive/oud/oud.md", "# Oud\n\nDe ketel is gerepareerd.\n"),
        ],
    )
}

#[test]
fn a_status_question_finds_the_wiki_in_other_words() {
    let v = home("status");
    let out = json(&bvault(&v, &["find", "is het gerepareerd?", "--json"]));
    assert_eq!(out["schema"], "bubble-vault.find.v1");
    assert_eq!(out["status"], "found");
    let hits = out["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 1, "{out}");
    let hit = &hits[0];
    assert_eq!(hit["path"], "dossiers/ketel/ketel.md");
    assert_eq!(hit["title"], "Ketel");
    assert_eq!(hit["heading"], "Stand van zaken");
    // The source is checkable: the quote is the text of that line.
    let line = hit["line"].as_u64().unwrap() as usize;
    let text = fs::read_to_string(v.join("dossiers/ketel/ketel.md")).unwrap();
    let source = text.lines().nth(line - 1).unwrap();
    assert!(source.contains(hit["quote"].as_str().unwrap()), "{source}");
    assert!(
        hit["quote"]
            .as_str()
            .unwrap()
            .contains("Reparatie nog onbevestigd")
    );
}

#[test]
fn unrelated_subjects_give_no_false_hit() {
    let v = home("unrelated");
    for question in ["wanneer is de heg gesnoeid?", "terras tegels"] {
        let out = json(&bvault(&v, &["find", question, "--json"]));
        let paths: Vec<&str> = out["hits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|h| h["path"].as_str().unwrap())
            .collect();
        assert_eq!(paths, ["dossiers/tuin/tuin.md"], "{question}");
    }
    let out = json(&bvault(&v, &["find", "ketting gesmeerd", "--json"]));
    assert_eq!(out["hits"][0]["path"], "dossiers/fiets/fiets.md");
    assert_eq!(out["hits"].as_array().unwrap().len(), 1);
}

#[test]
fn compounds_match_their_parts() {
    let v = home("compound");
    let out = json(&bvault(&v, &["find", "lekkage", "--json"]));
    assert_eq!(out["hits"][0]["path"], "dossiers/dak/dak.md");
    assert_eq!(out["hits"][0]["line"], 3);
}

#[test]
fn no_match_is_no_evidence_not_absence() {
    let v = home("none");
    let out = json(&bvault(&v, &["find", "zonnepanelen offerte", "--json"]));
    assert_eq!(out["status"], "no_evidence");
    assert_eq!(out["hits"].as_array().unwrap().len(), 0);
    assert!(out["note"].as_str().unwrap().contains("does not mean"));
    let text = bvault(&v, &["find", "zonnepanelen"]);
    assert!(text.status.success());
    assert!(String::from_utf8_lossy(&text.stdout).starts_with("no_evidence"));
    let help = bvault(&v, &["help"]);
    assert!(String::from_utf8_lossy(&help.stdout).contains("no_evidence"));
}

#[test]
fn ignored_folders_and_scope_limit_the_search() {
    let v = home("scope");
    // The archive is ignored by default, so only the live wiki answers.
    let out = json(&bvault(&v, &["find", "ketel gerepareerd", "--json"]));
    let hits = out["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["path"], "dossiers/ketel/ketel.md");
    let out = json(&bvault(
        &v,
        &["find", "reparatie", "--scope", "dossiers/tuin", "--json"],
    ));
    assert_eq!(out["status"], "no_evidence");
    assert_eq!(out["scope"], "dossiers/tuin");
    let out = json(&bvault(
        &v,
        &[
            "find",
            "reparatie",
            "--scope",
            "./dossiers/ketel/",
            "--json",
        ],
    ));
    assert_eq!(out["scope"], "dossiers/ketel");
    assert_eq!(out["status"], "found");
    let bad = bvault(&v, &["find", "x", "--scope", "../elders"]);
    assert_eq!(bad.status.code(), Some(2));
}

#[test]
fn folder_names_do_not_make_every_note_match() {
    let v = home("folders");
    let out = json(&bvault(&v, &["find", "dossier over het zwembad", "--json"]));
    assert_eq!(out["status"], "no_evidence", "{out}");
}

#[test]
fn a_secret_line_is_withheld_from_the_quote() {
    let v = vault(
        "withheld",
        &[(
            "dossiers/thuisnetwerk/thuisnetwerk.md",
            "# Thuisnetwerk\n\nRouter wifi wachtwoord: hunter2-geheim\n",
        )],
    );
    let out = bvault(&v, &["find", "router wifi", "--json"]);
    let body = json(&out);
    assert_eq!(
        body["hits"][0]["quote"],
        "[line withheld: looks like a secret]"
    );
    assert_eq!(body["hits"][0]["line"], 3);
    assert!(!String::from_utf8_lossy(&out.stdout).contains("hunter2"));
}

#[test]
fn a_question_of_only_common_words_is_an_error() {
    let v = home("stopwords");
    assert_eq!(bvault(&v, &["find", "wat is het?"]).status.code(), Some(2));
}

#[test]
fn questions_about_secrets_are_refused() {
    let v = home("secret");
    for question in [
        "wat is het wifi-wachtwoord?",
        "api key van de router",
        "github token",
    ] {
        let out = bvault(&v, &["find", question, "--json"]);
        assert_eq!(out.status.code(), Some(2), "{question}");
        let body: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(body["schema"], "bubble-vault.error.v1");
        assert!(body["error"].as_str().unwrap().starts_with("refused"));
    }
}

#[test]
fn english_locale_joins_word_forms() {
    let v = vault(
        "english",
        &[
            (
                "dossiers/boiler/boiler.md",
                "# Boiler\n\nRepair still unconfirmed.\n",
            ),
            (
                "dossiers/garden/garden.md",
                "# Garden\n\nHedges trimmed in March.\n",
            ),
        ],
    );
    let out = json(&bvault(&v, &["find", "was it repaired?", "--json"]));
    let hits = out["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["path"], "dossiers/boiler/boiler.md");
    assert_eq!(hits[0]["quote"], "Repair still unconfirmed.");
}
