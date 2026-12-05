//! Clean one note's text with the rules, without a vault on disk: for text
//! another tool is about to save.

use crate::profile::Profile;
use crate::rules::{Entry, EntryKind, Finding, Snapshot, check_all};
use crate::writeset::Change;

/// How many fixes `clean_note` applies at most, as a guard against a rule
/// that keeps planning new work.
const MAX_FIXES: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cleaned {
    /// The note's text after every fix that applied.
    pub after: String,
    /// The findings that were fixed, in order.
    pub applied: Vec<Finding>,
    /// The findings on this note that are left.
    pub remaining: Vec<Finding>,
}

/// Put `text` at `path` in `snapshot` (replacing what is there) and apply,
/// one at a time, every fix that only changes this note's text. Fixes that
/// rename, create or delete are left in `remaining`, like findings without a
/// fix. Rules set to `off` are not run.
pub fn clean_note(profile: &Profile, snapshot: &Snapshot, path: &str, text: &str) -> Cleaned {
    let mut snap = snapshot.clone();
    add_note(&mut snap, path);
    snap.notes.insert(path.to_string(), text.to_string());
    let mut applied = Vec::new();
    let mut tried = Vec::new();
    while applied.len() < MAX_FIXES {
        let current = snap.notes[path].clone();
        let next = check_all(profile, &snap)
            .into_iter()
            .filter(|f| !tried.contains(&f.id()))
            .find_map(|f| only_this_note(&f, path, &current).map(|after| (f, after)));
        let Some((finding, after)) = next else {
            break;
        };
        tried.push(finding.id());
        if after != current {
            snap.notes.insert(path.to_string(), after);
            applied.push(finding);
        }
    }
    let remaining = check_all(profile, &snap)
        .into_iter()
        .filter(|f| f.path == path)
        .collect();
    Cleaned {
        after: snap.notes.remove(path).unwrap_or_default(),
        applied,
        remaining,
    }
}

/// The note's new text when the finding's fix is a chain of replaces of
/// `path` that starts from `current`.
fn only_this_note(finding: &Finding, path: &str, current: &str) -> Option<String> {
    let changes = &finding.fix.as_ref()?.changes;
    let mut text = current.to_string();
    for change in changes {
        match change {
            Change::Replace {
                path: p,
                before,
                after,
            } if p == path && *before == text => text = after.clone(),
            _ => return None,
        }
    }
    (!changes.is_empty()).then_some(text)
}

/// Add `path` and its missing parent folders to the snapshot's entries.
fn add_note(snapshot: &mut Snapshot, path: &str) {
    let mut folder = String::new();
    let parts: Vec<&str> = path.split('/').collect();
    for (i, part) in parts.iter().enumerate() {
        if !folder.is_empty() {
            folder.push('/');
        }
        folder.push_str(part);
        let kind = if i + 1 == parts.len() {
            EntryKind::File
        } else {
            EntryKind::Folder
        };
        if !snapshot.entries.iter().any(|e| e.path == folder) {
            snapshot.entries.push(Entry {
                path: folder.clone(),
                kind,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::date::Date;

    fn empty() -> Snapshot {
        Snapshot {
            entries: Vec::new(),
            notes: Default::default(),
            today: Date::parse("2026-12-02").unwrap(),
            time: None,
            base: None,
            snippets: Default::default(),
            bases: Default::default(),
            peers: Default::default(),
        }
    }

    #[test]
    fn fixes_note_rules_and_leaves_the_snapshot_alone() {
        let mut snap = empty();
        add_note(&mut snap, "dossiers/garden/garden.md");
        let path = "inbox/20261202-x/20261202-x.md";
        let text = "# X\n\nSee [[dossiers/garden/garden|Garden]].\n";
        let out = clean_note(&Profile::default(), &snap, path, text);
        let rules: Vec<&str> = out.applied.iter().map(|f| f.rule).collect();
        assert!(rules.contains(&"link-style"), "{out:?}");
        assert!(out.after.contains("See [[garden]]."), "{}", out.after);
        assert!(out.remaining.iter().all(|f| f.path == path));
        assert!(snap.notes.is_empty());
    }

    #[test]
    fn a_clean_note_stays_the_same() {
        let out = clean_note(&Profile::default(), &empty(), "inbox/x/x.md", "");
        let again = clean_note(&Profile::default(), &empty(), "inbox/x/x.md", &out.after);
        assert_eq!(again.after, out.after);
        assert!(again.applied.is_empty(), "{again:?}");
    }
}
