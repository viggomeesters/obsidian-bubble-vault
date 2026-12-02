//! Move a note to another folder. A package note or folder note takes its
//! whole folder along; any other note moves alone. Link updates are the
//! caller's job (`links::rename_updates`, or Obsidian's own setting).

use crate::event::is_package_note;
use crate::links::stem;
use crate::profile::Profile;
use crate::rules::{Entry, is_skipped};
use crate::writeset::Change;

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
}
