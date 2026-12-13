//! The guard on a fix: a fix may not leave a finding behind that no fix
//! resolves. `bvault apply` and `write-check` use the same comparison on
//! the whole vault.

use std::collections::{BTreeMap, BTreeSet};

use crate::Profile;
use crate::rules::tiles::WAIT_HINT;
use crate::rules::{Finding, Snapshot, check_all};
use crate::writeset::{Change, WriteSet, apply_to_snapshot};

/// The findings `plan` would add to `before`. A finding counts as new when
/// the snapshot holds more findings with its rule, path and message
/// afterwards than before, so findings that only move to another line, or
/// move along with a renamed file or folder, are not new.
pub fn added(
    profile: &Profile,
    before: &Snapshot,
    plan: &WriteSet,
) -> Result<Vec<Finding>, String> {
    let after = apply_to_snapshot(profile, before, plan)?;
    let mut baseline: BTreeMap<(&str, String, String), usize> = BTreeMap::new();
    let old = check_all(profile, before);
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

/// Refuse a fix that would leave a new finding in the notes it writes that
/// has no fix of its own. A new finding with a fix is the next step of a
/// round and may stay. Only the notes the fix writes are checked, so the
/// guard stays cheap on a large vault; the other notes keep their text.
pub fn fix_guard(profile: &Profile, snapshot: &Snapshot, plan: &WriteSet) -> Result<(), String> {
    let targets: BTreeSet<&str> = plan.changes.iter().map(Change::target).collect();
    // The reference wikis stay too: rules compare the notes written to them.
    let reference: BTreeSet<String> = profile
        .templates
        .wiki
        .iter()
        .filter_map(crate::bases::reference_note)
        .collect();
    let narrow = Snapshot {
        entries: snapshot.entries.clone(),
        notes: snapshot
            .notes
            .iter()
            .filter(|(p, _)| {
                targets.contains(p.as_str()) || reference.contains(*p) || renamed(plan, p) != **p
            })
            .map(|(p, t)| (p.clone(), t.clone()))
            .collect(),
        today: snapshot.today,
        time: snapshot.time,
        base: snapshot.base.clone(),
        snippets: snapshot.snippets.clone(),
        bases: snapshot.bases.clone(),
        peers: snapshot.peers.clone(),
    };
    let stuck: Vec<Finding> = added(profile, &narrow, plan)?
        .into_iter()
        .filter(|f| f.fix.is_none() && !new_in_inbox(profile, plan, f))
        .collect();
    match stuck.as_slice() {
        [] => Ok(()),
        [first, rest @ ..] => {
            let more = if rest.is_empty() {
                String::new()
            } else {
                format!(" (and {} more)", rest.len())
            };
            Err(format!(
                "this fix would leave a finding no fix resolves: {} {}{more}; nothing changed",
                first.id(),
                first.message
            ))
        }
    }
}

/// An event the fix creates in the inbox waits there for Assign to dossier,
/// a choice no fix makes: its `event-unassigned` finding may stay.
fn new_in_inbox(profile: &Profile, plan: &WriteSet, f: &Finding) -> bool {
    let inbox = format!("{}/", profile.folders.inbox.trim_matches('/'));
    f.rule == crate::rules::events::UNASSIGNED
        && f.path.starts_with(&inbox)
        && plan
            .changes
            .iter()
            .any(|c| matches!(c, Change::Create { path, .. } if *path == f.path))
}

/// Where `path` ends up after the renames in `plan`.
pub fn renamed(plan: &WriteSet, path: &str) -> String {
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

/// A message without its line numbers or its wait hint: a fix that shifts
/// lines, or that unblocks another finding's fix, leaves that finding the
/// same one. Other numbers (a count, a date in a name) still tell findings
/// apart.
pub fn shape(message: &str) -> String {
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

#[cfg(test)]
mod guard_tests {
    use super::*;
    use crate::rules::folders::test_day;
    use crate::rules::{Entry, EntryKind};

    const OK: &str = "# N\n\n## Activity\n\n> [!activity-day|2026-12-02] Wednesday 2 December 2026\n\n> [!activity-message|human] Alex\n> Hi.\n>\n> *14:05 · Alex · Add Bubble*\n";

    fn snap(notes: &[(&str, &str)]) -> Snapshot {
        Snapshot {
            entries: notes
                .iter()
                .map(|(p, _)| Entry {
                    path: p.to_string(),
                    kind: EntryKind::File,
                })
                .collect(),
            notes: notes
                .iter()
                .map(|(p, t)| (p.to_string(), t.to_string()))
                .collect(),
            today: test_day(),
            time: None,
            base: None,
            snippets: Default::default(),
            bases: Default::default(),
            peers: Default::default(),
        }
    }

    fn footer(to: &str) -> WriteSet {
        WriteSet {
            changes: vec![Change::Replace {
                path: "n.md".into(),
                before: OK.into(),
                after: OK.replace("*14:05 · Alex · Add Bubble*", to),
            }],
        }
    }

    #[test]
    fn a_fix_that_leaves_an_unfixable_finding_is_refused() {
        let profile = Profile::default();
        // An unfixable finding elsewhere does not count: only the notes written.
        let other = OK.replace("*14:05 · Alex · Add Bubble*", "*Bob · X*");
        let snapshot = snap(&[("n.md", OK), ("o.md", &other)]);
        let err = fix_guard(&profile, &snapshot, &footer("*Bob · X*")).unwrap_err();
        assert!(err.contains("bubble-malformed:n.md"), "{err}");
        // A new finding with its own fix is the next step of a round.
        assert_eq!(
            fix_guard(&profile, &snapshot, &footer("*14:05 · Add Bubble*")),
            Ok(())
        );
        assert_eq!(
            fix_guard(&profile, &snapshot, &footer("*14:06 · Alex · Add Bubble*")),
            Ok(())
        );
        // A finding that was already there is not new.
        let stuck = snap(&[("n.md", &other)]);
        let edit = WriteSet {
            changes: vec![Change::Replace {
                path: "n.md".into(),
                before: other.clone(),
                after: other.replace("Hi.", "Hello."),
            }],
        };
        assert_eq!(fix_guard(&profile, &stuck, &edit), Ok(()));
    }

    #[test]
    fn a_folder_rename_checks_the_notes_it_moves() {
        let profile = Profile::default();
        let bad = OK.replace("*14:05 · Alex · Add Bubble*", "*Bob · X*");
        let mut snapshot = snap(&[("a/n.md", &bad), ("b.md", OK)]);
        snapshot.entries.push(Entry {
            path: "a".into(),
            kind: EntryKind::Folder,
        });
        let plan = WriteSet::single(Change::Rename {
            from: "a".into(),
            to: "c".into(),
        });
        // The moved note keeps its old finding: not new, so allowed.
        assert_eq!(fix_guard(&profile, &snapshot, &plan), Ok(()));
    }
}
