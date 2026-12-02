//! `bvault assign <note> <owner> [--new]`: move an event or task package
//! into a dossier or contact wiki, through the same check and transaction
//! as `apply`.

use bubble_vault_core::add;
use bubble_vault_core::move_note::{OwnerAction, OwnerMove, plan_owner_move_links};
use bubble_vault_core::rules::navigation::add_tile;
use bubble_vault_core::writeset::apply_to_snapshot;
use bubble_vault_core::{Change, WriteSet};
use bubble_vault_fs::inside;

use crate::checker::{snapshot, today};
use crate::{Exit, Flags, load, now, writes};

/// `owner` is a wiki folder (or its wiki note); with `--new` it is the name
/// of a new dossier, made like New wiki makes it.
pub(crate) fn assign(flags: &Flags, note: &str, owner: &str) -> Result<Exit, String> {
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    inside(&root, note)?;
    let at = match flags.get("at") {
        Some(text) => bubble_vault_core::date::DateTime::parse(text).map_err(|e| e.to_string())?,
        None => now()?,
    };
    let snap = snapshot(&root, &profile, today(flags)?)?;
    let base = root.to_str();
    // A new dossier: its files and its tile first, then the move into it.
    let mut made: Vec<Change> = Vec::new();
    let (snap, owner) = if flags.has("new") {
        let dossiers = profile.folders.dossiers.trim_matches('/');
        let name = dossiers.rsplit('/').next().unwrap_or(dossiers);
        let page = format!("{dossiers}/{name}.md");
        if !snap.notes.contains_key(&page) {
            return Err(format!(
                "{page} is missing; --new makes the dossier from there"
            ));
        }
        let plan = add::plan(&profile, &page, owner, at, &new_id(), base, |p| {
            snap.entries.iter().any(|e| e.path.eq_ignore_ascii_case(p))
        })
        .map_err(|e| e.to_string())?;
        let add::Plan::Create {
            path,
            changes,
            tile,
        } = plan
        else {
            return Err(format!("{page} is not a navigation page"));
        };
        made = changes;
        if let Some(tile) = tile
            && let Some(text) = snap.notes.get(&tile.page)
            && let Some(change) = add_tile(&tile.page, text, &path, &tile.title)
        {
            made.push(change);
        }
        let with = apply_to_snapshot(
            &profile,
            &snap,
            &WriteSet {
                changes: made.clone(),
            },
        )
        .map_err(|e| e.to_string())?;
        let folder = path
            .rsplit_once('/')
            .map_or(String::new(), |(d, _)| d.to_string());
        (with, folder)
    } else {
        let owner = owner.trim_matches('/');
        // The wiki note names its folder too.
        let folder = match owner.strip_suffix(".md").and_then(|o| o.rsplit_once('/')) {
            Some((folder, _)) => folder.to_string(),
            None => owner.to_string(),
        };
        (snap, folder)
    };
    let text = snap
        .notes
        .get(note)
        .ok_or_else(|| format!("not a note file: {note}"))?
        .clone();
    let m = OwnerMove {
        note,
        text: &text,
        owner: &owner,
        action: OwnerAction::Assign,
        at,
        base,
        old_category: None,
        new_category: None,
    };
    let moved = plan_owner_move_links(&profile, &snap, &m).map_err(|e| e.to_string())?;
    let mut plan = merge(made, moved);
    let skipped = writes::add_scope_links(flags, &root, &profile, &snap, &mut plan)?;
    writes::apply_plan(flags, &root, &profile, &plan, &skipped)
}

/// The new dossier's changes, then the move. A change of the move to a
/// file the dossier makes or changes (its note, the navigation page) goes
/// into that change, so every file is written once.
fn merge(made: Vec<Change>, moved: WriteSet) -> WriteSet {
    let mut changes = made;
    for change in moved.changes {
        if let Change::Replace { path, after, .. } = &change
            && let Some(earlier) = changes.iter_mut().find(|c| match c {
                Change::Replace { path: p, .. } | Change::Create { path: p, .. } => p == path,
                _ => false,
            })
        {
            match earlier {
                Change::Replace { after: text, .. } | Change::Create { content: text, .. } => {
                    *text = after.clone();
                }
                _ => {}
            }
            continue;
        }
        changes.push(change);
    }
    WriteSet { changes }
}

/// An id for a new wiki's `{id}`: random enough to stay unique in a vault.
fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    for _ in 0..2 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        out.push_str(&format!("{:016x}", h.finish()));
    }
    format!(
        "{}-{}-4{}-a{}-{}",
        &out[0..8],
        &out[8..12],
        &out[13..16],
        &out[17..20],
        &out[20..32]
    )
}
