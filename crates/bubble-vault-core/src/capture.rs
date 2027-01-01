//! Quick Note and Quick Task: a new event package in the inbox whose first
//! Activity bubble holds the captured text.

use crate::activity::{ActivityError, Bubble, Speaker, add_bubble};
use crate::date::DateTime;
use crate::profile::Profile;
use crate::rules::layout::is_wiki;
use crate::slug::slugify;
use crate::task::STATUS_SOURCE;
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
    /// The title; `None` takes the first line of the text.
    pub title: Option<&'a str>,
    /// The `category` of the wiki the capture goes in, if any.
    pub owner: Option<&'a str>,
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

/// The wiki folder a capture made while the note `from` is open goes in:
/// that wiki, or the wiki around an event or loose note; `None` (the inbox)
/// for anything else. Anything inside an event package, its subfolders
/// included, belongs to the wiki around that package.
pub fn owner(profile: &Profile, from: &str) -> Option<String> {
    let parent = crate::task::task_parent(from);
    let folder = crate::rules::layout::above_event_package(&parent);
    let (_, name) = crate::rules::split(folder);
    let note = format!("{folder}/{name}.md");
    (!name.is_empty() && is_wiki(profile, &note)).then(|| folder.to_string())
}

/// The `category` of the wiki a note in `from` belongs to (see [`owner`]),
/// with `read` giving a note's text.
pub fn owner_category<'t>(
    profile: &Profile,
    from: &str,
    read: impl Fn(&str) -> Option<&'t str>,
) -> Option<String> {
    let folder = owner(profile, from)?;
    let (_, name) = crate::rules::split(&folder);
    crate::frontmatter::get(read(&format!("{folder}/{name}.md"))?, "category")
}

/// Plan a capture made while the note `from` is open: in its wiki (see
/// [`owner`]), else in the inbox.
pub fn plan_from(
    profile: &Profile,
    capture: &Capture<'_>,
    from: Option<&str>,
    taken: impl Fn(&str) -> bool,
) -> Result<Change, CaptureError> {
    let Some(folder) = from.and_then(|f| owner(profile, f)) else {
        return plan(profile, capture, taken);
    };
    let source = match capture.kind {
        Kind::Note => &profile.capture.note_source,
        Kind::Task => &profile.capture.task_source,
    };
    plan_in(profile, capture, &folder, source, taken)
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
    plan_with(profile, capture, parent, source, &Extra::default(), taken)
}

/// What a capture adds to the plain event: more frontmatter lines (already
/// rendered as `key: value`) and the slug used when the title gives none.
#[derive(Debug, Default)]
pub(crate) struct Extra<'a> {
    pub frontmatter: &'a [String],
    pub fallback_slug: Option<&'a str>,
    /// The name after the date in the package name, instead of the title's slug.
    pub slug: Option<&'a str>,
    /// The whole `# ` heading, instead of the title cut to its maximum.
    pub heading: Option<&'a str>,
    /// No first bubble: the event starts without an Activity.
    pub no_bubble: bool,
}

/// [`plan_in`] with [`Extra`] frontmatter and fallback slug.
pub(crate) fn plan_with(
    profile: &Profile,
    capture: &Capture<'_>,
    parent: &str,
    source: &str,
    extra: &Extra<'_>,
    taken: impl Fn(&str) -> bool,
) -> Result<Change, CaptureError> {
    // Drop a byte-order mark and turn CRLF and lone CR into LF.
    let text = capture
        .text
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    if text.trim().is_empty() && !extra.no_bubble {
        return Err(CaptureError::EmptyText);
    }
    let title = match capture.title {
        Some(given) if !given.trim().is_empty() => self::title(given),
        _ => title(&text),
    };
    let status = match capture.kind {
        Kind::Note => None,
        Kind::Task => Some(task_status(profile)?),
    };

    let slug = extra
        .slug
        .and_then(slugify)
        .or_else(|| slugify(&title))
        .map(|s| shorten(&s))
        .unwrap_or_else(|| {
            extra
                .fallback_slug
                .unwrap_or(capture.kind.as_str())
                .to_string()
        });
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

    let heading = match extra.heading {
        Some(heading) => heading,
        None if title.is_empty() => capture.kind.as_str(),
        None => &title,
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
            owner: capture.owner,
            extra: extra.frontmatter,
            base: capture.base,
        },
    );

    // A task by an agent shows the agent as its writer. A note keeps the
    // human bubble it always had, also from another plugin.
    let speaker = match capture.kind {
        Kind::Task => Speaker::of(profile, capture.author),
        Kind::Note => Speaker::Human,
    };
    let bubble = Bubble {
        at: capture.at,
        speaker,
        author: capture.author,
        source,
        text: &text,
    };
    if extra.no_bubble {
        return Ok(Change::Create {
            path: format!("{}/{name}.md", folder(&name)),
            content: header,
        });
    }
    let mut content = add_bubble(profile, &header, &bubble).map_err(CaptureError::Activity)?;
    // A task shows its status in the Activity too, as the Status button does.
    if let Some((_, label)) = status {
        let status = Bubble {
            at: capture.at,
            speaker,
            author: capture.author,
            source: STATUS_SOURCE,
            text: &format!("Status: {label}"),
        };
        content = add_bubble(profile, &content, &status).map_err(CaptureError::Activity)?;
    }
    Ok(Change::Create {
        path: format!("{}/{name}.md", folder(&name)),
        content,
    })
}

/// Source label of the bubble a placed capture gets (see [`Placement`]).
pub const PLACE_SOURCE: &str = "Capture route";

/// Where a capture is placed and why: an owner chosen up front (`--into`)
/// or by [`crate::route::decide`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Placement<'a> {
    /// The owner wiki folder; `None` keeps the capture in the inbox.
    pub owner: Option<&'a str>,
    /// Why it goes there, written as `route_reason`.
    pub reason: Option<&'a str>,
    /// For a capture left in the inbox: the likeliest owner folder, written
    /// as `suggested_owner` (ready for `bvault assign --to`).
    pub suggested: Option<&'a str>,
    /// Who placed it: written as `placed_by`, with an Activity bubble that
    /// says where and why.
    pub placed_by: Option<&'a str>,
    /// Every vault file, for the shortest unique link to the owner.
    pub files: &'a [&'a str],
}

/// Plan a capture placed with an owner (or in the inbox), with the
/// placement written to the frontmatter and, with `placed_by`, to the
/// Activity. The owner link is the one Assign to dossier writes.
pub fn plan_placed(
    profile: &Profile,
    capture: &Capture<'_>,
    placement: &Placement<'_>,
    taken: impl Fn(&str) -> bool,
) -> Result<Change, CaptureError> {
    use crate::frontmatter::yaml_string;
    let mut extra = Vec::new();
    if let Some(reason) = placement.reason {
        extra.push(format!("route_reason: {}", yaml_string(reason)));
    }
    if let Some(suggested) = placement.suggested {
        extra.push(format!("suggested_owner: {}", yaml_string(suggested)));
    }
    if let Some(by) = placement.placed_by {
        extra.push(format!("placed_by: {}", yaml_string(by)));
    }
    let source = match capture.kind {
        Kind::Note => &profile.capture.note_source,
        Kind::Task => &profile.capture.task_source,
    };
    let parent = placement.owner.unwrap_or(&profile.folders.inbox);
    let extra = Extra {
        frontmatter: &extra,
        fallback_slug: None,
        ..Extra::default()
    };
    let change = plan_with(profile, capture, parent, source, &extra, taken)?;
    let Change::Create { path, mut content } = change else {
        unreachable!("plan_with plans a Create");
    };
    // The package's owner (wiki or inbox), linked as Assign to dossier does.
    let package = path.rsplit_once('/').map_or("", |(d, _)| d);
    let link = template::owner_link(profile, package, Some(placement.files));
    if placement.owner.is_some() {
        content = crate::move_note::set_event_owner(&content, &link, None);
    }
    if let Some(by) = placement.placed_by {
        let nl = profile.locale == crate::profile::Locale::Nl;
        let mut text = if nl {
            format!("Geplaatst in [[{link}]] door {by}")
        } else {
            format!("Placed in [[{link}]] by {by}")
        };
        if let Some(reason) = placement.reason {
            text.push_str(&format!(": {reason}"));
        }
        if let Some(suggested) = placement.suggested {
            text.push_str(&if nl {
                format!(" (voorstel: {suggested})")
            } else {
                format!(" (suggested: {suggested})")
            });
        }
        let bubble = Bubble {
            at: capture.at,
            speaker: Speaker::Assistant,
            author: by,
            source: PLACE_SOURCE,
            text: &text,
        };
        content = add_bubble(profile, &content, &bubble).map_err(CaptureError::Activity)?;
    }
    Ok(Change::Create { path, content })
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
            title: None,
            owner: None,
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
            "---\ntype: note\ncategory: \"source\"\ncreated: 2026-12-02\nevent_date: 2026-12-02\ncaptured: \"2026-12-02T14:05\"\nsource: \"Quick Note\"\ncssclasses: [vault-navigation, vault-dashboard, vault-event, vault-event-v1-1, vault-event-compact]\nactivity_contract: \"provenance-v1\"\n---\n\n# Call supplier\n\n> [!navigation|shortcuts]\n> - [[inbox/inbox|Back]]\n> - [Finder](file:///vault/inbox/20261202-call-supplier)\n\n> [!event-owner]\n> **[[inbox]]**\n\n## Activity\n\n> [!activity-day|2026-12-02] Wednesday 2 December 2026\n\n> [!activity-message|human] Alex\n> Call supplier\n> Delivery moves to Friday.\n>\n> *14:05 · Alex · Quick Note*\n"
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
                // A capture lands in the inbox: it has no dossier until
                // Assign to dossier gives it one.
                let found: Vec<_> =
                    crate::rules::findings_for(&profile, &[(&path, &content)], base)
                        .into_iter()
                        .filter(|f| f.rule != crate::rules::events::UNASSIGNED)
                        .collect();
                assert!(found.is_empty(), "{kind:?} {base:?}: {found:#?}\n{content}");
            }
        }
    }

    #[test]
    fn quick_task_shows_its_status_right_after_the_first_bubble() {
        let p = Profile {
            author: "Alex".into(),
            ..Profile::default()
        };
        let (_, note) = create(plan(&p, &capture(Kind::Note, "Call"), |_| false).unwrap());
        assert!(!note.contains("Task status"), "{note}");
        assert!(!note.contains("status:"), "{note}");
        let (_, task) = create(plan(&p, &capture(Kind::Task, "Call"), |_| false).unwrap());
        assert!(
            task.ends_with(
                "> Call\n>\n> *14:05 · Alex · Quick Task*\n\n> [!activity-message|human] Alex\n> Status: 🔴 to-do\n>\n> *14:05 · Alex · Task status*\n"
            ),
            "{task}"
        );
    }

    #[test]
    fn capture_from_a_wiki_goes_to_that_wiki() {
        let p = Profile::default();
        assert_eq!(
            owner(&p, "dossiers/house/house.md").as_deref(),
            Some("dossiers/house")
        );
        assert_eq!(
            owner(&p, "dossiers/house/20261201-x/20261201-x.md").as_deref(),
            Some("dossiers/house")
        );
        assert_eq!(owner(&p, "dossiers/dossiers.md"), None);
        assert_eq!(owner(&p, "inbox/20261201-x/20261201-x.md"), None);
        let mut c = capture(Kind::Task, "Call");
        c.owner = Some("dossier");
        let (path, content) =
            create(plan_from(&p, &c, Some("dossiers/house/house.md"), |_| false).unwrap());
        assert_eq!(path, "dossiers/house/20261202-call/20261202-call.md");
        assert!(
            content.contains("category: \"dossier-task\"\n"),
            "{content}"
        );
        assert!(
            content.contains("> - [[dossiers/house/house|Back]]\n"),
            "{content}"
        );
        let found = crate::rules::findings_for(&p, &[(&path, &content)], None);
        assert!(found.is_empty(), "{found:#?}\n{content}");
        let (path, _) = create(plan_from(&p, &c, Some("dossiers/dossiers.md"), |_| false).unwrap());
        assert!(path.starts_with("inbox/"), "{path}");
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

    #[test]
    fn placed_capture_goes_to_its_owner_with_reason_and_bubble() {
        let p = Profile::default();
        let files = [
            "dossiers/gardening/gardening.md",
            "contacts/people/alex-example/alex-example.md",
        ];
        for kind in [Kind::Note, Kind::Task] {
            let mut c = capture(kind, "Buy seeds");
            c.owner = Some("dossier");
            let placement = Placement {
                owner: Some("dossiers/gardening"),
                reason: Some("the text names dossiers/gardening"),
                placed_by: Some("Sorter"),
                files: &files,
                ..Placement::default()
            };
            let (path, content) = create(plan_placed(&p, &c, &placement, |_| false).unwrap());
            assert_eq!(
                path,
                "dossiers/gardening/20261202-buy-seeds/20261202-buy-seeds.md"
            );
            assert!(content.contains("> **[[gardening]]**\n"), "{content}");
            assert!(
                content.contains("route_reason: \"the text names dossiers/gardening\"\n"),
                "{content}"
            );
            assert!(content.contains("placed_by: \"Sorter\"\n"), "{content}");
            assert!(!content.contains("suggested_owner"), "{content}");
            assert!(
                content.contains(
                    "> Placed in [[gardening]] by Sorter: the text names dossiers/gardening\n"
                ),
                "{content}"
            );
            assert!(content.contains("Sorter · Capture route*"), "{content}");
            let found = crate::rules::findings_for(&p, &[(&path, &content)], None);
            assert!(found.is_empty(), "{kind:?}: {found:#?}\n{content}");
        }
    }

    #[test]
    fn placed_capture_links_an_ambiguous_owner_by_path() {
        let p = Profile::default();
        let files = [
            "dossiers/garden/garden.md",
            "contacts/companies/garden/garden.md",
        ];
        let placement = Placement {
            owner: Some("dossiers/garden"),
            files: &files,
            ..Placement::default()
        };
        let (_, content) =
            create(plan_placed(&p, &capture(Kind::Note, "Seeds"), &placement, |_| false).unwrap());
        assert!(
            content.contains("> **[[dossiers/garden/garden]]**\n"),
            "{content}"
        );
        assert!(!content.contains("placed_by"), "{content}");
        assert!(!content.contains("route_reason"), "{content}");
    }

    #[test]
    fn placed_capture_without_owner_stays_in_the_inbox_with_a_suggestion() {
        let p = Profile::default();
        let placement = Placement {
            reason: Some("the text names several owners"),
            suggested: Some("dossiers/gardening"),
            placed_by: Some("Sorter"),
            files: &[],
            ..Placement::default()
        };
        let (path, content) =
            create(plan_placed(&p, &capture(Kind::Note, "Seeds"), &placement, |_| false).unwrap());
        assert_eq!(path, "inbox/20261202-seeds/20261202-seeds.md");
        assert!(content.contains("> **[[inbox]]**\n"), "{content}");
        assert!(
            content.contains("suggested_owner: \"dossiers/gardening\"\n"),
            "{content}"
        );
        assert!(
            content.contains(
                "> Placed in [[inbox]] by Sorter: the text names several owners (suggested: dossiers/gardening)\n"
            ),
            "{content}"
        );
        let found: Vec<_> = crate::rules::findings_for(&p, &[(&path, &content)], None)
            .into_iter()
            .filter(|f| f.rule != crate::rules::events::UNASSIGNED)
            .collect();
        assert!(found.is_empty(), "{found:#?}\n{content}");
    }

    #[test]
    fn placed_bubble_follows_the_locale() {
        let p = Profile::from_toml("locale = \"nl\"").unwrap();
        let files = ["dossiers/gardening/gardening.md"];
        let placement = Placement {
            owner: Some("dossiers/gardening"),
            placed_by: Some("Sorter"),
            files: &files,
            ..Placement::default()
        };
        let (_, content) =
            create(plan_placed(&p, &capture(Kind::Note, "Zaad"), &placement, |_| false).unwrap());
        assert!(
            content.contains("> Geplaatst in [[gardening]] door Sorter\n"),
            "{content}"
        );
    }

    #[test]
    fn capture_inside_an_event_package_goes_to_the_wiki_around_it() {
        let p = Profile::default();
        for from in [
            "dossiers/house/20261129-interior/16-kitchen/16-kitchen.md",
            "dossiers/house/20261129-interior/16-kitchen/offer.md",
            "dossiers/house/20261129-interior/16-kitchen/20261201-tiles/20261201-tiles.md",
        ] {
            assert_eq!(owner(&p, from).as_deref(), Some("dossiers/house"), "{from}");
        }
        let read = |path: &str| {
            (path == "dossiers/house/20261129-interior/16-kitchen/16-kitchen.md")
                .then_some("---\ncategory: \"kitchen\"\n---\n")
                .or((path == "dossiers/house/house.md")
                    .then_some("---\ncategory: \"house\"\n---\n"))
        };
        assert_eq!(
            owner_category(
                &p,
                "dossiers/house/20261129-interior/16-kitchen/offer.md",
                read
            )
            .as_deref(),
            Some("house")
        );
        assert_eq!(
            owner(&p, "inbox/20261129-interior/16-kitchen/16-kitchen.md"),
            None
        );
    }
}
