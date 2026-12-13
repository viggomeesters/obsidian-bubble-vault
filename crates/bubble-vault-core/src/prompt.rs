//! The AI prompt: a ready-made instruction for an agent to process the
//! unprocessed events of a wiki, or one event, into that wiki. An event is
//! processed once its frontmatter has `processed: YYYY-MM-DD`. Nothing here
//! runs an agent; the plugin copies the text and `bvault prompt` prints it.

use crate::frontmatter;
use crate::links::link_to;
use crate::profile::Profile;
use crate::rules::layout::{NoteKind, note_kind};
use crate::rules::{EntryKind, Snapshot, join, split};

/// The default prompt for a wiki.
pub const WIKI_PROMPT: &str = "Wiki: {wiki}

Unprocessed events:
{events}

Process the unprocessed events under this dossier and add new information to this wiki. Cite every addition with a [[link]] to its event. Set `processed: {today}` in each event you processed. Change nothing else.
";

/// The default prompt for one event.
pub const EVENT_PROMPT: &str = "Event: {note}
Wiki: {wiki}

Process this note and add new information to the wiki. Cite it with a link to this event. Set `processed: {today}`.
";

/// The default prompt for one task, copied from the task cockpit.
pub const TASK_PROMPT: &str = "Let's pick up this task together.

Task: {note}
Dossier: {wiki}

Read the task note and the dossier wiki, including the bubbles under Activity and the notes they link to. Find out whether the situation is still current: what is done, what is still open and what has changed since. Then propose the next concrete steps and ask which one to start with. Change nothing until I agree.
";

const PLACEHOLDERS: [&str; 4] = ["note", "wiki", "events", "today"];

/// The `{name}` placeholders in `template`, with their byte ranges. Braces
/// around anything other than a lowercase name are plain text.
fn placeholders(template: &str) -> Vec<(usize, usize, &str)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(open) = template[from..].find('{').map(|i| from + i) {
        let rest = &template[open + 1..];
        let len = rest
            .find(|c: char| !(c.is_ascii_lowercase() || c == '_'))
            .unwrap_or(rest.len());
        if len > 0 && rest[len..].starts_with('}') {
            out.push((open, open + len + 2, &rest[..len]));
            from = open + len + 2;
        } else {
            from = open + 1;
        }
    }
    out
}

/// A prompt template is valid when it is not empty and uses only the known
/// placeholders.
pub fn check_template(template: &str) -> Result<(), String> {
    if template.trim().is_empty() {
        return Err("the prompt cannot be empty".into());
    }
    match placeholders(template)
        .into_iter()
        .find(|(_, _, name)| !PLACEHOLDERS.contains(name))
    {
        Some((_, _, name)) => Err(format!(
            "unknown placeholder {{{name}}}; use {{note}}, {{wiki}}, {{events}} or {{today}}"
        )),
        None => Ok(()),
    }
}

/// Fill the placeholders in one pass, so a value is never filled again.
fn render(template: &str, value: impl Fn(&str) -> String) -> String {
    let mut out = String::new();
    let mut last = 0;
    for (start, end, name) in placeholders(template) {
        out.push_str(&template[last..start]);
        out.push_str(&value(name));
        last = end;
    }
    out.push_str(&template[last..]);
    out
}

#[derive(Debug, PartialEq, Eq)]
pub enum PromptError {
    /// Not a wiki or an event (a navigation page, a plain note).
    NotWikiOrEvent(String),
    /// The event has no wiki above it.
    NoWiki(String),
    /// Nothing to process.
    NothingToProcess(String),
}

impl std::fmt::Display for PromptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotWikiOrEvent(p) => write!(f, "{p} is not a wiki or an event"),
            Self::NoWiki(p) => write!(f, "{p} has no wiki above it"),
            Self::NothingToProcess(p) => write!(f, "no unprocessed events for {p}"),
        }
    }
}

impl std::error::Error for PromptError {}

#[derive(Debug, PartialEq, Eq)]
pub struct Prompt {
    pub text: String,
    /// The wiki the prompt writes to.
    pub wiki: String,
    /// The unprocessed events it covers.
    pub events: Vec<String>,
}

/// True when `text` records that the event was processed.
pub fn is_processed(text: &str) -> bool {
    frontmatter::get(text, "processed").is_some_and(|v| !v.trim().is_empty())
}

/// The nearest wiki above the folder note `note`, not counting itself. A
/// folder without its folder note is passed over.
fn wiki_above(profile: &Profile, snapshot: &Snapshot, note: &str) -> Option<String> {
    let mut folder = split(split(note).0).0;
    while !folder.is_empty() {
        let candidate = join(folder, &format!("{}.md", split(folder).1));
        let exists = snapshot
            .entries
            .iter()
            .any(|e| e.kind == EntryKind::File && e.path == candidate);
        if exists && note_kind(profile, &candidate) == Some(NoteKind::Wiki) {
            return Some(candidate);
        }
        folder = split(folder).0;
    }
    None
}

/// Build the prompt for `note`, a wiki or an event. The snapshot needs the
/// text of the events concerned; `snapshot.base` makes the paths absolute.
pub fn build(profile: &Profile, snapshot: &Snapshot, note: &str) -> Result<Prompt, PromptError> {
    let full = |path: &str| match &snapshot.base {
        Some(base) => format!("{}/{path}", base.trim_end_matches(['/', '\\'])),
        None => path.to_string(),
    };
    let unprocessed = |path: &str| snapshot.notes.get(path).is_none_or(|t| !is_processed(t));
    let (wiki, events, template) = match note_kind(profile, note) {
        Some(NoteKind::Wiki) => {
            let mut events: Vec<String> = snapshot
                .entries
                .iter()
                .filter(|e| e.kind == EntryKind::File)
                .map(|e| e.path.as_str())
                .filter(|p| {
                    note_kind(profile, p) == Some(NoteKind::Event)
                        && wiki_above(profile, snapshot, p).as_deref() == Some(note)
                        && unprocessed(p)
                })
                .map(str::to_string)
                .collect();
            events.sort();
            (note.to_string(), events, &profile.ai.wiki_prompt)
        }
        Some(NoteKind::Event) => {
            let wiki = wiki_above(profile, snapshot, note)
                .ok_or_else(|| PromptError::NoWiki(note.into()))?;
            let events = if unprocessed(note) {
                vec![note.to_string()]
            } else {
                Vec::new()
            };
            (wiki, events, &profile.ai.event_prompt)
        }
        _ => return Err(PromptError::NotWikiOrEvent(note.into())),
    };
    if events.is_empty() {
        return Err(PromptError::NothingToProcess(note.into()));
    }
    let files: Vec<&str> = snapshot
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .map(|e| e.path.as_str())
        .collect();
    let list = events
        .iter()
        .map(|e| format!("- {} ([[{}]])", full(e), link_to(&files, e)))
        .collect::<Vec<_>>()
        .join("\n");
    let text = render(template, |name| match name {
        "note" => full(note),
        "wiki" => full(&wiki),
        "events" => list.clone(),
        "today" => snapshot.today.to_string(),
        other => format!("{{{other}}}"),
    });
    Ok(Prompt { text, wiki, events })
}

/// The prompt for the task `note` in the wiki `wiki` (`None`: the inbox),
/// with absolute paths under `base` when given.
pub fn task(
    profile: &Profile,
    base: Option<&str>,
    note: &str,
    wiki: Option<&str>,
    today: &str,
) -> String {
    let full = |path: &str| match base {
        Some(base) if !base.is_empty() => format!("{}/{path}", base.trim_end_matches(['/', '\\'])),
        _ => path.to_string(),
    };
    render(&profile.ai.task_prompt, |name| match name {
        "note" => full(note),
        "wiki" => wiki.map_or_else(|| "none (inbox)".to_string(), full),
        "today" => today.to_string(),
        "events" => String::new(),
        other => format!("{{{other}}}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Entry;

    const WIKI: &str = "dossiers/house/house.md";
    const E1: &str = "dossiers/house/20261201-offer/20261201-offer.md";
    const E2: &str = "dossiers/house/20261202-call/20261202-call.md";
    const E3: &str = "dossiers/house/20261130-done/20261130-done.md";
    const SUB: &str = "dossiers/house/roof/20261203-quote/20261203-quote.md";

    fn snap(events: &[(&str, &str)]) -> Snapshot {
        let mut paths = vec![
            "dossiers",
            "dossiers/house",
            "dossiers/house/roof",
            WIKI,
            "dossiers/house/roof/roof.md",
        ];
        paths.extend(events.iter().map(|(p, _)| *p));
        Snapshot {
            entries: paths
                .iter()
                .map(|p| Entry {
                    path: (*p).into(),
                    kind: if p.ends_with(".md") {
                        EntryKind::File
                    } else {
                        EntryKind::Folder
                    },
                })
                .collect(),
            notes: events
                .iter()
                .map(|(p, t)| (p.to_string(), t.to_string()))
                .collect(),
            today: crate::date::Date::parse("2026-12-02").unwrap(),
            base: Some("/vault".into()),
            time: None,
            snippets: Default::default(),
            bases: Default::default(),
            peers: Default::default(),
        }
    }

    #[test]
    fn a_wiki_without_unprocessed_events_gets_no_prompt() {
        let p = Profile::default();
        assert_eq!(
            build(&p, &snap(&[]), WIKI),
            Err(PromptError::NothingToProcess(WIKI.into()))
        );
        let done = snap(&[(E3, "---\nprocessed: 2026-12-01\n---\n")]);
        assert_eq!(
            build(&p, &done, WIKI),
            Err(PromptError::NothingToProcess(WIKI.into()))
        );
    }

    #[test]
    fn a_wiki_with_one_event() {
        let prompt = build(&Profile::default(), &snap(&[(E1, "# Offer\n")]), WIKI).unwrap();
        assert_eq!(prompt.events, [E1]);
        assert_eq!(
            prompt.text,
            "Wiki: /vault/dossiers/house/house.md\n\nUnprocessed events:\n\
             - /vault/dossiers/house/20261201-offer/20261201-offer.md ([[20261201-offer]])\n\n\
             Process the unprocessed events under this dossier and add new information to this wiki. \
             Cite every addition with a [[link]] to its event. Set `processed: 2026-12-02` in each \
             event you processed. Change nothing else.\n"
        );
    }

    #[test]
    fn a_wiki_with_more_events_lists_only_its_unprocessed_ones() {
        let s = snap(&[
            (E2, "# Call\n"),
            (E1, "---\nprocessed:\n---\n"),
            (E3, "---\nprocessed: 2026-12-01\n---\n"),
            (SUB, "# Quote\n"),
        ]);
        let prompt = build(&Profile::default(), &s, WIKI).unwrap();
        // Processed events and those of the roof wiki below are left out.
        assert_eq!(prompt.events, [E1, E2]);
        assert!(prompt.text.contains("([[20261201-offer]])\n- /vault/"));
        let roof = build(&Profile::default(), &s, "dossiers/house/roof/roof.md").unwrap();
        assert_eq!(roof.events, [SUB]);
    }

    #[test]
    fn an_event_names_its_wiki() {
        let s = snap(&[(SUB, "# Quote\n")]);
        let prompt = build(&Profile::default(), &s, SUB).unwrap();
        assert_eq!(prompt.wiki, "dossiers/house/roof/roof.md");
        assert!(prompt.text.starts_with(
            "Event: /vault/dossiers/house/roof/20261203-quote/20261203-quote.md\nWiki: /vault/dossiers/house/roof/roof.md\n"
        ));
        assert!(prompt.text.contains("Set `processed: 2026-12-02`."));
    }

    #[test]
    fn an_event_without_a_dossier_or_a_navigation_page_gets_no_prompt() {
        let p = Profile::default();
        let loose = "inbox/20261202-idea/20261202-idea.md";
        let mut s = snap(&[(loose, "# Idea\n")]);
        assert_eq!(build(&p, &s, loose), Err(PromptError::NoWiki(loose.into())));
        assert_eq!(
            build(&p, &s, "dossiers/dossiers.md"),
            Err(PromptError::NotWikiOrEvent("dossiers/dossiers.md".into()))
        );
        // A processed event has nothing left to process.
        s.notes
            .insert(SUB.into(), "---\nprocessed: 2026-12-01\n---\n".into());
        assert_eq!(
            build(&p, &s, SUB),
            Err(PromptError::NothingToProcess(SUB.into()))
        );
    }

    #[test]
    fn a_folder_without_its_note_is_passed_over() {
        let deep = "dossiers/house/loose/20261204-x/20261204-x.md";
        let s = snap(&[(deep, "# X\n")]);
        let p = Profile::default();
        assert_eq!(build(&p, &s, deep).unwrap().wiki, WIKI);
        assert_eq!(build(&p, &s, WIKI).unwrap().events, [deep]);
    }

    #[test]
    fn raw_packages_are_not_events() {
        let p = Profile::from_toml("[layers]\nraw = \"raw\"\n").unwrap();
        let raw = "dossiers/house/raw/20261201-mail/20261201-mail.md";
        let s = snap(&[(raw, "# Mail\n")]);
        assert_eq!(
            build(&p, &s, raw),
            Err(PromptError::NotWikiOrEvent(raw.into()))
        );
        assert_eq!(
            build(&p, &s, WIKI),
            Err(PromptError::NothingToProcess(WIKI.into()))
        );
    }

    #[test]
    fn templates_are_checked_and_filled_once() {
        assert!(check_template(WIKI_PROMPT).is_ok());
        assert!(check_template(EVENT_PROMPT).is_ok());
        assert!(check_template("Use {wikki}").is_err());
        assert!(check_template("  ").is_err());
        assert!(check_template("JSON {\"a\": 1} and {Note} stay").is_ok());
        assert!(Profile::from_toml("[ai]\nevent_prompt = \"{x}\"\n").is_err());
        let p =
            Profile::from_toml("[ai]\nevent_prompt = \"{note} for {wiki} on {today}\"\n").unwrap();
        let s = snap(&[(E1, "# {wiki}\n")]);
        assert_eq!(
            build(&p, &s, E1).unwrap().text,
            "/vault/dossiers/house/20261201-offer/20261201-offer.md for /vault/dossiers/house/house.md on 2026-12-02"
        );
    }

    #[test]
    fn task_prompt_names_the_task_and_its_dossier_by_absolute_path() {
        let p = Profile::default();
        let text = task(
            &p,
            Some("/v/"),
            "dossiers/house/20261201-fix/20261201-fix.md",
            Some(WIKI),
            "2026-12-13",
        );
        assert!(text.contains("Task: /v/dossiers/house/20261201-fix/20261201-fix.md"));
        assert!(text.contains("Dossier: /v/dossiers/house/house.md"));
        let inbox = task(&p, None, "inbox/x/x.md", None, "2026-12-13");
        assert!(inbox.contains("Task: inbox/x/x.md") && inbox.contains("Dossier: none (inbox)"));
        let own = Profile::from_toml("[ai]\ntask_prompt = \"Do {note} by {today}\"\n").unwrap();
        assert_eq!(
            task(&own, None, "a.md", None, "2026-12-13"),
            "Do a.md by 2026-12-13"
        );
    }
}
