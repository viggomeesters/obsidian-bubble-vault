//! `bvault capture note|task --into <folder>` and `--route auto`: a capture
//! placed with its owner right away, with `--placed-by` saying who placed it
//! and why. Without these flags `capture` keeps the inbox route.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use bubble_vault_core::capture::{self, Capture, Placement};
use bubble_vault_core::identity::SourceId;
use bubble_vault_core::move_note::owner_wiki;
use bubble_vault_core::route::{self, Decision};
use bubble_vault_core::rules::EntryKind;
use bubble_vault_core::{Change, Profile, WriteSet};
use serde_json::json;

use crate::checker::{snapshot, today};
use crate::{Flags, identity, wiki};

/// Full-text hits read for a suggestion.
const SUGGEST_HITS: usize = 10;

/// Whether `capture` is asked to place the capture (see the module docs).
pub(crate) fn wanted(flags: &Flags) -> bool {
    flags.has("into") || flags.has("route") || flags.has("placed-by")
}

/// The owner up front or by routing, then the capture in one checked write.
pub(crate) fn capture(
    flags: &Flags,
    profile: &Profile,
    root: &Path,
    request: &Capture<'_>,
    source_id: Option<&SourceId>,
) -> Result<(), String> {
    let into = flags
        .get("into")
        .map(|raw| wiki::relative(raw, "--into"))
        .transpose()?;
    let auto = match flags.get("route") {
        None => false,
        Some("auto") => true,
        Some(other) => return Err(format!("--route takes auto, not {other:?}")),
    };
    if into.is_some() && auto {
        return Err("use --into <folder> or --route auto, not both".into());
    }
    let placed_by = match flags.get("placed-by").map(str::trim) {
        Some("") => return Err("--placed-by needs a name".into()),
        other => other,
    };
    if placed_by.is_some() && into.is_none() && !auto {
        return Err("--placed-by needs --into <folder> or --route auto".into());
    }

    let snap = snapshot(root, profile, today(flags)?)?;
    let files: Vec<&str> = snap
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .map(|e| e.path.as_str())
        .collect();
    let wikis = wiki_texts(profile, root, &snap);
    let decision = match &into {
        Some(folder) => {
            let name = folder.rsplit('/').next().unwrap_or(folder);
            let note = format!("{folder}/{name}.md");
            if !(files.contains(&note.as_str()) && owner_wiki(profile, &note)) {
                return Err(format!(
                    "--into {folder} is not an owner: give a dossier or contact wiki folder with its folder note ({note})"
                ));
            }
            Decision {
                owner: Some(folder.clone()),
                reason: "placed with --into".to_string(),
                matches: Vec::new(),
                suggested: None,
            }
        }
        None => decide(profile, root, &snap, &wikis, request.text),
    };
    // `--into` alone is a plain choice; the reason is written when routing
    // decided it or someone is named as placing it.
    let reason = (auto || placed_by.is_some()).then_some(decision.reason.as_str());
    // A task with an owner takes the task category of the owner's wiki, as
    // `assign` gives it.
    let category = decision.owner.as_deref().and_then(|folder| {
        let name = folder.rsplit('/').next().unwrap_or(folder);
        capture::owner_category(profile, &format!("{folder}/{name}.md"), |p| {
            wikis.get(p).map(String::as_str)
        })
    });
    let request = Capture {
        owner: category.as_deref().or(request.owner),
        ..*request
    };
    let request = &request;
    let placement = Placement {
        owner: decision.owner.as_deref(),
        reason,
        suggested: decision.suggested.as_deref(),
        placed_by,
        files: &files,
    };

    // A second capture can take the same name between planning and
    // writing; plan again with the next suffix.
    for _ in 0..5 {
        let mut change = capture::plan_placed(profile, request, &placement, |rel| {
            fs::symlink_metadata(root.join(rel)).is_ok()
        })
        .map_err(|e| e.to_string())?;
        let Change::Create { path, .. } = &change else {
            return Err("internal: expected a Create change".into());
        };
        let path = path.clone();
        if let Some(id) = source_id {
            identity::stamp_create(std::slice::from_mut(&mut change), &path, id)?;
        }
        let Change::Create { content, .. } = &change else {
            return Err("internal: expected a Create change".into());
        };
        if flags.has("dry-run") {
            if !print(flags, false, &path, &change, &decision) {
                println!("{path}");
                print!("{content}");
                note_reason(&decision);
            }
            return Ok(());
        }
        let plan = WriteSet {
            changes: vec![change.clone()],
        };
        match bubble_vault_fs::apply(root, &plan) {
            Ok(()) => {
                if !print(flags, true, &path, &change, &decision) {
                    println!("{path}");
                    note_reason(&decision);
                }
                return Ok(());
            }
            Err(error) => {
                // Only a package name taken in the meantime is worth a
                // second plan; anything else is the answer.
                let message = String::from(error);
                if message.ends_with("already exists; nothing written") {
                    continue;
                }
                return Err(message);
            }
        }
    }
    Err("the package name kept being taken while planning; nothing written".into())
}

/// `--route auto`: the owner the text names, else the inbox with a
/// suggestion (from the names, else from the best full-text hit).
fn decide(
    profile: &Profile,
    root: &Path,
    snap: &bubble_vault_core::rules::Snapshot,
    wikis: &BTreeMap<String, String>,
    text: &str,
) -> Decision {
    let owners = route::owners(profile, &snap.entries, |p| wikis.get(p).map(String::as_str));
    let mut decision = route::decide(text, &owners);
    // Every note is read only for the full-text suggestion, and only when
    // no name matched.
    if decision.matches.is_empty() {
        let notes: BTreeMap<String, String> =
            crate::raw::all_notes(root, snap).into_iter().collect();
        let templates = profile.folders.templates.trim_matches('/');
        let in_templates = |p: &str| {
            !templates.is_empty()
                && p.strip_prefix(templates)
                    .is_some_and(|rest| rest.starts_with('/'))
        };
        let pool = notes
            .iter()
            .filter(|(p, _)| !in_templates(p))
            .map(|(p, t)| (p.as_str(), t.as_str()));
        // A question find refuses (a secret word, no words) gives no
        // suggestion; the capture itself goes on.
        if let Ok(hits) = bubble_vault_core::find::find(profile.locale, text, pool, SUGGEST_HITS) {
            decision.suggest_from_hits(&owners, hits.iter().map(|h| h.path.as_str()));
        }
    }
    decision
}

/// The text of every owner's folder note, from the snapshot, else from
/// disk.
fn wiki_texts(
    profile: &Profile,
    root: &Path,
    snap: &bubble_vault_core::rules::Snapshot,
) -> BTreeMap<String, String> {
    route::owner_folders(profile, &snap.entries)
        .into_iter()
        .filter_map(|folder| {
            let name = folder.rsplit('/').next().unwrap_or(&folder);
            let note = format!("{folder}/{name}.md");
            let text = match snap.notes.get(&note) {
                Some(text) => text.clone(),
                None => fs::read_to_string(root.join(&note)).ok()?,
            };
            Some((note, text))
        })
        .collect()
}

/// With --json, the `bubble-vault.result.v1` object with the placement.
fn print(flags: &Flags, applied: bool, path: &str, change: &Change, d: &Decision) -> bool {
    if !flags.has("json") {
        return false;
    }
    let mut out = crate::report::result_value(
        flags,
        applied,
        Some(path),
        std::slice::from_ref(change),
        None,
    );
    out["owner"] = json!(d.owner);
    out["routed"] = json!(d.owner.is_some());
    out["reason"] = json!(d.reason);
    out["matches"] = d
        .matches
        .iter()
        .map(|m| json!({"owner": m.owner, "term": m.term, "field": m.field.as_str()}))
        .collect();
    out["suggested"] = json!(d.suggested);
    println!("{out}");
    true
}

/// The placement on stderr, so stdout keeps only the path.
fn note_reason(d: &Decision) {
    match (&d.owner, &d.suggested) {
        (Some(owner), _) => eprintln!("bvault: placed in {owner}: {}", d.reason),
        (None, Some(s)) => eprintln!("bvault: kept in the inbox ({}); suggested: {s}", d.reason),
        (None, None) => eprintln!("bvault: kept in the inbox ({})", d.reason),
    }
}
