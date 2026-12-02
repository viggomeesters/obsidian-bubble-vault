//! Move a note to another folder. A package note or folder note takes its
//! whole folder along; any other note moves alone. Link updates are the
//! caller's job (`links::rename_updates`, or Obsidian's own setting).
//!
//! [`plan_folder_move`] and [`plan_package`] move a whole folder or turn a
//! loose note into a package, and plan the link updates themselves.

use crate::event::is_package_note;
use crate::links::{plan_link_updates, stem};
use crate::profile::{NameCase, Profile};
use crate::rules::{Entry, EntryKind, Snapshot, is_skipped};
use crate::slug::slugify;
use crate::writeset::{Change, WriteSet};

#[derive(Debug, PartialEq, Eq)]
pub enum MoveError {
    /// The note is not in the vault.
    NoNote(String),
    /// The target folder name is empty, has `..` or a hidden or ignored part.
    BadTarget(String),
    /// The note or its folder already sits in the target folder.
    AlreadyThere(String),
    /// A folder cannot move into itself.
    IntoItself(String),
    /// Something with that name already exists in the target folder.
    Taken(String),
    /// The folder is a profile root or holds other packages or folder notes.
    Container(String),
    /// The path is not a folder in the vault.
    NoFolder(String),
    /// The note is already a folder note or package note.
    NotLoose(String),
    /// The note's name gives no usable slug.
    NoSlug(String),
    /// The links could not be updated (a hidden folder inside).
    Links(String),
}

impl std::fmt::Display for MoveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoNote(p) => write!(f, "{p} is not a note in this vault"),
            Self::BadTarget(t) => write!(
                f,
                "'{t}' is not a folder to move to (no '..', hidden or ignored folders)"
            ),
            Self::AlreadyThere(t) => write!(f, "it is already in '{t}'"),
            Self::IntoItself(t) => write!(f, "a folder cannot move into itself ('{t}')"),
            Self::Taken(p) => write!(f, "{p} already exists"),
            Self::Container(p) => write!(
                f,
                "'{p}' holds other notes' folders or is a profile folder; move those one by one"
            ),
            Self::NoFolder(p) => write!(f, "{p} is not a folder in this vault"),
            Self::NotLoose(p) => write!(f, "{p} already has its own folder"),
            Self::NoSlug(p) => write!(f, "no folder name can be made from {p}"),
            Self::Links(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for MoveError {}

/// What moves when `note` moves: its folder for a package or folder note,
/// else the note itself.
pub fn moving_part(note: &str) -> &str {
    match note.rsplit_once('/') {
        Some((folder, _))
            if is_package_note(note) || folder.rsplit('/').next() == Some(stem(note)) =>
        {
            folder
        }
        _ => note,
    }
}

/// Plan the move of `note` into `to` (vault-relative; empty or `/` for the
/// root). `entries` is the vault tree.
pub fn plan_move(
    profile: &Profile,
    note: &str,
    to: &str,
    entries: &[Entry],
) -> Result<Change, MoveError> {
    if !entries.iter().any(|e| e.path == note) || !note.ends_with(".md") {
        return Err(MoveError::NoNote(note.to_string()));
    }
    let to = to
        .split('/')
        .map(str::trim)
        .filter(|p| !p.is_empty() && *p != ".")
        .collect::<Vec<_>>()
        .join("/");
    if to.split('/').any(|p| p == "..")
        || (!to.is_empty() && is_skipped(&to, &profile.folders.ignore))
    {
        return Err(MoveError::BadTarget(to));
    }
    let from = moving_part(note);
    if from != note {
        let f = &profile.folders;
        let roots = [&f.inbox, &f.dossiers, &f.daily, &f.contacts, &f.system];
        let inside = format!("{from}/");
        let holds_others = entries.iter().any(|e| {
            e.path.ends_with(".md")
                && e.path.starts_with(&inside)
                && moving_part(&e.path) != from
                && moving_part(&e.path) != e.path
        });
        if holds_others || roots.iter().any(|r| r.trim_matches('/') == from) {
            return Err(MoveError::Container(from.to_string()));
        }
    }
    let (parent, name) = from.rsplit_once('/').unwrap_or(("", from));
    // Case-insensitive, as on the usual macOS and Windows disks.
    let (low_to, low_from) = (to.to_lowercase(), from.to_lowercase());
    if parent.to_lowercase() == low_to {
        return Err(MoveError::AlreadyThere(to));
    }
    if low_to == low_from || low_to.starts_with(&format!("{low_from}/")) {
        return Err(MoveError::IntoItself(to));
    }
    if let Some(file) = entries.iter().find(|e| e.path.to_lowercase() == low_to)
        && (file.path.ends_with(".md")
            || (file.kind == crate::rules::EntryKind::File && file.path.contains('.')))
    {
        return Err(MoveError::BadTarget(to));
    }
    let dest = if to.is_empty() {
        name.to_string()
    } else {
        format!("{to}/{name}")
    };
    let lower = dest.to_lowercase();
    if entries.iter().any(|e| e.path.to_lowercase() == lower) {
        return Err(MoveError::Taken(dest));
    }
    Ok(Change::Rename {
        from: from.to_string(),
        to: dest,
    })
}

/// A vault-relative path without empty, `.` or padded parts.
fn clean_path(path: &str) -> String {
    path.split('/')
        .map(str::trim)
        .filter(|p| !p.is_empty() && *p != ".")
        .collect::<Vec<_>>()
        .join("/")
}

/// The profile's own folders (`inbox`, `dossiers`, …), without slashes.
pub fn profile_roots(profile: &Profile) -> Vec<&str> {
    let f = &profile.folders;
    let mut roots: Vec<&str> = [&f.inbox, &f.dossiers, &f.daily, &f.contacts, &f.system]
        .iter()
        .map(|r| r.trim_matches('/'))
        .filter(|r| !r.is_empty())
        .collect();
    roots.dedup();
    roots
}

pub(crate) fn exists_ci<'a>(entries: &'a [Entry], path: &str) -> Option<&'a Entry> {
    let lower = path.to_lowercase();
    entries.iter().find(|e| e.path.to_lowercase() == lower)
}

/// Plan moving the folder `from` to `to`, like `mv`: into `to` when that is
/// a folder already, else to the path `to` (which renames it). When the
/// folder's name changes, its folder note `<name>/<name>.md` is renamed
/// along. Every link to a moved file is updated; notes keep their text and
/// frontmatter (`id` included) apart from those links.
pub fn plan_folder_move(
    profile: &Profile,
    snapshot: &Snapshot,
    from: &str,
    to: &str,
) -> Result<WriteSet, MoveError> {
    let entries = &snapshot.entries;
    let from = clean_path(from);
    let to = clean_path(to);
    let ignore = &profile.folders.ignore;
    if from.is_empty()
        || is_skipped(&from, ignore)
        || !entries
            .iter()
            .any(|e| e.path == from && e.kind == EntryKind::Folder)
    {
        return Err(MoveError::NoFolder(from));
    }
    if to.split('/').any(|p| p == "..") || (!to.is_empty() && is_skipped(&to, ignore)) {
        return Err(MoveError::BadTarget(to));
    }
    let inside_from = format!("{}/", from.to_lowercase());
    if profile_roots(profile).iter().any(|r| {
        r.to_lowercase() == from.to_lowercase() || r.to_lowercase().starts_with(&inside_from)
    }) {
        return Err(MoveError::Container(from));
    }
    let name = from.rsplit('/').next().unwrap_or(&from);
    let dest = match exists_ci(entries, &to) {
        _ if to.is_empty() => name.to_string(),
        Some(e) if e.kind == EntryKind::Folder && e.path != from => format!("{}/{name}", e.path),
        Some(e) if e.kind == EntryKind::File => return Err(MoveError::BadTarget(to)),
        _ => to.clone(),
    };
    let (low_dest, low_from) = (dest.to_lowercase(), from.to_lowercase());
    if dest == from {
        return Err(MoveError::AlreadyThere(to));
    }
    if low_dest.starts_with(&inside_from) {
        return Err(MoveError::IntoItself(to));
    }
    if low_dest != low_from && exists_ci(entries, &dest).is_some() {
        return Err(MoveError::Taken(dest));
    }
    let mut changes = vec![Change::Rename {
        from: from.clone(),
        to: dest.clone(),
    }];
    let new_name = dest.rsplit('/').next().unwrap_or(&dest);
    // The folder note, in whatever letter case it is written.
    let note = exists_ci(entries, &format!("{from}/{name}.md"))
        .filter(|e| e.kind == EntryKind::File)
        .and_then(|e| e.path.rsplit('/').next());
    let wanted = format!("{new_name}.md");
    if let Some(file) = note.filter(|f| new_name != name && *f != wanted) {
        let taken = format!("{from}/{wanted}");
        if new_name.to_lowercase() != name.to_lowercase() && exists_ci(entries, &taken).is_some() {
            return Err(MoveError::Taken(taken));
        }
        changes.push(Change::Rename {
            from: format!("{dest}/{file}"),
            to: format!("{dest}/{wanted}"),
        });
    }
    with_links(snapshot, changes)
}

/// Plan turning the loose note `note` into a package: `<slug>/<slug>.md`
/// in the same folder, with every link to it updated. With `naming.case =
/// "kebab"` the name is slugified; otherwise it keeps its name.
pub fn plan_package(
    profile: &Profile,
    snapshot: &Snapshot,
    note: &str,
) -> Result<WriteSet, MoveError> {
    let entries = &snapshot.entries;
    let note = clean_path(note);
    if !note.ends_with(".md")
        || is_skipped(&note, &profile.folders.ignore)
        || !entries
            .iter()
            .any(|e| e.path == note && e.kind == EntryKind::File)
    {
        return Err(MoveError::NoNote(note));
    }
    if moving_part(&note) != note {
        return Err(MoveError::NotLoose(note));
    }
    let (parent, _) = note.rsplit_once('/').unwrap_or(("", &note));
    let name = match profile.naming.case {
        NameCase::Kebab => slugify(stem(&note)).ok_or_else(|| MoveError::NoSlug(note.clone()))?,
        NameCase::Any => stem(&note).to_string(),
    };
    let folder = if parent.is_empty() {
        name.clone()
    } else {
        format!("{parent}/{name}")
    };
    if exists_ci(entries, &folder).is_some() {
        return Err(MoveError::Taken(folder));
    }
    let changes = vec![Change::Rename {
        from: note.clone(),
        to: format!("{folder}/{name}.md"),
    }];
    with_links(snapshot, changes)
}

fn with_links(snapshot: &Snapshot, changes: Vec<Change>) -> Result<WriteSet, MoveError> {
    let mut plan = WriteSet { changes };
    let updates = plan_link_updates(snapshot, &plan).map_err(MoveError::Links)?;
    plan.changes.extend(updates);
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::EntryKind;

    fn entries(paths: &[&str]) -> Vec<Entry> {
        paths
            .iter()
            .map(|p| Entry {
                path: p.trim_end_matches('/').to_string(),
                kind: if p.ends_with('/') {
                    EntryKind::Folder
                } else {
                    EntryKind::File
                },
            })
            .collect()
    }

    fn tree() -> Vec<Entry> {
        entries(&[
            "inbox/",
            "inbox/20261202-call/",
            "inbox/20261202-call/20261202-call.md",
            "inbox/loose.md",
            "dossiers/",
            "dossiers/house/",
            "dossiers/house/house.md",
            "dossiers/house/Loose.md",
        ])
    }

    fn rename(change: Change) -> (String, String) {
        match change {
            Change::Rename { from, to } => (from, to),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn packages_and_folder_notes_take_their_folder() {
        let p = Profile::default();
        let t = tree();
        assert_eq!(
            rename(
                plan_move(
                    &p,
                    "inbox/20261202-call/20261202-call.md",
                    "dossiers/house",
                    &t
                )
                .unwrap()
            ),
            (
                "inbox/20261202-call".into(),
                "dossiers/house/20261202-call".into()
            )
        );
        assert_eq!(
            rename(plan_move(&p, "dossiers/house/house.md", "/", &t).unwrap()),
            ("dossiers/house".into(), "house".into())
        );
        assert_eq!(
            rename(plan_move(&p, "inbox/loose.md", "dossiers/new", &t).unwrap()),
            ("inbox/loose.md".into(), "dossiers/new/loose.md".into())
        );
    }

    #[test]
    fn refuses_unsafe_moves() {
        let p = Profile::default();
        let t = tree();
        assert_eq!(
            plan_move(&p, "inbox/loose.md", "dossiers/house", &t),
            Err(MoveError::Taken("dossiers/house/loose.md".into()))
        );
        assert_eq!(
            plan_move(&p, "inbox/loose.md", "inbox", &t),
            Err(MoveError::AlreadyThere("inbox".into()))
        );
        assert_eq!(
            plan_move(&p, "dossiers/house/house.md", "dossiers/house/sub", &t),
            Err(MoveError::IntoItself("dossiers/house/sub".into()))
        );
        for bad in ["../x", "archive", ".obsidian/x"] {
            assert!(
                matches!(
                    plan_move(&p, "inbox/loose.md", bad, &t),
                    Err(MoveError::BadTarget(_))
                ),
                "{bad}"
            );
        }
        assert!(matches!(
            plan_move(&p, "nope.md", "inbox", &t),
            Err(MoveError::NoNote(_))
        ));
        assert_eq!(
            plan_move(&p, "dossiers/house/house.md", "Dossiers/House/sub", &t),
            Err(MoveError::IntoItself("Dossiers/House/sub".into()))
        );
        assert_eq!(
            plan_move(&p, "inbox/loose.md", "Inbox", &t),
            Err(MoveError::AlreadyThere("Inbox".into()))
        );
        assert!(matches!(
            plan_move(&p, "inbox/loose.md", "dossiers/house/house.md", &t),
            Err(MoveError::BadTarget(_))
        ));
        let mut t = t;
        t.extend(entries(&["inbox/inbox.md", "dossiers/dossiers.md"]));
        for root in ["inbox/inbox.md", "dossiers/dossiers.md"] {
            assert!(
                matches!(plan_move(&p, root, "x", &t), Err(MoveError::Container(_))),
                "{root}"
            );
        }
        let mut t2 = tree();
        t2.extend(entries(&[
            "areas/",
            "areas/areas.md",
            "areas/sub/",
            "areas/sub/sub.md",
        ]));
        assert!(matches!(
            plan_move(&p, "areas/areas.md", "x", &t2),
            Err(MoveError::Container(_))
        ));
        assert_eq!(
            rename(plan_move(&p, "inbox/loose.md", " dossiers / new ", &t).unwrap()),
            ("inbox/loose.md".into(), "dossiers/new/loose.md".into())
        );
    }

    fn snap(paths: &[&str], notes: &[(&str, &str)]) -> Snapshot {
        Snapshot {
            entries: entries(paths),
            notes: notes
                .iter()
                .map(|(p, t)| (p.to_string(), t.to_string()))
                .collect(),
            today: crate::date::Date::new(2026, 12, 2).unwrap(),
            base: None,
            time: None,
            snippets: Default::default(),
        }
    }

    fn house() -> Snapshot {
        snap(
            &[
                "dossiers/",
                "dossiers/house/",
                "dossiers/house/house.md",
                "dossiers/house/roof.png",
                "dossiers/house/20261202-call/",
                "dossiers/house/20261202-call/20261202-call.md",
                "dossiers/garden/",
                "dossiers/garden/garden.md",
                "inbox/",
                "inbox/Loose Idea.md",
                "inbox/other.md",
            ],
            &[
                (
                    "dossiers/house/house.md",
                    "---\nid: 01H\n---\n# House\n![[dossiers/house/roof.png]] [[20261202-call]]\n",
                ),
                (
                    "dossiers/house/20261202-call/20261202-call.md",
                    "[[house]]\n",
                ),
                (
                    "dossiers/garden/garden.md",
                    "[[house]] [[dossiers/house/house]]\n",
                ),
                ("inbox/Loose Idea.md", "---\nid: 02X\n---\nidea\n"),
                (
                    "inbox/other.md",
                    "[[Loose Idea]] [[inbox/Loose Idea|idea]]\n",
                ),
            ],
        )
    }

    fn summary(plan: &WriteSet) -> Vec<String> {
        plan.changes
            .iter()
            .map(|c| match c {
                Change::Rename { from, to } => format!("{from} -> {to}"),
                Change::Replace { path, after, .. } => format!("{path}: {after}"),
                other => format!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn folder_rename_takes_its_folder_note_and_links() {
        let p = Profile::default();
        let plan = plan_folder_move(&p, &house(), "dossiers/house", "dossiers/home").unwrap();
        assert_eq!(
            summary(&plan),
            [
                "dossiers/house -> dossiers/home",
                "dossiers/home/house.md -> dossiers/home/home.md",
                "dossiers/garden/garden.md: [[home]] [[dossiers/home/home]]\n",
                "dossiers/home/20261202-call/20261202-call.md: [[home]]\n",
                "dossiers/home/home.md: ---\nid: 01H\n---\n# House\n![[dossiers/home/roof.png]] [[20261202-call]]\n",
            ]
        );
    }

    #[test]
    fn folder_moves_into_an_existing_folder_like_mv() {
        let p = Profile::default();
        let plan = plan_folder_move(&p, &house(), "dossiers/house/", "dossiers/garden").unwrap();
        let s = summary(&plan);
        assert_eq!(s[0], "dossiers/house -> dossiers/garden/house");
        // The name stays, so the folder note keeps its name and bare links.
        assert!(!s.iter().any(|c| c.contains("home.md")));
        assert!(
            s.contains(
                &"dossiers/garden/garden.md: [[house]] [[garden/house/house]]\n".to_string()
            ),
            "{s:?}"
        );
        let plan = plan_folder_move(&p, &house(), "dossiers/house", "/").unwrap();
        assert_eq!(summary(&plan)[0], "dossiers/house -> house");
    }

    #[test]
    fn folder_move_refusals() {
        let p = Profile::default();
        let h = house();
        let err = |from, to| plan_folder_move(&p, &h, from, to).unwrap_err();
        assert_eq!(
            err("dossiers/nope", "x"),
            MoveError::NoFolder("dossiers/nope".into())
        );
        assert_eq!(
            err("inbox/other.md", "x"),
            MoveError::NoFolder("inbox/other.md".into())
        );
        assert_eq!(err("inbox", "x"), MoveError::Container("inbox".into()));
        assert_eq!(
            err("dossiers/house", "dossiers"),
            MoveError::AlreadyThere("dossiers".into())
        );
        assert_eq!(
            err("dossiers/house", "dossiers/house/sub"),
            MoveError::IntoItself("dossiers/house/sub".into())
        );
        assert_eq!(
            err("dossiers/house", "dossiers/Garden/garden.md"),
            MoveError::BadTarget("dossiers/Garden/garden.md".into())
        );
        assert!(matches!(
            err("dossiers/house", "../x"),
            MoveError::BadTarget(_)
        ));
        assert!(matches!(
            err("dossiers/house", ".obsidian"),
            MoveError::BadTarget(_)
        ));
        let mut hidden = house();
        hidden.entries.extend(entries(&["dossiers/house/.git/"]));
        assert!(matches!(
            plan_folder_move(&p, &hidden, "dossiers/house", "dossiers/home"),
            Err(MoveError::Links(_))
        ));
        let mut taken = house();
        taken.entries.extend(entries(&["dossiers/Home/"]));
        assert_eq!(
            plan_folder_move(&p, &taken, "dossiers/house", "dossiers/garden/house")
                .map(|w| summary(&w)[0].clone()),
            Ok("dossiers/house -> dossiers/garden/house".into())
        );
        assert_eq!(
            plan_folder_move(&p, &taken, "dossiers/garden", "dossiers/home/x/..").unwrap_err(),
            MoveError::BadTarget("dossiers/home/x/..".into())
        );
    }

    #[test]
    fn case_only_folder_rename() {
        let p = Profile::default();
        let plan = plan_folder_move(&p, &house(), "dossiers/house", "dossiers/House").unwrap();
        assert_eq!(
            summary(&plan)[..2],
            [
                "dossiers/house -> dossiers/House",
                "dossiers/House/house.md -> dossiers/House/House.md"
            ]
        );
        // A folder note in another letter case goes along too.
        let s = snap(&["Garden/", "Garden/garden.md"], &[]);
        let plan = plan_folder_move(&p, &s, "Garden", "yard").unwrap();
        assert_eq!(
            summary(&plan),
            ["Garden -> yard", "yard/garden.md -> yard/yard.md"]
        );
    }

    #[test]
    fn package_makes_a_slug_folder_and_keeps_the_id() {
        let p = Profile::default();
        let plan = plan_package(&p, &house(), "inbox/Loose Idea.md").unwrap();
        assert_eq!(
            summary(&plan),
            [
                "inbox/Loose Idea.md -> inbox/loose-idea/loose-idea.md",
                "inbox/other.md: [[loose-idea]] [[loose-idea/loose-idea|idea]]\n",
            ]
        );
        let any = Profile {
            naming: crate::profile::Naming {
                case: NameCase::Any,
                ..Profile::default().naming
            },
            ..Profile::default()
        };
        let plan = plan_package(&any, &house(), "inbox/Loose Idea.md").unwrap();
        assert_eq!(
            summary(&plan)[0],
            "inbox/Loose Idea.md -> inbox/Loose Idea/Loose Idea.md"
        );
    }

    #[test]
    fn package_refusals() {
        let p = Profile::default();
        let h = house();
        assert_eq!(
            plan_package(&p, &h, "dossiers/house/house.md"),
            Err(MoveError::NotLoose("dossiers/house/house.md".into()))
        );
        assert_eq!(
            plan_package(&p, &h, "dossiers/house/20261202-call/20261202-call.md"),
            Err(MoveError::NotLoose(
                "dossiers/house/20261202-call/20261202-call.md".into()
            ))
        );
        assert!(matches!(
            plan_package(&p, &h, "nope.md"),
            Err(MoveError::NoNote(_))
        ));
        assert!(matches!(
            plan_package(&p, &h, "dossiers/house/roof.png"),
            Err(MoveError::NoNote(_))
        ));
        let mut taken = house();
        taken.entries.extend(entries(&["inbox/Other/"]));
        assert_eq!(
            plan_package(&p, &taken, "inbox/other.md"),
            Err(MoveError::Taken("inbox/other".into()))
        );
    }
}
