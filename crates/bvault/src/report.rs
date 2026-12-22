//! The JSON shapes scripts read from `bvault`. Every top-level object has a
//! versioned `schema`; see `docs/cli-json.md`.

use bubble_vault_core::Profile;
use bubble_vault_core::profile::RuleMode;
use bubble_vault_core::rules::Finding;
use bubble_vault_core::{Change, WriteSet};
use serde_json::{Value, json};

use crate::Flags;

pub(crate) const CHECK_SCHEMA: &str = "bubble-vault.check.v1";
pub(crate) const WRITE_CHECK_SCHEMA: &str = "bubble-vault.write-check.v1";
pub(crate) const APPLY_SCHEMA: &str = "bubble-vault.apply.v1";
pub(crate) const FIX_SCHEMA: &str = "bubble-vault.fix.v1";
pub(crate) const NOTE_FIX_SCHEMA: &str = "bubble-vault.note-fix.v1";
pub(crate) const RESULT_SCHEMA: &str = "bubble-vault.result.v1";
pub(crate) const ERROR_SCHEMA: &str = "bubble-vault.error.v1";
pub(crate) const VERSION_SCHEMA: &str = "bubble-vault.version.v1";
pub(crate) const PROFILE_SCHEMA: &str = "bubble-vault.profile.v1";
pub(crate) const PATH_SCHEMA: &str = "bubble-vault.path.v1";
pub(crate) const ADOPT_PLAN_SCHEMA: &str = "bubble-vault.adopt-plan.v1";
pub(crate) const RAW_SCHEMA: &str = "bubble-vault.package.v1";
pub(crate) const RESOLVE_SCHEMA: &str = "bubble-vault.resolve.v1";
pub(crate) const PROMPT_SCHEMA: &str = "bubble-vault.prompt.v1";
pub(crate) const BACKLOG_SCHEMA: &str = "bubble-vault.backlog.v1";
pub(crate) const FIND_SCHEMA: &str = "bubble-vault.find.v1";
pub(crate) const TASKS_SCHEMA: &str = "bubble-vault.tasks.v1";
pub(crate) const INBOX_SCHEMA: &str = "bubble-vault.inbox.v1";
pub(crate) const LOG_SCHEMA: &str = "bubble-vault.log.v1";

/// Every schema this `bvault` reads or prints, for `version --json`.
pub(crate) const SCHEMAS: [&str; 20] = [
    bubble_vault_core::writeset::WRITE_SET_SCHEMA,
    CHECK_SCHEMA,
    WRITE_CHECK_SCHEMA,
    APPLY_SCHEMA,
    FIX_SCHEMA,
    NOTE_FIX_SCHEMA,
    RESULT_SCHEMA,
    ERROR_SCHEMA,
    VERSION_SCHEMA,
    PROFILE_SCHEMA,
    PATH_SCHEMA,
    ADOPT_PLAN_SCHEMA,
    RAW_SCHEMA,
    RESOLVE_SCHEMA,
    PROMPT_SCHEMA,
    BACKLOG_SCHEMA,
    FIND_SCHEMA,
    TASKS_SCHEMA,
    INBOX_SCHEMA,
    LOG_SCHEMA,
];

/// `error` for a rule the profile enforces (`fix` mode), `warning` for one
/// it only reports.
pub(crate) fn severity(profile: &Profile, finding: &Finding) -> &'static str {
    match profile.rule_mode(finding.rule) {
        RuleMode::Fix => "error",
        _ => "warning",
    }
}

/// `(errors, warnings)` in a list of findings.
pub(crate) fn counts(profile: &Profile, findings: &[Finding]) -> (usize, usize) {
    let errors = findings
        .iter()
        .filter(|f| severity(profile, f) == "error")
        .count();
    (errors, findings.len() - errors)
}

pub(crate) fn finding_json(profile: &Profile, f: &Finding) -> Value {
    let mut out = json!({
        "id": f.id(),
        "severity": severity(profile, f),
        "rule": f.rule,
        "path": f.path,
        "line": f.line,
        "message": f.message,
        "auto": f.auto,
        "fix": f.fix.as_ref().map(|w| w.changes.iter().map(change_json).collect::<Vec<_>>()),
    });
    // The path the fix writes to, when it is not the finding's own path.
    let target = f
        .fix
        .as_ref()
        .and_then(|w| w.changes.first())
        .map(Change::target)
        .filter(|t| *t != f.path);
    if let Some(target) = target {
        out["target"] = json!(target);
    }
    out
}

pub(crate) fn change_json(change: &Change) -> Value {
    serde_json::to_value(change).unwrap_or(Value::Null)
}

/// A change without its contents: `op` and the paths it touches.
pub(crate) fn change_summary(change: &Change) -> Value {
    match change {
        Change::Rename { from, to } | Change::Copy { from, to, .. } => {
            json!({"op": change_json(change)["op"], "from": from, "to": to})
        }
        other => {
            let op = change_json(other)["op"].clone();
            json!({"op": op, "path": other.target()})
        }
    }
}

/// With `--json`, print what a writing command did (`applied`) or would do,
/// and return true so the caller skips its text output.
pub(crate) fn result(flags: &Flags, applied: bool, path: Option<&str>, changes: &[Change]) -> bool {
    result_with(flags, applied, path, changes, None)
}

/// [`result`], with `current`: the text of `path` as it was read, for its
/// hash when the command leaves it as it is or only moves it.
pub(crate) fn result_with(
    flags: &Flags,
    applied: bool,
    path: Option<&str>,
    changes: &[Change],
    current: Option<&str>,
) -> bool {
    if !flags.has("json") {
        return false;
    }
    println!("{}", result_value(flags, applied, path, changes, current));
    true
}

/// The `bubble-vault.result.v1` object [`result_with`] prints, for a
/// command that adds its own fields.
pub(crate) fn result_value(
    flags: &Flags,
    applied: bool,
    path: Option<&str>,
    changes: &[Change],
    current: Option<&str>,
) -> Value {
    let plan = WriteSet {
        changes: changes.to_vec(),
    };
    let primary = path.zip(current);
    json!({
        "schema": RESULT_SCHEMA,
        "applied": applied,
        "dry_run": flags.has("dry-run"),
        "path": path,
        "changes": changes.iter().map(change_json).collect::<Vec<_>>(),
        "sha256": crate::expect::hashes(&plan, primary),
    })
}

/// [`result_with`] for a write set, with the primary note's path and text.
pub(crate) fn result_plan(
    flags: &Flags,
    applied: bool,
    path: Option<&str>,
    plan: &WriteSet,
    primary: Option<(&str, &str)>,
) -> bool {
    result_with(flags, applied, path, &plan.changes, primary.map(|p| p.1))
}
