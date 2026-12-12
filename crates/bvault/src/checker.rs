//! `bvault check` and `bvault fix`: run the vault rules and apply their
//! planned fixes on disk.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use bubble_vault_core::clean::clean_note;
use bubble_vault_core::date::Date;
use bubble_vault_core::guard::fix_guard;
use bubble_vault_core::links::plan_link_updates;
use bubble_vault_core::rules::{Finding, Snapshot, check_all};
use bubble_vault_core::writeset::Change;
use bubble_vault_core::{Profile, WriteSet};
use serde_json::{Value, json};

use crate::report::{
    CHECK_SCHEMA, FIX_SCHEMA, NOTE_FIX_SCHEMA, change_summary, counts, finding_json,
};

pub(crate) use bubble_vault_fs::{apply, describe};

use crate::{Exit, Flags, load, now};

/// `fix --all` tries at most this many fixes, or three per fixable finding
/// it starts with when that is more: a guard against a rule that keeps
/// planning new work, not a limit on a large vault.
const MAX_FIXES: usize = 1000;

pub(crate) fn check(flags: &Flags) -> Result<Exit, String> {
    let (vault, profile, _) = load(flags)?;
    let scope = scope(&vault, flags)?;
    let in_scope = |path: &str| match &scope {
        None => true,
        Some(scope) => scope.iter().any(|s| {
            path == s
                || path
                    .strip_prefix(s.as_str())
                    .is_some_and(|r| r.starts_with('/'))
        }),
    };
    let snapshot = snapshot(&vault, &profile, today(flags)?)?;
    let mut all = check_all(&profile, &snapshot);
    all.extend(crate::mail::check(&vault, &profile, &snapshot));
    all.sort_by(|a, b| (&a.path, a.line, a.rule).cmp(&(&b.path, b.line, b.rule)));
    let findings: Vec<Finding> = all.into_iter().filter(|f| in_scope(&f.path)).collect();
    if flags.has("json") {
        let checked = snapshot
            .entries
            .iter()
            .filter(|e| in_scope(&e.path))
            .count();
        let (errors, warnings) = counts(&profile, &findings);
        let out = json!({
            "schema": CHECK_SCHEMA,
            "checked": checked,
            "errors": errors,
            "warnings": warnings,
            "findings": findings.iter().map(|f| finding_json(&profile, f)).collect::<Vec<_>>(),
        });
        println!("{out}");
    } else {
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
    }
    Ok(if findings.is_empty() {
        Exit::Clean
    } else {
        Exit::Findings
    })
}

/// The vault-relative paths given with `--paths` or `--folder`, or the
/// files changed since `--changed-since`; `None` for the whole vault. Each
/// given path must exist.
fn scope(vault: &Path, flags: &Flags) -> Result<Option<Vec<String>>, String> {
    let mut given = flags.all("paths");
    given.extend(flags.all("folder"));
    if let Some(rev) = flags.get("changed-since") {
        if !given.is_empty() {
            return Err("use --changed-since or --paths/--folder, not both".into());
        }
        return crate::changed::changed_since(vault, rev).map(Some);
    }
    if given.is_empty() {
        return Ok(None);
    }
    given
        .into_iter()
        .map(|raw| {
            let path = raw.trim_start_matches("./").trim_end_matches('/');
            if path.is_empty() || path == "." {
                return Err(format!(
                    "{raw:?} is the whole vault; leave out --paths and --folder"
                ));
            }
            bubble_vault_fs::check_relative(path)?;
            if std::fs::symlink_metadata(vault.join(path)).is_err() {
                return Err(format!("not in the vault: {raw}"));
            }
            Ok(path.to_string())
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

/// `fix --stdin --path <p>`: clean one note's text read from stdin and
/// print it; nothing is written. With `--vault` the rules see that vault
/// (for links and folders), otherwise an empty one with default settings.
pub(crate) fn fix_stdin(flags: &Flags) -> Result<Exit, String> {
    if flags.has("all") {
        return Err("use --stdin or --all, not both".into());
    }
    let path = flags.required("path")?;
    bubble_vault_fs::check_relative(path)?;
    if !path.ends_with(".md") {
        return Err(format!("--path must name a note (.md): {path}"));
    }
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut text)
        .map_err(|e| format!("could not read stdin: {e}"))?;
    let today = today(flags)?;
    let (profile, base) = if flags.has("vault") {
        let (vault, profile, _) = load(flags)?;
        let snap = snapshot(&vault, &profile, today)?;
        (profile, snap)
    } else {
        let empty = Snapshot {
            entries: Vec::new(),
            notes: BTreeMap::new(),
            today,
            time: now().ok().map(|at| at.time),
            base: None,
            snippets: Default::default(),
            bases: Default::default(),
            peers: Default::default(),
        };
        (Profile::default(), empty)
    };
    let cleaned = clean_note(&profile, &base, path, &text);
    if flags.has("json") {
        let list = |found: &[Finding]| -> Vec<Value> {
            found.iter().map(|f| finding_json(&profile, f)).collect()
        };
        let out = json!({
            "schema": NOTE_FIX_SCHEMA,
            "path": path,
            "after": cleaned.after,
            "applied": list(&cleaned.applied),
            "remaining": list(&cleaned.remaining),
        });
        println!("{out}");
    } else {
        print!("{}", cleaned.after);
        for f in &cleaned.remaining {
            eprintln!("bvault: left {}  {}", f.id(), f.message);
        }
    }
    Ok(if cleaned.remaining.is_empty() {
        Exit::Clean
    } else {
        Exit::Findings
    })
}

pub(crate) fn fix(flags: &Flags, id: Option<&str>) -> Result<(), String> {
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let today = today(flags)?;
    let dry = flags.has("dry-run");
    let with_links = flags.has("with-links");
    let mut log = FixLog {
        json: flags.has("json"),
        dry,
        fixed: Vec::new(),
        skipped: Vec::new(),
    };
    let rule = flags.get("rule");
    if let Some(rule) = rule
        && !bubble_vault_core::settings::RULE_IDS.contains(&rule)
    {
        return Err(format!("unknown rule {rule:?}"));
    }
    let scope = scope(&root, flags)?;
    if (rule.is_some() || scope.is_some()) && id.is_some() {
        return Err("--rule, --paths and --folder go with --all, not with a finding id".into());
    }
    // `fix --all` applies the fixes of rules in `fix` mode; with `--rule`
    // it applies that rule's fixes whatever its mode, and `--paths` or
    // `--folder` keep it to part of the vault.
    let select = |f: &Finding| {
        rule.map_or(f.auto, |r| f.rule == r)
            && scope.as_ref().is_none_or(|scope| {
                scope.iter().any(|s| {
                    f.path == *s
                        || f.path
                            .strip_prefix(s.as_str())
                            .is_some_and(|r| r.starts_with('/'))
                })
            })
    };
    let done = fix_with(
        &root,
        &profile,
        today,
        id,
        flags
            .has("all")
            .then_some(&select as &dyn Fn(&Finding) -> bool),
        with_links,
        &mut log,
    );
    if log.json && done.is_ok() {
        let out = json!({
            "schema": FIX_SCHEMA,
            "dry_run": dry,
            "fixed": log.fixed,
            "skipped": log.skipped,
        });
        println!("{out}");
    }
    done
}

fn fix_with(
    root: &Path,
    profile: &Profile,
    today: Date,
    id: Option<&str>,
    // With `--all`: which findings it fixes.
    all: Option<&dyn Fn(&Finding) -> bool>,
    with_links: bool,
    log: &mut FixLog,
) -> Result<(), String> {
    let dry = log.dry;
    match (id, all) {
        (Some(_), Some(_)) | (None, None) => Err("give one finding id or --all".into()),
        (Some(id), None) => {
            let snapshot = snapshot(root, profile, today)?;
            let found = check_all(profile, &snapshot)
                .into_iter()
                .find(|f| f.id() == id)
                .ok_or_else(|| format!("no finding {id}; run `bvault check` for current ids"))?;
            let fix = found
                .fix
                .as_ref()
                .ok_or_else(|| format!("{id} has no fix; resolve it by hand"))?;
            let plan = with_link_updates(&snapshot, fix, with_links)?;
            fix_guard(profile, &snapshot, &plan)?;
            if !dry {
                apply(root, &plan)?;
            }
            log.fixed(&found, &plan);
            Ok(())
        }
        (None, Some(select)) => {
            if dry {
                let snapshot = snapshot(root, profile, today)?;
                let open: Vec<Finding> = check_all(profile, &snapshot)
                    .into_iter()
                    .filter(|f| select(f))
                    .collect();
                let guarded = guard_together(profile, &snapshot, &open);
                for found in &open {
                    if let Some(fix) = &found.fix {
                        let key = fix_key(&found.id(), fix);
                        match with_link_updates(&snapshot, fix, with_links).and_then(|plan| {
                            if guarded.contains(&key) {
                                return Ok(plan);
                            }
                            fix_guard(profile, &snapshot, &plan).map(|()| plan)
                        }) {
                            Ok(plan) => log.fixed(found, &plan),
                            Err(e) => log.skipped(found, &e),
                        }
                    }
                }
                return Ok(());
            }
            // Plan in rounds: from one snapshot, apply every fix that only
            // replaces text in files no earlier fix of the round touched
            // (a replace refuses stale text), then plan afresh. A rename,
            // create or delete runs on its own at the start of a round.
            // Findings tried without success, by path; a fix that changes a
            // file forgets that file's entries, since its lines have moved.
            let mut tried: BTreeSet<(String, String)> = BTreeSet::new();
            // A fix that was applied and comes back unchanged did not help.
            let mut applied: BTreeSet<u64> = BTreeSet::new();
            let (mut done, mut skipped, mut tries) = (0, 0, 0);
            let mut budget = None;
            let mut stopped = false;
            'rounds: loop {
                let snapshot = snapshot(root, profile, today)?;
                let open: Vec<Finding> = check_all(profile, &snapshot)
                    .into_iter()
                    .filter(|f| select(f) && !tried.contains(&(f.path.clone(), f.id())))
                    .collect();
                let budget = *budget.get_or_insert(MAX_FIXES.max(open.len() * 3));
                let guarded = guard_together(profile, &snapshot, &open);
                let mut touched = BTreeSet::new();
                let before = tries;
                for found in open {
                    let Some(fix) = &found.fix else {
                        tried.insert((found.path.clone(), found.id()));
                        continue;
                    };
                    let key = fix_key(&found.id(), fix);
                    if applied.contains(&key) {
                        tried.insert((found.path.clone(), found.id()));
                        continue;
                    }
                    let alone = !fix
                        .changes
                        .iter()
                        .all(|c| matches!(c, Change::Replace { .. }));
                    let paths: Vec<&str> = fix.changes.iter().map(Change::target).collect();
                    if (alone && !touched.is_empty()) || paths.iter().any(|p| touched.contains(*p))
                    {
                        if alone {
                            break;
                        }
                        continue;
                    }
                    if tries == budget {
                        stopped = true;
                        break 'rounds;
                    }
                    tries += 1;
                    let result = with_link_updates(&snapshot, fix, with_links)
                        .and_then(|plan| {
                            if guarded.contains(&key) {
                                return Ok(plan);
                            }
                            fix_guard(profile, &snapshot, &plan).map(|()| plan)
                        })
                        .and_then(|plan| apply(root, &plan).map(|()| plan).map_err(String::from));
                    match result {
                        Ok(plan) => {
                            log.fixed(&found, &plan);
                            done += 1;
                            applied.insert(key);
                            touched.extend(plan.changes.iter().map(|c| c.target().to_string()));
                            tried.retain(|(path, _)| !touched.contains(path));
                        }
                        Err(e) => {
                            log.skipped(&found, &e);
                            skipped += 1;
                            tried.insert((found.path.clone(), found.id()));
                        }
                    }
                    if alone {
                        break;
                    }
                }
                // Every round with an open fix tries at least one.
                if tries == before {
                    break;
                }
            }
            if stopped {
                eprintln!(
                    "bvault: stopped after {tries} tries ({done} fixed), the most for this run; run `bvault fix --all` again for the rest"
                );
            }
            if !log.json {
                println!("{done} fixed, {skipped} skipped");
            }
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
    let mut snapshot =
        bubble_vault_fs::snapshot_with(vault, profile, today, |w| eprintln!("bvault: {w}"))?;
    snapshot.time = crate::now().ok().map(|at| at.time);
    Ok(snapshot)
}

/// The fix plus the link updates its renames need. Renaming something other
/// notes link to is refused unless the caller allows link updates.
pub(crate) fn with_link_updates(
    snapshot: &Snapshot,
    fix: &WriteSet,
    with_links: bool,
) -> Result<WriteSet, String> {
    let updates = plan_link_updates(snapshot, fix)?;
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

/// What `fix` did, printed as it goes or collected for `--json`.
struct FixLog {
    json: bool,
    dry: bool,
    fixed: Vec<Value>,
    skipped: Vec<Value>,
}

impl FixLog {
    fn fixed(&mut self, found: &Finding, plan: &WriteSet) {
        if self.json {
            self.fixed.push(json!({
                "id": found.id(),
                "changes": plan.changes.iter().map(change_summary).collect::<Vec<_>>(),
            }));
            return;
        }
        let verb = if self.dry { "would fix" } else { "fixed" };
        println!("{verb} {}", found.id());
        for change in &plan.changes {
            println!("  {}", describe(change));
        }
    }

    fn skipped(&mut self, found: &Finding, error: &str) {
        if self.json {
            self.skipped.push(json!({"id": found.id(), "error": error}));
        } else {
            println!("skip {}: {error}", found.id());
        }
    }
}

/// A short fingerprint of a finding's id and its planned fix.
/// The fixes that pass the guard together: the fixes that only replace
/// text, each in files no other one touches, guarded as one plan. The guard
/// rescans the vault's entries, so one pass for a round instead of one per
/// fix keeps a large cleanup fast. When the joint plan would leave a
/// finding, none count as guarded and each is guarded on its own as before.
fn guard_together(profile: &Profile, snapshot: &Snapshot, open: &[Finding]) -> BTreeSet<u64> {
    let mut touched: BTreeSet<&str> = BTreeSet::new();
    let mut keys = BTreeSet::new();
    let mut changes = Vec::new();
    for found in open {
        let Some(fix) = &found.fix else { continue };
        let text_only = fix
            .changes
            .iter()
            .all(|c| matches!(c, Change::Replace { .. }));
        let targets: Vec<&str> = fix.changes.iter().map(Change::target).collect();
        if !text_only || targets.iter().any(|t| touched.contains(t)) {
            continue;
        }
        touched.extend(targets);
        keys.insert(fix_key(&found.id(), fix));
        changes.extend(fix.changes.iter().cloned());
    }
    if keys.len() < 2 || fix_guard(profile, snapshot, &WriteSet { changes }).is_err() {
        return BTreeSet::new();
    }
    keys
}

fn fix_key(id: &str, fix: &WriteSet) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    id.hash(&mut hasher);
    format!("{fix:?}").hash(&mut hasher);
    hasher.finish()
}
