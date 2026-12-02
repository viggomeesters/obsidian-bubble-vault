//! Event note packages: `<parent>/<YYYYMMDD>-<slug>/<YYYYMMDD>-<slug>.md`.

use crate::date::Date;
use crate::slug::slugify;

#[derive(Debug, PartialEq, Eq)]
pub enum EventError {
    EmptyTitle,
}

impl std::fmt::Display for EventError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyTitle => write!(f, "the title has no letters or digits to name the note"),
        }
    }
}

impl std::error::Error for EventError {}

/// Name shared by an event package folder and its note, without extension.
pub fn package_name(date: Date, title: &str) -> Result<String, EventError> {
    let slug = slugify(title).ok_or(EventError::EmptyTitle)?;
    Ok(format!("{}-{slug}", date.compact()))
}

/// Vault-relative path of the note inside a new event package under `parent`.
/// `parent` uses `/` separators; an empty parent means the vault root.
pub fn package_note_path(parent: &str, date: Date, title: &str) -> Result<String, EventError> {
    let name = package_name(date, title)?;
    let parent = parent.trim_matches('/');
    Ok(if parent.is_empty() {
        format!("{name}/{name}.md")
    } else {
        format!("{parent}/{name}/{name}.md")
    })
}

/// True when a note path follows the package rule: the note's file name
/// equals its folder name and starts with an 8-digit date.
pub fn is_package_note(path: &str) -> bool {
    let mut parts = path.trim_matches('/').rsplit('/');
    let (Some(file), Some(folder)) = (parts.next(), parts.next()) else {
        return false;
    };
    let Some(stem) = file.strip_suffix(".md") else {
        return false;
    };
    stem == folder
        && stem.len() > 9
        && stem.as_bytes()[..8].iter().all(u8::is_ascii_digit)
        && stem.as_bytes()[8] == b'-'
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d() -> Date {
        Date::new(2026, 12, 2).unwrap()
    }

    #[test]
    fn builds_package_paths() {
        assert_eq!(
            package_note_path("dossiers/move-to-new-laptop/", d(), "Call with IT").unwrap(),
            "dossiers/move-to-new-laptop/20261202-call-with-it/20261202-call-with-it.md"
        );
        assert_eq!(
            package_note_path("", d(), "Idea").unwrap(),
            "20261202-idea/20261202-idea.md"
        );
        assert_eq!(package_name(d(), "!!"), Err(EventError::EmptyTitle));
    }

    #[test]
    fn recognises_package_notes() {
        assert!(is_package_note("inbox/20261202-idea/20261202-idea.md"));
        assert!(!is_package_note("inbox/20261202-idea/20261201-idea.md"));
        assert!(!is_package_note("dossiers/topic/topic.md"));
        assert!(!is_package_note("20261202-idea.md"));
    }
}
