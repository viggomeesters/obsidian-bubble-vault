//! What still waits in the inbox: every package or loose note directly
//! under the profile's inbox folder. Reads only; filing an item away is
//! `assign` or `move`.

use std::collections::BTreeMap;

use crate::date::Date;
use crate::frontmatter;
use crate::rules::{Entry, EntryKind};
use crate::task;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The package's main note, else the package folder or the loose note.
    pub path: String,
    /// A folder (package) rather than a loose note.
    pub package: bool,
    /// The first `# ` heading, else the file or folder name.
    pub title: String,
    /// The frontmatter `type` of the note.
    pub kind: Option<String>,
    /// `created`, else the `YYYYMMDD` prefix of the name.
    pub date: Option<Date>,
    /// Days since `date`.
    pub age: Option<i64>,
    /// Files in the package besides its main note, in subfolders too;
    /// hidden ones (a name starting with `.`) are left out.
    pub files: usize,
}

/// The items directly under `inbox` (a vault-relative folder), oldest
/// first, undated last, then by path. The inbox's own folder note and
/// non-note files are left out.
pub fn list(
    inbox: &str,
    entries: &[Entry],
    notes: &BTreeMap<String, String>,
    today: Date,
) -> Vec<Item> {
    let inbox = inbox.trim_matches('/');
    let prefix = format!("{inbox}/");
    let folder_note = format!("{prefix}{}.md", inbox.rsplit('/').next().unwrap_or(inbox));
    let mut out = Vec::new();
    for entry in entries {
        let Some(rest) = entry.path.strip_prefix(&prefix) else {
            continue;
        };
        let rest = rest.trim_end_matches('/');
        if rest.is_empty() || rest.contains('/') || rest.starts_with('.') {
            continue;
        }
        let item = match entry.kind {
            EntryKind::Folder => {
                let folder = format!("{prefix}{rest}");
                let main = format!("{folder}/{rest}.md");
                let inside = format!("{folder}/");
                let files = entries
                    .iter()
                    .filter(|e| e.kind == EntryKind::File && e.path != main)
                    .filter_map(|e| e.path.strip_prefix(&inside))
                    .filter(|r| !r.split('/').any(|part| part.starts_with('.')))
                    .count();
                match notes.get(&main) {
                    Some(text) => item(&main, rest, Some(text), true, files),
                    None => item(&folder, rest, None, true, files),
                }
            }
            EntryKind::File => {
                if !rest.ends_with(".md") || entry.path == folder_note {
                    continue;
                }
                let stem = rest.strip_suffix(".md").unwrap_or(rest);
                item(&entry.path, stem, notes.get(&entry.path), false, 0)
            }
        };
        out.push(item);
    }
    for i in &mut out {
        i.age = i.date.map(|d| d.days_until(today));
    }
    out.sort_by(|a, b| {
        (a.date.is_none(), a.date)
            .cmp(&(b.date.is_none(), b.date))
            .then_with(|| a.path.cmp(&b.path))
    });
    out
}

fn item(path: &str, name: &str, text: Option<&String>, package: bool, files: usize) -> Item {
    let field = |key: &str| text.and_then(|t| frontmatter::get(t, key));
    let created =
        field("created").and_then(|v| v.trim().get(..10).and_then(|d| Date::parse(d).ok()));
    let prefix = name
        .get(..8)
        .filter(|p| p.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|p| Date::parse(&format!("{}-{}-{}", &p[..4], &p[4..6], &p[6..])).ok());
    Item {
        path: path.to_string(),
        package,
        title: match text {
            Some(t) => task::title(path, t),
            None => name.to_string(),
        },
        kind: field("type")
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty()),
        date: created.or(prefix),
        age: None,
        files,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(paths: &[(&str, Option<&str>)]) -> (Vec<Entry>, BTreeMap<String, String>) {
        let mut entries = Vec::new();
        let mut notes = BTreeMap::new();
        for (path, text) in paths {
            let kind = if path.ends_with('/') {
                EntryKind::Folder
            } else {
                EntryKind::File
            };
            entries.push(Entry {
                path: path.trim_end_matches('/').to_string(),
                kind,
            });
            if let Some(t) = text {
                notes.insert(path.to_string(), t.to_string());
            }
        }
        (entries, notes)
    }

    fn day(s: &str) -> Date {
        Date::parse(s).unwrap()
    }

    #[test]
    fn packages_and_loose_notes_oldest_first() {
        let (entries, notes) = tree(&[
            ("inbox/", None),
            ("inbox/inbox.md", Some("# Inbox\n")),
            ("inbox/inbox.base", None),
            ("inbox/20261130-call-plumber/", None),
            (
                "inbox/20261130-call-plumber/20261130-call-plumber.md",
                Some("---\ntype: task\ncreated: 2026-11-28\n---\n\n# Call the plumber\n"),
            ),
            ("inbox/20261130-call-plumber/quote.pdf", None),
            ("inbox/20261130-call-plumber/photo.jpg", None),
            ("inbox/20261130-call-plumber/.DS_Store", None),
            ("inbox/20261130-call-plumber/.cache/x", None),
            ("inbox/20261130-call-plumberx/", None),
            ("inbox/20261130-call-plumberx/y.txt", None),
            ("inbox/20261201-recording/", None),
            ("inbox/20261201-recording/audio.wav", None),
            ("inbox/idea.md", Some("Just a thought\n")),
            (
                "inbox/20261202-note.md",
                Some("---\ntype: note\n---\n\n# Seeds\n"),
            ),
            ("inbox/20261130-call-plumber/notes/", None),
            ("dossiers/garden/garden.md", Some("# Garden\n")),
        ]);
        let items = list("inbox", &entries, &notes, day("2026-12-03"));
        let got: Vec<_> = items
            .iter()
            .map(|i| {
                (
                    i.path.as_str(),
                    i.title.as_str(),
                    i.kind.as_deref(),
                    i.age,
                    i.files,
                    i.package,
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                (
                    "inbox/20261130-call-plumber/20261130-call-plumber.md",
                    "Call the plumber",
                    Some("task"),
                    Some(5),
                    2,
                    true
                ),
                (
                    "inbox/20261130-call-plumberx",
                    "20261130-call-plumberx",
                    None,
                    Some(3),
                    1,
                    true
                ),
                (
                    "inbox/20261201-recording",
                    "20261201-recording",
                    None,
                    Some(2),
                    1,
                    true
                ),
                (
                    "inbox/20261202-note.md",
                    "Seeds",
                    Some("note"),
                    Some(1),
                    0,
                    false
                ),
                ("inbox/idea.md", "idea", None, None, 0, false),
            ]
        );
    }

    #[test]
    fn nested_inbox_and_odd_dates() {
        let (entries, notes) = tree(&[
            ("00/in/", None),
            ("00/in/in.md", Some("# In\n")),
            ("00/in/20261399-bad.md", Some("---\ncreated: soon\n---\n")),
            (
                "00/in/later.md",
                Some("---\ncreated: 2026-12-05T09:00\n---\n"),
            ),
        ]);
        let items = list("/00/in/", &entries, &notes, day("2026-12-03"));
        let got: Vec<_> = items.iter().map(|i| (i.path.as_str(), i.age)).collect();
        assert_eq!(
            got,
            vec![
                ("00/in/later.md", Some(-2)),
                ("00/in/20261399-bad.md", None)
            ]
        );
    }

    #[test]
    fn days_until_crosses_months_and_leap_years() {
        assert_eq!(day("2024-02-28").days_until(day("2024-03-01")), 2);
        assert_eq!(day("2025-12-31").days_until(day("2026-01-01")), 1);
        assert_eq!(day("2026-12-03").days_until(day("2026-11-30")), -3);
        assert_eq!(day("1970-01-01").days_until(day("2000-01-01")), 10_957);
    }
}
