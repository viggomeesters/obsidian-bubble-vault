//! The JSON shapes scripts read from `bvault`. Every top-level object has a
//! versioned `schema`; see `docs/cli-json.md`.

use bubble_vault_core::Change;
use bubble_vault_core::Profile;
use bubble_vault_core::profile::RuleMode;
use bubble_vault_core::rules::Finding;
use serde_json::{Value, json};

pub(crate) const WRITE_CHECK_SCHEMA: &str = "bubble-vault.write-check.v1";
pub(crate) const APPLY_SCHEMA: &str = "bubble-vault.apply.v1";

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
        Change::Rename { from, to } => json!({"op": "rename", "from": from, "to": to}),
        other => {
            let op = change_json(other)["op"].clone();
            json!({"op": op, "path": other.target()})
        }
    }
}
