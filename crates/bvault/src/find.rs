//! `bvault find "<question>"`: the notes whose words answer a question,
//! each with its path, heading and a quote as source.

use std::path::Path;

use bubble_vault_core::Profile;
use bubble_vault_core::find::{self, Hit};
use bubble_vault_core::rules::Snapshot;
use serde_json::json;

use crate::checker::{snapshot, today};
use crate::report::FIND_SCHEMA;
use crate::{Flags, load};

/// What an empty result means, in the JSON and the text output.
const NO_EVIDENCE: &str = "no_evidence: no note matches these words. This does not mean the fact is absent from the vault; it may be worded differently or not written down.";

/// The `--scope` folder, cleaned (`./dossiers/` is `dossiers`); an error
/// when it is not a folder in the vault.
pub(crate) fn scope(flags: &Flags, root: &Path) -> Result<Option<String>, String> {
    let scope = flags
        .get("scope")
        .map(|s| {
            s.split(['/', '\\'])
                .filter(|part| !part.is_empty() && *part != ".")
                .collect::<Vec<_>>()
                .join("/")
        })
        .filter(|s| !s.is_empty());
    if let Some(scope) = &scope {
        let dir = bubble_vault_fs::inside(root, scope)?;
        if !dir.is_dir() {
            return Err(format!("--scope is not a folder: {scope}"));
        }
    }
    Ok(scope)
}

/// The notes of the snapshot inside `scope`, without the templates folder.
pub(crate) fn scoped<'a>(
    snap: &'a Snapshot,
    profile: &Profile,
    scope: Option<&'a str>,
) -> impl Iterator<Item = (&'a str, &'a str)> {
    let templates = profile.folders.templates.trim_matches('/').to_string();
    let under = |path: &str, folder: &str| {
        path.strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('/'))
    };
    snap.notes
        .iter()
        .filter(move |(path, _)| {
            (templates.is_empty() || !under(path, &templates))
                && scope.is_none_or(|s| under(path, s))
        })
        .map(|(p, t)| (p.as_str(), t.as_str()))
}

pub(crate) fn find(flags: &Flags, question: &str) -> Result<(), String> {
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let scope = scope(flags, &root)?;
    let limit = match flags.get("limit") {
        Some(n) => n
            .parse::<usize>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(|| format!("--limit needs a positive number, not {n:?}"))?,
        None => 10,
    };
    let snap = snapshot(&root, &profile, today(flags)?)?;
    let notes = scoped(&snap, &profile, scope.as_deref());
    let hits = find::find(profile.locale, question, notes, limit).map_err(|e| e.to_string())?;
    let status = if hits.is_empty() {
        "no_evidence"
    } else {
        "found"
    };
    if flags.has("json") {
        let mut out = json!({
            "schema": FIND_SCHEMA,
            "query": question,
            "scope": scope,
            "status": status,
            "hits": hits.iter().map(hit_json).collect::<Vec<_>>(),
        });
        if hits.is_empty() {
            out["note"] = json!(NO_EVIDENCE);
        }
        println!("{out}");
    } else if hits.is_empty() {
        println!("{NO_EVIDENCE}");
    } else {
        for hit in &hits {
            let heading = hit
                .heading
                .as_deref()
                .map(|h| format!(" § {h}"))
                .unwrap_or_default();
            println!("{}:{}  {}{heading}", hit.path, hit.line, hit.title);
            println!("  > {}", hit.quote);
        }
    }
    Ok(())
}

fn hit_json(hit: &Hit) -> serde_json::Value {
    json!({
        "path": hit.path,
        "title": hit.title,
        "heading": hit.heading,
        "line": hit.line,
        "quote": hit.quote,
        "matched": hit.matched,
        "score": hit.score,
    })
}
