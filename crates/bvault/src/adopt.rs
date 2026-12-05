//! `bvault adopt plan|apply|recover`: rename an existing vault's folders to
//! the profile's folders, with every link updated, and undo that again.

use std::fs;
use std::path::Path;

use bubble_vault_core::adopt::{fingerprint, inverse, plan};
use bubble_vault_core::links::plan_scope_updates;
use bubble_vault_core::writeset::WRITE_SET_SCHEMA;
use bubble_vault_core::{Change, WriteSet};
use serde_json::{Value, json};

use crate::checker::{snapshot, today};
use crate::report::{ADOPT_PLAN_SCHEMA, APPLY_SCHEMA, change_summary};
use crate::writes::{apply_plan, parse_write_set};
use crate::{Exit, Flags, load};

/// The undo write set of the last `adopt apply`, inside the vault but hidden.
pub(crate) const RECOVERY_PATH: &str = ".bubble-vault/adopt-recovery.json";

fn write_set_json(plan: &WriteSet) -> Value {
    json!({"schema": WRITE_SET_SCHEMA, "changes": plan.changes})
}

/// `bvault adopt plan`: print the plan as JSON. Writes nothing.
pub(crate) fn plan_cmd(flags: &Flags) -> Result<Exit, String> {
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let snap = snapshot(&root, &profile, today(flags)?)?;
    let include_ignored = flags.has("include-ignored");
    let mut adopt = plan(&profile, &snap)?;
    let skipped = add_scope_links(&root, &profile, &snap, &mut adopt.changes, include_ignored)?;
    let links: Vec<&str> = adopt
        .changes
        .changes
        .iter()
        .filter_map(|c| match c {
            Change::Replace { path, .. } => Some(path.as_str()),
            _ => None,
        })
        .collect();
    let out = json!({
        "schema": ADOPT_PLAN_SCHEMA,
        "fingerprint": fingerprint(&snap),
        "renames": adopt.renames.iter().map(|(from, to)| json!({"from": from, "to": to})).collect::<Vec<_>>(),
        "links": links,
        "conflicts": adopt.conflicts.iter().map(|c| json!({
            "path": c.path,
            "target": c.target,
            "reason": c.reason,
        })).collect::<Vec<_>>(),
        "include_ignored": include_ignored,
        "skipped_links": skipped,
        "write_set": write_set_json(&adopt.changes),
    });
    println!("{out}");
    Ok(Exit::Clean)
}

fn recovery_exists(root: &Path) -> bool {
    fs::symlink_metadata(root.join(RECOVERY_PATH)).is_ok()
}

/// `bvault adopt apply <plan>`: apply a saved plan when the vault is still
/// as it was, together with the recovery file, as one transaction.
pub(crate) fn apply_cmd(flags: &Flags, file: &str) -> Result<Exit, String> {
    let text = fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let doc: Value = serde_json::from_str(&text).map_err(|e| format!("{file}: not JSON: {e}"))?;
    if doc.get("schema").and_then(Value::as_str) != Some(ADOPT_PLAN_SCHEMA) {
        return Err(format!(
            "{file} is not a {ADOPT_PLAN_SCHEMA} document; make one with bvault adopt plan"
        ));
    }
    let saved = doc
        .get("write_set")
        .ok_or_else(|| format!("{file} has no write_set"))
        .and_then(|w| parse_write_set(&w.to_string()))?;
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    if recovery_exists(&root) {
        return Err(format!(
            "{RECOVERY_PATH} exists from an earlier adopt; run bvault adopt recover, or remove it to keep that result"
        ));
    }
    let snap = snapshot(&root, &profile, today(flags)?)?;
    if doc.get("fingerprint").and_then(Value::as_str) != Some(fingerprint(&snap).as_str()) {
        return Err(
            "the vault changed since the plan; nothing written (run adopt plan again)".into(),
        );
    }
    // The plan's own choice, so apply rebuilds the same write set.
    let include_ignored = doc.get("include_ignored").and_then(Value::as_bool) == Some(true);
    let mut adopt = plan(&profile, &snap)?;
    let skipped = add_scope_links(&root, &profile, &snap, &mut adopt.changes, include_ignored)?;
    if adopt.changes != saved {
        return Err(
            "the plan no longer matches the profile; nothing written (run adopt plan again)".into(),
        );
    }
    if adopt.changes.is_empty() {
        return Err("nothing to adopt".into());
    }
    let undo = inverse(&adopt.changes)?;
    let mut changes = adopt.changes;
    changes.changes.push(Change::Create {
        path: RECOVERY_PATH.to_string(),
        content: format!("{:#}\n", write_set_json(&undo)),
    });
    apply_plan(flags, &root, &profile, &changes, &skipped, None)
}

/// The adopt plan's link updates in `.base`, `.canvas` and (when asked)
/// ignored files; returns the ignored files left as they are.
fn add_scope_links(
    root: &Path,
    profile: &bubble_vault_core::Profile,
    snap: &bubble_vault_core::rules::Snapshot,
    changes: &mut WriteSet,
    include_ignored: bool,
) -> Result<Vec<String>, String> {
    let scope = bubble_vault_fs::link_scope(root, profile, snap, include_ignored);
    let extra = plan_scope_updates(snap, changes, &scope)?;
    changes.changes.extend(extra.changes);
    Ok(extra.skipped)
}

/// `bvault adopt recover`: undo the last `adopt apply` with its recovery
/// file, as one transaction. The used file is renamed aside, not deleted.
pub(crate) fn recover_cmd(flags: &Flags) -> Result<Exit, String> {
    let (vault, _, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let text = match fs::read_to_string(root.join(RECOVERY_PATH)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!("no {RECOVERY_PATH}; nothing to recover"));
        }
        Err(e) => return Err(format!("{RECOVERY_PATH}: {e}")),
    };
    let mut undo = parse_write_set(&text)?;
    // Keep the used file under the first free name, so nothing is deleted.
    let used = (1..)
        .map(|n| format!(".bubble-vault/adopt-recovered-{n}.json"))
        .find(|p| fs::symlink_metadata(root.join(p)).is_err())
        .unwrap_or_default();
    undo.changes.push(Change::Rename {
        from: RECOVERY_PATH.to_string(),
        to: used,
    });
    // Undoing restores the old folders, findings and all, so findings are
    // not checked. The transaction still refuses notes edited since.
    let dry = flags.has("dry-run");
    if dry {
        bubble_vault_fs::validate(&root, &undo)?;
    } else {
        bubble_vault_fs::apply(&root, &undo)?;
    }
    if flags.has("json") {
        let out = json!({
            "schema": APPLY_SCHEMA,
            "applied": !dry,
            "dry_run": dry,
            "changes": undo.changes.iter().map(change_summary).collect::<Vec<_>>(),
            "findings": [],
        });
        println!("{out}");
    } else {
        let verb = if dry { "would" } else { "did" };
        for change in &undo.changes {
            println!("{verb} {}", bubble_vault_fs::describe(change));
        }
    }
    Ok(Exit::Clean)
}
