//! `empty-folder`: folders that hold no notes or attachments.

use std::collections::BTreeSet;

use super::{Entry, EntryKind, Finding, finding, is_skipped};
use crate::profile::{Profile, RuleMode};
use crate::writeset::{Change, WriteSet};

pub const RULE: &str = "empty-folder";

/// Operating-system files that do not make a folder "used".
pub const SYSTEM_FILES: [&str; 3] = [".DS_Store", "Thumbs.db", "desktop.ini"];

/// Report the top-most empty folders. A folder whose only contents are
/// other empty folders is reported once, at the top.
pub fn check(profile: &Profile, entries: &[Entry]) -> Vec<Finding> {
    let mode = profile.rule_mode(RULE);
    if mode == RuleMode::Off {
        return Vec::new();
    }

    let mut used: BTreeSet<&str> = BTreeSet::new();
    for entry in entries {
        let name = entry.path.rsplit('/').next().unwrap_or("");
        // A hidden folder (such as `.git`) or an ignored one is content we
        // never look inside: it keeps its parents, so we never plan to
        // delete it with them.
        let counts = match entry.kind {
            EntryKind::File => !SYSTEM_FILES.contains(&name),
            EntryKind::Folder => {
                name.starts_with('.') || profile.folders.ignore.iter().any(|i| i == name)
            }
        };
        if !counts {
            continue;
        }
        let mut path = entry.path.as_str();
        while let Some((parent, _)) = path.rsplit_once('/') {
            used.insert(parent);
            path = parent;
        }
    }

    let mut empty: Vec<&str> = entries
        .iter()
        .filter(|e| e.kind == EntryKind::Folder)
        .map(|e| e.path.as_str())
        .filter(|p| !p.is_empty() && !used.contains(p) && !is_skipped(p, &profile.folders.ignore))
        .collect();
    empty.sort_unstable();

    let mut findings = Vec::new();
    let mut last_reported: Option<&str> = None;
    for path in empty {
        if let Some(top) = last_reported
            && path
                .strip_prefix(top)
                .is_some_and(|rest| rest.starts_with('/'))
        {
            continue;
        }
        last_reported = Some(path);
        findings.extend(finding(
            profile,
            RULE,
            path,
            None,
            "Folder holds no notes or attachments.",
            Some(WriteSet::single(Change::DeleteEmptyFolder {
                path: path.to_string(),
            })),
        ));
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(p: &str) -> Entry {
        Entry {
            path: p.into(),
            kind: EntryKind::Folder,
        }
    }
    fn file(p: &str) -> Entry {
        Entry {
            path: p.into(),
            kind: EntryKind::File,
        }
    }

    #[test]
    fn reports_top_most_empty_folder_with_fix() {
        let entries = [
            folder("dossiers"),
            folder("dossiers/a"),
            file("dossiers/a/a.md"),
            folder("dossiers/b"),
            folder("dossiers/b/c"),
            file("dossiers/b/c/.DS_Store"),
            folder("dossiers/bb"),
        ];
        let findings = check(&Profile::default(), &entries);
        let paths: Vec<_> = findings.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["dossiers/b", "dossiers/bb"]);
        assert_eq!(
            findings[0].fix,
            Some(WriteSet::single(Change::DeleteEmptyFolder {
                path: "dossiers/b".into()
            }))
        );
    }

    #[test]
    fn skips_hidden_and_ignored_folders() {
        let entries = [
            folder(".obsidian"),
            folder("archive"),
            folder("archive/old"),
            folder("x"),
            folder("x/.git"),
            folder("y"),
            folder("z"),
            folder("z/archive"),
        ];
        let paths: Vec<_> = check(&Profile::default(), &entries)
            .into_iter()
            .map(|f| f.path)
            .collect();
        // `x` holds a hidden folder and `z` an ignored one: not empty.
        assert_eq!(paths, ["y"]);
    }

    #[test]
    fn respects_rule_mode() {
        let report = Profile::from_toml("[rules]\nempty-folder = \"report\"").unwrap();
        let found = &check(&report, &[folder("e")])[0];
        assert!(found.fix.is_some() && !found.auto);
        assert!(check(&Profile::default(), &[folder("e")])[0].auto);
        let off = Profile::from_toml("[rules]\nempty-folder = \"off\"").unwrap();
        assert!(check(&off, &[folder("e")]).is_empty());
    }
}
