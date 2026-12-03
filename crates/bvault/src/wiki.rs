//! `bvault wiki new <title> --in <folder>`: make a wiki (a dossier, or a
//! person or organization contact card with its own `id`) the way + New
//! wiki does from the navigation page of `<folder>`, through the same check
//! and transaction as `apply`.

use bubble_vault_core::add;
use bubble_vault_core::date::DateTime;
use bubble_vault_core::rules::Snapshot;
use bubble_vault_core::rules::navigation::add_tile;
use bubble_vault_core::{Change, Profile, WriteSet};
use bubble_vault_fs::inside;

use crate::checker::{snapshot, today};
use crate::{Exit, Flags, load, writes};

pub(crate) fn new(flags: &Flags, title: &str) -> Result<Exit, String> {
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let folder = flags.required("in")?.trim_matches('/').to_string();
    if folder.is_empty() {
        return Err("--in needs a folder".into());
    }
    inside(&root, &folder)?;
    let at = crate::clock::at(flags, &profile)?;
    let snap = snapshot(&root, &profile, today(flags)?)?;
    let name = folder.rsplit('/').next().unwrap_or(&folder);
    let page = format!("{folder}/{name}.md");
    let (_, changes) = plan(&profile, &snap, &page, title, at, root.to_str())?;
    let plan = WriteSet { changes };
    writes::apply_plan(flags, &root, &profile, &plan, &[])
}

/// The files of a new wiki made from the navigation page `page`, its tile
/// on that page included, and the path of its wiki note.
pub(crate) fn plan(
    profile: &Profile,
    snap: &Snapshot,
    page: &str,
    title: &str,
    at: DateTime,
    base: Option<&str>,
) -> Result<(String, Vec<Change>), String> {
    if title.trim().is_empty() {
        return Err("a new wiki needs a title".into());
    }
    if !snap.notes.contains_key(page) {
        return Err(format!("{page} is missing; a new wiki is made from there"));
    }
    if add::target(profile, page) != Some("wiki") {
        return Err(format!(
            "no wiki can be made from {page}: it is no navigation page or it is the inbox \
             (a nested folder needs to be in layout.navigation)"
        ));
    }
    let plan = add::plan(profile, page, title, at, &new_id(), base, |p| {
        snap.entries.iter().any(|e| e.path.eq_ignore_ascii_case(p))
    })
    .map_err(|e| e.to_string())?;
    let add::Plan::Create {
        path,
        mut changes,
        tile,
    } = plan
    else {
        return Err(format!("{page} is not a navigation page"));
    };
    if let Some(tile) = tile
        && let Some(text) = snap.notes.get(&tile.page)
        && let Some(change) = add_tile(&tile.page, text, &path, &tile.title)
    {
        changes.push(change);
    }
    Ok((path, changes))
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
