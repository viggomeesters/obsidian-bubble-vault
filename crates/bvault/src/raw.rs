//! `bvault task stage`, `bvault raw adopt` and `bvault resolve`: put a source
//! in a raw package with a stable id, and find a package by that id.

use std::fs;
use std::path::Path;

use bubble_vault_core::Profile;
use bubble_vault_core::raw::{self, Origin, Purpose, Request};
use bubble_vault_core::rules::{EntryKind, Snapshot};
use serde_json::json;

use crate::checker::{snapshot, today, with_link_updates};
use crate::report::{PROMPT_SCHEMA, RAW_SCHEMA, RESOLVE_SCHEMA, change_summary, finding_json};
use crate::writes::{new_findings, print_findings};
use crate::{Exit, Flags, load};

/// Every note with its text, also those in ignored folders, so ids stay
/// unique across the whole vault. Hidden folders are not read.
pub(crate) fn all_notes(root: &Path, snap: &Snapshot) -> Vec<(String, String)> {
    snap.entries
        .iter()
        .filter(|e| e.kind == EntryKind::File && e.path.ends_with(".md"))
        .filter_map(|e| match snap.notes.get(&e.path) {
            Some(text) => Some((e.path.clone(), text.clone())),
            None => fs::read_to_string(root.join(&e.path))
                .ok()
                .map(|text| (e.path.clone(), text)),
        })
        .collect()
}

/// The source as a vault path, or a file outside the vault: its text, or
/// for any other file its size and SHA-256, so the copy can be checked.
enum Found {
    Inside(String),
    Outside {
        name: String,
        absolute: String,
        content: String,
    },
    Binary {
        name: String,
        absolute: String,
        size: u64,
        sha256: String,
    },
}

fn find_source(root: &Path, arg: &str) -> Result<Found, String> {
    let path = if Path::new(arg).is_absolute() {
        Path::new(arg).to_path_buf()
    } else if root.join(arg).exists() {
        root.join(arg)
    } else {
        Path::new(arg).to_path_buf()
    };
    let path = path.canonicalize().map_err(|e| format!("{arg}: {e}"))?;
    if !path.is_file() {
        return Err(format!("not a file: {arg}"));
    }
    if let Ok(rel) = path.strip_prefix(root) {
        let rel = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        return Ok(Found::Inside(rel));
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .ok_or_else(|| format!("not a file: {arg}"))?;
    let absolute = path.to_string_lossy().to_string();
    let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(match String::from_utf8(bytes) {
        Ok(content) => Found::Outside {
            name,
            absolute,
            content,
        },
        Err(_) => {
            let (size, sha256) = bubble_vault_fs::digest(&path)?;
            Found::Binary {
                name,
                absolute,
                size,
                sha256,
            }
        }
    })
}

/// Plan the package, check it against the rules and write it.
pub(crate) fn package(flags: &Flags, file: &str, purpose: Purpose) -> Result<Exit, String> {
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let topic = match purpose {
        Purpose::Task => flags.required("project")?,
        Purpose::Adopt => flags.required("into")?,
    };
    let at = crate::clock::at(flags, &profile)?;
    let day = today(flags)?;
    let snap = snapshot(&root, &profile, day)?;
    let notes = all_notes(&root, &snap);
    let ids: Vec<String> = raw::ids(notes.iter().map(|(p, t)| (p.as_str(), t.as_str())))
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    let source_id = crate::identity::source_id(flags, &profile)?;
    if let Some(id) = &source_id {
        // The source note itself may carry the value; it is no package yet.
        // A source that is gone (moved by an earlier run) is no reason to
        // fail: the package it went into is what the importer wants back.
        let own = file.trim_start_matches("./");
        let others: Vec<(String, String)> =
            notes.iter().filter(|(p, _)| p != own).cloned().collect();
        if let Some(path) = crate::identity::existing(&profile, &others, id)? {
            return existing(flags, &others, &path, id);
        }
    }
    let found = find_source(&root, file)?;
    let (origin, recorded) = match &found {
        Found::Inside(rel) => (Origin::Moved { from: rel }, rel.as_str()),
        Found::Outside {
            name,
            absolute,
            content,
        } => (Origin::Copied { name, content }, absolute.as_str()),
        Found::Binary {
            name,
            absolute,
            size,
            sha256,
        } => (
            Origin::External {
                name,
                from: absolute,
                size: *size,
                sha256,
            },
            absolute.as_str(),
        ),
    };
    let source = flags.get("source").unwrap_or(recorded);
    let author = flags.get("author").unwrap_or(&profile.author);
    if purpose == Purpose::Adopt && !flags.has("plain") {
        let (path, name) = match &found {
            Found::Inside(rel) => (root.join(rel), rel.rsplit('/').next().unwrap_or(rel)),
            Found::Outside { name, absolute, .. } | Found::Binary { name, absolute, .. } => {
                (absolute.into(), name.as_str())
            }
        };
        if let Some(bytes) = crate::mail::is_export(&path, name)? {
            return crate::mail::adopt(crate::mail::Adopt {
                flags,
                root: &root,
                profile: &profile,
                snap: &snap,
                ids: &ids,
                topic,
                at,
                day,
                origin,
                bytes: &bytes,
                source,
                author,
                source_id: source_id.as_ref(),
            });
        }
    }
    let request = Request {
        topic,
        origin,
        source,
        purpose,
        at,
        author,
        code: None,
    };
    let mut planned = raw::plan(&profile, &snap, &ids, &request).map_err(|e| e.to_string())?;
    if let Some(id) = &source_id {
        crate::identity::stamp_create(&mut planned.plan.changes, &planned.path, id)?;
    }
    let plan = with_link_updates(&snap, &planned.plan, true)?;
    let new = new_findings(&root, &profile, &plan, day)?;
    let dry = flags.has("dry-run");
    let refused = !new.is_empty() && !flags.has("allow-findings");
    let applied = !dry && !refused;
    if applied {
        bubble_vault_fs::apply(&root, &plan)?;
    }
    if flags.has("json") {
        let out = json!({
            "schema": RAW_SCHEMA,
            "id": planned.id,
            "path": planned.path,
            "file": planned.file,
            "source": planned.source,
            "applied": applied,
            "dry_run": dry,
            "changes": plan.changes.iter().map(change_summary).collect::<Vec<_>>(),
            "findings": new.iter().map(|f| finding_json(&profile, f)).collect::<Vec<_>>(),
        });
        println!("{out}");
    } else {
        print_findings(&new);
        if refused {
            println!(
                "{} new finding(s); nothing written (use --allow-findings to write anyway)",
                new.len()
            );
        }
        let verb = if applied { "did" } else { "would" };
        for change in &plan.changes {
            println!("{verb} {}", bubble_vault_fs::describe(change));
        }
        println!("{}  {}", planned.id, planned.path);
    }
    Ok(if refused { Exit::Findings } else { Exit::Clean })
}

/// The package that already has the source id: change nothing and say
/// where it is.
fn existing(
    flags: &Flags,
    notes: &[(String, String)],
    path: &str,
    id: &bubble_vault_core::identity::SourceId,
) -> Result<Exit, String> {
    let text = notes
        .iter()
        .find(|(p, _)| p == path)
        .map_or("", |(_, t)| t.as_str());
    let get = |key: &str| bubble_vault_core::frontmatter::get(text, key);
    let package_id = get("id").ok_or_else(|| {
        format!(
            "{path} already has {}={} but is no raw package (it has no id); nothing written",
            id.key, id.value
        )
    })?;
    if flags.has("json") {
        let out = json!({
            "schema": RAW_SCHEMA,
            "id": package_id,
            "path": path,
            "file": null,
            "source": get("source"),
            "applied": false,
            "dry_run": flags.has("dry-run"),
            "existing": true,
            "changes": [],
            "findings": [],
        });
        println!("{out}");
    } else {
        eprintln!(
            "bvault: {}={} is already in {path}; nothing written",
            id.key, id.value
        );
        println!("{package_id}  {path}");
    }
    Ok(Exit::Clean)
}

/// `bvault prompt <note>`: the AI prompt for a wiki or an event.
pub(crate) fn prompt(flags: &Flags, note: &str) -> Result<(), String> {
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    bubble_vault_fs::inside(&root, note)?;
    let snap = snapshot(&root, &profile, today(flags)?)?;
    let built =
        bubble_vault_core::prompt::build(&profile, &snap, note).map_err(|e| e.to_string())?;
    if flags.has("json") {
        let out = json!({
            "schema": PROMPT_SCHEMA,
            "note": note,
            "wiki": built.wiki,
            "events": built.events,
            "prompt": built.text,
        });
        println!("{out}");
    } else {
        print!("{}", built.text);
    }
    Ok(())
}

/// `bvault resolve <id>`: the note that carries `id`, wherever it moved.
pub(crate) fn resolve(flags: &Flags, id: &str) -> Result<(), String> {
    let (vault, profile, _): (_, Profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let snap = snapshot(&root, &profile, today(flags)?)?;
    let notes = all_notes(&root, &snap);
    let found = raw::resolve(id, notes.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let path = match found.as_slice() {
        [] => return Err(format!("no note has id {id}")),
        [path] => *path,
        more => {
            return Err(format!(
                "id {id} is on more than one note: {}",
                more.join(", ")
            ));
        }
    };
    if flags.has("json") {
        println!(
            "{}",
            json!({"schema": RESOLVE_SCHEMA, "id": id, "path": path})
        );
    } else {
        println!("{path}");
    }
    Ok(())
}
