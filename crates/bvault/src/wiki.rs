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
    let folder = relative(flags.required("in")?, "--in")?;
    let at = crate::clock::at(flags, &profile)?;
    let snap = snapshot(&root, &profile, today(flags)?)?;
    let name = folder.rsplit('/').next().unwrap_or(&folder);
    let page = format!("{folder}/{name}.md");
    let (path, changes) = plan(&profile, &snap, &page, title, at, root.to_str())?;
    inside(&root, &folder)?;
    // + New wiki puts a wiki from a folder that is no wiki area under the
    // dossiers folder; the CLI makes it only where --in says.
    let landed = path.rsplitn(3, '/').nth(2).unwrap_or("");
    if landed != folder {
        return Err(format!(
            "a wiki from {folder} would be made in {landed}, not in {folder}; \
             use --in {landed}"
        ));
    }
    let plan = WriteSet { changes };
    writes::apply_plan(flags, &root, &profile, &plan, &[], None)
}

/// `raw` (given as `what`, such as `--in`) as a vault-relative folder: `.`
/// and empty parts dropped; an absolute path or `..` refused.
pub(crate) fn relative(raw: &str, what: &str) -> Result<String, String> {
    let absolute = raw.starts_with('/')
        || raw.starts_with('\\')
        || (raw.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && raw.as_bytes().get(1) == Some(&b':'));
    if absolute {
        return Err(format!("{what} {raw}: give a folder relative to the vault"));
    }
    let parts: Vec<&str> = raw
        .split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    if parts.contains(&"..") {
        return Err(format!(
            "{what} {raw}: the folder must stay inside the vault"
        ));
    }
    if parts.is_empty() {
        return Err(format!("{what} needs a folder"));
    }
    Ok(parts.join("/"))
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
    // The reference wikis' notes and Bases (`bases_from`), for copies.
    let mut files = snap.bases.clone();
    for note in profile
        .templates
        .wiki
        .iter()
        .filter_map(bubble_vault_core::bases::reference_note)
    {
        if let Some(text) = snap.notes.get(&note) {
            files.insert(note, text.clone());
        }
    }
    let plan = add::plan_with(profile, page, title, at, &new_id(), base, &files, |p| {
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
