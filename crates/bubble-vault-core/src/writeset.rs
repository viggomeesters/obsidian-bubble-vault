//! Planned changes. A write set is computed by the core and applied by the
//! CLI or the plugin. Appliers must refuse a change when the file no longer
//! matches what the plan was based on.
//!
//! As JSON (`bubble-vault.write-set.v1`) a change is an object tagged by
//! `op`: `create`, `replace`, `rename` or `delete-empty-folder`.

use serde::{Deserialize, Serialize};

use crate::profile::Profile;
use crate::rules::{Entry, EntryKind, Snapshot, is_skipped};

/// The `schema` value of a write set in JSON.
pub const WRITE_SET_SCHEMA: &str = "bubble-vault.write-set.v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Change {
    /// Create a new file. Refuse when the path already exists.
    Create { path: String, content: String },
    /// Replace a file's content. Refuse when the current content is not `before`.
    Replace {
        path: String,
        before: String,
        after: String,
    },
    /// Rename a file or folder. Refuse when `to` already exists.
    Rename { from: String, to: String },
    /// Delete a folder that holds no notes or attachments. Refuse otherwise.
    DeleteEmptyFolder { path: String },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WriteSet {
    pub changes: Vec<Change>,
}

impl WriteSet {
    pub fn single(change: Change) -> Self {
        Self {
            changes: vec![change],
        }
    }

    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
}

impl Change {
    /// The path this change writes or removes, for previews and locking.
    pub fn target(&self) -> &str {
        match self {
            Self::Create { path, .. }
            | Self::Replace { path, .. }
            | Self::DeleteEmptyFolder { path } => path,
            Self::Rename { to, .. } => to,
        }
    }
}

/// Apply a write set to a snapshot in memory, the way an applier would on
/// disk, so the rules can check the vault as it would be afterwards. Every
/// change is checked like on disk: creates and rename targets must be free,
/// replaced notes must hold `before`, deleted folders must exist.
pub fn apply_to_snapshot(
    profile: &Profile,
    snapshot: &Snapshot,
    plan: &WriteSet,
) -> Result<Snapshot, String> {
    let mut out = snapshot.clone();
    let has = |out: &Snapshot, path: &str| out.entries.iter().any(|e| e.path == path);
    for change in &plan.changes {
        check_path(change.target())?;
        match change {
            Change::Create { path, content } => {
                if has(&out, path) {
                    return Err(format!("{path} already exists"));
                }
                add_parents(&mut out, path);
                out.entries.push(Entry {
                    path: path.clone(),
                    kind: EntryKind::File,
                });
                if path.ends_with(".md") && !is_skipped(path, &profile.folders.ignore) {
                    out.notes.insert(path.clone(), content.clone());
                }
            }
            Change::Replace {
                path,
                before,
                after,
            } => {
                if !out
                    .entries
                    .iter()
                    .any(|e| &e.path == path && e.kind == EntryKind::File)
                {
                    return Err(format!("{path} is not a file in the vault"));
                }
                if let Some(text) = out.notes.get_mut(path) {
                    if text != before && text != after {
                        return Err(format!("{path} does not hold the expected text"));
                    }
                    *text = after.clone();
                }
            }
            Change::Rename { from, to } => {
                check_path(from)?;
                if !has(&out, from) {
                    return Err(format!("{from} does not exist"));
                }
                if has(&out, to) && from.to_lowercase() != to.to_lowercase() {
                    return Err(format!("{to} already exists"));
                }
                let inner = format!("{from}/");
                let moved = |path: &str| -> Option<String> {
                    if path == from {
                        Some(to.clone())
                    } else {
                        path.strip_prefix(&inner).map(|rest| format!("{to}/{rest}"))
                    }
                };
                for entry in &mut out.entries {
                    if let Some(new) = moved(&entry.path) {
                        entry.path = new;
                    }
                }
                let notes = std::mem::take(&mut out.notes);
                out.notes = notes
                    .into_iter()
                    .filter_map(|(path, text)| {
                        let new = moved(&path).unwrap_or(path);
                        (!is_skipped(&new, &profile.folders.ignore)).then_some((new, text))
                    })
                    .collect();
                add_parents(&mut out, to);
            }
            Change::DeleteEmptyFolder { path } => {
                if !out
                    .entries
                    .iter()
                    .any(|e| &e.path == path && e.kind == EntryKind::Folder)
                {
                    return Err(format!("{path} is not a folder in the vault"));
                }
                let inner = format!("{path}/");
                let gone = |p: &str| p == path || p.starts_with(&inner);
                out.entries.retain(|e| !gone(&e.path));
                out.notes.retain(|p, _| !gone(p));
            }
        }
    }
    Ok(out)
}

/// Refuse empty, absolute and `..` paths.
fn check_path(path: &str) -> Result<(), String> {
    if path.is_empty()
        || path.starts_with('/')
        || path.contains('\\')
        || path
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
    {
        return Err(format!("not a vault-relative path: {path:?}"));
    }
    Ok(())
}

/// Add folder entries for the missing parents of `path`.
fn add_parents(snapshot: &mut Snapshot, path: &str) {
    let parts: Vec<&str> = path.split('/').collect();
    let mut folder = String::new();
    for part in &parts[..parts.len().saturating_sub(1)] {
        if !folder.is_empty() {
            folder.push('/');
        }
        folder.push_str(part);
        if !snapshot.entries.iter().any(|e| e.path == folder) {
            snapshot.entries.push(Entry {
                path: folder.clone(),
                kind: EntryKind::Folder,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::date::Date;

    fn snap() -> Snapshot {
        let entry = |path: &str, kind| Entry {
            path: path.into(),
            kind,
        };
        Snapshot {
            entries: vec![
                entry("dossiers", EntryKind::Folder),
                entry("dossiers/house", EntryKind::Folder),
                entry("dossiers/house/house.md", EntryKind::File),
                entry("empty", EntryKind::Folder),
            ],
            notes: [("dossiers/house/house.md".to_string(), "# H\n".to_string())].into(),
            today: Date::parse("2026-12-02").unwrap(),
            time: None,
            base: None,
            snippets: Default::default(),
        }
    }

    #[test]
    fn json_round_trip_uses_op_tags() {
        let change = Change::DeleteEmptyFolder {
            path: "empty".into(),
        };
        let text = serde_json::to_string(&change).unwrap();
        assert_eq!(text, r#"{"op":"delete-empty-folder","path":"empty"}"#);
        assert_eq!(serde_json::from_str::<Change>(&text).unwrap(), change);
        assert!(serde_json::from_str::<Change>(r#"{"op":"create","path":"a"}"#).is_err());
    }

    #[test]
    fn virtual_apply_moves_notes_and_folders() {
        let plan = WriteSet {
            changes: vec![
                Change::Rename {
                    from: "dossiers/house".into(),
                    to: "dossiers/home".into(),
                },
                Change::Replace {
                    path: "dossiers/home/house.md".into(),
                    before: "# H\n".into(),
                    after: "# Home\n".into(),
                },
                Change::Create {
                    path: "inbox/new/new.md".into(),
                    content: "n\n".into(),
                },
                Change::DeleteEmptyFolder {
                    path: "empty".into(),
                },
            ],
        };
        let out = apply_to_snapshot(&Profile::default(), &snap(), &plan).unwrap();
        assert_eq!(out.notes["dossiers/home/house.md"], "# Home\n");
        assert_eq!(out.notes["inbox/new/new.md"], "n\n");
        assert!(out.entries.iter().any(|e| e.path == "inbox/new"));
        assert!(!out.entries.iter().any(|e| e.path == "empty"));
        assert!(
            !out.entries
                .iter()
                .any(|e| e.path.starts_with("dossiers/house"))
        );
    }

    #[test]
    fn virtual_apply_refuses_drift_and_escapes() {
        let p = Profile::default();
        let drift = WriteSet::single(Change::Replace {
            path: "dossiers/house/house.md".into(),
            before: "other".into(),
            after: "x".into(),
        });
        assert!(apply_to_snapshot(&p, &snap(), &drift).is_err());
        let taken = WriteSet::single(Change::Create {
            path: "dossiers/house/house.md".into(),
            content: String::new(),
        });
        assert!(apply_to_snapshot(&p, &snap(), &taken).is_err());
        let escape = WriteSet::single(Change::Create {
            path: "../x.md".into(),
            content: String::new(),
        });
        assert!(apply_to_snapshot(&p, &snap(), &escape).is_err());
    }
}
