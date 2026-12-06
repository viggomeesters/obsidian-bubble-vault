//! Tree rules: folder notes, event packages, name case and stray files.
//!
//! - `readme-instead-of-folder-note`: a folder holds `README.md` or
//!   `index.md` but no `<folder>.md`.
//! - `event-package-mismatch`: a dated folder (`YYYYMMDD-…`) whose note is
//!   not named after the folder.
//! - `folder-note-missing`: a dossier or an event package without any note.
//! - `name-case`: a note or folder name that is not kebab-case. Names that
//!   tools read as they are (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`,
//!   `__pycache__`, `node_modules`) and paths under a `naming.keep` glob
//!   are left alone.
//! - `stray-file-in-area-root`: a file directly in the inbox, dossiers or
//!   contacts folder instead of in a package or subfolder.
//! - `folder-out-of-place`: a folder directly in the contacts folder that is
//!   not one of its groups (`people`, `companies`), such as a dossier.

use std::collections::{BTreeMap, BTreeSet};

use super::empty_folder::SYSTEM_FILES;
use super::layout::{NoteKind, note_kind};
use super::{EntryKind, Finding, Snapshot, finding, is_skipped, join, split};
use crate::date::{Date, DateTime, Time};
use crate::frontmatter;
use crate::profile::{NameCase, Profile};
use crate::slug::slugify;
use crate::template;
use crate::writeset::{Change, WriteSet};

pub const README: &str = "readme-instead-of-folder-note";
pub const EVENT: &str = "event-package-mismatch";
pub const MISSING: &str = "folder-note-missing";
pub const NAME_CASE: &str = "name-case";
pub const STRAY: &str = "stray-file-in-area-root";
pub const PLACE: &str = "folder-out-of-place";

/// The groups directly under the contacts folder.
const CONTACT_GROUPS: [&str; 2] = ["people", "companies"];

/// The tree as folders with their direct files and subfolders.
struct Tree<'a> {
    /// Every path in the snapshot, lowercased, to test for collisions on
    /// case-insensitive file systems.
    taken: BTreeSet<String>,
    exact: BTreeSet<&'a str>,
    files: BTreeMap<&'a str, Vec<&'a str>>,
    folders: Vec<&'a str>,
    /// Folders that hold at least one real file somewhere below them.
    used: BTreeSet<&'a str>,
}

impl<'a> Tree<'a> {
    fn new(snapshot: &'a Snapshot) -> Self {
        let mut tree = Tree {
            taken: BTreeSet::new(),
            exact: BTreeSet::new(),
            files: BTreeMap::new(),
            folders: Vec::new(),
            used: BTreeSet::new(),
        };
        for entry in &snapshot.entries {
            tree.taken.insert(entry.path.to_lowercase());
            tree.exact.insert(&entry.path);
            let (parent, name) = split(&entry.path);
            match entry.kind {
                EntryKind::Folder => tree.folders.push(&entry.path),
                EntryKind::File => {
                    tree.files.entry(parent).or_default().push(name);
                    if !SYSTEM_FILES.contains(&name) {
                        let mut path = entry.path.as_str();
                        while let Some((up, _)) = path.rsplit_once('/') {
                            tree.used.insert(up);
                            path = up;
                        }
                    }
                }
            }
        }
        tree
    }

    fn files(&self, folder: &str) -> &[&'a str] {
        self.files.get(folder).map_or(&[], Vec::as_slice)
    }

    fn notes(&self, folder: &str) -> Vec<&'a str> {
        self.files(folder)
            .iter()
            .copied()
            .filter(|n| n.ends_with(".md"))
            .collect()
    }

    fn has(&self, path: &str) -> bool {
        self.taken.contains(&path.to_lowercase())
    }
}

/// `YYYYMMDD-rest`: the date part and the rest.
pub(crate) fn dated(name: &str) -> Option<(&str, &str)> {
    let bytes = name.as_bytes();
    (bytes.len() > 9 && bytes[..8].iter().all(u8::is_ascii_digit) && bytes[8] == b'-')
        .then(|| (&name[..8], &name[9..]))
}

/// "my-project" → "My project".
fn title_from_slug(slug: &str) -> String {
    let words = slug.replace('-', " ");
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The folder note `folder-note-missing` creates for `folder`, shaped like
/// a note Bubble Vault makes there, so it passes the same rules: an event
/// package gets the event template (dates from its name, the package as its
/// `source`), a wiki the wiki template with its Bases. Anything else (or an
/// event whose name holds no valid date) gets only a title.
fn stub(
    profile: &Profile,
    snapshot: &Snapshot,
    tree: &Tree<'_>,
    folder: &str,
    name: &str,
    target: String,
) -> WriteSet {
    let slug = dated(name).map_or(name, |(_, rest)| rest);
    let title = title_from_slug(slug);
    let base = snapshot.base.as_deref();
    let content = match note_kind(profile, &target) {
        Some(NoteKind::Event) => dated(name)
            .and_then(|(d, _)| Date::parse(&format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..])).ok())
            .map(|date| {
                let status = template::event_status(
                    profile,
                    template::has_status_base(snapshot.entries.iter().map(|e| e.path.as_str())),
                );
                template::event_stub(profile, folder, &title, date, base, status.as_deref())
            }),
        Some(NoteKind::Wiki) => {
            let at = DateTime {
                date: snapshot.today,
                time: snapshot.time.unwrap_or(Time { hour: 0, minute: 0 }),
            };
            let note = template::wiki(
                profile,
                &template::Wiki {
                    title: &title,
                    folder,
                    at,
                    id: "",
                    base,
                },
            );
            let parent = split(folder).0;
            let t = template::wiki_template(profile, parent, None, None);
            let reference = t
                .and_then(crate::bases::reference_note)
                .and_then(|n| snapshot.notes.get(&n));
            let (note, bases) = crate::bases::new_wiki(
                profile,
                t,
                folder,
                note,
                &snapshot.bases,
                reference.map(String::as_str),
            );
            let mut changes = vec![Change::Create {
                path: target.clone(),
                content: note,
            }];
            // An existing Base is never replaced.
            changes.extend(
                bases
                    .into_iter()
                    .map(|(file, content)| (join(folder, &file), content))
                    .filter(|(path, _)| !tree.has(path))
                    .map(|(path, content)| Change::Create { path, content }),
            );
            return WriteSet { changes };
        }
        _ => None,
    };
    WriteSet::single(Change::Create {
        path: target,
        content: content.unwrap_or_else(|| format!("# {title}\n")),
    })
}

fn rename(from: String, to: String) -> Option<WriteSet> {
    Some(WriteSet::single(Change::Rename { from, to }))
}

pub fn check(profile: &Profile, snapshot: &Snapshot) -> Vec<Finding> {
    let tree = Tree::new(snapshot);
    let ignore = &profile.folders.ignore;
    let mut out = Vec::new();

    for &folder in &tree.folders {
        if is_skipped(folder, ignore) {
            continue;
        }
        let (parent, name) = split(folder);
        let own_note = format!("{name}.md");
        let notes = tree.notes(folder);
        if notes.contains(&own_note.as_str()) {
            continue;
        }
        let readme = notes
            .iter()
            .find(|n| n.eq_ignore_ascii_case("README.md"))
            .or_else(|| notes.iter().find(|n| n.eq_ignore_ascii_case("index.md")));
        let event = profile.naming.event_package && dated(name).is_some();
        let dossier = parent == profile.folders.dossiers.trim_matches('/');

        if let (true, Some(readme)) = (profile.naming.folder_notes, readme) {
            let target = join(folder, &own_note);
            let fix = (!tree.has(&target)).then(|| rename(join(folder, readme), target));
            out.extend(finding(
                profile,
                README,
                folder,
                None,
                format!("Folder note is {readme}; Obsidian folder notes use {own_note}."),
                fix.flatten(),
            ));
            continue;
        }
        if event && !notes.is_empty() {
            let fix = match notes.as_slice() {
                [only] => rename(join(folder, only), join(folder, &own_note)),
                _ => None,
            };
            out.extend(finding(
                profile,
                EVENT,
                folder,
                None,
                if fix.is_some() {
                    format!("Event package note should be named {own_note}.")
                } else {
                    format!("Event package holds several notes but none is {own_note}.")
                },
                fix,
            ));
            continue;
        }
        if (event || (dossier && profile.naming.folder_notes)) && tree.used.contains(folder) {
            let target = join(folder, &own_note);
            // On a case-insensitive disk `Plan.md` is the folder note under
            // another case: rename it instead of creating a second one.
            let (message, fix) = match notes.iter().find(|n| n.eq_ignore_ascii_case(&own_note)) {
                Some(other) => (
                    format!("Folder note is {other}; expected {own_note}."),
                    rename(join(folder, other), target),
                ),
                None if tree.has(&target) => (
                    format!("Folder has no note; {own_note} is taken by another entry."),
                    None,
                ),
                None => (
                    format!("Folder has no note; expected {own_note}."),
                    Some(stub(profile, snapshot, &tree, folder, name, target)),
                ),
            };
            out.extend(finding(profile, MISSING, folder, None, message, fix));
        }
    }

    if profile.naming.case == NameCase::Kebab {
        name_case(profile, snapshot, &tree, &mut out);
    }
    stray(profile, snapshot, &tree, &mut out);
    out_of_place(profile, snapshot, &tree, &mut out);
    out
}

/// A folder in the contacts root that is not a contact group moves to where
/// its folder note says it belongs: a person or an organization to its group,
/// anything else to the dossiers.
fn out_of_place(profile: &Profile, snapshot: &Snapshot, tree: &Tree<'_>, out: &mut Vec<Finding>) {
    let contacts = profile.folders.contacts.trim_matches('/');
    let dossiers = profile.folders.dossiers.trim_matches('/');
    let inbox = profile.folders.inbox.trim_matches('/');
    if contacts.is_empty() || is_skipped(contacts, &profile.folders.ignore) {
        return;
    }
    for &folder in &tree.folders {
        let (parent, name) = split(folder);
        if parent != contacts
            || name.starts_with('.')
            // `contacts/People` is a group in the wrong case: `name-case`.
            || CONTACT_GROUPS.iter().any(|g| g.eq_ignore_ascii_case(name))
            || is_skipped(folder, &profile.folders.ignore)
        {
            continue;
        }
        let kind = [format!("{name}.md"), "README.md".into(), "index.md".into()]
            .iter()
            .filter_map(|n| snapshot.notes.get(&join(folder, n)))
            .find_map(|n| frontmatter::get(n, "contact_kind"));
        let (target_parent, what) = match kind.as_deref() {
            Some("person") => (join(contacts, "people"), "a person"),
            Some("organization") => (join(contacts, "companies"), "an organization"),
            _ if profile.naming.event_package && dated(name).is_some() => {
                (inbox.to_string(), "an event package")
            }
            _ => (dossiers.to_string(), "a dossier"),
        };
        let target = join(&target_parent, name);
        // Never move a folder into itself, e.g. when the dossiers folder
        // is configured inside the contacts folder.
        let inside = |p: &str| p == folder || p.starts_with(&format!("{folder}/"));
        if inside(dossiers) || inside(inbox) {
            continue;
        }
        let fix = (!target_parent.is_empty() && !tree.has(&target))
            .then(|| rename(folder.to_string(), target.clone()))
            .flatten();
        out.extend(finding(
            profile,
            PLACE,
            folder,
            None,
            format!(
                "{contacts}/ holds only {}; this looks like {what} and belongs in {target_parent}/.",
                CONTACT_GROUPS.map(|g| format!("{g}/")).join(" and ")
            ),
            fix,
        ));
    }
}

/// Files that agents and tools look up by this exact name.
const TOOL_FILES: [&str; 3] = ["AGENTS.md", "CLAUDE.md", "GEMINI.md"];
/// Folders that tools create and look up by this exact name.
const TOOL_FOLDERS: [&str; 2] = ["__pycache__", "node_modules"];

/// True when `path` or a folder above it is a tool folder or matches a
/// `naming.keep` glob.
fn kept_name(profile: &Profile, path: &str) -> bool {
    let mut prefix = String::new();
    path.split('/').any(|part| {
        if !prefix.is_empty() {
            prefix.push('/');
        }
        prefix.push_str(part);
        TOOL_FOLDERS.contains(&part)
            || profile
                .naming
                .keep
                .iter()
                .any(|pattern| super::schema::glob(pattern.trim_matches('/'), &prefix))
    })
}

fn name_case(profile: &Profile, snapshot: &Snapshot, tree: &Tree<'_>, out: &mut Vec<Finding>) {
    let system = profile.folders.system.trim_matches('/');
    for entry in &snapshot.entries {
        let path = entry.path.as_str();
        if is_skipped(path, &profile.folders.ignore)
            || path == system
            || path.starts_with(&format!("{system}/"))
            || kept_name(profile, path)
            || (entry.kind == EntryKind::File && TOOL_FILES.contains(&split(path).1))
        {
            continue;
        }
        let (parent, name) = split(path);
        let (stem, ext) = match entry.kind {
            EntryKind::Folder => (name, ""),
            EntryKind::File => match name.strip_suffix(".md") {
                // A folder note is renamed together with its folder; README
                // and index notes belong to `readme-instead-of-folder-note`.
                Some(stem)
                    if (stem != split(parent).1 || parent.is_empty())
                        && !stem.eq_ignore_ascii_case("readme")
                        && !stem.eq_ignore_ascii_case("index") =>
                {
                    (stem, ".md")
                }
                _ => continue,
            },
        };
        let slug = slugify(stem);
        if slug.as_deref() == Some(stem) {
            continue;
        }
        let fix = slug.and_then(|slug| {
            let to = join(parent, &format!("{slug}{ext}"));
            // A case-only rename is the same path to a case-insensitive disk.
            if tree.has(&to)
                && (to.to_lowercase() != path.to_lowercase() || tree.exact.contains(to.as_str()))
            {
                return None;
            }
            let mut changes = Vec::new();
            if entry.kind == EntryKind::Folder {
                let note = format!("{name}.md");
                if tree.files(path).contains(&note.as_str()) {
                    changes.push(Change::Rename {
                        from: join(path, &note),
                        to: join(path, &format!("{slug}.md")),
                    });
                }
            }
            changes.push(Change::Rename {
                from: path.to_string(),
                to,
            });
            Some(WriteSet { changes })
        });
        let what = if entry.kind == EntryKind::Folder {
            "Folder"
        } else {
            "Note"
        };
        out.extend(finding(
            profile,
            NAME_CASE,
            path,
            None,
            format!("{what} name is not kebab-case."),
            fix,
        ));
    }
}

fn stray(profile: &Profile, snapshot: &Snapshot, tree: &Tree<'_>, out: &mut Vec<Finding>) {
    let inbox = profile.folders.inbox.trim_matches('/');
    for area in [
        &profile.folders.inbox,
        &profile.folders.dossiers,
        &profile.folders.contacts,
    ] {
        let area = area.trim_matches('/');
        if area.is_empty() || is_skipped(area, &profile.folders.ignore) {
            continue;
        }
        let area_note = format!("{}.md", split(area).1);
        for &name in tree.files(area) {
            if name == area_note || name.starts_with('.') || SYSTEM_FILES.contains(&name) {
                continue;
            }
            let path = join(area, name);
            let fix = name
                .strip_suffix(".md")
                .filter(|_| profile.naming.event_package)
                .and_then(|stem| {
                    let (date, rest) = match dated(stem) {
                        Some((compact, rest)) => (compact.to_string(), rest),
                        None => (snapshot.today.compact(), stem),
                    };
                    let package = format!("{date}-{}", slugify(rest)?);
                    let to = format!("{inbox}/{package}/{package}.md");
                    (!tree.has(&join(inbox, &package))).then(|| rename(path.clone(), to))?
                });
            out.extend(finding(
                profile,
                STRAY,
                &path,
                None,
                format!("File sits directly in {area}/; give it its own package or folder."),
                fix,
            ));
        }
    }
}

/// Today's date as used in tests.
#[cfg(test)]
pub(crate) fn test_day() -> crate::date::Date {
    crate::date::Date::new(2026, 12, 2).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::RuleMode;
    use crate::rules::Entry;

    fn snap(paths: &[&str]) -> Snapshot {
        Snapshot {
            entries: paths
                .iter()
                .map(|p| match p.strip_suffix('/') {
                    Some(folder) => Entry {
                        path: folder.into(),
                        kind: EntryKind::Folder,
                    },
                    None => Entry {
                        path: (*p).into(),
                        kind: EntryKind::File,
                    },
                })
                .collect(),
            notes: BTreeMap::new(),
            today: test_day(),
            time: None,
            snippets: BTreeMap::new(),
            bases: Default::default(),
            peers: Default::default(),
            base: None,
        }
    }

    fn run(paths: &[&str]) -> Vec<Finding> {
        check(&Profile::default(), &snap(paths))
    }

    fn renames(f: &Finding) -> Vec<(String, String)> {
        f.fix
            .iter()
            .flat_map(|w| &w.changes)
            .filter_map(|c| match c {
                Change::Rename { from, to } => Some((from.clone(), to.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn readme_becomes_the_folder_note() {
        let found = run(&["dossiers/", "dossiers/garden/", "dossiers/garden/README.md"]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].rule, README);
        assert!(found[0].auto);
        assert_eq!(
            renames(&found[0]),
            [(
                "dossiers/garden/README.md".into(),
                "dossiers/garden/garden.md".into()
            )]
        );
    }

    #[test]
    fn event_package_note_is_renamed_when_alone() {
        let found = run(&[
            "inbox/",
            "inbox/20261201-call/",
            "inbox/20261201-call/notes.md",
            "inbox/20261201-call/photo.jpg",
            "inbox/20261202-two/",
            "inbox/20261202-two/a.md",
            "inbox/20261202-two/b.md",
        ]);
        let event: Vec<_> = found.iter().filter(|f| f.rule == EVENT).collect();
        assert_eq!(event.len(), 2);
        assert_eq!(
            renames(event[0]),
            [(
                "inbox/20261201-call/notes.md".into(),
                "inbox/20261201-call/20261201-call.md".into()
            )]
        );
        assert!(event[1].fix.is_none());
    }

    #[test]
    fn missing_note_is_created_for_used_dossiers_and_packages() {
        let found = run(&[
            "dossiers/",
            "dossiers/old-house/",
            "dossiers/old-house/plan.pdf",
            "dossiers/empty/",
            "inbox/",
            "inbox/20261201-trip-north/",
            "inbox/20261201-trip-north/map.png",
        ]);
        let missing: Vec<_> = found.iter().filter(|f| f.rule == MISSING).collect();
        assert_eq!(missing.len(), 2);
        let created = |f: &Finding| -> Vec<(String, String)> {
            f.fix
                .iter()
                .flat_map(|w| &w.changes)
                .filter_map(|c| match c {
                    Change::Create { path, content } => Some((path.clone(), content.clone())),
                    _ => None,
                })
                .collect()
        };
        let wiki = created(missing[0]);
        assert_eq!(wiki[0].0, "dossiers/old-house/old-house.md");
        assert!(wiki[0].1.contains("# Old house\n"), "{}", wiki[0].1);
        assert!(wiki[0].1.starts_with("---\n"), "{}", wiki[0].1);
        let event = created(missing[1]);
        assert_eq!(event.len(), 1);
        assert_eq!(
            event[0].0,
            "inbox/20261201-trip-north/20261201-trip-north.md"
        );
        let text = &event[0].1;
        assert!(text.contains("# Trip north\n"), "{text}");
        assert_eq!(
            frontmatter::get(text, "event_date").as_deref(),
            Some("2026-12-01")
        );
        assert_eq!(
            frontmatter::get(text, "source").as_deref(),
            Some("inbox/20261201-trip-north")
        );
    }

    /// A stub the fix writes passes every rule: nothing is left to repair.
    #[test]
    fn created_notes_pass_every_rule() {
        let mut profile = Profile::default();
        for rule in crate::settings::RULE_IDS {
            profile.rules.insert(rule.into(), RuleMode::Report);
        }
        let paths = [
            "dossiers/",
            "dossiers/dossiers.md",
            "dossiers/old-house/",
            "dossiers/old-house/plan.pdf",
            "inbox/",
            "inbox/inbox.md",
            "inbox/20261201-trip-north/",
            "inbox/20261201-trip-north/map.png",
            "dossiers/old-house/20261130-visit/",
            "dossiers/old-house/20261130-visit/photo.jpg",
        ];
        let mut snapshot = snap(&paths);
        snapshot.base = Some("/vault".into());
        for index in ["dossiers/dossiers.md", "inbox/inbox.md"] {
            snapshot.notes.insert(index.into(), String::new());
        }
        let fixes: Vec<WriteSet> = check(&profile, &snapshot)
            .into_iter()
            .filter(|f| f.rule == MISSING)
            .filter_map(|f| f.fix)
            .collect();
        assert_eq!(fixes.len(), 3);
        let mut made = Vec::new();
        for change in fixes.iter().flat_map(|w| &w.changes) {
            let Change::Create { path, content } = change else {
                panic!("{change:?}");
            };
            snapshot.entries.push(Entry {
                path: path.clone(),
                kind: EntryKind::File,
            });
            snapshot.notes.insert(path.clone(), content.clone());
            made.push(path.clone());
        }
        let left: Vec<_> = crate::rules::check_all(&profile, &snapshot)
            .into_iter()
            .filter(|f| made.contains(&f.path))
            // An inbox package has no dossier until it is assigned one.
            .filter(|f| f.rule != crate::rules::events::UNASSIGNED)
            .collect();
        assert!(left.is_empty(), "{left:#?}\n{:#?}", snapshot.notes);
    }

    #[test]
    fn missing_note_in_another_case_is_renamed() {
        let found = run(&["dossiers/", "dossiers/plan/", "dossiers/plan/Plan.md"]);
        let missing: Vec<_> = found.iter().filter(|f| f.rule == MISSING).collect();
        assert_eq!(missing.len(), 1, "{found:?}");
        assert_eq!(
            renames(missing[0]),
            [(
                "dossiers/plan/Plan.md".into(),
                "dossiers/plan/plan.md".into()
            )]
        );
    }

    #[test]
    fn name_case_renames_notes_and_folders_with_their_note() {
        let found = run(&[
            "dossiers/",
            "dossiers/My Garden/",
            "dossiers/My Garden/My Garden.md",
            "dossiers/My Garden/Seeds List.md",
            "dossiers/My Garden/photo IMG.jpg",
            "system/",
            "system/Template.md",
        ]);
        let case: Vec<_> = found.iter().filter(|f| f.rule == NAME_CASE).collect();
        assert_eq!(case.len(), 2, "{case:?}");
        assert!(!case[0].auto);
        assert_eq!(
            renames(case[0]),
            [
                (
                    "dossiers/My Garden/My Garden.md".into(),
                    "dossiers/My Garden/my-garden.md".into()
                ),
                ("dossiers/My Garden".into(), "dossiers/my-garden".into()),
            ]
        );
        assert_eq!(
            renames(case[1]),
            [(
                "dossiers/My Garden/Seeds List.md".into(),
                "dossiers/My Garden/seeds-list.md".into()
            )]
        );
    }

    #[test]
    fn name_case_keeps_tool_names_and_kept_paths() {
        let paths = [
            "AGENTS.md",
            "CLAUDE.md",
            "HOME.md",
            "dossiers/",
            "dossiers/course/",
            "dossiers/course/__pycache__/",
            "dossiers/course/__pycache__/Mod.pyc",
            "dossiers/course/cases/",
            "dossiers/course/cases/Start hier.md",
            "dossiers/course/cases/Fase 2/",
            "dossiers/course/cases/Fase 2/CLAUDE.md",
            "dossiers/course/Plan B.md",
            "dossiers/mail/",
            "dossiers/mail/20261202-mail/",
            "dossiers/mail/20261202-mail/attachments/",
            "dossiers/mail/20261202-mail/attachments/Offer IMG.md",
        ];
        let case = |profile: &Profile| -> Vec<String> {
            check(profile, &snap(&paths))
                .into_iter()
                .filter(|f| f.rule == NAME_CASE)
                .map(|f| f.path)
                .collect()
        };
        assert_eq!(
            case(&Profile::default()),
            [
                "HOME.md",
                "dossiers/course/cases/Start hier.md",
                "dossiers/course/cases/Fase 2",
                "dossiers/course/Plan B.md",
                "dossiers/mail/20261202-mail/attachments/Offer IMG.md",
            ]
        );
        let profile = Profile::from_toml(
            "[naming]\nkeep = [\"HOME.md\", \"dossiers/*/cases/\", \"**/attachments\"]\n",
        )
        .unwrap();
        assert_eq!(case(&profile), ["dossiers/course/Plan B.md"]);
    }

    #[test]
    fn name_case_does_not_overwrite() {
        let found = run(&["notes/", "notes/Plan.md", "notes/plan.md"]);
        let case: Vec<_> = found.iter().filter(|f| f.rule == NAME_CASE).collect();
        assert_eq!(case.len(), 1);
        assert!(case[0].fix.is_none());
    }

    #[test]
    fn stray_files_move_into_an_inbox_package() {
        let found = run(&[
            "inbox/",
            "inbox/inbox.md",
            "inbox/loose-thought.md",
            "inbox/.DS_Store",
            "contacts/",
            "contacts/20261115-met-someone.md",
            "contacts/card.vcf",
        ]);
        let stray: Vec<_> = found.iter().filter(|f| f.rule == STRAY).collect();
        let paths: Vec<_> = stray.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "inbox/loose-thought.md",
                "contacts/20261115-met-someone.md",
                "contacts/card.vcf"
            ]
        );
        assert_eq!(
            renames(stray[0]),
            [(
                "inbox/loose-thought.md".into(),
                "inbox/20261202-loose-thought/20261202-loose-thought.md".into()
            )]
        );
        assert_eq!(
            renames(stray[1]),
            [(
                "contacts/20261115-met-someone.md".into(),
                "inbox/20261115-met-someone/20261115-met-someone.md".into()
            )]
        );
        assert!(stray[2].fix.is_none());
    }

    #[test]
    fn folders_out_of_place_in_contacts_move_by_kind() {
        let mut s = snap(&[
            "contacts/",
            "contacts/people/",
            "contacts/people/ada/",
            "contacts/people/ada/ada.md",
            "contacts/companies/",
            "contacts/test-dossier/",
            "contacts/test-dossier/test-dossier.md",
            "contacts/bob/",
            "contacts/bob/bob.md",
            "contacts/acme/",
            "contacts/acme/acme.md",
            "contacts/.trash/",
            "dossiers/",
            "dossiers/taken/",
            "dossiers/taken/taken.md",
            "contacts/taken/",
            "contacts/taken/taken.md",
            "contacts/20261201-call/",
            "contacts/20261201-call/20261201-call.md",
        ]);
        s.notes.insert(
            "contacts/test-dossier/test-dossier.md".into(),
            "---\ntype: reference\n---\n".into(),
        );
        s.notes.insert(
            "contacts/bob/bob.md".into(),
            "---\ncontact_kind: person\n---\n".into(),
        );
        s.notes.insert(
            "contacts/acme/acme.md".into(),
            "---\ncontact_kind: organization\n---\n".into(),
        );
        let found = check(&Profile::default(), &s);
        let mut place: Vec<_> = found.iter().filter(|f| f.rule == PLACE).collect();
        place.sort_by_key(|f| &f.path);
        let paths: Vec<_> = place.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "contacts/20261201-call",
                "contacts/acme",
                "contacts/bob",
                "contacts/taken",
                "contacts/test-dossier"
            ]
        );
        let moved = |i: usize| renames(place[i]).pop().unwrap().1;
        assert_eq!(moved(0), "inbox/20261201-call");
        assert_eq!(moved(1), "contacts/companies/acme");
        assert_eq!(moved(2), "contacts/people/bob");
        assert!(place[3].fix.is_none(), "dossiers/taken exists");
        assert_eq!(moved(4), "dossiers/test-dossier");
        assert!(!place[4].auto);
    }

    #[test]
    fn out_of_place_never_moves_a_folder_into_itself() {
        let mut profile = Profile::default();
        profile.folders.dossiers = "contacts/dossiers".into();
        let s = snap(&[
            "contacts/",
            "contacts/People/",
            "contacts/People/People.md",
            "contacts/dossiers/",
            "contacts/dossiers/garden/",
            "contacts/dossiers/garden/garden.md",
        ]);
        let found = check(&profile, &s);
        assert!(found.iter().all(|f| f.rule != PLACE), "{found:?}");
    }

    #[test]
    fn clean_vault_has_no_findings() {
        let found = run(&[
            "inbox/",
            "inbox/inbox.md",
            "inbox/20261202-call/",
            "inbox/20261202-call/20261202-call.md",
            "dossiers/",
            "dossiers/garden/",
            "dossiers/garden/garden.md",
            "dossiers/garden/seeds.md",
        ]);
        assert!(found.is_empty(), "{found:?}");
    }
}
