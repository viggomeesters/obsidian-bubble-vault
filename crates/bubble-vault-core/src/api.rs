//! Events for other plugins: the core of the plugin API
//! (`docs/plugin-api.md`). A caller names a day, a title and the wiki the
//! event goes in; the event is the one Add or a capture makes there, with
//! the caller's frontmatter merged in.

use crate::capture::{self, Capture, CaptureError, Extra, Kind};
use crate::date::DateTime;
use crate::frontmatter::{self, yaml_string};
use crate::profile::Profile;
use crate::rules::split;
use crate::writeset::Change;

/// `wiki_status` of an event that needs no wiki processing: it is never
/// pending (see [`crate::processed::pending`]) and gets no AI prompt.
pub const WIKI_SKIP: &str = "skip";

/// Frontmatter keys the event template and the wiki processing own; a
/// caller cannot set them, in any case (Obsidian ignores case in property names).
pub const OWN_KEYS: &[&str] = &[
    "type",
    "created",
    "event_date",
    "captured",
    "source",
    "cssclasses",
    "activity_contract",
    "wiki_status",
    // What marks an event as processed is the wiki processing's to write.
    "processed",
    "wiki_processed_on",
    "wiki_target",
    "updated",
];

/// A frontmatter value from a caller.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Number(f64),
    Bool(bool),
    List(Vec<Value>),
}

impl Value {
    /// The value as a YAML scalar or flow list on one line.
    pub fn yaml(&self) -> String {
        match self {
            Self::Text(t) => yaml_string(t),
            Self::Number(n) if n.fract() == 0.0 && n.abs() < 1e15 => format!("{}", *n as i64),
            Self::Number(n) => n.to_string(),
            Self::Bool(b) => b.to_string(),
            Self::List(items) => {
                frontmatter::flow_list(&items.iter().map(Value::yaml).collect::<Vec<_>>())
            }
        }
    }
}

/// A new event from a caller.
#[derive(Debug)]
pub struct NewEvent<'a> {
    pub title: &'a str,
    /// The wiki folder (or its folder note) the event goes in; empty for
    /// the inbox.
    pub parent: &'a str,
    /// The name after the date in the package name; `None` takes the slug
    /// of the title.
    pub name: Option<&'a str>,
    /// The event's day and the time of its first bubble.
    pub at: DateTime,
    pub author: &'a str,
    /// The `source` of the event and the label on its first bubble.
    pub source: &'a str,
    /// The vault's folder on disk, for the Finder button.
    pub base: Option<&'a str>,
    /// Frontmatter the caller adds or overrides (not [`OWN_KEYS`]).
    pub frontmatter: &'a [(String, Value)],
    /// The first bubble; `None` starts without an Activity.
    pub bubble: Option<&'a str>,
    /// `false` marks the event as needing no wiki processing ([`WIKI_SKIP`]).
    pub wiki: bool,
    /// Every vault file, for the shortest link to the owner.
    pub files: &'a [&'a str],
}

#[derive(Debug, PartialEq, Eq)]
pub enum ApiError {
    /// The parent is neither a dossier or contact wiki nor the inbox.
    NotAnOwner(String),
    /// A frontmatter key the caller may not set, or no plain key.
    BadKey(String),
    EmptyTitle,
    /// The package name has no letters or digits.
    BadName(String),
    Capture(CaptureError),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAnOwner(p) => write!(f, "{p} is no dossier or contact wiki, nor the inbox"),
            Self::BadKey(k) => write!(f, "the frontmatter key {k:?} cannot be set by a caller"),
            Self::EmptyTitle => write!(f, "an event needs a title"),
            Self::BadName(n) => write!(f, "the name {n:?} has no letters or digits"),
            Self::Capture(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ApiError {}

/// The folder the event goes in: an owner wiki's folder, or the inbox.
fn owner_folder(profile: &Profile, parent: &str) -> Result<Option<String>, ApiError> {
    let clean = parent.trim().trim_matches('/');
    let folder = clean.strip_suffix(".md").map_or(clean, |stem| {
        // `dossiers/x/x.md` names the folder `dossiers/x`.
        let (dir, name) = split(stem);
        if split(dir).1 == name { dir } else { stem }
    });
    let inbox = profile.folders.inbox.trim_matches('/');
    if folder.is_empty() || folder == inbox {
        return Ok(None);
    }
    let note = format!("{folder}/{}.md", split(folder).1);
    if crate::move_note::owner_wiki(profile, &note) {
        Ok(Some(folder.to_string()))
    } else {
        Err(ApiError::NotAnOwner(parent.to_string()))
    }
}

/// Plan the event: one [`Change::Create`] of its note. `taken` says
/// whether a vault-relative folder exists; a taken package name gets the
/// next free suffix (`-2`, `-3`, …), so nothing is ever overwritten.
pub fn plan_event(
    profile: &Profile,
    e: &NewEvent<'_>,
    taken: impl Fn(&str) -> bool,
) -> Result<Change, ApiError> {
    let title = e.title.trim();
    if title.is_empty() {
        return Err(ApiError::EmptyTitle);
    }
    for (key, _) in e.frontmatter {
        if !frontmatter::is_plain_key(key) || OWN_KEYS.iter().any(|k| k.eq_ignore_ascii_case(key)) {
            return Err(ApiError::BadKey(key.clone()));
        }
    }
    if let Some(name) = e.name
        && crate::slug::slugify(name).is_none()
    {
        return Err(ApiError::BadName(name.to_string()));
    }
    let owner = owner_folder(profile, e.parent)?;
    let parent = owner.as_deref().unwrap_or(&profile.folders.inbox);
    let bubble = e.bubble.filter(|b| !b.trim().is_empty());
    let capture = Capture {
        kind: Kind::Note,
        text: bubble.unwrap_or(""),
        at: e.at,
        author: e.author,
        base: e.base,
        title: Some(title),
        owner: None,
    };
    let mut lines = Vec::new();
    if !e.wiki {
        lines.push(format!("wiki_status: {}", yaml_string(WIKI_SKIP)));
    }
    let extra = Extra {
        frontmatter: &lines,
        fallback_slug: Some("event"),
        slug: e.name,
        heading: None,
        no_bubble: bubble.is_none(),
    };
    let change = capture::plan_with(profile, &capture, parent, e.source, &extra, taken)
        .map_err(ApiError::Capture)?;
    let Change::Create { path, mut content } = change else {
        unreachable!("plan_with plans a Create");
    };
    if owner.is_some() {
        let package = path.rsplit_once('/').map_or("", |(d, _)| d);
        let link = crate::template::owner_link(profile, package, Some(e.files));
        content = crate::move_note::set_event_owner(&content, &link, None);
    }
    for (key, value) in e.frontmatter {
        content = frontmatter::set(&content, key, Some(&value.yaml()))
            .map_err(|_| ApiError::BadKey(key.clone()))?;
    }
    Ok(Change::Create { path, content })
}

/// The note path [`plan_event`] would create now.
pub fn event_path(
    profile: &Profile,
    e: &NewEvent<'_>,
    taken: impl Fn(&str) -> bool,
) -> Result<String, ApiError> {
    plan_event(profile, e, taken).map(|c| c.target().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event<'a>(fm: &'a [(String, Value)]) -> NewEvent<'a> {
        NewEvent {
            title: "Headache day 2026-12-13",
            parent: "dossiers/health",
            name: Some("headache-day"),
            at: DateTime::parse("2026-12-13T08:30").unwrap(),
            author: "Alex",
            source: "Headache Diary",
            base: None,
            frontmatter: fm,
            bubble: None,
            wiki: false,
            files: &["dossiers/health/health.md"],
        }
    }

    fn created(c: Change) -> (String, String) {
        match c {
            Change::Create { path, content } => (path, content),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_event_in_a_wiki_with_caller_frontmatter() {
        let p = Profile::default();
        let fm = [
            ("category".to_string(), Value::Text("headache-day".into())),
            ("pain".to_string(), Value::Number(3.0)),
            ("aura".to_string(), Value::Bool(false)),
            (
                "triggers".to_string(),
                Value::List(vec![
                    Value::Text("sleep".into()),
                    Value::Text("stress".into()),
                ]),
            ),
        ];
        let (path, content) = created(plan_event(&p, &event(&fm), |_| false).unwrap());
        assert_eq!(
            path,
            "dossiers/health/20261213-headache-day/20261213-headache-day.md"
        );
        for line in [
            "type: note\n",
            "category: \"headache-day\"\n",
            "event_date: 2026-12-13\n",
            "source: \"Headache Diary\"\n",
            "wiki_status: \"skip\"\n",
            "pain: 3\n",
            "aura: false\n",
            "triggers: [\"sleep\", \"stress\"]\n",
            "# Headache day 2026-12-13\n",
            "> [!event-owner]\n> **[[health]]**\n",
        ] {
            assert!(content.contains(line), "{line:?} in {content}");
        }
        assert!(!content.contains("## Activity"), "{content}");
        assert_eq!(content.matches("category:").count(), 1, "{content}");
    }

    #[test]
    fn a_first_bubble_and_wiki_processing() {
        let p = Profile::default();
        let mut e = event(&[]);
        e.bubble = Some("Woke up with a headache");
        e.wiki = true;
        let (_, content) = created(plan_event(&p, &e, |_| false).unwrap());
        assert!(!content.contains("wiki_status"), "{content}");
        assert!(content.contains("> Woke up with a headache\n"), "{content}");
        assert!(
            content.contains("*08:30 · Alex · Headache Diary*"),
            "{content}"
        );
    }

    #[test]
    fn a_taken_name_gets_a_suffix_and_the_path_matches() {
        let p = Profile::default();
        let e = event(&[]);
        let taken = |f: &str| f == "dossiers/health/20261213-headache-day";
        let path = event_path(&p, &e, taken).unwrap();
        assert_eq!(
            path,
            "dossiers/health/20261213-headache-day-2/20261213-headache-day-2.md"
        );
        assert_eq!(plan_event(&p, &e, taken).unwrap().target(), path);
    }

    #[test]
    fn parents_keys_and_titles_are_checked() {
        let p = Profile::default();
        let mut e = event(&[]);
        e.parent = "dossiers/health/health.md";
        assert!(plan_event(&p, &e, |_| false).is_ok());
        e.parent = "";
        let (path, _) = created(plan_event(&p, &e, |_| false).unwrap());
        assert!(path.starts_with("inbox/20261213-headache-day/"), "{path}");
        e.parent = "dossiers/health/20261201-x/kitchen";
        assert_eq!(
            plan_event(&p, &e, |_| false),
            Err(ApiError::NotAnOwner(
                "dossiers/health/20261201-x/kitchen".into()
            ))
        );
        let fm = [("type".to_string(), Value::Text("task".into()))];
        let e = event(&fm);
        assert_eq!(
            plan_event(&p, &e, |_| false),
            Err(ApiError::BadKey("type".into()))
        );
        let mut e = event(&[]);
        e.title = " ";
        assert_eq!(plan_event(&p, &e, |_| false), Err(ApiError::EmptyTitle));
        for key in [
            "Type",
            "WIKI_STATUS",
            "processed",
            "wiki_processed_on",
            "updated",
        ] {
            let fm = [(key.to_string(), Value::Text("x".into()))];
            assert_eq!(
                plan_event(&p, &event(&fm), |_| false),
                Err(ApiError::BadKey(key.into()))
            );
        }
        let mut e = event(&[]);
        e.name = Some("!!!");
        assert_eq!(
            plan_event(&p, &e, |_| false),
            Err(ApiError::BadName("!!!".into()))
        );
    }
}
