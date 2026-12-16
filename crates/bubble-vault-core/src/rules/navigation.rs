//! Navigation rules: navigation pages list what lies below them. The group
//! is off unless the profile turns a rule on.
//!
//! - `index-missing-child`: a navigation page has no link to a direct
//!   subfolder (with a folder note) or a direct note. The fix adds a tile
//!   row to its `[!navigation]` block.
//! - `index-dead-link`: a navigation page links to a note that does not
//!   exist. The fix removes such rows from the tile block.
//! - `index-orphan`: a wiki or navigation page that no folder note links to.
//!   Only checked when the snapshot holds every note.
//! - `wiki-missing-child`: a wiki has no link to the folder note of a direct,
//!   undated subfolder. Report only.

use std::collections::BTreeSet;

use super::folders::dated;
use super::layout::{NoteKind, note_kind};
use super::{EntryKind, Finding, Snapshot, callout_head, finding, is_skipped, join, split};
use crate::links::{LinkIndex, link_to, wikilinks, without_md};
use crate::profile::Profile;
use crate::writeset::{Change, WriteSet};

pub const MISSING_CHILD: &str = "index-missing-child";
pub const DEAD_LINK: &str = "index-dead-link";
pub const ORPHAN: &str = "index-orphan";
pub const WIKI_MISSING_CHILD: &str = "wiki-missing-child";

pub fn check(profile: &Profile, snapshot: &Snapshot) -> Vec<Finding> {
    let files: Vec<&str> = snapshot
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .map(|e| e.path.as_str())
        .collect();
    let index = LinkIndex::new(files.iter().copied());
    let mut out = Vec::new();
    for (path, text) in &snapshot.notes {
        match note_kind(profile, path) {
            Some(NoteKind::Navigation) => {
                missing_children(profile, snapshot, &files, &index, path, text, &mut out);
                dead_links(profile, &index, path, text, &mut out);
            }
            // Also for a folder note inside an event package: it owns no
            // events (see `layout::is_wiki`), but its children must still be
            // reachable from it, so this rule stays on there on purpose.
            Some(NoteKind::Wiki) => {
                wiki_missing_children(profile, snapshot, &index, path, text, &mut out)
            }
            _ => {}
        }
    }
    orphans(profile, snapshot, &files, &index, &mut out);
    out
}

/// The `[!navigation]` tile block (no metadata): header line and the end
/// of its quote lines, as zero-based `start..end`.
pub(crate) fn tile_block(lines: &[&str]) -> Option<(usize, usize)> {
    let start = lines.iter().position(|l| {
        callout_head(l).is_some_and(|(kind, meta)| kind == "navigation" && meta.is_empty())
    })?;
    let mut end = start + 1;
    while end < lines.len() && lines[end].starts_with('>') && callout_head(lines[end]).is_none() {
        end += 1;
    }
    Some((start, end))
}

/// The title of a note (its first `# ` heading), or its name made readable.
fn label(snapshot: &Snapshot, path: &str) -> String {
    if let Some(title) = snapshot.notes.get(path).and_then(|text| {
        text.lines()
            .find_map(|l| l.strip_prefix("# ").map(|t| t.trim().to_string()))
    }) {
        return title;
    }
    let name = split(without_md(path)).1.replace(['-', '_'], " ");
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => name,
    }
}

/// A dated name: an event package (`20261202-x`) or a day (`2026-12-02`).
fn is_dated(name: &str) -> bool {
    dated(name).is_some() || crate::date::Date::parse(name).is_ok()
}

/// The notes a navigation page in `folder` should link to: the folder
/// notes of direct subfolders and the other notes directly in the folder.
/// Event packages and days (dated names) are listed by their own views, not here.
fn children(profile: &Profile, snapshot: &Snapshot, folder: &str, own: &str) -> Vec<String> {
    let files: BTreeSet<&str> = snapshot
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .map(|e| e.path.as_str())
        .collect();
    let mut out = Vec::new();
    for entry in &snapshot.entries {
        let (parent, name) = split(&entry.path);
        if parent != folder || is_skipped(&entry.path, &profile.folders.ignore) {
            continue;
        }
        match entry.kind {
            EntryKind::Folder => {
                let note = format!("{}.md", join(&entry.path, name));
                if !is_dated(name) && files.contains(note.as_str()) {
                    out.push(note);
                }
            }
            EntryKind::File => {
                let stem = name.strip_suffix(".md");
                if stem.is_some_and(|s| !is_dated(s)) && entry.path != own {
                    out.push(entry.path.clone());
                }
            }
        }
    }
    out
}

fn missing_children(
    profile: &Profile,
    snapshot: &Snapshot,
    files: &[&str],
    index: &LinkIndex<'_>,
    path: &str,
    text: &str,
    out: &mut Vec<Finding>,
) {
    let folder = split(path).0;
    let linked: BTreeSet<&str> = wikilinks(text)
        .iter()
        .filter_map(|l| index.resolve(l.target))
        .collect();
    let missing: Vec<String> = children(profile, snapshot, folder, path)
        .into_iter()
        .filter(|c| !linked.contains(c.as_str()))
        .collect();
    if missing.is_empty() {
        return;
    }
    let rows: Vec<String> = missing
        .iter()
        .map(|c| format!("> - [[{}|{}]]", link_to(files, c), label(snapshot, c)))
        .collect();
    let (after, line) = with_rows(text, &rows);
    let count = missing.len();
    let names: Vec<&str> = missing.iter().map(|m| without_md(m)).collect();
    out.extend(finding(
        profile,
        MISSING_CHILD,
        path,
        line,
        format!(
            "{count} {} not listed: {}.",
            if count == 1 {
                "child is"
            } else {
                "children are"
            },
            names.join(", ")
        ),
        Some(WriteSet::single(Change::Replace {
            path: path.to_string(),
            before: text.to_string(),
            after,
        })),
    ));
}

/// A wiki should link to the folder note of each direct, undated subfolder,
/// so no sub-collection is out of reach. Event packages and other notes are
/// left to the wiki's Bases. Report only: where the link belongs is the
/// writer's choice.
fn wiki_missing_children(
    profile: &Profile,
    snapshot: &Snapshot,
    index: &LinkIndex<'_>,
    path: &str,
    text: &str,
    out: &mut Vec<Finding>,
) {
    if profile.rule_mode(WIKI_MISSING_CHILD) == crate::profile::RuleMode::Off {
        return;
    }
    let folder = split(path).0;
    let linked: BTreeSet<&str> = wikilinks(text)
        .iter()
        .filter_map(|l| index.resolve(l.target))
        .collect();
    let missing: Vec<String> = children(profile, snapshot, folder, path)
        .into_iter()
        .filter(|c| split(c).0 != folder && !linked.contains(c.as_str()))
        .collect();
    if missing.is_empty() {
        return;
    }
    let count = missing.len();
    let names: Vec<&str> = missing.iter().map(|m| split(without_md(m)).1).collect();
    out.extend(finding(
        profile,
        WIKI_MISSING_CHILD,
        path,
        None,
        format!(
            "{count} {} not linked: {}.",
            if count == 1 {
                "subfolder is"
            } else {
                "subfolders are"
            },
            names.join(", ")
        ),
        None,
    ));
}

/// The navigation page `page` (with `text`) with a tile for the new note
/// `note` titled `title`, or None when the page already links to it. The
/// tile goes at the end of the `[!navigation]` tile block, which is made
/// under the buttons when there is none; the shortcuts stay as they are.
pub fn add_tile(page: &str, text: &str, note: &str, title: &str) -> Option<Change> {
    let index = LinkIndex::new([note]);
    if wikilinks(text)
        .iter()
        .any(|l| index.resolve(l.target) == Some(note))
    {
        return None;
    }
    let row = format!("> - [[{}|{}]]", without_md(note), title.replace('|', "-"));
    Some(Change::Replace {
        path: page.to_string(),
        before: text.to_string(),
        after: with_rows(text, &[row]).0,
    })
}

/// `text` with `rows` added to the end of its tile block, or in a new tile
/// block under the buttons; also the 1-based line of the block's first row
/// when the block already existed.
fn with_rows(text: &str, rows: &[String]) -> (String, Option<usize>) {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut new: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    let line = match tile_block(&lines) {
        Some((start, end)) => {
            // Before a trailing `\r` the block may carry, keep the style.
            let cr = if lines[start].ends_with('\r') {
                "\r"
            } else {
                ""
            };
            let rows = rows.iter().map(|r| format!("{r}{cr}"));
            new.splice(end..end, rows);
            Some(start + 1)
        }
        None => {
            let after = super::layout::after_buttons(&lines);
            let mut block = Vec::new();
            if after > 0 && !lines[after - 1].trim().is_empty() {
                block.push(String::new());
            }
            block.push("> [!navigation]".to_string());
            block.extend(rows.iter().cloned());
            if after < lines.len() && !lines[after].trim().is_empty() {
                block.push(String::new());
            }
            new.splice(after..after, block);
            None
        }
    };
    (new.join("\n"), line)
}

/// A row that holds one link and nothing else but quote and list markers.
fn only_link(line: &str) -> bool {
    let links = wikilinks(line);
    let [link] = links.as_slice() else {
        return false;
    };
    let rest = format!("{}{}", &line[..link.start], &line[link.end..]);
    rest.chars()
        .all(|c| c.is_whitespace() || matches!(c, '>' | '-' | '*' | '+'))
}

fn dead_links(
    profile: &Profile,
    index: &LinkIndex<'_>,
    path: &str,
    text: &str,
    out: &mut Vec<Finding>,
) {
    let dead: Vec<_> = wikilinks(text)
        .into_iter()
        .filter(|l| !l.target.is_empty() && index.resolve(l.target).is_none())
        .collect();
    let Some(first) = dead.first() else {
        return;
    };
    let lines: Vec<&str> = text.split('\n').collect();
    // Rows of the tile block that hold nothing but a dead link go.
    let drop: BTreeSet<usize> = match tile_block(&lines) {
        Some((start, end)) => dead
            .iter()
            .map(|l| l.line - 1)
            .filter(|&n| n > start && n < end)
            .filter(|&n| only_link(lines[n]))
            .collect(),
        None => BTreeSet::new(),
    };
    let fix = (!drop.is_empty()).then(|| {
        let after: Vec<&str> = lines
            .iter()
            .enumerate()
            .filter(|(n, _)| !drop.contains(n))
            .map(|(_, l)| *l)
            .collect();
        WriteSet::single(Change::Replace {
            path: path.to_string(),
            before: text.to_string(),
            after: after.join("\n"),
        })
    });
    let targets: Vec<&str> = dead.iter().map(|l| l.target).collect();
    out.extend(finding(
        profile,
        DEAD_LINK,
        path,
        Some(first.line),
        format!("Links to notes that do not exist: {}.", targets.join(", ")),
        fix,
    ));
}

fn orphans(
    profile: &Profile,
    snapshot: &Snapshot,
    files: &[&str],
    index: &LinkIndex<'_>,
    out: &mut Vec<Finding>,
) {
    if profile.rule_mode(ORPHAN) == crate::profile::RuleMode::Off {
        return;
    }
    let system = profile.folders.system.trim_matches('/');
    // Every note must be in the snapshot, or "no link" proves nothing.
    let complete = files.iter().all(|f| {
        !f.ends_with(".md")
            || is_skipped(f, &profile.folders.ignore)
            || f.starts_with(&format!("{system}/"))
            || snapshot.notes.contains_key(*f)
    });
    if !complete {
        return;
    }
    let mut reached: BTreeSet<&str> = BTreeSet::new();
    for (path, text) in &snapshot.notes {
        // A daily mentions notes; it does not file them.
        if matches!(note_kind(profile, path), None | Some(NoteKind::Daily)) {
            continue;
        }
        for link in wikilinks(text) {
            if let Some(file) = index.resolve(link.target)
                && file != path
            {
                reached.insert(file);
            }
        }
    }
    for path in snapshot.notes.keys() {
        let kind = note_kind(profile, path);
        let top = !split(path).0.contains('/');
        let wanted = match kind {
            Some(NoteKind::Wiki) => true,
            Some(NoteKind::Navigation) => !top,
            _ => false,
        };
        if wanted && !reached.contains(path.as_str()) {
            out.extend(finding(
                profile,
                ORPHAN,
                path,
                None,
                "No folder note links here; add it to the navigation page above.".to_string(),
                None,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::RuleMode;
    use crate::rules::Entry;
    use crate::rules::folders::test_day;

    fn on() -> Profile {
        let mut p = Profile::default();
        for rule in [MISSING_CHILD, DEAD_LINK, ORPHAN] {
            p.rules.insert(rule.into(), RuleMode::Report);
        }
        p
    }

    fn snap(notes: &[(&str, &str)], folders: &[&str]) -> Snapshot {
        Snapshot {
            entries: folders
                .iter()
                .map(|f| Entry {
                    path: f.to_string(),
                    kind: EntryKind::Folder,
                })
                .chain(notes.iter().map(|(p, _)| Entry {
                    path: p.to_string(),
                    kind: EntryKind::File,
                }))
                .collect(),
            notes: notes
                .iter()
                .map(|(p, t)| (p.to_string(), t.to_string()))
                .collect(),
            today: test_day(),
            time: None,
            snippets: Default::default(),
            bases: Default::default(),
            peers: Default::default(),
            base: None,
        }
    }

    fn after(f: &Finding) -> String {
        match &f.fix.as_ref().unwrap().changes[0] {
            Change::Replace { after, .. } => after.clone(),
            other => panic!("{other:?}"),
        }
    }

    const FOLDERS: &[&str] = &["dossiers", "dossiers/garden", "dossiers/house"];

    #[test]
    fn off_by_default() {
        let s = snap(
            &[
                ("dossiers/dossiers.md", "# Dossiers\n\n[[gone]]\n"),
                ("dossiers/garden/garden.md", "# Garden\n"),
            ],
            FOLDERS,
        );
        assert!(check(&Profile::default(), &s).is_empty());
    }

    #[test]
    fn missing_child_gets_a_tile_row() {
        let index = "# Dossiers\n\n> [!navigation|shortcuts]\n> - [[HOME|Back]]\n\n> [!navigation]\n> - [[garden|Garden]]\n\nText.\n";
        let s = snap(
            &[
                ("dossiers/dossiers.md", index),
                ("dossiers/garden/garden.md", "# Garden\n"),
                ("dossiers/house/house.md", "# The house\n"),
            ],
            FOLDERS,
        );
        let f: Vec<_> = check(&on(), &s)
            .into_iter()
            .filter(|f| f.rule == MISSING_CHILD)
            .collect();
        assert_eq!(f.len(), 1, "{f:?}");
        assert_eq!(f[0].line, Some(6));
        assert_eq!(
            after(&f[0]),
            "# Dossiers\n\n> [!navigation|shortcuts]\n> - [[HOME|Back]]\n\n> [!navigation]\n> - [[garden|Garden]]\n> - [[house|The house]]\n\nText.\n"
        );
    }

    #[test]
    fn missing_tile_block_is_created_after_the_buttons() {
        let index = "# Dossiers\n\n> [!navigation|shortcuts]\n> - [[HOME|Back]]\n\nText.\n";
        let s = snap(
            &[
                ("dossiers/dossiers.md", index),
                ("dossiers/garden/garden.md", "# Garden\n"),
            ],
            &["dossiers", "dossiers/garden"],
        );
        let f: Vec<_> = check(&on(), &s)
            .into_iter()
            .filter(|f| f.rule == MISSING_CHILD)
            .collect();
        assert_eq!(
            after(&f[0]),
            "# Dossiers\n\n> [!navigation|shortcuts]\n> - [[HOME|Back]]\n\n> [!navigation]\n> - [[garden|Garden]]\n\nText.\n"
        );
    }

    #[test]
    fn wiki_lists_its_undated_subfolders() {
        let wiki = "# Garden\n\nSee [[beds]] and [[garden/plan]].\n";
        let notes = [
            ("dossiers/garden/garden.md", wiki),
            ("dossiers/garden/beds/beds.md", "# Beds\n"),
            ("dossiers/garden/tools/tools.md", "# Tools\n"),
            ("dossiers/garden/plan.md", "# Plan\n"),
            ("dossiers/garden/notes.md", "# Notes\n"),
            ("dossiers/garden/20261202-call/20261202-call.md", "# Call\n"),
            ("dossiers/garden/2026-12-02/2026-12-02.md", "# Day\n"),
            ("dossiers/garden/empty/x.png", ""),
        ];
        let folders = [
            "dossiers",
            "dossiers/garden",
            "dossiers/garden/beds",
            "dossiers/garden/tools",
            "dossiers/garden/20261202-call",
            "dossiers/garden/2026-12-02",
            "dossiers/garden/empty",
        ];
        let s = snap(&notes, &folders);
        assert!(check(&Profile::default(), &s).is_empty());
        let mut p = Profile::default();
        p.rules
            .insert(WIKI_MISSING_CHILD.into(), crate::profile::RuleMode::Fix);
        let f = check(&p, &s);
        assert_eq!(f.len(), 1, "{f:?}");
        assert_eq!(
            (f[0].rule, f[0].path.as_str(), f[0].line),
            (WIKI_MISSING_CHILD, "dossiers/garden/garden.md", None)
        );
        assert_eq!(f[0].message, "1 subfolder is not linked: tools.");
        assert!(f[0].fix.is_none() && !f[0].auto);
    }

    #[test]
    fn event_packages_are_not_children() {
        let s = snap(
            &[
                ("inbox/inbox.md", "# Inbox\n"),
                ("inbox/20261202-call/20261202-call.md", "# Call\n"),
            ],
            &["inbox", "inbox/20261202-call"],
        );
        assert!(check(&on(), &s).iter().all(|f| f.rule != MISSING_CHILD));
    }

    #[test]
    fn dead_tile_rows_are_removed() {
        let index = "# Dossiers\n\n> [!navigation]\n> - [[garden|Garden]]\n> - [[gone|Gone]]\n\nSee [[missing]].\n";
        let s = snap(
            &[
                ("dossiers/dossiers.md", index),
                ("dossiers/garden/garden.md", "# Garden\n"),
            ],
            &["dossiers", "dossiers/garden"],
        );
        let f: Vec<_> = check(&on(), &s)
            .into_iter()
            .filter(|f| f.rule == DEAD_LINK)
            .collect();
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].line, Some(5));
        assert!(f[0].message.contains("gone, missing"));
        assert_eq!(
            after(&f[0]),
            "# Dossiers\n\n> [!navigation]\n> - [[garden|Garden]]\n\nSee [[missing]].\n"
        );
    }

    #[test]
    fn orphans_need_every_note() {
        let notes = [
            (
                "dossiers/dossiers.md",
                "# Dossiers\n\n> [!navigation]\n> - [[garden]]\n",
            ),
            ("dossiers/garden/garden.md", "# Garden\n"),
            ("dossiers/house/house.md", "# House\n"),
        ];
        let s = snap(&notes, FOLDERS);
        let f: Vec<_> = check(&on(), &s)
            .into_iter()
            .filter(|f| f.rule == ORPHAN)
            .collect();
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].path, "dossiers/house/house.md");

        let mut partial = snap(&notes, FOLDERS);
        partial.notes.remove("dossiers/garden/garden.md");
        assert!(check(&on(), &partial).iter().all(|f| f.rule != ORPHAN));
    }

    #[test]
    fn dead_rows_with_more_text_are_only_reported() {
        let index = "# Dossiers\n\n> [!navigation]\n> - [[gone|Gone]] (see the archive)\n";
        let s = snap(&[("dossiers/dossiers.md", index)], &["dossiers"]);
        let f: Vec<_> = check(&on(), &s)
            .into_iter()
            .filter(|f| f.rule == DEAD_LINK)
            .collect();
        assert_eq!(f.len(), 1);
        assert!(f[0].fix.is_none());
    }

    #[test]
    fn a_folder_note_inside_an_event_package_still_links_its_children() {
        // Deliberate: such a note owns no events, but its subfolders must
        // stay reachable from it.
        let sub = "dossiers/house/20261129-interior/kitchen/kitchen.md";
        let s = snap(
            &[
                (
                    "dossiers/house/20261129-interior/20261129-interior.md",
                    "# Interior\n",
                ),
                (sub, "# Kitchen\n"),
                (
                    "dossiers/house/20261129-interior/kitchen/tiles/tiles.md",
                    "# Tiles\n",
                ),
            ],
            &[
                "dossiers/house/20261129-interior",
                "dossiers/house/20261129-interior/kitchen",
                "dossiers/house/20261129-interior/kitchen/tiles",
            ],
        );
        let mut p = Profile::default();
        p.rules
            .insert(WIKI_MISSING_CHILD.into(), crate::profile::RuleMode::Report);
        assert!(
            check(&p, &s)
                .iter()
                .any(|f| f.rule == WIKI_MISSING_CHILD && f.path == sub)
        );
    }
}
