//! End-to-end tests for `bvault backlog`: the same events as `bvault prompt`
//! per wiki, read once for the whole vault.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

fn vault(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-backlog-{}-{name}", std::process::id()));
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
        .args(["--vault", v.to_str().unwrap(), "--today", "2026-12-10"])
        .output()
        .unwrap()
}

fn json_of(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {out:?}"))
}

const HOUSE: &str = "dossiers/house/house.md";
const ROOF: &str = "dossiers/house/roof/roof.md";
const ALEX: &str = "contacts/people/alex/alex.md";
const QUIET: &str = "dossiers/quiet/quiet.md";

fn files() -> Vec<(&'static str, &'static str)> {
    vec![
        (HOUSE, "# House\n"),
        (ROOF, "# Roof\n"),
        (ALEX, "# Alex\n"),
        (QUIET, "# Quiet\n"),
        // No wiki_status: waits.
        (
            "dossiers/house/20261201-offer/20261201-offer.md",
            "---\ntype: event\nevent_date: 2026-12-01\n---\n# Offer\n",
        ),
        // Processed, then changed again: waits.
        (
            "dossiers/house/20261202-call/20261202-call.md",
            "---\ntype: note\nwiki_status: processed\nwiki_processed_on: 2026-12-02\nupdated: 2026-12-05\n---\n",
        ),
        // Processed and not changed since: done.
        (
            "dossiers/house/20261130-old/20261130-old.md",
            "---\nwiki_status: processed\nwiki_processed_on: 2026-12-01\n---\n",
        ),
        // Needs no processing.
        (
            "dossiers/house/20261129-skip/20261129-skip.md",
            "---\nwiki_status: skip\n---\n",
        ),
        // An open task is left to the tasks; a closed one waits.
        (
            "dossiers/house/20261203-fix/20261203-fix.md",
            "---\ntype: task\nstatus: \"🔴 to-do\"\n---\n",
        ),
        (
            "dossiers/house/20261204-paid/20261204-paid.md",
            "---\ntype: task\nstatus: \"🟢 done\"\nwiki_status: pending\n---\n",
        ),
        // Belongs to the roof wiki below the house.
        (
            "dossiers/house/roof/20261205-quote/20261205-quote.md",
            "# Quote\n",
        ),
        (
            "contacts/people/alex/20261206-lunch/20261206-lunch.md",
            "# Lunch\n",
        ),
        // The inbox has its own round.
        ("inbox/20261207-new/20261207-new.md", "# New\n"),
        (
            "dossiers/quiet/20261101-done/20261101-done.md",
            "---\nwiki_status: processed\nwiki_processed_on: 2026-11-02\n---\n",
        ),
    ]
}

#[test]
fn backlog_gives_per_wiki_what_prompt_gives() {
    let v = vault("same", &files());
    let out = json_of(&bvault(&v, &["backlog", "--json"]));
    assert_eq!(out["schema"], "bubble-vault.backlog.v1");
    let owners = out["owners"].as_array().unwrap();
    let wikis: Vec<&str> = owners.iter().map(|o| o["wiki"].as_str().unwrap()).collect();
    // Most first; a wiki with nothing waiting is left out.
    assert_eq!(wikis, [HOUSE, ALEX, ROOF]);
    assert_eq!(out["total"], 5);

    for wiki in [HOUSE, ROOF, ALEX] {
        let row = owners.iter().find(|o| o["wiki"] == wiki).unwrap();
        let prompt = json_of(&bvault(&v, &["prompt", wiki, "--json"]));
        let paths: Vec<&Value> = row["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| &e["path"])
            .collect();
        assert_eq!(json!(paths), prompt["events"], "{wiki}");
        assert_eq!(row["count"], prompt["events"].as_array().unwrap().len());
    }
    // And prompt has nothing for the wiki backlog leaves out.
    assert_eq!(
        bvault(&v, &["prompt", QUIET, "--json"]).status.code(),
        Some(2)
    );

    let house = &owners[0];
    assert_eq!(house["owner"], "dossiers/house");
    assert_eq!(
        house["events"][0],
        json!({
            "path": "dossiers/house/20261201-offer/20261201-offer.md",
            "type": "event",
            "date": "2026-12-01",
            "wiki_status": null,
        })
    );
    assert_eq!(house["events"][1]["date"], "2026-12-02");
    assert_eq!(house["events"][1]["wiki_status"], "processed");
    let _ = fs::remove_dir_all(&v);
}

#[test]
fn owner_picks_one_wiki_and_text_lists_most_first() {
    let v = vault("owner", &files());
    let out = json_of(&bvault(
        &v,
        &["backlog", "--owner", "dossiers/house/roof", "--json"],
    ));
    assert_eq!(out["total"], 1);
    assert_eq!(out["owners"][0]["wiki"], ROOF);

    let quiet = json_of(&bvault(
        &v,
        &["backlog", "--owner", "dossiers/quiet", "--json"],
    ));
    assert_eq!(quiet["owners"][0]["count"], 0);

    let refused = bvault(&v, &["backlog", "--owner", "inbox"]);
    assert_eq!(refused.status.code(), Some(2));

    let text = bvault(&v, &["backlog"]);
    let text = String::from_utf8(text.stdout).unwrap();
    assert_eq!(
        text,
        "    3  dossiers/house\n    1  contacts/people/alex\n    1  dossiers/house/roof\n5 unprocessed event(s) in 3 wiki(s)\n"
    );
    let _ = fs::remove_dir_all(&v);
}
