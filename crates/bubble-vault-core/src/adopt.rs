//! Adopt an existing vault: rename its folders to the profile's folders
//! (for example `00-inbox` to `inbox`), with every link updated, and undo
//! that again. The core only plans; the caller applies the write set.

use crate::links::{hidden_folder_inside, plan_link_updates};
use crate::move_note::{exists_ci, profile_roots};
use crate::profile::Profile;
use crate::rules::{EntryKind, Snapshot, is_skipped};
use crate::writeset::{Change, WriteSet};

/// A folder that matches a profile folder but is left alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// The folder in the vault.
    pub path: String,
    /// The profile folder it matches.
    pub target: String,
    pub reason: String,
}

/// What adopting would do. `changes` holds the renames followed by the link
/// updates they need; nothing is written by planning.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdoptPlan {
    /// Folder renames, `(from, to)`, folder notes included.
    pub renames: Vec<(String, String)>,
    pub conflicts: Vec<Conflict>,
    pub changes: WriteSet,
}

/// `name` without a leading number of one to three digits, such as `00-`,
/// `10 ` or `01. `. A longer number (a year or a date) is part of the name,
/// and so is a name that is only a number.
pub fn without_number(name: &str) -> &str {
    let rest = name.trim_start_matches(|c: char| c.is_ascii_digit());
    let digits = name.len() - rest.len();
    if digits == 0 || digits > 3 {
        return name;
    }
    let rest = rest.trim_start_matches([' ', '-', '_', '.']);
    if rest.is_empty() { name } else { rest }
}

/// The profile folders and the folders they sit in (`contacts` for
/// `contacts/people`), parents first.
fn targets(profile: &Profile) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for root in profile_roots(profile) {
        let mut path = String::new();
        for part in root.split('/') {
            if !path.is_empty() {
                path.push('/');
            }
            path.push_str(part);
            if !out.contains(&path) {
                out.push(path.clone());
            }
        }
    }
    out.sort_by_key(|p| p.matches('/').count());
    out
}

/// Where `path` is after the folder renames planned so far.
fn renamed(renames: &[Change], path: &str) -> String {
    let mut path = path.to_string();
    for change in renames {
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

/// Compare the vault with the profile's folders and plan the renames.
///
/// A folder matches a profile folder (or a folder a profile folder sits
/// in) when it sits in the same parent, after that parent's own rename,
/// and has the same name apart from a leading number and letter case. It
/// is renamed when it is the only match and the profile folder does not
/// exist yet; its folder note (`00-inbox/00-inbox.md`) is renamed along.
/// Every other match is a conflict and stays as it is.
pub fn plan(profile: &Profile, snapshot: &Snapshot) -> Result<AdoptPlan, String> {
    let mut out = AdoptPlan::default();
    let ignore = &profile.folders.ignore;
    let folders: Vec<&str> = snapshot
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::Folder && !is_skipped(&e.path, ignore))
        .map(|e| e.path.as_str())
        .collect();
    let find = |path: &str| exists_ci(&snapshot.entries, path);
    let mut renames: Vec<Change> = Vec::new();
    for target in targets(profile) {
        let target = target.as_str();
        let (parent, name) = target.rsplit_once('/').unwrap_or(("", target));
        // Each match as (path now, path after the planned renames).
        let mut matches: Vec<(&str, String)> = folders
            .iter()
            .map(|f| (*f, renamed(&renames, f)))
            .filter(|(_, now)| {
                let (p, n) = now.rsplit_once('/').unwrap_or(("", now));
                p == parent && n != name && without_number(n).eq_ignore_ascii_case(name)
            })
            .collect();
        matches.sort_unstable();
        let conflict = |path: &str, reason: String| Conflict {
            path: path.to_string(),
            target: target.to_string(),
            reason,
        };
        // Anything at the target already, in any letter case, other than a
        // match itself (a case-only difference is renamed like any other).
        let taken = snapshot.entries.iter().any(|e| {
            renamed(&renames, &e.path).eq_ignore_ascii_case(target)
                && !matches.iter().any(|(m, _)| *m == e.path)
        });
        if taken {
            for (m, _) in matches {
                out.conflicts.push(conflict(
                    m,
                    format!("{target} exists too; merge them by hand"),
                ));
            }
            continue;
        }
        if matches.len() > 1 {
            for (m, _) in &matches {
                out.conflicts.push(conflict(
                    m,
                    format!(
                        "{} folders match {target}; rename one by hand",
                        matches.len()
                    ),
                ));
            }
            continue;
        }
        let Some((from, now)) = matches.into_iter().next() else {
            continue;
        };
        if let Some(hidden) = hidden_folder_inside(snapshot, from) {
            out.conflicts.push(conflict(
                from,
                format!("it holds the hidden folder {hidden}; move it by hand"),
            ));
            continue;
        }
        renames.push(Change::Rename {
            from: now,
            to: target.to_string(),
        });
        // The folder note, in whatever letter case it is written.
        let old_name = from.rsplit('/').next().unwrap_or(from);
        let note = find(&format!("{from}/{old_name}.md"))
            .filter(|e| e.kind == EntryKind::File)
            .and_then(|e| e.path.rsplit('/').next());
        let wanted = format!("{name}.md");
        if let Some(file) = note.filter(|f| *f != wanted) {
            let taken = format!("{from}/{wanted}");
            if find(&taken).is_some() && !file.eq_ignore_ascii_case(&wanted) {
                out.conflicts.push(conflict(
                    &format!("{from}/{file}"),
                    format!("{taken} exists too; the folder is renamed, its notes are not"),
                ));
            } else {
                renames.push(Change::Rename {
                    from: format!("{target}/{file}"),
                    to: format!("{target}/{wanted}"),
                });
            }
        }
    }
    out.renames = renames
        .iter()
        .filter_map(|c| match c {
            Change::Rename { from, to } => Some((from.clone(), to.clone())),
            _ => None,
        })
        .collect();
    let mut changes = WriteSet { changes: renames };
    let updates = plan_link_updates(snapshot, &changes)?;
    changes.changes.extend(updates);
    out.changes = changes;
    Ok(out)
}

/// A short fingerprint of the vault as the snapshot sees it: every path
/// and every note's text. Two snapshots of an unchanged vault give the same
/// fingerprint, in any order. Hidden files and folders (`.bubble-vault`,
/// `.obsidian`, `.DS_Store`) do not count: adopting never touches them.
pub fn fingerprint(snapshot: &Snapshot) -> String {
    // FNV-1a, 64 bit: stable across versions and platforms, unlike the
    // standard library's hasher. Not meant to resist tampering.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for b in bytes.iter().chain([&0xff]) {
            hash ^= u64::from(*b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };
    let mut entries: Vec<(&str, bool)> = snapshot
        .entries
        .iter()
        .filter(|e| !e.path.split('/').any(|part| part.starts_with('.')))
        .map(|e| (e.path.as_str(), e.kind == EntryKind::Folder))
        .collect();
    entries.sort_unstable();
    for (path, folder) in entries {
        feed(path.as_bytes());
        feed(if folder { b"d" } else { b"f" });
    }
    for (path, text) in &snapshot.notes {
        feed(path.as_bytes());
        feed(text.as_bytes());
    }
    format!("{hash:016x}")
}

/// The write set that undoes `plan`: its renames backwards, then every edit
/// restored at the path it has again. Only renames followed by edits (the
/// shape [`plan`] makes) can be undone.
pub fn inverse(plan: &WriteSet) -> Result<WriteSet, String> {
    let mut renames = Vec::new();
    let mut edits = Vec::new();
    for change in plan.changes.iter().rev() {
        match change {
            Change::Rename { from, to } => renames.push((to.clone(), from.clone())),
            Change::Replace { .. } if !renames.is_empty() => {
                return Err("cannot undo an edit planned before a rename".to_string());
            }
            Change::Replace {
                path,
                before,
                after,
            } => edits.push((path.clone(), after.clone(), before.clone())),
            other => {
                return Err(format!("cannot undo {:?} at {}", other, other.target()));
            }
        }
    }
    let back = |path: &str| -> String {
        let mut path = path.to_string();
        for (from, to) in &renames {
            if path == *from {
                path = to.clone();
            } else if let Some(rest) = path.strip_prefix(&format!("{from}/")) {
                path = format!("{to}/{rest}");
            }
        }
        path
    };
    let mut changes: Vec<Change> = renames
        .iter()
        .map(|(from, to)| Change::Rename {
            from: from.clone(),
            to: to.clone(),
        })
        .collect();
    edits.reverse();
    changes.extend(
        edits
            .into_iter()
            .map(|(path, before, after)| Change::Replace {
                path: back(&path),
                before,
                after,
            }),
    );
    Ok(WriteSet { changes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::date::Date;
    use crate::rules::Entry;
    use crate::writeset::apply_to_snapshot;

    fn snap(paths: &[&str], notes: &[(&str, &str)]) -> Snapshot {
        Snapshot {
            entries: paths
                .iter()
                .map(|p| Entry {
                    path: p.trim_end_matches('/').to_string(),
                    kind: if p.ends_with('/') {
                        EntryKind::Folder
                    } else {
                        EntryKind::File
                    },
                })
                .collect(),
            notes: notes
                .iter()
                .map(|(p, t)| (p.to_string(), t.to_string()))
                .collect(),
            today: Date::new(2026, 12, 2).unwrap(),
            base: None,
            time: None,
            snippets: Default::default(),
            bases: Default::default(),
            peers: Default::default(),
        }
    }

    fn numbered() -> Snapshot {
        snap(
            &[
                "00-inbox/",
                "00-inbox/00-inbox.md",
                "00-inbox/idea.md",
                "10 Dossiers/",
                "10 Dossiers/house/",
                "10 Dossiers/house/house.md",
                "HOME.md",
                "20-daily/",
                "daily/",
                "90-archive/",
            ],
            &[
                ("00-inbox/00-inbox.md", "# Inbox\n"),
                ("00-inbox/idea.md", "---\nid: 1\n---\n[[house]]\n"),
                ("10 Dossiers/house/house.md", "[[00-inbox/idea]]\n"),
                (
                    "HOME.md",
                    "[[00-inbox]] [[10 Dossiers/house/house|House]] [[daily]]\n",
                ),
            ],
        )
    }

    #[test]
    fn strips_leading_numbers() {
        assert_eq!(without_number("00-inbox"), "inbox");
        assert_eq!(without_number("10 Dossiers"), "Dossiers");
        assert_eq!(without_number("01. daily"), "daily");
        assert_eq!(without_number("99_system"), "system");
        assert_eq!(without_number("2026"), "2026");
        assert_eq!(without_number("2024-inbox"), "2024-inbox");
        assert_eq!(without_number("inbox"), "inbox");
    }

    #[test]
    fn plans_renames_links_and_conflicts() {
        let s = numbered();
        let plan = plan(&Profile::default(), &s).unwrap();
        assert_eq!(
            plan.renames,
            [
                ("00-inbox".to_string(), "inbox".to_string()),
                ("inbox/00-inbox.md".into(), "inbox/inbox.md".into()),
                ("10 Dossiers".into(), "dossiers".into()),
            ]
        );
        assert_eq!(plan.conflicts.len(), 1);
        assert_eq!(plan.conflicts[0].path, "20-daily");
        assert_eq!(plan.conflicts[0].target, "daily");
        let edited: Vec<(&str, &str)> = plan
            .changes
            .changes
            .iter()
            .filter_map(|c| match c {
                Change::Replace { path, after, .. } => Some((path.as_str(), after.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(
            edited,
            [
                ("dossiers/house/house.md", "[[inbox/idea]]\n"),
                (
                    "HOME.md",
                    "[[inbox]] [[dossiers/house/house|House]] [[daily]]\n"
                ),
            ]
        );
        // The plan applies cleanly, and its inverse restores the vault.
        let profile = Profile::default();
        let after = apply_to_snapshot(&profile, &s, &plan.changes).unwrap();
        assert!(after.notes.contains_key("inbox/inbox.md"));
        assert_ne!(fingerprint(&after), fingerprint(&s));
        let back = apply_to_snapshot(&profile, &after, &inverse(&plan.changes).unwrap()).unwrap();
        assert_eq!(back.notes, s.notes);
        assert_eq!(fingerprint(&back), fingerprint(&s));
    }

    #[test]
    fn several_matches_and_hidden_folders_are_conflicts() {
        let s = snap(
            &[
                "00-inbox/",
                "01-Inbox/",
                "10-dossiers/",
                "10-dossiers/.git/",
            ],
            &[],
        );
        let plan = plan(&Profile::default(), &s).unwrap();
        assert!(plan.renames.is_empty());
        let paths: Vec<&str> = plan.conflicts.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["00-inbox", "01-Inbox", "10-dossiers"]);
        // An adopted vault plans nothing.
        let done = snap(&["inbox/", "dossiers/"], &[]);
        assert_eq!(plan_of(&done), AdoptPlan::default());
    }

    fn plan_of(s: &Snapshot) -> AdoptPlan {
        plan(&Profile::default(), s).unwrap()
    }

    #[test]
    fn fingerprint_ignores_order_and_sees_edits() {
        let a = numbered();
        let mut b = numbered();
        b.entries.reverse();
        assert_eq!(fingerprint(&a), fingerprint(&b));
        b.entries.push(Entry {
            path: ".bubble-vault".into(),
            kind: EntryKind::Folder,
        });
        assert_eq!(fingerprint(&a), fingerprint(&b));
        b.notes.insert("HOME.md".into(), "changed\n".into());
        assert_ne!(fingerprint(&a), fingerprint(&b));
    }

    #[test]
    fn nested_profile_folders_adopt_in_one_plan() {
        let mut profile = Profile::default();
        profile.folders.contacts = "contacts/people".into();
        let s = snap(
            &[
                "50-contacts/",
                "50-contacts/10-people/",
                "50-contacts/10-people/ann/",
                "50-contacts/10-people/ann/ann.md",
                "2024-inbox/",
                "Dossiers/",
                "Dossiers/DOSSIERS.md",
                "Daily",
                "00-daily/",
            ],
            &[
                ("50-contacts/10-people/ann/ann.md", "ann\n"),
                ("Dossiers/DOSSIERS.md", "d\n"),
            ],
        );
        let plan = plan(&profile, &s).unwrap();
        assert_eq!(
            plan.renames,
            [
                ("Dossiers".to_string(), "dossiers".to_string()),
                ("dossiers/DOSSIERS.md".into(), "dossiers/dossiers.md".into()),
                ("50-contacts".into(), "contacts".into()),
                ("contacts/10-people".into(), "contacts/people".into()),
            ]
        );
        // A year is no leading number; a file at the target is a conflict.
        let conflicts: Vec<&str> = plan.conflicts.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(conflicts, ["00-daily"]);
        let after = apply_to_snapshot(&profile, &s, &plan.changes).unwrap();
        assert!(after.notes.contains_key("contacts/people/ann/ann.md"));
        let back = apply_to_snapshot(&profile, &after, &inverse(&plan.changes).unwrap()).unwrap();
        assert_eq!(back.notes, s.notes);
    }

    #[test]
    fn inverse_refuses_creates() {
        let plan = WriteSet::single(Change::Create {
            path: "a.md".into(),
            content: String::new(),
        });
        assert!(inverse(&plan).is_err());
        let edit_first = WriteSet {
            changes: vec![
                Change::Replace {
                    path: "a.md".into(),
                    before: "a".into(),
                    after: "b".into(),
                },
                Change::Rename {
                    from: "a.md".into(),
                    to: "b.md".into(),
                },
            ],
        };
        assert!(inverse(&edit_first).is_err());
    }
}
