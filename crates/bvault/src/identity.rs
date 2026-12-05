//! `--source-id key=value` and `bvault resolve --key key=value`: find the
//! note an importer made before, anywhere in the vault, instead of making a
//! second one.

use std::path::Path;

use bubble_vault_core::identity::{self, SourceId};
use bubble_vault_core::{Change, Profile};
use serde_json::json;

use crate::checker::{snapshot, today};
use crate::report::{RESOLVE_SCHEMA, RESULT_SCHEMA};
use crate::{Flags, load};

/// The commands that take `--source-id`.
pub(crate) fn supported(words: &[&str]) -> bool {
    matches!(
        words,
        ["capture", "note" | "task"]
            | ["capture", "bookmark", _]
            | ["raw", "adopt", _]
            | ["task", "stage", _]
    )
}

/// `--source-id`, checked against `[identity] keys`.
pub(crate) fn source_id(flags: &Flags, profile: &Profile) -> Result<Option<SourceId>, String> {
    flags
        .get("source-id")
        .map(|arg| SourceId::parse(profile, arg).map_err(|e| format!("--source-id: {e}")))
        .transpose()
}

/// The one note that already holds `id`, or none. More than one is an
/// error: the importer has to pick.
pub(crate) fn existing(
    profile: &Profile,
    notes: &[(String, String)],
    id: &SourceId,
) -> Result<Option<String>, String> {
    let found = identity::find(
        profile,
        id,
        notes.iter().map(|(p, t)| (p.as_str(), t.as_str())),
    );
    match found.as_slice() {
        [] => Ok(None),
        [path] => Ok(Some((*path).to_string())),
        more => Err(format!(
            "{}={} is on more than one note: {}",
            id.key,
            id.value,
            more.join(", ")
        )),
    }
}

/// [`existing`], reading the whole vault under `root`.
pub(crate) fn existing_in(
    flags: &Flags,
    root: &Path,
    profile: &Profile,
    id: &SourceId,
) -> Result<Option<String>, String> {
    let snap = snapshot(root, profile, today(flags)?)?;
    existing(profile, &crate::raw::all_notes(root, &snap), id)
}

/// Set the identity field on the new note `path` in `changes`.
pub(crate) fn stamp_create(
    changes: &mut [Change],
    path: &str,
    id: &SourceId,
) -> Result<(), String> {
    for change in changes {
        if let Change::Create { path: p, content } = change
            && p == path
        {
            *content = identity::stamp(content, id)?;
            return Ok(());
        }
    }
    Err(format!("internal: no new note {path} to set {} on", id.key))
}

/// Print the note that already has the source id: its path, or a
/// `bubble-vault.result.v1` object with `existing: true` under --json.
pub(crate) fn print_existing(flags: &Flags, path: &str, id: &SourceId) {
    if flags.has("json") {
        let out = json!({
            "schema": RESULT_SCHEMA,
            "applied": false,
            "dry_run": flags.has("dry-run"),
            "path": path,
            "changes": [],
            "existing": true,
        });
        println!("{out}");
    } else {
        println!("{path}");
        eprintln!(
            "bvault: {}={} is already in {path}; nothing written",
            id.key, id.value
        );
    }
}

/// `bvault resolve --key key=value`: the note with that identity field.
pub(crate) fn resolve(flags: &Flags, arg: &str) -> Result<(), String> {
    let (vault, profile, _) = load(flags)?;
    let id = SourceId::parse(&profile, arg).map_err(|e| format!("--key: {e}"))?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let path = existing_in(flags, &root, &profile, &id)?
        .ok_or_else(|| format!("no note has {}={}", id.key, id.value))?;
    if flags.has("json") {
        let out = json!({
            "schema": RESOLVE_SCHEMA,
            "key": id.key,
            "value": id.value,
            "path": path,
        });
        println!("{out}");
    } else {
        println!("{path}");
    }
    Ok(())
}
