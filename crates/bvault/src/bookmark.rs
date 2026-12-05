//! `bvault capture bookmark <url>`: keep a URL as a new note, or give back
//! the note in the target folder (or, with `--anywhere` or `url` as an
//! identity key, anywhere in the vault) that already has it.

use std::fs;
use std::path::Path;

use bubble_vault_core::Change;
use bubble_vault_core::bookmark::{self, Bookmark, Planned};
use bubble_vault_fs::{CreateError, apply_create, inside};
use serde_json::json;

use crate::checker::{snapshot, today};
use crate::{Flags, clock, load, report};

pub(crate) fn capture(flags: &Flags, url: &str) -> Result<(), String> {
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let parent = match flags.get("into") {
        Some(into) => {
            let into = into.trim_matches('/');
            let dir = inside(&root, into)?;
            if !dir.is_dir() {
                return Err(format!("--into is not a folder in the vault: {into}"));
            }
            into.to_string()
        }
        None => profile.folders.inbox.clone(),
    };
    let parent = parent
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect::<Vec<_>>()
        .join("/");
    let at = clock::at(flags, &profile)?;
    let source_id = crate::identity::source_id(flags, &profile)?;
    if let Some(id) = &source_id
        && let Some(path) = crate::identity::existing_in(flags, &root, &profile, id)?
    {
        crate::identity::print_existing(flags, &path, id);
        return Ok(());
    }
    // Over the whole vault when asked, or when `url` identifies a note.
    if flags.has("anywhere")
        || profile
            .identity
            .keys
            .iter()
            .any(|k| k == bookmark::URL_FIELD)
    {
        let clean = bookmark::normalize(url).map_err(|e| e.to_string())?;
        let snap = snapshot(&root, &profile, today(flags)?)?;
        let notes = crate::raw::all_notes(&root, &snap);
        let found = bookmark::find_anywhere(
            &profile,
            &clean,
            notes.iter().map(|(p, t)| (p.as_str(), t.as_str())),
        );
        match found.as_slice() {
            [] => {}
            [path] => {
                print_result(flags, false, path, &[], true);
                return Ok(());
            }
            more => {
                return Err(format!(
                    "{clean} is on more than one note: {}",
                    more.join(", ")
                ));
            }
        }
    }
    let request = Bookmark {
        url,
        title: flags.get("title"),
        at,
        author: flags.get("author").unwrap_or(&profile.author),
        base: root.to_str(),
    };
    // A second capture can take the same name between planning and
    // creating; plan again with the next suffix.
    for _ in 0..5 {
        let texts = notes_in(&root, &parent);
        let notes: Vec<(&str, &str)> = texts
            .iter()
            .map(|(p, t)| (p.as_str(), t.as_str()))
            .collect();
        let planned = bookmark::plan(&profile, &request, &parent, &notes, |rel| {
            fs::symlink_metadata(root.join(rel)).is_ok()
        })
        .map_err(|e| e.to_string())?;
        let change = match planned {
            Planned::Existing(path) => {
                print_result(flags, false, &path, &[], true);
                return Ok(());
            }
            Planned::New(change) => change,
        };
        let mut change = change;
        if let (Some(id), Change::Create { path, .. }) = (&source_id, &change) {
            let path = path.clone();
            crate::identity::stamp_create(std::slice::from_mut(&mut change), &path, id)?;
        }
        let Change::Create { path, content } = &change else {
            return Err("internal: expected a Create change".into());
        };
        if flags.has("dry-run") {
            if !print_result(flags, false, path, std::slice::from_ref(&change), false) {
                print!("{content}");
            }
            return Ok(());
        }
        match apply_create(&root, path, content) {
            Ok(()) => {
                print_result(flags, true, path, std::slice::from_ref(&change), false);
                return Ok(());
            }
            Err(CreateError::Taken) => continue,
            Err(CreateError::Other(message)) => return Err(message.into()),
        }
    }
    Err("the package name kept being taken while planning; nothing written".into())
}

/// Print the note's path, or a `bubble-vault.result.v1` object with
/// `existing` under --json. True when JSON was printed.
fn print_result(
    flags: &Flags,
    applied: bool,
    path: &str,
    changes: &[Change],
    existing: bool,
) -> bool {
    if !flags.has("json") {
        println!("{path}");
        if existing {
            eprintln!("bvault: this URL is already in {path}; nothing written");
        }
        return false;
    }
    let out = json!({
        "schema": report::RESULT_SCHEMA,
        "applied": applied,
        "dry_run": flags.has("dry-run"),
        "path": path,
        "changes": changes.iter().map(report::change_json).collect::<Vec<_>>(),
        "existing": existing,
    });
    println!("{out}");
    true
}

/// The notes directly in `parent`: package notes `<name>/<name>.md` and
/// loose `.md` files, as (vault-relative path, text). Unreadable ones are
/// left out.
fn notes_in(root: &Path, parent: &str) -> Vec<(String, String)> {
    let rel = |name: &str| {
        if parent.is_empty() {
            name.to_string()
        } else {
            format!("{parent}/{name}")
        }
    };
    let Ok(entries) = fs::read_dir(root.join(parent)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let note = if kind.is_dir() {
            rel(&format!("{name}/{name}.md"))
        } else if kind.is_file() && name.ends_with(".md") {
            rel(&name)
        } else {
            continue;
        };
        if let Ok(text) = fs::read_to_string(root.join(&note)) {
            out.push((note, text));
        }
    }
    out.sort();
    out
}
