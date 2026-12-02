//! Add: the next item for the open note. A navigation page gets a new wiki
//! in its folder (the inbox gets an event), a wiki gets a new event package,
//! and an event gets a new bubble.

use crate::capture::{self, Capture, CaptureError, Kind, shorten};
use crate::date::DateTime;
use crate::frontmatter::yaml_string;
use crate::profile::Profile;
use crate::rules::layout::{NoteKind, note_kind};
use crate::slug::slugify;
use crate::writeset::Change;

/// What Add does for a note.
#[derive(Debug, PartialEq, Eq)]
pub enum Plan {
    /// Add a bubble to the note itself.
    Bubble,
    /// Create this file.
    Create { path: String, content: String },
}

#[derive(Debug, PartialEq, Eq)]
pub enum AddError {
    /// The note is not a navigation page, wiki or event.
    NotANote,
    Capture(CaptureError),
}

impl std::fmt::Display for AddError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotANote => write!(f, "Add works on a navigation page, wiki or event"),
            Self::Capture(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for AddError {}

/// What Add will make for the note at `path`: "wiki", "event", "bubble",
/// or None.
pub fn target(profile: &Profile, path: &str) -> Option<&'static str> {
    match note_kind(profile, path)? {
        NoteKind::Event => Some("bubble"),
        NoteKind::Wiki => Some("event"),
        NoteKind::Navigation if folder(path) == clean(&profile.folders.inbox) => Some("event"),
        NoteKind::Navigation => Some("wiki"),
    }
}

/// Plan Add for the note at `path`. `text` is the new title (or the first
/// bubble of an event), `id` fills `{id}` in a wiki template, `base` is the
/// vault's folder on disk (for Finder buttons) and `taken` says whether a
/// vault-relative folder already exists.
pub fn plan(
    profile: &Profile,
    path: &str,
    text: &str,
    at: DateTime,
    id: &str,
    base: Option<&str>,
    taken: impl Fn(&str) -> bool,
) -> Result<Plan, AddError> {
    let here = folder(path);
    let create = |change: Change| match change {
        Change::Create { path, content } => Ok(Plan::Create { path, content }),
        _ => unreachable!("capture only creates"),
    };
    match target(profile, path).ok_or(AddError::NotANote)? {
        "bubble" => Ok(Plan::Bubble),
        "event" => {
            let capture = Capture {
                kind: Kind::Note,
                text,
                at,
                author: &profile.author,
                base,
            };
            capture::plan_in(
                profile,
                &capture,
                &here,
                &profile.capture.note_source,
                taken,
            )
            .map_err(AddError::Capture)
            .and_then(create)
        }
        _ => wiki(profile, &here, text, at, id, taken).map_err(AddError::Capture),
    }
}

fn wiki(
    profile: &Profile,
    parent: &str,
    text: &str,
    at: DateTime,
    id: &str,
    taken: impl Fn(&str) -> bool,
) -> Result<Plan, CaptureError> {
    let title = capture::title(text);
    if title.is_empty() {
        return Err(CaptureError::EmptyText);
    }
    let base = slugify(&title)
        .map(|s| shorten(&s))
        .unwrap_or_else(|| "wiki".to_string());
    let folder = |name: &str| {
        if parent.is_empty() {
            name.to_string()
        } else {
            format!("{parent}/{name}")
        }
    };
    let name = std::iter::once(base.clone())
        .chain((2..=999).map(|n| format!("{base}-{n}")))
        .find(|name| !taken(&folder(name)))
        .ok_or_else(|| CaptureError::NoFreeName(base.clone()))?;
    let template = profile
        .layout
        .add
        .iter()
        .filter(|t| {
            let f = clean(&t.folder);
            parent == f || parent.starts_with(&format!("{f}/"))
        })
        .max_by_key(|t| clean(&t.folder).len())
        .map_or("type: reference", |t| t.frontmatter.as_str());
    let frontmatter = template
        .trim()
        .replace("{date}", &at.date.to_string())
        .replace("{id}", id)
        // Last, so a title that contains a placeholder stays as typed.
        .replace("{title}", &yaml_string(&title));
    Ok(Plan::Create {
        path: format!("{}/{name}.md", folder(&name)),
        content: format!("---\n{frontmatter}\n---\n\n# {title}\n"),
    })
}

fn clean(folder: &str) -> String {
    folder
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect::<Vec<_>>()
        .join("/")
}

/// The folder of a note's folder: where its siblings live.
fn folder(path: &str) -> String {
    let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
    clean(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at() -> DateTime {
        DateTime::parse("2026-12-02T14:05").unwrap()
    }

    fn created(plan: Plan) -> (String, String) {
        match plan {
            Plan::Create { path, content } => (path, content),
            Plan::Bubble => panic!("expected Create"),
        }
    }

    #[test]
    fn navigation_page_gets_a_new_wiki() {
        let p = Profile::default();
        let (path, content) = created(
            plan(
                &p,
                "dossiers/dossiers.md",
                "Garden",
                at(),
                "x1",
                None,
                |_| false,
            )
            .unwrap(),
        );
        assert_eq!(path, "dossiers/garden/garden.md");
        assert_eq!(content, "---\ntype: reference\n---\n\n# Garden\n");
    }

    #[test]
    fn template_is_picked_by_the_longest_folder() {
        let p = Profile::from_toml(
            "[layout]\nnavigation = [\"contacts/people\"]\n[[layout.add]]\nfolder = \"contacts\"\nfrontmatter = \"type: contact\"\n[[layout.add]]\nfolder = \"contacts/people\"\nfrontmatter = \"id: {id}\\ncontact_kind: person\\ncreated: {date}\"",
        )
        .unwrap();
        let (path, content) = created(
            plan(
                &p,
                "contacts/people/people.md",
                "Ada Lane",
                at(),
                "c-7",
                None,
                |_| false,
            )
            .unwrap(),
        );
        assert_eq!(path, "contacts/people/ada-lane/ada-lane.md");
        assert_eq!(
            content,
            "---\nid: c-7\ncontact_kind: person\ncreated: 2026-12-02\n---\n\n# Ada Lane\n"
        );
    }

    #[test]
    fn title_placeholders_are_not_filled_twice() {
        let p = Profile::from_toml(
            "[[layout.add]]\nfolder = \"dossiers\"\nfrontmatter = \"name: {title}\"",
        )
        .unwrap();
        let (_, content) = created(
            plan(
                &p,
                "dossiers/dossiers.md",
                "Plan {date}",
                at(),
                "x",
                None,
                |_| false,
            )
            .unwrap(),
        );
        assert!(
            content.starts_with("---\nname: \"Plan {date}\"\n"),
            "{content}"
        );
    }

    #[test]
    fn taken_wiki_name_gets_a_suffix() {
        let p = Profile::default();
        let (path, _) = created(
            plan(&p, "dossiers/dossiers.md", "Garden", at(), "", None, |f| {
                f == "dossiers/garden"
            })
            .unwrap(),
        );
        assert_eq!(path, "dossiers/garden-2/garden-2.md");
    }

    #[test]
    fn wiki_gets_an_event_package() {
        let p = Profile::default();
        let (path, content) = created(
            plan(
                &p,
                "dossiers/garden/garden.md",
                "Cut hedge",
                at(),
                "",
                Some("/v"),
                |_| false,
            )
            .unwrap(),
        );
        assert_eq!(
            path,
            "dossiers/garden/20261202-cut-hedge/20261202-cut-hedge.md"
        );
        assert!(content.contains("# Cut hedge"));
        assert!(
            content.contains("> - [[dossiers/garden/garden|Back]]\n> - [Finder](file:///v/dossiers/garden/20261202-cut-hedge)\n"),
            "{content}"
        );
        assert!(content.contains("event_date: 2026-12-02\n"), "{content}");
        let found = crate::rules::findings_for(&p, &[(&path, &content)], Some("/v"));
        assert!(found.is_empty(), "{found:#?}");
    }

    #[test]
    fn inbox_gets_an_event_and_event_gets_a_bubble() {
        let p = Profile::default();
        assert_eq!(target(&p, "inbox/inbox.md"), Some("event"));
        assert_eq!(
            plan(
                &p,
                "dossiers/garden/20261202-cut-hedge/20261202-cut-hedge.md",
                "x",
                at(),
                "",
                None,
                |_| false
            ),
            Ok(Plan::Bubble)
        );
        assert_eq!(target(&p, "dossiers/garden/notes.md"), None);
    }
}
