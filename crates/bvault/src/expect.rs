//! `--expect-sha256`: refuse a write when a file changed since the caller
//! read it. This replaces a claim or lease: two agents that both want to
//! change the same note collide on the hash, and the second one reads again.

use std::collections::BTreeMap;
use std::path::Path;

use bubble_vault_core::{Change, WriteSet};
use bubble_vault_fs::digest_bytes;

use crate::Flags;

/// The error code (and message prefix) of a refused expectation.
pub(crate) const CHANGED_SINCE_READ: &str = "changed_since_read";

/// The commands that take `--expect-sha256`.
pub(crate) const COMMANDS: [&str; 7] = [
    "move",
    "assign",
    "package",
    "bubble",
    "apply",
    "task",
    "processed",
];

/// One `--expect-sha256` value: a hash for the command's note, or
/// `<path>=<hash>` for any file in the vault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Expect {
    pub path: Option<String>,
    pub sha256: String,
}

/// Every `--expect-sha256` value, checked for shape.
pub(crate) fn parse(flags: &Flags) -> Result<Vec<Expect>, String> {
    flags
        .all("expect-sha256")
        .into_iter()
        .map(|value| {
            let (path, hash) = match value.rsplit_once('=') {
                Some((path, hash)) => (Some(clean(path)?), hash),
                None => (None, value),
            };
            let hash = hash.trim().to_ascii_lowercase();
            if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!(
                    "--expect-sha256 takes a SHA-256 (64 hex characters) or <path>=<sha256>: {value}"
                ));
            }
            Ok(Expect { path, sha256: hash })
        })
        .collect()
}

fn clean(path: &str) -> Result<String, String> {
    let path = path.trim().trim_start_matches("./").trim_matches('/');
    if path.is_empty() {
        return Err("--expect-sha256 <path>=<sha256> needs a path".into());
    }
    bubble_vault_fs::check_relative(path)?;
    Ok(path.to_string())
}

/// Lowercase hex SHA-256 of `text`.
pub(crate) fn sha256(text: &str) -> String {
    digest_bytes(text.as_bytes()).1
}

/// Refuse with `changed_since_read` unless every expectation holds.
/// `primary` is the command's own note (for a bare hash); `known` gives the
/// text the plan was made from, so nothing can change between this check
/// and planning. A path it does not know is read from disk.
pub(crate) fn check(
    expects: &[Expect],
    root: &Path,
    primary: Option<&str>,
    known: impl Fn(&str) -> Option<String>,
) -> Result<(), String> {
    for e in expects {
        let path = match (&e.path, primary) {
            (Some(path), _) => path.as_str(),
            (None, Some(primary)) => primary,
            (None, None) => {
                return Err(
                    "--expect-sha256 needs <path>=<sha256> here: this command has no single note"
                        .into(),
                );
            }
        };
        let found = match known(path) {
            Some(text) => Some(sha256(&text)),
            None => {
                let file = root.join(path);
                match std::fs::read(&file) {
                    Ok(bytes) => Some(digest_bytes(&bytes).1),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                    Err(e) => return Err(format!("{path}: {e}")),
                }
            }
        };
        match found {
            Some(found) if found == e.sha256 => {}
            Some(found) => {
                return Err(format!(
                    "{CHANGED_SINCE_READ}: {path} has SHA-256 {found}, not {}; read it again, nothing written",
                    e.sha256
                ));
            }
            None => {
                return Err(format!(
                    "{CHANGED_SINCE_READ}: {path} no longer exists; nothing written"
                ));
            }
        }
    }
    Ok(())
}

/// Where `path` ends up after the renames in `changes`.
pub(crate) fn renamed<'a>(changes: impl IntoIterator<Item = &'a Change>, path: &str) -> String {
    let mut path = path.to_string();
    for change in changes {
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

/// The SHA-256 of every file `plan` writes text to, at the path it has at
/// the end, plus `primary` (a note and the text it was planned from) when
/// the plan only moves it.
pub(crate) fn hashes(plan: &WriteSet, primary: Option<(&str, &str)>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some((path, text)) = primary {
        out.insert(renamed(&plan.changes, path), sha256(text));
    }
    for (i, change) in plan.changes.iter().enumerate() {
        let (path, text) = match change {
            Change::Create { path, content } => (path, content),
            Change::Replace { path, after, .. } => (path, after),
            _ => continue,
        };
        out.insert(renamed(&plan.changes[i + 1..], path), sha256(text));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_follow_later_renames_only() {
        let plan = WriteSet {
            changes: vec![
                Change::Replace {
                    path: "inbox/a/a.md".into(),
                    before: "x".into(),
                    after: "y".into(),
                },
                Change::Rename {
                    from: "inbox/a".into(),
                    to: "dossiers/h/a".into(),
                },
                Change::Replace {
                    path: "inbox/b.md".into(),
                    before: "x".into(),
                    after: "z".into(),
                },
            ],
        };
        let h = hashes(&plan, None);
        assert_eq!(h["dossiers/h/a/a.md"], sha256("y"));
        assert_eq!(h["inbox/b.md"], sha256("z"));
        assert_eq!(h.len(), 2);
    }
}
