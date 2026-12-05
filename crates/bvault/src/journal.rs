//! The move journal: `move`, `package` and `assign` write their plan to
//! `.bubble-vault/move-recovery.json` before applying it, and remove it
//! when the transaction ends. A journal that is still there means the
//! process stopped halfway (a crash, a power cut, a killed process);
//! `bvault move recover` then undoes the part that was done.

use std::fs;
use std::path::Path;

use bubble_vault_core::writeset::WRITE_SET_SCHEMA;
use bubble_vault_core::{Change, WriteSet};
use serde_json::json;

use crate::report::{APPLY_SCHEMA, change_summary};
use crate::writes::parse_write_set;
use crate::{Exit, Flags, load};

/// The plan of the move that is being applied, inside the vault but hidden.
pub(crate) const JOURNAL_PATH: &str = ".bubble-vault/move-recovery.json";

fn exists(root: &Path, rel: &str) -> bool {
    fs::symlink_metadata(root.join(rel)).is_ok()
}

/// Apply `plan` with the journal around it. A plan of one change cannot
/// stop halfway, so it gets no journal.
pub(crate) fn apply(root: &Path, plan: &WriteSet) -> Result<(), String> {
    if exists(root, JOURNAL_PATH) {
        return Err(format!(
            "{JOURNAL_PATH} exists from a move that stopped halfway; run bvault move recover, or remove it to keep that result"
        ));
    }
    if plan.changes.len() < 2 {
        return Ok(bubble_vault_fs::apply(root, plan)?);
    }
    // A plan that does not fit the disk is refused before any journal.
    bubble_vault_fs::validate(root, plan)?;
    let dir = root.join(".bubble-vault");
    let made_dir = !dir.exists();
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let journal = root.join(JOURNAL_PATH);
    let tmp = dir.join(format!("move-recovery.{}.tmp", std::process::id()));
    let text = format!(
        "{:#}\n",
        json!({"schema": WRITE_SET_SCHEMA, "changes": plan.changes})
    );
    let written = fs::File::create(&tmp)
        .and_then(|mut f| {
            std::io::Write::write_all(&mut f, text.as_bytes())?;
            f.sync_all()
        })
        .and_then(|()| fs::rename(&tmp, &journal));
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(format!("{JOURNAL_PATH}: {e}; nothing written"));
    }
    let result = bubble_vault_fs::apply(root, plan).map_err(|e| e.to_string());
    // Done, or nothing in place (undone in process, or never started): the
    // journal has no more use. The disk decides, not the error text. Only
    // a vault that is partly done keeps the journal.
    let settled = result.is_ok() || {
        let in_place = plan.changes.iter().filter(|c| done(root, c)).count();
        in_place == 0 || in_place == plan.changes.len()
    };
    if !settled {
        return result.map_err(|e| {
            format!("{e}; the move is partly done: run bvault move recover to undo it")
        });
    }
    let _ = fs::remove_file(&journal);
    if made_dir {
        let _ = fs::remove_dir(&dir);
    }
    result
}

/// The vault paths `change` names.
fn paths(change: &Change) -> Vec<&str> {
    match change {
        Change::Create { path, .. }
        | Change::Replace { path, .. }
        | Change::DeleteEmptyFolder { path } => vec![path],
        // A copy's source is a file outside the vault.
        Change::Copy { to, .. } => vec![to],
        Change::Rename { from, to } => vec![from, to],
    }
}

/// Whether `change` is in place on disk.
fn done(root: &Path, change: &Change) -> bool {
    let read = |rel: &str| fs::read_to_string(root.join(rel)).ok();
    match change {
        // The plan checked the path was free, so whatever is there now
        // came from the move, also a file it only half wrote.
        Change::Create { path, .. } => exists(root, path),
        Change::Copy { to, .. } => exists(root, to),
        Change::Replace { path, after, .. } => read(path).as_deref() == Some(after.as_str()),
        Change::Rename { from, to } => {
            if from.to_lowercase() == to.to_lowercase() {
                // A case-only rename: the folder lists the new spelling.
                let (parent, name) = to.rsplit_once('/').unwrap_or(("", to));
                fs::read_dir(root.join(parent)).is_ok_and(|items| {
                    items
                        .flatten()
                        .any(|i| i.file_name().to_string_lossy() == name)
                })
            } else {
                exists(root, to) && !exists(root, from)
            }
        }
        Change::DeleteEmptyFolder { path } => !exists(root, path),
    }
}

/// Whether `change` is clearly not in place: the state from before it is
/// fully there.
fn reverted(root: &Path, change: &Change) -> bool {
    match change {
        Change::Create { path, .. } | Change::Copy { to: path, .. } => !exists(root, path),
        Change::Replace { path, before, .. } => {
            fs::read_to_string(root.join(path)).ok().as_deref() == Some(before.as_str())
        }
        Change::Rename { from, to } => {
            !done(root, change)
                && exists(root, from)
                && (from.to_lowercase() == to.to_lowercase() || !exists(root, to))
        }
        Change::DeleteEmptyFolder { path } => exists(root, path),
    }
}

/// Which changes of `plan` to undo. The transaction applies them in order,
/// so everything up to the last change in place was applied; an undo that
/// failed halfway can leave gaps there, which are skipped.
fn in_place(root: &Path, plan: &WriteSet) -> Vec<bool> {
    let applied = (0..plan.changes.len())
        .rev()
        .find(|&i| done(root, &plan.changes[i]))
        .map_or(0, |i| i + 1);
    plan.changes
        .iter()
        .enumerate()
        .map(|(i, c)| i < applied && !reverted(root, c))
        .collect()
}

/// The undo of the changes marked in `done`, last first. A created file is
/// moved aside into `aside`, never deleted. Deleted folders come back
/// after the transaction, parents first; they are returned separately.
fn undo(plan: &WriteSet, done: &[bool], aside: &str) -> (WriteSet, Vec<String>) {
    let mut changes = Vec::new();
    let mut folders = Vec::new();
    for (change, _) in plan.changes.iter().zip(done).rev().filter(|(_, d)| **d) {
        match change {
            Change::Rename { from, to } => changes.push(Change::Rename {
                from: to.clone(),
                to: from.clone(),
            }),
            Change::Replace {
                path,
                before,
                after,
            } => changes.push(Change::Replace {
                path: path.clone(),
                before: after.clone(),
                after: before.clone(),
            }),
            Change::Create { path, .. } | Change::Copy { to: path, .. } => {
                changes.push(Change::Rename {
                    from: path.clone(),
                    to: format!("{aside}/{path}"),
                });
            }
            Change::DeleteEmptyFolder { path } => folders.push(path.clone()),
        }
    }
    folders.sort_by_key(|f| f.matches('/').count());
    (WriteSet { changes }, folders)
}

/// `bvault move recover`: undo the part of a move that was applied before
/// it stopped, as one transaction. The journal is renamed aside.
pub(crate) fn recover_cmd(flags: &Flags) -> Result<Exit, String> {
    let (vault, _, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let text = match fs::read_to_string(root.join(JOURNAL_PATH)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!("no {JOURNAL_PATH}; nothing to recover"));
        }
        Err(e) => return Err(format!("{JOURNAL_PATH}: {e}")),
    };
    let plan = parse_write_set(&text).map_err(|e| format!("{JOURNAL_PATH}: {e}"))?;
    for change in &plan.changes {
        for rel in paths(change) {
            bubble_vault_fs::check_relative(rel).map_err(|e| format!("{JOURNAL_PATH}: {e}"))?;
        }
    }
    let mask = in_place(&root, &plan);
    let done = mask.iter().filter(|d| **d).count();
    // The first free number, for both the used journal and the files aside.
    let n = (1..)
        .find(|n| {
            !exists(&root, &format!(".bubble-vault/move-recovered-{n}.json"))
                && !exists(&root, &format!(".bubble-vault/move-recovered-{n}"))
        })
        .unwrap_or(1);
    let (changes, folders) = undo(&plan, &mask, &format!(".bubble-vault/move-recovered-{n}"));
    let used = format!(".bubble-vault/move-recovered-{n}.json");
    // The transaction refuses a file that changed since the move, and then
    // writes nothing. The journal is set aside only once the folders are
    // back too, so a failure there can be recovered again.
    let dry = flags.has("dry-run");
    if dry {
        bubble_vault_fs::validate(&root, &changes)
    } else {
        bubble_vault_fs::apply(&root, &changes)
    }
    .map_err(|e| format!("the vault no longer matches {JOURNAL_PATH}: {e}"))?;
    let mut recreated = Vec::new();
    for folder in &folders {
        if !exists(&root, folder) {
            if !dry {
                let dir = bubble_vault_fs::inside(&root, folder)?;
                fs::create_dir_all(&dir).map_err(|e| format!("{folder}: {e}"))?;
            }
            recreated.push(folder.clone());
        }
    }
    if !dry {
        fs::rename(root.join(JOURNAL_PATH), root.join(&used))
            .map_err(|e| format!("{JOURNAL_PATH}: {e}"))?;
    }
    if flags.has("json") {
        let out = json!({
            "schema": APPLY_SCHEMA,
            "applied": !dry,
            "dry_run": dry,
            "journal_changes": plan.changes.len(),
            "undone": done,
            "changes": changes.changes.iter().map(change_summary).collect::<Vec<_>>(),
            "journal_kept_as": used,
            "recreated_folders": recreated,
            "findings": [],
        });
        println!("{out}");
    } else {
        let verb = if dry { "would" } else { "did" };
        println!(
            "{done} of {} change(s) of the stopped move were applied",
            plan.changes.len()
        );
        for change in &changes.changes {
            println!("{verb} {}", bubble_vault_fs::describe(change));
        }
        for folder in &recreated {
            println!("{verb} recreate folder {folder}");
        }
        println!("{verb} rename {JOURNAL_PATH} -> {used}");
    }
    Ok(Exit::Clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_inverts_in_reverse_and_sets_new_files_aside() {
        let plan = WriteSet {
            changes: vec![
                Change::Rename {
                    from: "a/x.md".into(),
                    to: "b/x.md".into(),
                },
                Change::Replace {
                    path: "b/x.md".into(),
                    before: "1".into(),
                    after: "2".into(),
                },
                Change::Create {
                    path: "b/n.md".into(),
                    content: "n".into(),
                },
                Change::DeleteEmptyFolder { path: "a".into() },
            ],
        };
        let (set, folders) = undo(
            &plan,
            &[true, true, true, false],
            ".bubble-vault/move-recovered-1",
        );
        assert_eq!(
            set.changes,
            vec![
                Change::Rename {
                    from: "b/n.md".into(),
                    to: ".bubble-vault/move-recovered-1/b/n.md".into(),
                },
                Change::Replace {
                    path: "b/x.md".into(),
                    before: "2".into(),
                    after: "1".into(),
                },
                Change::Rename {
                    from: "b/x.md".into(),
                    to: "a/x.md".into(),
                },
            ]
        );
        assert!(folders.is_empty());
        let (_, folders) = undo(&plan, &[true; 4], "aside");
        assert_eq!(folders, ["a"]);
        // A gap left by a failed undo: only what is in place is undone.
        let (set, _) = undo(&plan, &[true, false, true, false], "aside");
        assert_eq!(set.changes.len(), 2);
    }
}
