//! The AI prompt: a ready-made instruction for an agent to process the
//! unprocessed events of a wiki, or one event, into that wiki. An event is
//! processed once its frontmatter has `wiki_status: processed` and it has not
//! changed since `wiki_processed_on` (see [`crate::processed`]). Nothing here
//! runs an agent; the plugin copies the text and `bvault prompt` prints it.

use std::collections::{BTreeMap, HashSet};

use crate::frontmatter;
use crate::links::link_to;
use crate::profile::Profile;
use crate::rules::layout::{NoteKind, is_wiki, note_kind};
use crate::rules::{EntryKind, Snapshot, join, split};

/// The default prompt for a wiki.
pub const WIKI_PROMPT: &str = "Wiki: {wiki}

Unprocessed events:
{events}

Process the unprocessed events under this dossier and add new information to this wiki. Cite every addition with a [[link]] to its event. Mark each event you processed with `wiki_status: processed` and `wiki_processed_on: {today}` in its frontmatter. Change nothing else.
";

/// The default prompt for one event.
pub const EVENT_PROMPT: &str = "Event: {note}
Wiki: {wiki}

Process this note and add new information to the wiki. Cite it with a link to this event. Mark it with `wiki_status: processed` and `wiki_processed_on: {today}` in its frontmatter.
";

/// The default prompt for one task, copied from the task cockpit.
pub const TASK_PROMPT: &str = "Close this task in this session.

Task: {note}
Dossier: {wiki}

1. Read the whole task note: its context, every bubble under Activity, and the notes it links to.
2. Work out what this task asks for: what has to happen for it to be done.
3. Work out where it stands: what is done, what is still open, and the timeline (plan date, deadline, who or what it waits on). Read the dossier wiki and the dossier's other open tasks (`bvault task list --vault <the vault> --scope <the dossier's folder, relative to the vault> --json`). An open task there that asks the same thing is a duplicate; one that belongs with it (a step before or after it, or the same subject) is related. A task in the inbox has no dossier yet: propose one.
4. If anything in step 2 or 3 is unclear, or you found a duplicate, ask me in one survey round: one decision per question, a few concrete options to choose from, your proposal first and marked as recommended (for a duplicate: cancel it with the reason `Duplicate of [[<the task that stays>]]`). Then work on without checking in.
5. Log it in the task note, as a bubble under Activity (`bvault bubble --vault <the vault> --note <the task's path, relative to the vault> --text \"…\"`): what the task asks, where it stands, my answers, and what you changed. Link each related task with a wikilink and one sentence on how they belong together; do not merge them or change their status.
6. Propose how to go on, then set the task's status to match, so the change is logged: done when nothing is left (`bvault task status <state> --note <the task's path, relative to the vault> --reason \"…\"`), cancelled with the reason when it no longer applies, waiting when it waits on someone (`bvault task wait`, which also plans a follow-up), else in progress with a plan date (`bvault task plan --date`). The state ids are in the profile.

Work only on this task. Leave other tasks alone; cancel a duplicate only after my yes. Carry out a proposed step only after my yes; in a repository, always work through an issue or work item, a branch, a pull request and a merge, and link them in a bubble.
";

/// The default prompt for a group of tasks, copied from a group in the task
/// cockpit: one main session that starts a session per task.
pub const TASKS_PROMPT: &str = "Close these tasks, one session per task, as the main session.

Tasks:
{tasks}

Start a session of its own for each task, one I can open and talk to (not a subagent), so it can ask me its questions; give it the task, its dossier and the instructions below. Run tasks that change the same repository or the same note one after another, the rest side by side. When a session starts, set its task to in progress and plan it for {today}. Close with one overview: per task the result, its links and its new status.

Instructions for each session:

1. Read the whole task note: its context, every bubble under Activity, and the notes it links to.
2. Work out what the task asks for: what has to happen for it to be done.
3. Work out where it stands: what is done, what is still open, and the timeline (plan date, deadline, who or what it waits on). Read the dossier wiki and the dossier's other open tasks (`bvault task list --vault <the vault> --scope <the dossier's folder, relative to the vault> --json`). An open task there that asks the same thing is a duplicate; one that belongs with it (a step before or after it, or the same subject) is related. A task in the inbox has no dossier yet: propose one.
4. If anything in step 2 or 3 is unclear, or you found a duplicate, ask me in one survey round: one decision per question, a few concrete options to choose from, your proposal first and marked as recommended (for a duplicate: cancel it with the reason `Duplicate of [[<the task that stays>]]`). Then work on without checking in.
5. Log it in the task note, as a bubble under Activity (`bvault bubble --vault <the vault> --note <the task's path, relative to the vault> --text \"…\"`): what the task asks, where it stands, my answers, and what you changed. Link each related task with a wikilink and one sentence on how they belong together; do not merge them or change their status.
6. Propose how to go on, then set the task's status to match, so the change is logged: done when nothing is left (`bvault task status <state> --note <the task's path, relative to the vault> --reason \"…\"`), cancelled with the reason when it no longer applies, waiting when it waits on someone (`bvault task wait`, which also plans a follow-up), else in progress with a plan date (`bvault task plan --date`). The state ids are in the profile.

Work only on the task. Leave other tasks alone; cancel a duplicate only after my yes. Carry out a proposed step only after my yes; in a repository, always work through an issue or work item, a branch, a pull request and a merge, and link them in a bubble.
";

/// The default prompt for every dossier with unprocessed events at once.
pub const WIKIS_PROMPT: &str = "Process the unprocessed events of these dossiers into their wikis.

Dossiers (the wiki, and how many events wait):
{wikis}

1. List the events: `bvault backlog --vault <the vault> --json` names, per wiki, the events that wait now (bvault 2.23 or later). Without that command, an event waits when its `wiki_status` is not `processed` or `skip`, or when its `updated` is later than its `wiki_processed_on`; leave open tasks out. Take only the dossiers above.
2. Per dossier: read its wiki, then its unprocessed events, and add the new information to that wiki. Cite every addition with a [[link]] to its event, with the path in the link when another note has the same name. Dossiers may run side by side, but never two agents on one wiki.
3. Mark each event you processed with `wiki_status: processed` and `wiki_processed_on` (the date on which you mark it) in its frontmatter. Change nothing else.
4. Close with one overview: per dossier what was added, and which events you left and why.
";

const PLACEHOLDERS: [&str; 6] = ["note", "wiki", "events", "tasks", "wikis", "today"];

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
            "unknown placeholder {{{name}}}; use {{note}}, {{wiki}}, {{events}}, {{tasks}}, {{wikis}} or {{today}}"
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

/// The nearest wiki above the folder note `note`, not counting itself. A
/// folder without its folder note is passed over, and so is a folder note
/// inside an event package (it belongs to that event, see
/// [`crate::rules::layout::is_wiki`]). `files` holds every file path.
fn wiki_above(profile: &Profile, files: &HashSet<&str>, note: &str) -> Option<String> {
    let mut folder = split(split(note).0).0;
    while !folder.is_empty() {
        let candidate = join(folder, &format!("{}.md", split(folder).1));
        if files.contains(candidate.as_str()) && is_wiki(profile, &candidate) {
            return Some(candidate);
        }
        folder = split(folder).0;
    }
    None
}

/// Every file path in the snapshot.
fn file_set(snapshot: &Snapshot) -> HashSet<&str> {
    snapshot
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .map(|e| e.path.as_str())
        .collect()
}

/// Waiting to be processed, as the cockpit and the events Bases count it
/// (`processed::pending`).
fn pending(profile: &Profile, snapshot: &Snapshot, path: &str) -> bool {
    let text = snapshot.notes.get(path);
    crate::processed::pending(profile, path, |key| {
        text.and_then(|t| frontmatter::get(t, key))
    })
}

/// An open task is left to the tasks: its outcome is not there yet.
fn open_task(profile: &Profile, snapshot: &Snapshot, path: &str) -> bool {
    snapshot.notes.get(path).is_some_and(|t| {
        crate::task::is_task(t)
            && !crate::task::current_state(profile, t)
                .and_then(|id| profile.tasks.states.iter().find(|s| s.id == id))
                .is_some_and(|s| s.closed)
    })
}

/// One wiki and the events that wait to be processed into it, sorted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backlog {
    pub wiki: String,
    pub events: Vec<String>,
}

/// Every wiki with events that wait to be processed into it: the events a
/// wiki prompt ([`build`]) lists, for all wikis in one pass. Sorted by wiki.
pub fn backlog(profile: &Profile, snapshot: &Snapshot) -> Vec<Backlog> {
    let files = file_set(snapshot);
    let mut by_wiki: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for path in &files {
        if note_kind(profile, path) != Some(NoteKind::Event)
            || !pending(profile, snapshot, path)
            || open_task(profile, snapshot, path)
        {
            continue;
        }
        if let Some(wiki) = wiki_above(profile, &files, path) {
            by_wiki.entry(wiki).or_default().push((*path).to_string());
        }
    }
    by_wiki
        .into_iter()
        .map(|(wiki, mut events)| {
            events.sort();
            Backlog { wiki, events }
        })
        .collect()
}

/// Build the prompt for `note`, a wiki or an event. The snapshot needs the
/// text of the events concerned; `snapshot.base` makes the paths absolute.
pub fn build(profile: &Profile, snapshot: &Snapshot, note: &str) -> Result<Prompt, PromptError> {
    let full = |path: &str| match &snapshot.base {
        Some(base) => format!("{}/{path}", base.trim_end_matches(['/', '\\'])),
        None => path.to_string(),
    };
    let files = file_set(snapshot);
    let (wiki, events, template) = match note_kind(profile, note) {
        Some(NoteKind::Wiki) if is_wiki(profile, note) => {
            let events = backlog(profile, snapshot)
                .into_iter()
                .find(|b| b.wiki == note)
                .map(|b| b.events)
                .unwrap_or_default();
            (note.to_string(), events, &profile.ai.wiki_prompt)
        }
        Some(NoteKind::Event) => {
            let wiki = wiki_above(profile, &files, note)
                .ok_or_else(|| PromptError::NoWiki(note.into()))?;
            let events = if pending(profile, snapshot, note) {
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
    let ordered: Vec<&str> = snapshot
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .map(|e| e.path.as_str())
        .collect();
    let list = events
        .iter()
        .map(|e| format!("- {} ([[{}]])", full(e), link_to(&ordered, e)))
        .collect::<Vec<_>>()
        .join("\n");
    let text = render(template, |name| match name {
        "note" => full(note),
        "wiki" => full(&wiki),
        "events" => list.clone(),
        "tasks" | "wikis" => String::new(),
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
        "events" | "tasks" | "wikis" => String::new(),
        other => format!("{{{other}}}"),
    })
}

/// The prompt for a group of tasks (`ai.tasks_prompt`): each of `tasks` is a
/// task note and its wiki (`None`: the inbox), one line per task in
/// `{tasks}`, with absolute paths under `base` when given.
pub fn tasks(
    profile: &Profile,
    base: Option<&str>,
    tasks: &[(String, Option<String>)],
    today: &str,
) -> String {
    let full = |path: &str| match base {
        Some(base) if !base.is_empty() => format!("{}/{path}", base.trim_end_matches(['/', '\\'])),
        _ => path.to_string(),
    };
    let list = tasks
        .iter()
        .map(|(note, wiki)| {
            let wiki = wiki
                .as_deref()
                .map_or_else(|| "none (inbox)".to_string(), full);
            format!("- {} (dossier: {wiki})", full(note))
        })
        .collect::<Vec<_>>()
        .join("\n");
    render(&profile.ai.tasks_prompt, |name| match name {
        "tasks" => list.clone(),
        "today" => today.to_string(),
        "note" | "wiki" | "events" | "wikis" => String::new(),
        other => format!("{{{other}}}"),
    })
}

/// The prompt for every dossier with unprocessed events (`ai.wikis_prompt`)
/// and the wikis it covers, most events first. Only wikis below
/// `folders.dossiers` count, so contacts keep their own prompt: one line per wiki in `{wikis}`,
/// with absolute paths under the snapshot's base. `None` when nothing waits.
pub fn wikis(profile: &Profile, snapshot: &Snapshot) -> Option<(String, Vec<Backlog>)> {
    let mut rows = backlog(profile, snapshot);
    let root = profile.folders.dossiers.trim_matches('/');
    if !root.is_empty() {
        rows.retain(|b| {
            b.wiki
                .strip_prefix(root)
                .is_some_and(|rest| rest.starts_with('/'))
        });
    }
    if rows.is_empty() {
        return None;
    }
    // Stable: wikis with as many events stay in path order.
    rows.sort_by_key(|b| std::cmp::Reverse(b.events.len()));
    let full = |path: &str| match &snapshot.base {
        Some(base) => format!("{}/{path}", base.trim_end_matches(['/', '\\'])),
        None => path.to_string(),
    };
    let list = rows
        .iter()
        .map(|b| {
            let n = b.events.len();
            let noun = if n == 1 { "event" } else { "events" };
            format!("- {} ({n} {noun})", full(&b.wiki))
        })
        .collect::<Vec<_>>()
        .join("\n");
    let text = render(&profile.ai.wikis_prompt, |name| match name {
        "wikis" => list.clone(),
        "today" => snapshot.today.to_string(),
        "note" | "wiki" | "events" | "tasks" => String::new(),
        other => format!("{{{other}}}"),
    });
    Some((text, rows))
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
        let done = snap(&[(
            E3,
            "---\nwiki_status: processed\nwiki_processed_on: 2026-12-01\n---\n",
        )]);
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
             Cite every addition with a [[link]] to its event. Mark each event you processed with \
             `wiki_status: processed` and `wiki_processed_on: 2026-12-02` in its frontmatter. \
             Change nothing else.\n"
        );
    }

    #[test]
    fn a_wiki_with_more_events_lists_only_its_unprocessed_ones() {
        let s = snap(&[
            (E2, "# Call\n"),
            (E1, "---\nwiki_status: pending\n---\n"),
            (
                E3,
                "---\nwiki_status: processed\nwiki_processed_on: 2026-12-01\n---\n",
            ),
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
    fn backlog_lists_what_each_wiki_prompt_lists() {
        let s = snap(&[
            (E2, "# Call\n"),
            (E1, "---\nwiki_status: pending\n---\n"),
            (
                E3,
                "---\nwiki_status: processed\nwiki_processed_on: 2026-12-01\n---\n",
            ),
            (SUB, "# Quote\n"),
        ]);
        let p = Profile::default();
        let all = backlog(&p, &s);
        assert_eq!(
            all,
            [
                Backlog {
                    wiki: WIKI.into(),
                    events: vec![E1.into(), E2.into()],
                },
                Backlog {
                    wiki: "dossiers/house/roof/roof.md".into(),
                    events: vec![SUB.into()],
                },
            ]
        );
        for b in &all {
            assert_eq!(build(&p, &s, &b.wiki).unwrap().events, b.events);
        }
        assert!(backlog(&p, &snap(&[(E3, "---\nwiki_status: skip\n---\n")])).is_empty());
    }

    #[test]
    fn an_event_names_its_wiki() {
        let s = snap(&[(SUB, "# Quote\n")]);
        let prompt = build(&Profile::default(), &s, SUB).unwrap();
        assert_eq!(prompt.wiki, "dossiers/house/roof/roof.md");
        assert!(prompt.text.starts_with(
            "Event: /vault/dossiers/house/roof/20261203-quote/20261203-quote.md\nWiki: /vault/dossiers/house/roof/roof.md\n"
        ));
        assert!(
            prompt.text.contains(
                "Mark it with `wiki_status: processed` and `wiki_processed_on: 2026-12-02`"
            )
        );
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
            .insert(SUB.into(), "---\nwiki_status: processed\n---\n".into());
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

    #[test]
    fn tasks_prompt_lists_every_task_with_its_dossier() {
        let p = Profile::default();
        let list = [
            (
                "dossiers/house/20261201-fix/20261201-fix.md".to_string(),
                Some(WIKI.to_string()),
            ),
            ("inbox/x/x.md".to_string(), None),
        ];
        let text = tasks(&p, Some("/v"), &list, "2026-12-14");
        assert!(text.contains(
            "- /v/dossiers/house/20261201-fix/20261201-fix.md (dossier: /v/dossiers/house/house.md)\n- /v/inbox/x/x.md (dossier: none (inbox))\n"
        ));
        assert!(text.contains("plan it for 2026-12-14"));
        assert!(Profile::from_toml("[ai]\ntasks_prompt = \"Do {note}\"\n").is_err());
        let own = Profile::from_toml("[ai]\ntasks_prompt = \"Do:\\n{tasks}\"\n").unwrap();
        assert_eq!(
            tasks(&own, None, &list[..1], "2026-12-14"),
            "Do:\n- dossiers/house/20261201-fix/20261201-fix.md (dossier: dossiers/house/house.md)"
        );
    }

    #[test]
    fn wikis_prompt_lists_every_wiki_with_waiting_events() {
        let done = "---\nwiki_status: processed\nwiki_processed_on: 2026-12-01\n---\n";
        let s = snap(&[
            (SUB, "# Quote\n"),
            (E1, "# Offer\n"),
            (E2, "# Call\n"),
            (E3, done),
        ]);
        let p = Profile::default();
        let (text, rows) = wikis(&p, &s).unwrap();
        assert!(text.contains(
            "\n- /vault/dossiers/house/house.md (2 events)\n- /vault/dossiers/house/roof/roof.md (1 event)\n"
        ));
        assert_eq!(
            rows.iter().map(|b| b.events.len()).collect::<Vec<_>>(),
            [2, 1]
        );
        assert!(wikis(&p, &snap(&[(E3, done)])).is_none());
        // A wiki outside the dossiers folder keeps its own prompt.
        let mut elsewhere = Profile::default();
        elsewhere.folders.dossiers = "projects".into();
        assert!(!backlog(&elsewhere, &s).is_empty());
        assert!(wikis(&elsewhere, &s).is_none());
        assert!(Profile::from_toml("[ai]\nwikis_prompt = \"Do {wiki}\"\n").is_err());
        let own = Profile::from_toml("[ai]\nwikis_prompt = \"Do:\\n{wikis}\"\n").unwrap();
        assert!(
            wikis(&own, &s)
                .unwrap()
                .0
                .starts_with("Do:\n- /vault/dossiers/house/house.md")
        );
    }

    #[test]
    fn a_folder_note_inside_an_event_package_is_no_wiki() {
        let pkg = "dossiers/house/20261129-interior/20261129-interior.md";
        let sub = "dossiers/house/20261129-interior/kitchen/kitchen.md";
        let nested = "dossiers/house/20261129-interior/kitchen/20261201-tiles/20261201-tiles.md";
        let mut s = snap(&[(pkg, "# Interior\n"), (nested, "# Tiles\n")]);
        for path in [
            "dossiers/house/20261129-interior",
            "dossiers/house/20261129-interior/kitchen",
        ] {
            s.entries.push(Entry {
                path: path.into(),
                kind: EntryKind::Folder,
            });
        }
        s.entries.push(Entry {
            path: sub.into(),
            kind: EntryKind::File,
        });
        // The nested event belongs to the wiki around the package.
        let prompt = build(&Profile::default(), &s, nested).unwrap();
        assert_eq!(prompt.wiki, WIKI);
        assert!(
            build(&Profile::default(), &s, WIKI)
                .unwrap()
                .events
                .contains(&nested.to_string())
        );
        assert_eq!(
            build(&Profile::default(), &s, sub),
            Err(PromptError::NotWikiOrEvent(sub.into()))
        );
    }

    #[test]
    fn a_wiki_counts_its_events_as_the_cockpit_does() {
        // Changed after it was processed: waits again. An open task waits for
        // its outcome and is left out; a closed one is listed.
        let s = snap(&[
            (
                E1,
                "---\nwiki_status: processed\nwiki_processed_on: 2026-12-01\nupdated: 2026-12-02\n---\n",
            ),
            (E2, "---\ntype: task\nstatus: todo\n---\n"),
            (E3, "---\ntype: task\nstatus: done\n---\n"),
        ]);
        assert_eq!(
            build(&Profile::default(), &s, WIKI).unwrap().events,
            [E3, E1]
        );
        // The open task itself still gets the event prompt, for the arrow next to the AI button.
        assert_eq!(build(&Profile::default(), &s, E2).unwrap().events, [E2]);
    }

    #[test]
    fn an_event_that_needs_no_wiki_processing_gets_no_prompt() {
        let s = snap(&[(E1, "---\nwiki_status: skip\n---\n")]);
        assert_eq!(
            build(&Profile::default(), &s, WIKI),
            Err(PromptError::NothingToProcess(WIKI.into()))
        );
    }
}
