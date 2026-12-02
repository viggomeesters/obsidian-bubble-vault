//! Quick Note and Quick Task: a new event package in the inbox whose first
//! Activity bubble holds the captured text.

use crate::activity::{ActivityError, Bubble, Speaker, add_bubble};
use crate::date::DateTime;
use crate::profile::Profile;
use crate::slug::slugify;
use crate::template;
use crate::writeset::Change;

/// Longest title taken from the first line, in characters.
const TITLE_MAX: usize = 100;
/// Longest slug in a package name, in bytes (slugs are ASCII).
const SLUG_MAX: usize = 60;
/// Highest numeric suffix tried when a package name is taken.
const SUFFIX_MAX: u32 = 999;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Note,
    Task,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Note => "note",
            Self::Task => "task",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capture<'a> {
    pub kind: Kind,
    pub text: &'a str,
    pub at: DateTime,
    pub author: &'a str,
    /// The vault's folder on disk, for the Finder button; `None` when unknown.
    pub base: Option<&'a str>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CaptureError {
    EmptyText,
    /// `capture.task_state` names no state in `tasks.states`.
    UnknownTaskState(String),
    /// `tasks.field` is not a plain frontmatter key.
    BadTaskField(String),
    /// Every name up to the highest suffix is taken.
    NoFreeName(String),
    Activity(ActivityError),
}

impl std::fmt::Display for CaptureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyText => write!(f, "nothing to capture: the text is empty"),
            Self::UnknownTaskState(id) => write!(
                f,
                "capture.task_state '{id}' is not one of the profile's task states"
            ),
            Self::BadTaskField(field) => write!(
                f,
                "tasks.field '{field}' is not a plain frontmatter key (letters, digits, - and _)"
            ),
            Self::NoFreeName(name) => {
                write!(f, "every name from {name} to {name}-{SUFFIX_MAX} is taken")
            }
            Self::Activity(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for CaptureError {}

/// The title: the first non-blank line, trimmed, without leading `#`
/// heading marks, at most 100 characters.
pub fn title(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    line.trim_start_matches('#')
        .trim()
        .chars()
        .take(TITLE_MAX)
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// Plan a new capture. `taken` says whether a vault-relative package folder
/// already exists; a taken name gets a `-2`, `-3`, … suffix.
pub fn plan(
    profile: &Profile,
    capture: &Capture<'_>,
    taken: impl Fn(&str) -> bool,
) -> Result<Change, CaptureError> {
    let source = match capture.kind {
        Kind::Note => &profile.capture.note_source,
        Kind::Task => &profile.capture.task_source,
    };
    plan_in(profile, capture, &profile.folders.inbox, source, taken)
}

/// Plan a new package under `parent` (vault-relative, empty for the root),
/// with `source` as the label on the first bubble and in the frontmatter.
pub fn plan_in(
    profile: &Profile,
    capture: &Capture<'_>,
    parent: &str,
    source: &str,
    taken: impl Fn(&str) -> bool,
) -> Result<Change, CaptureError> {
    // Drop a byte-order mark and turn CRLF and lone CR into LF.
    let text = capture
        .text
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    if text.trim().is_empty() {
        return Err(CaptureError::EmptyText);
    }
    let title = title(&text);
    let status = match capture.kind {
        Kind::Note => None,
        Kind::Task => Some(task_status(profile)?),
    };

    let slug = slugify(&title)
        .map(|s| shorten(&s))
        .unwrap_or_else(|| capture.kind.as_str().to_string());
    let base = format!("{}-{slug}", capture.at.date.compact());
    let parent = parent
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect::<Vec<_>>()
        .join("/");
    let folder = |name: &str| {
        if parent.is_empty() {
            name.to_string()
        } else {
            format!("{parent}/{name}")
        }
    };
    let name = std::iter::once(base.clone())
        .chain((2..=SUFFIX_MAX).map(|n| format!("{base}-{n}")))
        .find(|name| !taken(&folder(name)))
        .ok_or_else(|| CaptureError::NoFreeName(base.clone()))?;

    let heading = if title.is_empty() {
        capture.kind.as_str()
    } else {
        &title
    };
    let header = template::event(
        profile,
        &template::Event {
            kind: capture.kind.as_str(),
            title: heading,
            folder: &folder(&name),
            at: capture.at,
            source,
            status,
            extra: &[],
            base: capture.base,
        },
    );

    let bubble = Bubble {
        at: capture.at,
        speaker: Speaker::Human,
        author: capture.author,
        source,
        text: &text,
    };
    let content = add_bubble(profile, &header, &bubble).map_err(CaptureError::Activity)?;
    Ok(Change::Create {
        path: format!("{}/{name}.md", folder(&name)),
        content,
    })
}

fn task_status(profile: &Profile) -> Result<(&str, &str), CaptureError> {
    let field = profile.tasks.field.as_str();
    let plain = !field.is_empty()
        && field
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !plain {
        return Err(CaptureError::BadTaskField(field.to_string()));
    }
    let state = &profile.capture.task_state;
    let label = profile
        .task_label(state)
        .ok_or_else(|| CaptureError::UnknownTaskState(state.clone()))?;
    Ok((field, label))
}

/// Cut a slug to `SLUG_MAX`, at a hyphen when there is one.
pub(crate) fn shorten(slug: &str) -> String {
    if slug.len() <= SLUG_MAX {
        return slug.to_string();
    }
    let cut = &slug[..SLUG_MAX];
    match cut.rfind('-') {
        Some(i) if i > 0 => cut[..i].to_string(),
        _ => cut.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at() -> DateTime {
        DateTime::parse("2026-12-02T14:05").unwrap()
    }

    fn capture(kind: Kind, text: &str) -> Capture<'_> {
        Capture {
            kind,
            text,
            at: at(),
            author: "Alex",
            base: None,
        }
    }

    fn create(change: Change) -> (String, String) {
        match change {
            Change::Create { path, content } => (path, content),
            other => panic!("expected Create, got {other:?}"),
        }
    }

    #[test]
    fn quick_note_is_an_inbox_package_with_one_bubble() {
        let mut c = capture(Kind::Note, "Call supplier\nDelivery moves to Friday.");
        c.base = Some("/vault");
        let (path, content) = create(plan(&Profile::default(), &c, |_| false).unwrap());
        assert_eq!(
            path,
            "inbox/20261202-call-supplier/20261202-call-supplier.md"
        );
        assert_eq!(
            content,
            "---\ntype: note\ncategory: \"source\"\ncreated: 2026-12-02\nevent_date: 2026-12-02\ncaptured: \"2026-12-02T14:05\"\nsource: \"Quick Note\"\ncssclasses: [vault-navigation, vault-dashboard, vault-event, vault-event-v1-1, vault-event-compact]\nactivity_contract: \"provenance-v1\"\n---\n\n# Call supplier\n\n> [!navigation|shortcuts]\n> - [[inbox/inbox|Back]]\n> - [Finder](file:///vault/inbox/20261202-call-supplier)\n\n## Activity\n\n> [!activity-day|2026-12-02] Wednesday 2 December 2026\n\n> [!activity-message|human] Alex\n> Call supplier\n> Delivery moves to Friday.\n>\n> *14:05 · Alex · Quick Note*\n"
        );
    }

    #[test]
    fn new_events_pass_every_check() {
        for kind in [Kind::Note, Kind::Task] {
            for base in [None, Some("/vault")] {
                let profile = Profile::default();
                let mut c = capture(kind, "Call supplier");
                c.base = base;
                let (path, content) = create(plan(&profile, &c, |_| false).unwrap());
                let found = crate::rules::findings_for(&profile, &[(&path, &content)], base);
                assert!(found.is_empty(), "{kind:?} {base:?}: {found:#?}\n{content}");
            }
        }
    }

    #[test]
    fn quick_task_gets_the_status_from_the_profile() {
        let profile = Profile::from_toml(
            "[tasks]\nfield = \"state\"\nstates = [{ id = \"open\", label = \"Open \\\"now\\\"\" }]\n[capture]\ntask_state = \"open\"\ntask_source = \"Hotkey\"",
        )
        .unwrap();
        let (_, content) =
            create(plan(&profile, &capture(Kind::Task, "Renew passport"), |_| false).unwrap());
        assert!(content.contains("type: task\n"), "{content}");
        assert!(
            content.contains("state: \"Open \\\"now\\\"\"\n"),
            "{content}"
        );
        assert!(content.contains("source: \"Hotkey\"\n"), "{content}");
        assert!(content.contains("*14:05 · Alex · Hotkey*"), "{content}");
    }

    #[test]
    fn taken_names_get_a_suffix() {
        let taken = ["inbox/20261202-idea", "inbox/20261202-idea-2"];
        let (path, _) = create(
            plan(&Profile::default(), &capture(Kind::Note, "Idea"), |p| {
                taken.contains(&p)
            })
            .unwrap(),
        );
        assert_eq!(path, "inbox/20261202-idea-3/20261202-idea-3.md");
        let all = plan(&Profile::default(), &capture(Kind::Note, "Idea"), |_| true);
        assert!(matches!(all, Err(CaptureError::NoFreeName(_))));
    }

    #[test]
    fn title_and_slug_edge_cases() {
        assert_eq!(title("\n  ## Heading  \nrest"), "Heading");
        assert_eq!(title(&"x".repeat(150)).len(), 100);
        let long = "word ".repeat(30);
        let (path, _) =
            create(plan(&Profile::default(), &capture(Kind::Note, &long), |_| false).unwrap());
        let name = path.rsplit('/').next().unwrap();
        assert!(name.len() <= "20261202-".len() + SLUG_MAX + 3, "{name}");
        assert!(!name.trim_end_matches(".md").ends_with('-'), "{name}");
        // Nothing sluggable: the kind names the package.
        let (path, content) =
            create(plan(&Profile::default(), &capture(Kind::Task, "🚀🚀"), |_| false).unwrap());
        assert_eq!(path, "inbox/20261202-task/20261202-task.md");
        assert!(content.contains("\n# 🚀🚀\n"), "{content}");
    }

    #[test]
    fn refuses_empty_text_and_bad_task_settings() {
        let p = Profile::default();
        assert_eq!(
            plan(&p, &capture(Kind::Note, " \n\t"), |_| false),
            Err(CaptureError::EmptyText)
        );
        let bad_state = Profile::from_toml("[capture]\ntask_state = \"nope\"").unwrap();
        assert!(matches!(
            plan(&bad_state, &capture(Kind::Task, "x"), |_| false),
            Err(CaptureError::UnknownTaskState(_))
        ));
        let bad_field = Profile::from_toml("[tasks]\nfield = \"a: b\"").unwrap();
        assert!(matches!(
            plan(&bad_field, &capture(Kind::Task, "x"), |_| false),
            Err(CaptureError::BadTaskField(_))
        ));
        // A note ignores task settings.
        assert!(plan(&bad_state, &capture(Kind::Note, "x"), |_| false).is_ok());
    }

    #[test]
    fn normalizes_text_and_inbox_path() {
        let p = Profile::from_toml("[folders]\ninbox = \"./a//b/.\"").unwrap();
        let (path, content) = create(
            plan(
                &p,
                &capture(Kind::Note, "\u{feff}# Hi\rsecond\r\nthird"),
                |_| false,
            )
            .unwrap(),
        );
        assert_eq!(path, "a/b/20261202-hi/20261202-hi.md");
        assert!(content.contains("\n# Hi\n"), "{content}");
        assert!(content.contains("> # Hi\n> second\n> third\n"), "{content}");
        assert!(!content.contains('\r'), "{content}");
    }

    #[test]
    fn refuses_labels_that_break_the_callout() {
        let p = Profile::from_toml("[capture]\nnote_source = \"Quick\\n## Injected\"").unwrap();
        assert!(matches!(
            plan(&p, &capture(Kind::Note, "x"), |_| false),
            Err(CaptureError::Activity(ActivityError::BadLabel(_)))
        ));
        let mut c = capture(Kind::Note, "x");
        c.author = "A\n---";
        assert!(plan(&Profile::default(), &c, |_| false).is_err());
    }

    #[test]
    fn empty_inbox_setting_means_the_vault_root() {
        let p = Profile::from_toml("[folders]\ninbox = \"\"").unwrap();
        let (path, _) = create(plan(&p, &capture(Kind::Note, "Root"), |_| false).unwrap());
        assert_eq!(path, "20261202-root/20261202-root.md");
    }
}
