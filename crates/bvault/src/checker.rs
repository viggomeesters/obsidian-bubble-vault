//! `bvault check` and `bvault fix`: run the vault rules and apply their
//! planned fixes on disk.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use bubble_vault_core::date::Date;
use bubble_vault_core::links::rename_updates;
use bubble_vault_core::rules::empty_folder::SYSTEM_FILES;
use bubble_vault_core::rules::{Entry, EntryKind, Finding, Snapshot, check_all, is_skipped};
use bubble_vault_core::{Change, Profile, WriteSet};
use serde_json::{Value, json};

use crate::{Flags, apply_replace, check_relative, inside, load, now};

/// `fix --all` stops after this many fixes, as a guard against a rule that
/// keeps planning new work.
const MAX_FIXES: usize = 1000;

pub(crate) fn check(flags: &Flags) -> Result<(), String> {
    let (vault, profile, _) = load(flags)?;
    let snapshot = snapshot(&vault, &profile, today(flags)?)?;
    let findings = check_all(&profile, &snapshot);
    if flags.has("json") {
        let list: Vec<Value> = findings.iter().map(finding_json).collect();
        println!("{}", Value::Array(list));
        return Ok(());
    }
    for f in &findings {
        let marker = match (&f.fix, f.auto) {
            (Some(_), true) => " [auto]",
            (Some(_), false) => " [fix]",
            (None, _) => "",
        };
        println!("{}  {}{marker}", f.id(), f.message);
    }
    let auto = findings.iter().filter(|f| f.auto).count();
    println!("{} finding(s), {auto} fixed by `fix --all`", findings.len());
    Ok(())
}

pub(crate) fn fix(flags: &Flags, id: Option<&str>) -> Result<(), String> {
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let today = today(flags)?;
    let dry = flags.has("dry-run");
    let with_links = flags.has("with-links");

    match (id, flags.has("all")) {
        (Some(_), true) | (None, false) => Err("give one finding id or --all".into()),
        (Some(id), false) => {
            let snapshot = snapshot(&root, &profile, today)?;
            let found = check_all(&profile, &snapshot)
                .into_iter()
                .find(|f| f.id() == id)
                .ok_or_else(|| format!("no finding {id}; run `bvault check` for current ids"))?;
            let fix = found
                .fix
                .as_ref()
                .ok_or_else(|| format!("{id} has no fix; resolve it by hand"))?;
            let plan = with_link_updates(&snapshot, fix, with_links)?;
            report(&found, &plan, dry);
            if !dry {
                apply(&root, &plan)?;
            }
            Ok(())
        }
        (None, true) => {
            if dry {
                let snapshot = snapshot(&root, &profile, today)?;
                for found in check_all(&profile, &snapshot).iter().filter(|f| f.auto) {
                    if let Some(fix) = &found.fix {
                        match with_link_updates(&snapshot, fix, with_links) {
                            Ok(plan) => report(found, &plan, true),
                            Err(e) => println!("skip {}: {e}", found.id()),
                        }
                    }
                }
                return Ok(());
            }
            let mut tried = BTreeSet::new();
            let (mut done, mut skipped) = (0, 0);
            while done + skipped < MAX_FIXES {
                // Every fix changes the tree, so plan the next one afresh.
                let snapshot = snapshot(&root, &profile, today)?;
                let Some(found) = check_all(&profile, &snapshot)
                    .into_iter()
                    .find(|f| f.auto && !tried.contains(&f.id()))
                else {
                    break;
                };
                tried.insert(found.id());
                let Some(fix) = &found.fix else { continue };
                let result = with_link_updates(&snapshot, fix, with_links)
                    .and_then(|plan| apply(&root, &plan).map(|()| plan));
                match result {
                    Ok(plan) => {
                        report(&found, &plan, false);
                        done += 1;
                    }
                    Err(e) => {
                        println!("skip {}: {e}", found.id());
                        skipped += 1;
                    }
                }
            }
            println!("{done} fixed, {skipped} skipped");
            Ok(())
        }
    }
}

pub(crate) fn today(flags: &Flags) -> Result<Date, String> {
    match flags.get("today") {
        Some(text) => Date::parse(text).map_err(|e| e.to_string()),
        None => now().map(|at| at.date),
    }
}

/// The tree below the vault and the text of every note the rules may read.
pub(crate) fn snapshot(vault: &Path, profile: &Profile, today: Date) -> Result<Snapshot, String> {
    let mut entries = Vec::new();
    let mut links = BTreeSet::new();
    walk(vault, vault, &mut entries, &mut links).map_err(|e| e.to_string())?;
    let mut notes = BTreeMap::new();
    for entry in &entries {
        // A symlinked note is never read: we could not write it back.
        if entry.kind == EntryKind::File
            && entry.path.ends_with(".md")
            && !links.contains(&entry.path)
            && !is_skipped(&entry.path, &profile.folders.ignore)
        {
            match fs::read_to_string(vault.join(&entry.path)) {
                Ok(text) => {
                    notes.insert(entry.path.clone(), text);
                }
                Err(e) => eprintln!("bvault: skipping {}: {e}", entry.path),
            }
        }
    }
    Ok(Snapshot {
        entries,
        notes,
        today,
        base: vault
            .canonicalize()
            .ok()
            .and_then(|p| p.to_str().map(str::to_string)),
    })
}

/// Collect every file and folder below `dir`, without entering hidden
/// folders or following symbolic links. Symbolic links are listed as files
/// and also collected in `links`.
fn walk(
    root: &Path,
    dir: &Path,
    out: &mut Vec<Entry>,
    links: &mut BTreeSet<String>,
) -> std::io::Result<()> {
    for item in fs::read_dir(dir)? {
        let item = item?;
        let path = item.path();
        let rel = path
            .strip_prefix(root)
            .map_err(std::io::Error::other)?
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let kind = item.file_type()?;
        if kind.is_dir() {
            let hidden = item.file_name().to_string_lossy().starts_with('.');
            out.push(Entry {
                path: rel,
                kind: EntryKind::Folder,
            });
            if !hidden {
                walk(root, &path, out, links)?;
            }
        } else {
            if kind.is_symlink() {
                links.insert(rel.clone());
            }
            out.push(Entry {
                path: rel,
                kind: EntryKind::File,
            });
        }
    }
    Ok(())
}

/// The fix plus the link updates its renames need. Renaming something other
/// notes link to is refused unless the caller allows link updates.
pub(crate) fn with_link_updates(
    snapshot: &Snapshot,
    fix: &WriteSet,
    with_links: bool,
) -> Result<WriteSet, String> {
    let files: Vec<&str> = snapshot
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .map(|e| e.path.as_str())
        .collect();
    // Every file's path before the fix → its path after the fix's renames.
    let mut current: Vec<(&str, String)> = files.iter().map(|f| (*f, f.to_string())).collect();
    for change in &fix.changes {
        let Change::Rename { from, to } = change else {
            continue;
        };
        let prefix = format!("{from}/");
        // Files in hidden folders are not in the snapshot, so links to them
        // could not be checked.
        if let Some(hidden) = snapshot.entries.iter().find(|e| {
            e.path
                .strip_prefix(&prefix)
                .is_some_and(|rest| rest.split('/').any(|p| p.starts_with('.')))
                && e.kind == EntryKind::Folder
        }) {
            return Err(format!(
                "{from} holds the hidden folder {}; move it by hand",
                hidden.path
            ));
        }
        for (_, path) in &mut current {
            if path == from {
                *path = to.clone();
            } else if let Some(rest) = path.strip_prefix(&prefix) {
                *path = format!("{to}/{rest}");
            }
        }
    }
    let moves: BTreeMap<String, String> = current
        .into_iter()
        .filter(|(old, new)| old != new)
        .map(|(old, new)| (old.to_string(), new))
        .collect();
    let updates = if moves.is_empty() {
        Vec::new()
    } else {
        rename_updates(&files, &snapshot.notes, &moves)
    };
    if !updates.is_empty() && !with_links {
        return Err(format!(
            "this rename changes links in {} note(s); run again with --with-links",
            updates.len()
        ));
    }
    let mut changes = fix.changes.clone();
    changes.extend(updates);
    Ok(WriteSet { changes })
}

fn report(found: &Finding, plan: &WriteSet, dry: bool) {
    println!("{} {}", if dry { "would fix" } else { "fixed" }, found.id());
    for change in &plan.changes {
        println!("  {}", describe(change));
    }
}

pub(crate) fn describe(change: &Change) -> String {
    match change {
        Change::Create { path, .. } => format!("create {path}"),
        Change::Replace { path, .. } => format!("edit {path}"),
        Change::Rename { from, to } => format!("rename {from} -> {to}"),
        Change::DeleteEmptyFolder { path } => format!("delete {path}/"),
    }
}

fn finding_json(f: &Finding) -> Value {
    json!({
        "id": f.id(),
        "rule": f.rule,
        "path": f.path,
        "line": f.line,
        "message": f.message,
        "auto": f.auto,
        "fix": f.fix.as_ref().map(|w| w.changes.iter().map(change_json).collect::<Vec<_>>()),
    })
}

fn change_json(change: &Change) -> Value {
    match change {
        Change::Create { path, content } => {
            json!({"op": "create", "path": path, "content": content})
        }
        Change::Replace {
            path,
            before,
            after,
        } => json!({"op": "replace", "path": path, "before": before, "after": after}),
        Change::Rename { from, to } => json!({"op": "rename", "from": from, "to": to}),
        Change::DeleteEmptyFolder { path } => json!({"op": "delete-empty-folder", "path": path}),
    }
}

/// Apply changes in order. Every change is checked against the disk
/// first, so a stale plan writes nothing; if a later step still fails, the
/// error says which changes were already applied.
pub(crate) fn apply(root: &Path, plan: &WriteSet) -> Result<(), String> {
    validate(root, plan)?;
    for (done, change) in plan.changes.iter().enumerate() {
        let step = match change {
            Change::Create { path, content } => create(root, path, content),
            Change::Replace { path, .. } => {
                inside(root, path).and_then(|file| apply_replace(&file, change))
            }
            Change::Rename { from, to } => rename(root, from, to),
            Change::DeleteEmptyFolder { path } => delete_empty(root, path),
        };
        if let Err(e) = step {
            if done == 0 {
                return Err(e);
            }
            let applied: Vec<String> = plan.changes[..done].iter().map(describe).collect();
            return Err(format!(
                "{e}; already applied: {}. Check these by hand.",
                applied.join(", ")
            ));
        }
    }
    Ok(())
}

/// Check the whole plan against the disk before writing anything: renamed
/// sources exist and targets are free, created files are free, and every
/// edited note still holds the text the plan was made from (an edit planned
/// at a renamed path is checked at the path it has now).
fn validate(root: &Path, plan: &WriteSet) -> Result<(), String> {
    let renames: Vec<(&str, &str)> = plan
        .changes
        .iter()
        .filter_map(|c| match c {
            Change::Rename { from, to } => Some((from.as_str(), to.as_str())),
            _ => None,
        })
        .collect();
    let before_renames = |path: &str| -> String {
        let mut path = path.to_string();
        for (from, to) in renames.iter().rev() {
            if path == *to {
                path = from.to_string();
            } else if let Some(rest) = path.strip_prefix(&format!("{to}/")) {
                path = format!("{from}/{rest}");
            }
        }
        path
    };
    let exists = |rel: &str| -> Result<bool, String> {
        Ok(fs::symlink_metadata(inside(root, rel)?).is_ok())
    };
    for change in &plan.changes {
        match change {
            Change::Create { path, .. } if exists(path)? => {
                return Err(format!("{path} already exists; nothing written"));
            }
            Change::Replace { path, before, .. } => {
                let now = before_renames(path);
                let text = fs::read_to_string(inside(root, &now)?)
                    .map_err(|e| format!("{now}: {e}; nothing written"))?;
                if &text != before {
                    return Err(format!("{now} changed since planning; nothing written"));
                }
            }
            Change::Rename { from, to } => {
                if !exists(from)? {
                    return Err(format!("{from} no longer exists; nothing written"));
                }
                let case_only = from.to_lowercase() == to.to_lowercase();
                if exists(to)? && !case_only {
                    return Err(format!("{to} already exists; nothing written"));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Create the folder `rel` (and its missing parents) inside the vault and
/// return its real path. The nearest existing ancestor is checked first, so
/// a symbolic link never makes us create folders outside the vault.
fn ensure_dir(root: &Path, rel: &str) -> Result<PathBuf, String> {
    check_relative(rel)?;
    let dir = root.join(rel);
    let escape = || format!("path must stay inside the vault: {rel}");
    let mut existing = dir.as_path();
    while fs::symlink_metadata(existing).is_err() {
        existing = existing.parent().unwrap_or(root);
    }
    let real = existing
        .canonicalize()
        .map_err(|e| format!("{}: {e}", existing.display()))?;
    if !real.starts_with(root) {
        return Err(escape());
    }
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let real = dir
        .canonicalize()
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    if !real.starts_with(root) {
        return Err(escape());
    }
    Ok(real)
}

fn parent_and_name(rel: &str) -> (&str, &str) {
    rel.rsplit_once('/').unwrap_or(("", rel))
}

fn create(root: &Path, rel: &str, content: &str) -> Result<(), String> {
    let (parent, name) = parent_and_name(rel);
    let file = ensure_dir(root, parent)?.join(name);
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&file)
        .map_err(|e| format!("{rel}: {e}"))?;
    std::io::Write::write_all(&mut out, content.as_bytes()).map_err(|e| format!("{rel}: {e}"))
}

fn rename(root: &Path, from: &str, to: &str) -> Result<(), String> {
    let source = inside(root, from)?;
    if fs::symlink_metadata(&source).is_err() {
        return Err(format!("{from} no longer exists; nothing renamed"));
    }
    let (parent, name) = parent_and_name(to);
    let target = ensure_dir(root, parent)?.join(name);
    if fs::symlink_metadata(&target).is_ok() {
        // On a case-insensitive disk a case-only rename finds itself.
        let same = source.canonicalize().ok() == target.canonicalize().ok()
            && from.to_lowercase() == to.to_lowercase();
        if !same {
            return Err(format!("{to} already exists; nothing renamed"));
        }
    }
    fs::rename(&source, &target).map_err(|e| format!("rename {from}: {e}"))
}

/// Delete a folder that still holds only empty folders and system files.
fn delete_empty(root: &Path, rel: &str) -> Result<(), String> {
    let dir = inside(root, rel)?;
    if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
        return Err(format!("{rel} is not a folder"));
    }
    verify_empty(&dir)
        .map_err(|why| format!("{rel} is no longer empty ({why}); nothing deleted"))?;
    remove_empty(&dir).map_err(|e| format!("{rel}: {e}"))
}

fn verify_empty(dir: &Path) -> Result<(), String> {
    for item in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let item = item.map_err(|e| e.to_string())?;
        let name = item.file_name().to_string_lossy().into_owned();
        let kind = item.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() && !name.starts_with('.') {
            verify_empty(&item.path())?;
        } else if !(kind.is_file() && SYSTEM_FILES.contains(&name.as_str())) {
            return Err(name);
        }
    }
    Ok(())
}

/// Remove a folder verified empty: only folders and system files go; any
/// other file that appeared since is an error, not a deletion.
fn remove_empty(dir: &Path) -> std::io::Result<()> {
    for item in fs::read_dir(dir)? {
        let item = item?;
        let kind = item.file_type()?;
        let name = item.file_name();
        if kind.is_dir() {
            remove_empty(&item.path())?;
        } else if kind.is_file() && SYSTEM_FILES.iter().any(|s| name == *s) {
            fs::remove_file(item.path())?;
        } else {
            return Err(std::io::Error::other(format!(
                "{} appeared; nothing more deleted",
                name.to_string_lossy()
            )));
        }
    }
    fs::remove_dir(dir)
}
