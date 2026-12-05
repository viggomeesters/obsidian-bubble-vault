//! `bvault assign <note> <owner> [--new]`: move an event or task package
//! into a dossier or contact wiki, through the same check and transaction
//! as `apply`.

use bubble_vault_core::move_note::{OwnerAction, OwnerMove, plan_owner_move_links};
use bubble_vault_core::slug::slugify;
use bubble_vault_core::writeset::apply_to_snapshot;
use bubble_vault_core::{Change, Profile, WriteSet};
use bubble_vault_fs::inside;

use crate::checker::{snapshot, today};
use crate::{Exit, Flags, load, wiki, writes};

/// `owner` is a wiki folder (or its wiki note); with `--new` it is the name
/// of a new dossier, made like New wiki makes it, or a path such as
/// `contacts/people/ada`: a new wiki at exactly that path, made from the
/// navigation page of its parent folder with that folder's template.
pub(crate) fn assign(flags: &Flags, note: &str, owner: &str) -> Result<Exit, String> {
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    inside(&root, note)?;
    let at = crate::clock::at(flags, &profile)?;
    let snap = snapshot(&root, &profile, today(flags)?)?;
    let expects = crate::expect::parse(flags)?;
    crate::expect::check(&expects, &root, Some(note), |p| snap.notes.get(p).cloned())?;
    let base = root.to_str();
    // A new dossier: its files and its tile first, then the move into it.
    let mut made: Vec<Change> = Vec::new();
    let (snap, owner) = if flags.has("new") {
        let new = new_owner(&profile, owner)?;
        if !snap.notes.contains_key(&new.page) {
            let hint = if new.wanted.is_some() {
                " (an owner with / or \\ is a path; give a name without them for a dossier)"
            } else {
                ""
            };
            return Err(format!(
                "{} is missing; --new makes the wiki from there{hint}",
                new.page
            ));
        }
        if let Some(wanted) = &new.wanted {
            inside(&root, wanted)?;
        }
        let (path, changes) = wiki::plan(&profile, &snap, &new.page, &new.title, at, base)?;
        // A path names exactly where the wiki goes: a taken name (-2), a
        // name cut short or a folder that is no wiki area (the dossiers
        // folder) is refused.
        if let Some(wanted) = &new.wanted
            && path.rsplit_once('/').map(|(d, _)| d) != Some(wanted.as_str())
        {
            return Err(format!(
                "--new {owner} would make {path}, not a wiki in {wanted}; \
                 a taken name or a folder that is no wiki area is refused \
                 (assign to an existing wiki without --new)"
            ));
        }
        made = changes;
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
    writes::apply_move_plan(flags, &root, &profile, &plan, &skipped, Some((note, &text)))
}

/// Where a `--new` owner is made: the navigation page, the title and, for a
/// path, the folder the new wiki must be.
struct NewOwner {
    page: String,
    title: String,
    wanted: Option<String>,
}

/// A plain name becomes a dossier, as before; a path (with `/`) becomes a
/// wiki at that path, made from the navigation page of its parent folder.
/// A path out of the vault is refused.
fn new_owner(profile: &Profile, owner: &str) -> Result<NewOwner, String> {
    let dossier = |title: &str| {
        let dossiers = profile.folders.dossiers.trim_matches('/');
        let name = dossiers.rsplit('/').next().unwrap_or(dossiers);
        NewOwner {
            page: format!("{dossiers}/{name}.md"),
            title: title.to_string(),
            wanted: None,
        }
    };
    if !owner.contains(['/', '\\']) && owner != ".." {
        return Ok(dossier(owner));
    }
    let path = wiki::relative(owner, "--new")?;
    let Some((parent, title)) = path.rsplit_once('/') else {
        // `garden/` is still a plain name.
        return Ok(dossier(&path));
    };
    let name = parent.rsplit('/').next().unwrap_or(parent);
    // The last part is the title; its folder is its slug, as + New wiki
    // names it (`Ada Lovelace` → `ada-lovelace`).
    let slug = slugify(title).unwrap_or_else(|| "wiki".to_string());
    Ok(NewOwner {
        page: format!("{parent}/{name}.md"),
        title: title.to_string(),
        wanted: Some(format!("{parent}/{slug}")),
    })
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
