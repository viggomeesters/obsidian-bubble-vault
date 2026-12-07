//! `bvault write-check` and `bvault apply`: check a write set from another
//! tool against the vault's rules, then apply it as one transaction.

use std::collections::BTreeMap;
use std::path::Path;

use bubble_vault_core::date::Date;
use bubble_vault_core::links::plan_scope_updates;
use bubble_vault_core::rules::tiles::WAIT_HINT;
use bubble_vault_core::rules::{Finding, Snapshot, check_all};
use bubble_vault_core::writeset::{WRITE_SET_SCHEMA, apply_to_snapshot};
use bubble_vault_core::{Change, Profile, WriteSet};
use serde_json::{Value, json};

use crate::checker::{snapshot, today};
use crate::report::{APPLY_SCHEMA, WRITE_CHECK_SCHEMA, change_summary, counts, finding_json};
use crate::{Exit, Flags, load};

/// Parse a `bubble-vault.write-set.v1` document.
pub(crate) fn parse_write_set(text: &str) -> Result<WriteSet, String> {
    let mut doc: Value =
        serde_json::from_str(text).map_err(|e| format!("write set is not JSON: {e}"))?;
    match doc.get("schema").and_then(Value::as_str) {
        Some(WRITE_SET_SCHEMA) => {}
        Some(other) => {
            return Err(format!(
                "unknown write set schema {other:?}; expected {WRITE_SET_SCHEMA:?}"
            ));
        }
        None => return Err(format!("write set needs \"schema\": {WRITE_SET_SCHEMA:?}")),
    }
    let changes = doc
        .get_mut("changes")
        .map(Value::take)
        .ok_or("write set needs a \"changes\" list")?;
    let changes: Vec<Change> =
        serde_json::from_value(changes).map_err(|e| format!("write set: {e}"))?;
    Ok(WriteSet { changes })
}

fn read_stdin() -> Result<String, String> {
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut text)
        .map_err(|e| format!("could not read stdin: {e}"))?;
    Ok(text)
}

/// Where `path` ends up after the renames in `plan`.
fn renamed(plan: &WriteSet, path: &str) -> String {
    let mut path = path.to_string();
    for change in &plan.changes {
        if let Change::Rename { from, to } = change {
            if path == *from {
                path = to.clone();
            } else if let Some(rest) = path.strip_prefix(&format!("{from}/")) {
                path = format!("{to}/{rest}");
            }
        }
    }
    path
}

/// The findings the write set would add. A finding counts as new when the
/// vault holds more findings with its rule, path and message afterwards
/// than before, so findings that only move to another line, or move along
/// with a renamed file or folder, are not new.
pub(crate) fn new_findings(
    root: &Path,
    profile: &Profile,
    plan: &WriteSet,
    today: Date,
) -> Result<Vec<Finding>, String> {
    bubble_vault_fs::validate(root, plan)?;
    let before = snapshot(root, profile, today)?;
    let after = apply_to_snapshot(profile, &before, plan)?;
    let mut baseline: BTreeMap<(&str, String, String), usize> = BTreeMap::new();
    let old = check_all(profile, &before);
    for f in &old {
        *baseline
            .entry((f.rule, renamed(plan, &f.path), shape(&f.message)))
            .or_default() += 1;
    }
    Ok(check_all(profile, &after)
        .into_iter()
        .filter(
            |f| match baseline.get_mut(&(f.rule, f.path.clone(), shape(&f.message))) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    false
                }
                _ => true,
            },
        )
        .collect())
}

/// A message without its line numbers or its wait hint: a fix that shifts
/// lines, or that unblocks another finding's fix, leaves that finding the
/// same one. Other numbers (a count, a date in a name) still tell findings
/// apart.
fn shape(message: &str) -> String {
    let message = message.strip_suffix(WAIT_HINT).unwrap_or(message);
    let mut out = String::with_capacity(message.len());
    let mut rest = message;
    while let Some(at) = rest.find("line") {
        let inside_word = rest[..at].ends_with(|c: char| c.is_alphanumeric());
        let (head, tail) = rest.split_at(at + "line".len());
        out.push_str(head);
        if inside_word {
            rest = tail;
            continue;
        }
        let tail = tail.strip_prefix('s').map_or(tail, |t| {
            out.push('s');
            t
        });
        let Some(nums) = tail.strip_prefix(' ') else {
            rest = tail;
            continue;
        };
        let end = nums
            .find(|c: char| !(c.is_ascii_digit() || matches!(c, ',' | ' ' | '-')))
            .unwrap_or(nums.len());
        let run = nums[..end].trim_end_matches([',', ' ', '-']);
        if run.starts_with(|c: char| c.is_ascii_digit()) {
            // Each number becomes `#`, so a list that grows is still new.
            out.push(' ');
            for c in run.chars() {
                if !c.is_ascii_digit() {
                    out.push(c);
                } else if !out.ends_with('#') {
                    out.push('#');
                }
            }
            rest = &nums[run.len()..];
        } else {
            out.push(' ');
            rest = nums;
        }
    }
    out.push_str(rest);
    out
}

pub(crate) fn print_findings(findings: &[Finding]) {
    for f in findings {
        println!("{}  {}", f.id(), f.message);
    }
}

pub(crate) fn write_check(flags: &Flags) -> Result<Exit, String> {
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let plan = parse_write_set(&read_stdin()?)?;
    let new = new_findings(&root, &profile, &plan, today(flags)?)?;
    if flags.has("json") {
        let (errors, warnings) = counts(&profile, &new);
        let out = json!({
            "schema": WRITE_CHECK_SCHEMA,
            "ok": new.is_empty(),
            "changes": plan.changes.len(),
            "errors": errors,
            "warnings": warnings,
            "findings": new.iter().map(|f| finding_json(&profile, f)).collect::<Vec<_>>(),
        });
        println!("{out}");
    } else {
        print_findings(&new);
        println!(
            "{} change(s), {} new finding(s)",
            plan.changes.len(),
            new.len()
        );
    }
    Ok(if new.is_empty() {
        Exit::Clean
    } else {
        Exit::Findings
    })
}

pub(crate) fn apply(flags: &Flags) -> Result<Exit, String> {
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let plan = parse_write_set(&read_stdin()?)?;
    // A bare --expect-sha256 is for the one note the write set edits. The
    // file on disk is checked, not the write set's `before`.
    let edited: Vec<&str> = plan
        .changes
        .iter()
        .filter_map(|c| match c {
            Change::Replace { path, .. } => Some(path.as_str()),
            _ => None,
        })
        .collect();
    let primary = match edited.as_slice() {
        [one] => Some(*one),
        _ => None,
    };
    let expects = crate::expect::parse(flags)?;
    crate::expect::check(&expects, &root, primary, |_| None)?;
    apply_plan(flags, &root, &profile, &plan, &[], None)
}

/// Add the link updates the renames in `plan` need in `.base` and `.canvas`
/// files and, with `--include-ignored`, in ignored folders. Returns the
/// files in ignored folders whose links were left as they are.
pub(crate) fn add_scope_links(
    flags: &Flags,
    root: &Path,
    profile: &Profile,
    snap: &Snapshot,
    plan: &mut WriteSet,
) -> Result<Vec<String>, String> {
    let scope = bubble_vault_fs::link_scope(root, profile, snap, flags.has("include-ignored"));
    let extra = plan_scope_updates(snap, plan, &scope)?;
    plan.changes.extend(extra.changes);
    Ok(extra.skipped)
}

/// The note for links left in ignored folders.
pub(crate) fn skipped_note(path: &str) -> String {
    format!("links left in {path} (ignored folder; --include-ignored updates them)")
}

/// Check `plan` like `write-check`, then apply it as one transaction unless
/// it adds findings (without `--allow-findings`) or `--dry-run` is given.
/// Prints the `bubble-vault.apply.v1` report.
pub(crate) fn apply_plan(
    flags: &Flags,
    root: &Path,
    profile: &Profile,
    plan: &WriteSet,
    skipped: &[String],
    primary: Option<(&str, &str)>,
) -> Result<Exit, String> {
    apply_plan_with(flags, root, profile, plan, skipped, primary, false)
}

/// [`apply_plan`] for `move`, `package` and `assign`: the plan is kept in
/// the move journal while it is applied, for `bvault move recover`.
pub(crate) fn apply_move_plan(
    flags: &Flags,
    root: &Path,
    profile: &Profile,
    plan: &WriteSet,
    skipped: &[String],
    primary: Option<(&str, &str)>,
) -> Result<Exit, String> {
    apply_plan_with(flags, root, profile, plan, skipped, primary, true)
}

fn apply_plan_with(
    flags: &Flags,
    root: &Path,
    profile: &Profile,
    plan: &WriteSet,
    skipped: &[String],
    primary: Option<(&str, &str)>,
    journal: bool,
) -> Result<Exit, String> {
    let new = new_findings(root, profile, plan, today(flags)?)?;
    let dry = flags.has("dry-run");
    let refused = !new.is_empty() && !flags.has("allow-findings");
    let applied = !dry && !refused;
    if applied && journal {
        crate::journal::apply(root, plan)?;
    } else if applied {
        bubble_vault_fs::apply(root, plan)?;
    }
    if flags.has("json") {
        let out = json!({
            "schema": APPLY_SCHEMA,
            "applied": applied,
            "dry_run": dry,
            "changes": plan.changes.iter().map(change_summary).collect::<Vec<_>>(),
            "findings": new.iter().map(|f| finding_json(profile, f)).collect::<Vec<_>>(),
            "skipped_links": skipped,
            // A refused write gives no hashes: nothing was written.
            "sha256": if refused { Default::default() } else { crate::expect::hashes(plan, primary) },
        });
        println!("{out}");
    } else {
        print_findings(&new);
        for path in skipped {
            println!("{}", skipped_note(path));
        }
        if refused {
            println!(
                "{} new finding(s); nothing written (use --allow-findings to apply anyway)",
                new.len()
            );
        }
        let verb = if applied { "did" } else { "would" };
        for change in &plan.changes {
            println!("{verb} {}", bubble_vault_fs::describe(change));
        }
        if plan.changes.is_empty() && skipped.is_empty() {
            println!("nothing to do");
        }
    }
    Ok(if refused { Exit::Findings } else { Exit::Clean })
}

#[cfg(test)]
mod shape_tests {
    use super::shape;

    #[test]
    fn only_line_numbers_are_ignored() {
        assert_eq!(
            shape("styled by a.css (line 2141, 2158 and 3 more)"),
            shape("styled by a.css (line 2097, 2114 and 3 more)")
        );
        assert_eq!(
            shape("lines 4-9 are outside"),
            shape("lines 5-10 are outside")
        );
        assert_eq!(
            shape("a heading on line 12; Activity"),
            "a heading on line #; Activity"
        );
        assert_ne!(shape("styled by a.css"), shape("styled by b.css"));
        assert_ne!(shape("2 links with a path"), shape("3 links with a path"));
        assert_ne!(shape("(line 1 and 3 more)"), shape("(line 1 and 4 more)"));
        assert_ne!(shape("on line 8"), shape("on line 8, 11"));
        assert_ne!(
            shape("missing: [[20261205-x]]"),
            shape("missing: [[20261206-x]]")
        );
        assert_eq!(shape("an outline item"), "an outline item");
        assert_ne!(shape("deadline 2026"), shape("deadline 2027"));
        let waiting = format!("tiles share one colour.{}", super::WAIT_HINT);
        assert_eq!(shape(&waiting), shape("tiles share one colour."));
    }
}
