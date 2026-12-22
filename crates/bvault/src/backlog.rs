//! `bvault backlog`: per wiki, the events that wait to be processed into it,
//! for the whole vault in one read. The same events `bvault prompt <wiki>`
//! lists (`prompt::backlog`).

use bubble_vault_core::frontmatter;
use bubble_vault_core::prompt;
use bubble_vault_core::rules::layout::is_wiki;
use bubble_vault_core::rules::{EntryKind, Snapshot};
use serde_json::{Value, json};

use crate::Flags;
use crate::checker::{snapshot, today};
use crate::report::BACKLOG_SCHEMA;

/// A frontmatter value without quotes and surrounding space; `None` when
/// missing or empty.
fn plain(text: Option<&String>, key: &str) -> Option<String> {
    let value = frontmatter::get(text?, key)?;
    let value = value.trim().trim_matches(['"', '\'']).trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// The day of an event: `event_date`, else the date its file name starts
/// with (`YYYYMMDD-…`), as the cockpit shows it.
fn day(text: Option<&String>, path: &str) -> Option<String> {
    if let Some(d) = plain(text, "event_date") {
        return Some(d.chars().take(10).collect());
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    let digits = name.get(..8)?;
    digits
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| format!("{}-{}-{}", &digits[..4], &digits[4..6], &digits[6..]))
}

fn event_json(snap: &Snapshot, path: &str) -> Value {
    let text = snap.notes.get(path);
    json!({
        "path": path,
        "type": plain(text, "type"),
        "date": day(text, path),
        "wiki_status": plain(text, "wiki_status"),
    })
}

/// The folder a wiki note belongs to.
fn owner_of(wiki: &str) -> &str {
    wiki.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// `bvault backlog [--owner <folder>]`.
pub(crate) fn backlog(flags: &Flags) -> Result<(), String> {
    let (vault, profile, _) = crate::load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let snap = snapshot(&root, &profile, today(flags)?)?;
    let mut rows = prompt::backlog(&profile, &snap);
    if let Some(folder) = flags.get("owner") {
        let folder = folder.trim_matches('/');
        let name = folder.rsplit('/').next().unwrap_or(folder);
        let wiki = format!("{folder}/{name}.md");
        let exists = snap
            .entries
            .iter()
            .any(|e| e.kind == EntryKind::File && e.path == wiki);
        if !exists || !is_wiki(&profile, &wiki) {
            return Err(format!(
                "{folder} is no dossier or contact folder (no wiki note {wiki})"
            ));
        }
        rows.retain(|b| b.wiki == wiki);
        if rows.is_empty() {
            rows.push(prompt::Backlog {
                wiki,
                events: Vec::new(),
            });
        }
    }
    // Most events first, then by wiki.
    rows.sort_by(|a, b| {
        b.events
            .len()
            .cmp(&a.events.len())
            .then(a.wiki.cmp(&b.wiki))
    });
    let total: usize = rows.iter().map(|b| b.events.len()).sum();
    if flags.has("json") {
        let owners: Vec<Value> = rows
            .iter()
            .map(|b| {
                json!({
                    "owner": owner_of(&b.wiki),
                    "wiki": b.wiki,
                    "count": b.events.len(),
                    "events": b.events.iter().map(|e| event_json(&snap, e)).collect::<Vec<_>>(),
                })
            })
            .collect();
        let out = json!({"schema": BACKLOG_SCHEMA, "total": total, "owners": owners});
        println!("{out}");
    } else {
        for b in &rows {
            println!("{:>5}  {}", b.events.len(), owner_of(&b.wiki));
        }
        println!(
            "{total} unprocessed event(s) in {} wiki(s)",
            rows.iter().filter(|b| !b.events.is_empty()).count()
        );
    }
    Ok(())
}
