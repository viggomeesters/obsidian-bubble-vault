//! `bvault check` and `bvault fix`: run the vault rules and apply their
//! planned fixes on disk.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use bubble_vault_core::date::Date;
use bubble_vault_core::links::rename_updates;
use bubble_vault_core::rules::{EntryKind, Finding, Snapshot, check_all};
use bubble_vault_core::{Change, Profile, WriteSet};
use serde_json::{Value, json};

pub(crate) use bubble_vault_fs::{apply, describe};

use crate::{Flags, load, now};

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
                    .and_then(|plan| apply(&root, &plan).map(|()| plan).map_err(String::from));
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
    Ok(bubble_vault_fs::snapshot_with(
        vault,
        profile,
        today,
        |w| eprintln!("bvault: {w}"),
    )?)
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
