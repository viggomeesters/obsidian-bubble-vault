//! Event rules: the frontmatter of dated event notes.
//!
//! - `event-frontmatter`: an event lacks `type`, `category`, `created`,
//!   `event_date`, `activity_contract` or one of the event classes in
//!   `cssclasses` (`templates` in the profile). The fix adds what is missing
//!   and keeps every other field: `type: note`, the category for its type
//!   (a task in a wiki: the `task_category` of the wiki's template),
//!   the date from the note's name, and the classes after the ones present.
//!   Wiki-only classes such as `folder-note` are reported and removed: a
//!   dated package is no folder note, also when it is a task.
//! - `event-source`: an event lacks `source`. The source cannot be derived
//!   from what the note says, so an event whose body is empty (a
//!   title and the navigation buttons, as a `folder-note-missing` stub) gets
//!   its own package folder, the files the note stands for; a note with
//!   bubbles gets the source in the footer of its first bubble (what wrote
//!   it, such as Quick Note or Note to Bubbles). A mail (a non-empty
//!   `mail.message_id_field`) gets `mail`, or `mail (<source_system>)` when
//!   `source_system` names the export, before any footer: its bubbles log
//!   who processed it, not where it came from. Other notes get no fix.
//! - `event-owner`: an event shows no `[!event-owner]` block at the top. The
//!   fix adds it under the buttons: the wiki or inbox the event is in (the
//!   Back target) and the status embed (`templates.event_status`, else the
//!   status view of `vault-event-status.base` when the vault has it), so an
//!   unassigned event shows its place and status as an assigned one does.
//!   A block whose owner link names another note than the wiki or inbox the
//!   event is in (after a move by hand) is reported too; the fix points the
//!   link at that owner.
//! - `event-unassigned`: an event or task whose owner is no wiki (the inbox,
//!   an area root, the vault root) is incomplete: it belongs to no dossier
//!   or contact. Only Assign to dossier knows where it goes, so no fix.

use super::folders::dated;
use super::layout::{NoteKind, back_target, note_kind};
use super::{EntryKind, Finding, Snapshot, finding, split};
use crate::date::Date;
use crate::frontmatter::{self, yaml_string};
use crate::profile::Profile;
use crate::writeset::{Change, WriteSet};

pub const FRONTMATTER: &str = "event-frontmatter";
pub const SOURCE: &str = "event-source";
pub const OWNER: &str = "event-owner";
pub const UNASSIGNED: &str = "event-unassigned";

pub fn check(profile: &Profile, snapshot: &Snapshot) -> Vec<Finding> {
    let mut out = Vec::new();
    let status = crate::template::event_status(
        profile,
        crate::template::has_status_base(snapshot.entries.iter().map(|e| e.path.as_str())),
    );
    let files: Vec<&str> = snapshot
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .map(|e| e.path.as_str())
        .collect();
    let known: std::collections::BTreeSet<&str> = files.iter().copied().collect();
    let index = crate::links::LinkIndex::new(files.iter().copied());
    for (path, text) in &snapshot.notes {
        if note_kind(profile, path) != Some(NoteKind::Event) {
            continue;
        }
        let (_, name) = split(path.strip_suffix(".md").unwrap_or(path));
        let date = dated(name)
            .and_then(|(d, _)| Date::parse(&format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..])).ok());
        let owner = crate::capture::owner_category(profile, path, |p| {
            snapshot.notes.get(p).map(String::as_str)
        });
        fields(profile, path, text, date, owner.as_deref(), &mut out);
        if frontmatter::get(text, "source").is_none() {
            let folder = split(path).0;
            // A mail came from mail; an empty stub stands for its package
            // folder; a note with bubbles came from what wrote its first
            // bubble.
            let source = mail_source(profile, text).or_else(|| {
                if empty_body(text) {
                    Some(folder.to_string())
                } else {
                    first_footer_source(text)
                }
            });
            let fix = source
                .filter(|_| !frontmatter::has(text, "source"))
                .and_then(|source| {
                    frontmatter::set(text, "source", Some(&yaml_string(&source))).ok()
                })
                .map(|after| {
                    WriteSet::single(Change::Replace {
                        path: path.to_string(),
                        before: text.to_string(),
                        after,
                    })
                });
            out.extend(finding(
                profile,
                SOURCE,
                path,
                None,
                "Event has no source: add `source:` (where it came from).",
                fix,
            ));
        }
        // The nearest wiki or navigation note that exists: a package in a
        // `sources/` folder of another package belongs to that package's
        // owner.
        let mut folder = split(path).0;
        while !folder.is_empty() && {
            let target = format!("{}.md", back_target(profile, folder));
            !known.contains(target.as_str()) || note_kind(profile, &target) == Some(NoteKind::Event)
        } {
            folder = split(folder).0;
        }
        let folder = if folder.is_empty() {
            split(path).0
        } else {
            folder
        };
        let target = back_target(profile, folder);
        let target_note = format!("{target}.md");
        // Assigned once any folder above it has a dossier or contact wiki:
        // a plain folder note inside a dossier (a sources index, say) does
        // not unassign what sits below it.
        let in_wiki = {
            let mut up = split(path).0;
            let mut found = false;
            while !up.is_empty() && !found {
                let note = format!("{}.md", back_target(profile, up));
                found =
                    known.contains(note.as_str()) && crate::move_note::owner_wiki(profile, &note);
                up = split(up).0;
            }
            found || crate::move_note::owner_wiki(profile, &target_note)
        };
        if !in_wiki {
            let place =
                if target == profile.layout.home || note_kind(profile, &target_note).is_none() {
                    "the vault root"
                } else {
                    target.rsplit('/').next().unwrap_or(&target)
                };
            out.extend(finding(
                profile,
                UNASSIGNED,
                path,
                None,
                format!(
                    "Event has no dossier: it sits in {place}, not in a dossier or contact wiki. Use Assign to dossier."
                ),
                None,
            ));
        }
        let owner = crate::template::owner_link(profile, folder, Some(&files));
        let message = match crate::move_note::event_owner_link(text) {
            _ if !crate::move_note::has_event_owner(text) => Some(
                "Event shows no owner: add the `[!event-owner]` block under the buttons."
                    .to_string(),
            ),
            None => Some("Event owner block names no wiki: add the link to its owner.".to_string()),
            Some(link)
                if !if known.contains(target_note.as_str()) {
                    index.resolve(&link) == Some(target_note.as_str())
                } else {
                    same_note(&link, &target)
                } =>
            {
                Some(format!(
                    "Event owner block names [[{link}]], but the event sits in [[{owner}]]."
                ))
            }
            Some(_) => None,
        };
        if let Some(message) = message {
            let after = crate::move_note::set_event_owner(text, &owner, status.as_deref());
            out.extend(finding(
                profile,
                OWNER,
                path,
                None,
                message,
                (after != *text).then(|| {
                    WriteSet::single(Change::Replace {
                        path: path.to_string(),
                        before: text.to_string(),
                        after,
                    })
                }),
            ));
        }
    }
    out
}

/// True when the link target `link` names the note at `target` (a vault
/// path without `.md`) when the note is not in the snapshot: the full path,
/// a path suffix or the bare name, ignoring case.
fn same_note(link: &str, target: &str) -> bool {
    let link = link.trim().trim_start_matches('/');
    let link = link.strip_suffix(".md").unwrap_or(link).to_lowercase();
    let target = target.to_lowercase();
    target == link || target.ends_with(&format!("/{link}"))
}

/// Bubble sources that log an action on a note that already existed, so they
/// never say where the note came from.
const ACTION_SOURCES: [&str; 5] = [
    crate::task::STATUS_SOURCE,
    crate::task::CONVERT_SOURCE,
    crate::move_note::MOVE_SOURCE,
    crate::move_note::ASSIGN_SOURCE,
    "Processed",
];

/// `mail`, or `mail (<source_system>)`, for a note with a message ID.
fn mail_source(profile: &Profile, text: &str) -> Option<String> {
    // A YAML null or a value over more lines is no value.
    let filled = |field: &str| {
        super::schema::scalar(text, field)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    filled(&profile.mail.message_id_field)?;
    Some(match filled("source_system") {
        Some(system) => format!("mail ({system})"),
        None => "mail".to_string(),
    })
}

/// The source in the footer of the first bubble (`> *time · author ·
/// source*`) outside code fences, skipping bubbles that log an action.
fn first_footer_source(text: &str) -> Option<String> {
    let body = frontmatter::body(text)?;
    let mut fences = crate::links::Fences::default();
    body.lines()
        .filter(|line| !fences.is_code(line))
        .find_map(|line| {
            let inner = line.trim_end().strip_prefix("> *")?.strip_suffix('*')?;
            let parts: Vec<&str> = inner.split(" · ").collect();
            let source = parts.get(2)?.trim();
            (parts.len() == 3
                && !source.is_empty()
                && source != "—"
                && !ACTION_SOURCES.contains(&source))
            .then(|| source.to_string())
        })
}

/// True when the note holds nothing but blank lines, one `# ` title and
/// navigation or owner callouts (`> [!navigation…]`, `> [!event-owner…]`,
/// with the lines quoted under them).
fn empty_body(text: &str) -> bool {
    let Some(body) = frontmatter::body(text) else {
        return false;
    };
    let mut titles = 0;
    let mut navigation = false;
    body.lines().map(str::trim).all(|line| {
        if line.starts_with("> [!navigation") || line.starts_with("> [!event-owner") {
            navigation = true;
            return true;
        }
        if line.starts_with('>') {
            return navigation;
        }
        navigation = false;
        if line.starts_with("# ") {
            titles += 1;
            titles == 1
        } else {
            line.is_empty()
        }
    })
}

/// `owner`: the category of the wiki the event is in, for a task's category.
fn fields(
    profile: &Profile,
    path: &str,
    text: &str,
    date: Option<Date>,
    owner: Option<&str>,
    out: &mut Vec<Finding>,
) {
    let t = &profile.templates;
    let task = frontmatter::get(text, "type").as_deref() == Some("task");
    let date = date.map(|d| d.to_string());
    let category = yaml_string(if task {
        crate::template::task_category(profile, owner)
    } else {
        &t.note_category
    });
    let contract = yaml_string(&t.activity_contract);
    let wanted: [(&str, Option<&str>); 5] = [
        ("type", Some("note")),
        ("category", Some(&category)),
        ("created", date.as_deref()),
        ("event_date", date.as_deref()),
        ("activity_contract", Some(&contract)),
    ];
    let missing: Vec<_> = wanted
        .iter()
        .filter(|(key, _)| frontmatter::get(text, key).is_none())
        .collect();
    // The event classes: kept in their order after the classes already there.
    let classes = frontmatter::list(text, "cssclasses");
    let have = classes.clone().unwrap_or_default();
    let lacking: Vec<&String> = t
        .event_cssclasses
        .iter()
        .filter(|c| !have.contains(c))
        .collect();
    // Wiki-only classes (`folder-note` and the like): a dated package is no
    // folder note, also when it is a task.
    let stray: Vec<&String> = have
        .iter()
        .filter(|c| t.wiki_cssclasses.contains(c) && !t.event_cssclasses.contains(c))
        .collect();
    let mut names: Vec<_> = missing.iter().map(|(k, _)| format!("`{k}`")).collect();
    if !lacking.is_empty() {
        let list: Vec<&str> = lacking.iter().map(|c| c.as_str()).collect();
        names.push(format!(
            "the event classes {} in `cssclasses`",
            list.join(", ")
        ));
    }
    let mut parts = Vec::new();
    if !names.is_empty() {
        parts.push(format!("misses {}", names.join(", ")));
    }
    if !stray.is_empty() {
        let list: Vec<&str> = stray.iter().map(|c| c.as_str()).collect();
        parts.push(format!(
            "has the wiki classes {} in `cssclasses`",
            list.join(", ")
        ));
    }
    if parts.is_empty() {
        return;
    }
    // A fix only when every missing value is known, no key is present with
    // an empty or block value (that would be overwritten) and the block parses.
    let blocked = missing.iter().any(|(key, _)| frontmatter::has(text, key));
    let after = (!blocked)
        .then(|| {
            let note = missing
                .iter()
                .try_fold(text.to_string(), |note, (key, value)| {
                    frontmatter::set(&note, key, Some((*value)?)).ok()
                })?;
            if lacking.is_empty() && stray.is_empty() {
                return Some(note);
            }
            let mut all: Vec<String> = have
                .iter()
                .filter(|c| !stray.contains(c))
                .cloned()
                .collect();
            all.extend(lacking.iter().map(|c| c.to_string()));
            frontmatter::set(&note, "cssclasses", Some(&frontmatter::flow_list(&all))).ok()
        })
        .flatten();
    let fix = after.map(|after| {
        WriteSet::single(Change::Replace {
            path: path.to_string(),
            before: text.to_string(),
            after,
        })
    });
    out.extend(finding(
        profile,
        FRONTMATTER,
        path,
        None,
        format!("Event frontmatter {}.", parts.join("; ")),
        fix,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{Entry, EntryKind};
    use std::collections::BTreeMap;

    const PATH: &str = "inbox/20261202-call/20261202-call.md";

    fn run(path: &str, text: &str) -> Vec<Finding> {
        let snap = Snapshot {
            entries: vec![Entry {
                path: path.into(),
                kind: EntryKind::File,
            }],
            notes: BTreeMap::from([(path.to_string(), text.to_string())]),
            today: Date::new(2026, 12, 2).unwrap(),
            time: None,
            snippets: BTreeMap::new(),
            bases: Default::default(),
            peers: Default::default(),
            base: None,
        };
        // The owner block and the dossier have their own tests.
        check(&Profile::default(), &snap)
            .into_iter()
            .filter(|f| f.rule != OWNER && f.rule != UNASSIGNED)
            .collect()
    }

    fn apply(f: &Finding) -> String {
        match &f.fix.as_ref().unwrap().changes[0] {
            Change::Replace { after, .. } => after.clone(),
            other => panic!("{other:?}"),
        }
    }

    const CLASSES: &str =
        "[vault-navigation, vault-dashboard, vault-event, vault-event-v1-1, vault-event-compact]";
    const REST: &str = "category: source\nactivity_contract: provenance-v1\ncssclasses:\n  - vault-navigation\n  - vault-dashboard\n  - vault-event\n  - vault-event-v1-1\n  - vault-event-compact\n";

    #[test]
    fn complete_event_is_clean() {
        let note = format!(
            "---\ntype: note\ncreated: 2026-12-02\nevent_date: 2026-12-02\nsource: mail\n{REST}---\n# Call\n"
        );
        assert!(run(PATH, &note).is_empty());
    }

    #[test]
    fn missing_fields_are_fixed_from_the_name() {
        let found = run(PATH, "---\nsource: mail\n---\n# Call\n");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].rule, FRONTMATTER);
        assert!(!found[0].auto);
        assert_eq!(
            apply(&found[0]),
            format!(
                "---\nsource: mail\ntype: note\ncategory: \"source\"\ncreated: 2026-12-02\nevent_date: 2026-12-02\nactivity_contract: \"provenance-v1\"\ncssclasses: {CLASSES}\n---\n# Call\n"
            )
        );
        assert!(run(PATH, &apply(&found[0])).is_empty());
    }

    #[test]
    fn existing_values_are_kept_and_tasks_need_an_event_date() {
        let note = "---\ntype: task\ncategory: dossier-task\ncreated: \"2026-11-30\"\nsource: mail\nstatus: x\ncssclasses: [extra, vault-event]\n---\n";
        let found = run(PATH, note);
        assert_eq!(found.len(), 1);
        assert!(
            found[0].message.contains("`event_date`"),
            "{}",
            found[0].message
        );
        assert_eq!(
            apply(&found[0]),
            "---\ntype: task\ncategory: dossier-task\ncreated: \"2026-11-30\"\nsource: mail\nstatus: x\ncssclasses: [extra, vault-event, vault-navigation, vault-dashboard, vault-event-v1-1, vault-event-compact]\nevent_date: 2026-12-02\nactivity_contract: \"provenance-v1\"\n---\n"
        );
        // A new task gets the task category.
        let found = run(PATH, "---\ntype: task\nsource: x\n---\n");
        assert!(apply(&found[0]).contains("category: \"task\"\n"));
    }

    #[test]
    fn a_task_in_a_wiki_gets_the_task_category_of_its_wiki() {
        let task = "dossiers/house/20261202-call/20261202-call.md";
        let wiki = "dossiers/house/house.md";
        let snap = |category: &str| Snapshot {
            entries: [task, wiki]
                .map(|p| Entry {
                    path: p.into(),
                    kind: EntryKind::File,
                })
                .to_vec(),
            notes: BTreeMap::from([
                (
                    task.to_string(),
                    "---\ntype: task\nsource: x\n---\n".to_string(),
                ),
                (
                    wiki.to_string(),
                    format!("---\ncategory: {category}\n---\n"),
                ),
            ]),
            today: Date::new(2026, 12, 2).unwrap(),
            time: None,
            snippets: BTreeMap::new(),
            bases: Default::default(),
            peers: Default::default(),
            base: None,
        };
        let fixed = |category: &str| {
            let found = check(&Profile::default(), &snap(category));
            let f = found.iter().find(|f| f.path == task).unwrap();
            apply(f)
        };
        assert!(fixed("dossier").contains("category: \"dossier-task\"\n"));
        // A project template sets no task category: the default applies.
        assert!(fixed("project").contains("category: \"task\"\n"));
    }

    #[test]
    fn a_task_package_loses_the_folder_note_class() {
        let note = "---\ntype: task\ncategory: dossier-task\nstatus: x\nwork_date: \"2026-12-07\"\ncreated: 2026-12-02\nsource: mail\ncssclasses: [folder-note]\n---\n";
        let found = run("dossiers/house/20261202-call/20261202-call.md", note);
        assert_eq!(found.len(), 1);
        assert!(
            found[0]
                .message
                .contains("has the wiki classes folder-note"),
            "{}",
            found[0].message
        );
        let fixed = apply(&found[0]);
        assert_eq!(
            fixed,
            format!(
                "---\ntype: task\ncategory: dossier-task\nstatus: x\nwork_date: \"2026-12-07\"\ncreated: 2026-12-02\nsource: mail\ncssclasses: [vault-navigation, vault-dashboard, vault-event, vault-event-v1-1, vault-event-compact]\nevent_date: 2026-12-02\nactivity_contract: \"provenance-v1\"\n---\n"
            )
        );
        assert!(run("dossiers/house/20261202-call/20261202-call.md", &fixed).is_empty());
    }

    #[test]
    fn a_mail_task_package_becomes_a_full_event_note() {
        let path = "dossiers/house/20261202-access/20261202-access.md";
        let mut note = "---\ntype: task\ncategory: dossier-task\nstatus: \"🔴 to-do\"\nname: \"Access\"\ncreated: 2026-12-02\nwork_date: \"2026-12-07\"\nsource: mail\nmessage_id: \"x@example.com\"\nsource_note: \"[[20261202-mail]]\"\ncssclasses: [folder-note]\n---\n\n# Access\n\n> [!navigation|shortcuts]\n> - [[dossiers/house/house|Back]]\n> - [Finder](file:///v/dossiers/house/20261202-access)\n\nTask from mail. Dossier: **[[house]]**\n\n- Mail: [[20261202-mail]]\n- Deadline: 2026-12-08\n".to_string();
        let profile = Profile::default();
        // Fix all, as the plugin does: apply one fix, check again.
        for _ in 0..10 {
            let found = crate::rules::findings_for(&profile, &[(path, &note)], Some("/v"));
            let Some(Change::Replace { after, .. }) = found
                .iter()
                .filter(|f| f.path == path)
                .find_map(|f| f.fix.as_ref())
                .map(|w| &w.changes[0])
            else {
                break;
            };
            note = after.clone();
        }
        let left: Vec<_> = crate::rules::findings_for(&profile, &[(path, &note)], Some("/v"))
            .into_iter()
            .filter(|f| f.path == path)
            .collect();
        assert!(left.is_empty(), "{left:#?}\n{note}");
        for kept in [
            "status: \"🔴 to-do\"",
            "work_date:",
            "source_note:",
            "message_id:",
            "vault-event-compact]",
            "event_date: 2026-12-02",
            "## Activity",
            "> Task from mail.",
        ] {
            assert!(note.contains(kept), "{kept}: {note}");
        }
        assert!(!note.contains("folder-note"), "{note}");
    }

    #[test]
    fn no_frontmatter_gets_a_block_and_source_is_reported() {
        let found = run(PATH, "# Call\n");
        let rules: Vec<_> = found.iter().map(|f| f.rule).collect();
        assert_eq!(rules, [FRONTMATTER, SOURCE]);
        assert!(
            apply(&found[0])
                .starts_with("---\ntype: note\ncategory: \"source\"\ncreated: 2026-12-02\n")
        );
        // An empty body: the package folder is the source.
        assert!(found[1].fix.is_some());
    }

    #[test]
    fn source_is_fixed_only_for_an_empty_body() {
        let stub = format!(
            "---\ntype: note\ncreated: 2026-12-02\nevent_date: 2026-12-02\n{REST}---\n\n# Call\n\n> [!navigation|shortcuts]\n> - [[inbox|Back]]\n"
        );
        let found = run(PATH, &stub);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].rule, SOURCE);
        let after = apply(&found[0]);
        assert_eq!(
            frontmatter::get(&after, "source").as_deref(),
            Some("inbox/20261202-call")
        );
        assert!(run(PATH, &after).is_empty(), "{after}");
        for content in [
            "Notes of the call.",
            "> - [ ] Send quote",
            "> - [[supplier]]",
        ] {
            let written = stub.replace("# Call\n", &format!("# Call\n\n{content}\n"));
            let found = run(PATH, &written);
            assert_eq!(found[0].rule, SOURCE);
            assert!(found[0].fix.is_none(), "{content}");
        }
        // A note with bubbles: the source of the first footer.
        let bubbles = stub.replace(
            "# Call\n",
            "# Call\n\n## Activity\n\n> [!activity-day|2026-12-02] Wednesday\n\n> [!activity-message|human] Alex\n> Hi.\n>\n> *14:05 · Alex · Note to Bubbles*\n\n> [!activity-message|human] Alex\n> Later.\n>\n> *15:00 · Alex · Add Bubble*\n",
        );
        let found = run(PATH, &bubbles);
        let source = found.iter().find(|f| f.rule == SOURCE).unwrap();
        assert_eq!(
            frontmatter::get(&apply(source), "source").as_deref(),
            Some("Note to Bubbles")
        );
        // A bubble that logs an action (Task status, Convert, Move) says
        // nothing about where the note came from.
        let logged = stub.replace(
            "# Call\n",
            "# Call\n\n## Activity\n\n> [!activity-day|2026-12-02] Wednesday\n\n> [!activity-message|human] Alex\n> Converted to task\n>\n> *14:05 · Alex · Convert*\n",
        );
        let found = run(PATH, &logged);
        let source = found.iter().find(|f| f.rule == SOURCE).unwrap();
        assert!(source.fix.is_none(), "{logged}");
        // A mail: its message ID says where it came from, before the footer
        // of whoever processed it; also when the body is empty.
        for (extra, expected) in [
            (
                "message_id: \"<a@b>\"\nsource_system: manual-eml\n",
                Some("mail (manual-eml)"),
            ),
            ("message_id: \"<a@b>\"\n", Some("mail")),
            ("message_id: \"<a@b>\"\nsource_system: \"\"\n", Some("mail")),
            ("message_id: \"\"\n", Some("Note to Bubbles")),
            ("source_system: manual-eml\n", Some("Note to Bubbles")),
            (
                "message_id: null\nsource_system: manual-eml\n",
                Some("Note to Bubbles"),
            ),
            ("message_id: ~\n", Some("Note to Bubbles")),
            ("message_id: \"<a@b>\"\nsource_system: ~\n", Some("mail")),
            (
                "message_id: \"<a@b>\"\nsource_system: |-\n  x\n",
                Some("mail"),
            ),
        ] {
            let mail = bubbles.replace("type: note\n", &format!("type: note\n{extra}"));
            let found = run(PATH, &mail);
            let source = found.iter().find(|f| f.rule == SOURCE).unwrap();
            assert_eq!(
                frontmatter::get(&apply(source), "source").as_deref(),
                expected,
                "{extra}"
            );
            let after = apply(source);
            assert!(
                run(PATH, &after).iter().all(|f| f.rule != SOURCE),
                "{after}"
            );
        }
        let empty = stub.replace("type: note\n", "type: note\nmessage_id: \"<a@b>\"\n");
        let found = run(PATH, &empty);
        assert_eq!(
            frontmatter::get(&apply(&found[0]), "source").as_deref(),
            Some("mail")
        );
    }

    #[test]
    fn invalid_date_in_name_reports_without_fix() {
        let path = "inbox/20261340-x/20261340-x.md";
        let found = run(path, &format!("---\ntype: note\nsource: x\n{REST}---\n"));
        assert_eq!(found.len(), 1);
        assert!(found[0].fix.is_none());
    }

    #[test]
    fn block_values_are_never_overwritten() {
        let note = format!("---\ntype:\n  - meeting\n  - call\nsource: x\n{REST}---\n");
        let found = run(PATH, &note);
        assert_eq!(found.len(), 1);
        assert!(found[0].fix.is_none());
    }

    #[test]
    fn crlf_is_kept_and_skipped_folders_are_ignored() {
        let found = run(PATH, "---\r\nsource: x\r\n---\r\n");
        assert!(
            apply(&found[0])
                .contains("type: note\r\ncategory: \"source\"\r\ncreated: 2026-12-02\r\n")
        );
        assert!(run("archive/20261202-x/20261202-x.md", "# X\n").is_empty());
        assert!(run("system/20261202-x/20261202-x.md", "# X\n").is_empty());
    }

    #[test]
    fn quoted_keys_count_as_present() {
        // The nutrition notes quote their keys; none may be added a second time.
        let note = "---\n\"activity_contract\": \"provenance-v1\"\n\"category\": \"nutrition\"\n\"created\": \"2026-10-15\"\n'type': \"note\"\n\"source\": mail\ncssclasses: [folder-note, vault-navigation, vault-dashboard, vault-event, vault-event-v1-1, vault-event-compact]\n---\n# Soup\n";
        let found = run(PATH, note);
        assert_eq!(found.len(), 1);
        let after = apply(&found[0]);
        for key in ["type", "category", "created", "activity_contract"] {
            assert!(
                !after.contains(&format!("\n{key}:")),
                "{key} added again: {after}"
            );
        }
        assert!(after.contains("\"created\": \"2026-10-15\""), "{after}");
        assert!(after.contains(&format!("cssclasses: {CLASSES}")), "{after}");
        assert!(run(PATH, &after).is_empty());
    }

    fn owner_findings(profile: &Profile, files: &[(&str, &str)]) -> Vec<Finding> {
        let snap = Snapshot {
            entries: files
                .iter()
                .map(|(p, _)| Entry {
                    path: (*p).into(),
                    kind: EntryKind::File,
                })
                .collect(),
            notes: files
                .iter()
                .filter(|(p, _)| p.ends_with(".md"))
                .map(|(p, t)| (p.to_string(), t.to_string()))
                .collect(),
            today: Date::new(2026, 12, 2).unwrap(),
            time: None,
            snippets: BTreeMap::new(),
            bases: Default::default(),
            peers: Default::default(),
            base: None,
        };
        check(profile, &snap)
            .into_iter()
            .filter(|f| f.rule == OWNER)
            .collect()
    }

    const BUTTONS: &str = "---\ntype: note\n---\n\n# Call\n\n> [!navigation|shortcuts]\n> - [[inbox/inbox|Back]]\n\n## Activity\n";

    #[test]
    fn an_inbox_event_gets_its_owner_and_status() {
        let base = "system/vault-event-status.base";
        let files = [(PATH, BUTTONS), ("inbox/inbox.md", "# Inbox\n"), (base, "")];
        let found = owner_findings(&Profile::default(), &files);
        assert_eq!(found.len(), 1);
        assert!(!found[0].auto);
        let after = apply(&found[0]);
        assert_eq!(
            after,
            "---\ntype: note\n---\n\n# Call\n\n> [!navigation|shortcuts]\n> - [[inbox/inbox|Back]]\n\n> [!event-owner]\n> **[[inbox]]**\n>\n> ![[vault-event-status.base#Wiki status]]\n\n## Activity\n"
        );
        let fixed = [(PATH, after.as_str()), files[1], files[2]];
        assert!(owner_findings(&Profile::default(), &fixed).is_empty());
        // Without the Base: the owner only.
        let found = owner_findings(&Profile::default(), &files[..2]);
        assert!(apply(&found[0]).contains("> **[[inbox]]**\n\n## Activity"));
    }

    #[test]
    fn the_profile_sets_the_status_embed_and_a_dossier_event_its_wiki() {
        let mut profile = Profile::default();
        profile.templates.event_status = "status.base#View".into();
        let path = "dossiers/house/20261202-call/20261202-call.md";
        let note = BUTTONS.replace("inbox/inbox|Back", "dossiers/house/house|Back");
        let found = owner_findings(&profile, &[(path, &note), ("dossiers/house/house.md", "")]);
        let after = apply(&found[0]);
        assert!(
            after.contains("> [!event-owner]\n> **[[house]]**\n>\n> ![[status.base#View]]\n"),
            "{after}"
        );
    }

    #[test]
    fn an_existing_owner_block_is_left_alone() {
        let note = BUTTONS.replace(
            "\n## Activity",
            "> [!event-owner]\n> **[[dossiers/x/x#Werkwijze|X · Werkwijze]]**\n\n## Activity",
        );
        let path = "dossiers/x/20261202-call/20261202-call.md";
        let wiki = ("dossiers/x/x.md", "");
        assert!(owner_findings(&Profile::default(), &[(path, &note), wiki]).is_empty());
        // A block further down, in the Activity, does not count.
        let late = format!("{BUTTONS}\n> [!event-owner]\n> **[[x]]**\n");
        assert_eq!(
            owner_findings(&Profile::default(), &[(PATH, &late)]).len(),
            1
        );
    }

    #[test]
    fn an_owner_block_naming_another_wiki_is_pointed_at_the_owner() {
        let path = "dossiers/house/20261202-call/20261202-call.md";
        let wiki = ("dossiers/house/house.md", "");
        let block = |link: &str| {
            BUTTONS.replace(
                "\n## Activity",
                &format!("> [!event-owner]\n> **[[{link}]]**\n>\n> ![[s.base#V]]\n\n## Activity"),
            )
        };
        // The bare name, the full path and an alias all name the owner.
        for ok in [
            "house",
            "dossiers/house/house",
            "house|House",
            "house#Werkwijze",
        ] {
            let note = block(ok);
            assert!(
                owner_findings(&Profile::default(), &[(path, &note), wiki]).is_empty(),
                "{ok}"
            );
        }
        let stale = block("garden");
        let found = owner_findings(&Profile::default(), &[(path, &stale), wiki]);
        assert_eq!(found.len(), 1);
        assert!(
            found[0].message.contains("[[garden]]"),
            "{}",
            found[0].message
        );
        let after = apply(&found[0]);
        assert_eq!(after, block("house"));
        assert!(owner_findings(&Profile::default(), &[(path, &after), wiki]).is_empty());
        // Case and an escaped alias (in a table) do not matter.
        for ok in ["House", "house\\|House"] {
            let note = block(ok);
            assert!(
                owner_findings(&Profile::default(), &[(path, &note), wiki]).is_empty(),
                "{ok}"
            );
        }
        // A bare name two notes share resolves to neither.
        let twin = ("contacts/people/house/house.md", "");
        assert_eq!(
            owner_findings(&Profile::default(), &[(path, &block("house")), wiki, twin]).len(),
            1
        );
        // A stale link in the header line counts; the fix moves it out.
        let header = BUTTONS.replace(
            "\n## Activity",
            "> [!event-owner] [[garden]]\n> **[[house]]**\n\n## Activity",
        );
        let found = owner_findings(&Profile::default(), &[(path, &header), wiki]);
        assert_eq!(found.len(), 1);
        let after = apply(&found[0]);
        assert!(
            after.contains("> [!event-owner]\n> **[[house]]**\n"),
            "{after}"
        );
        assert!(owner_findings(&Profile::default(), &[(path, &after), wiki]).is_empty());
        // A block with only the status embed gets the owner line, embed kept.
        let embed = BUTTONS.replace(
            "\n## Activity",
            "> [!event-owner]\n> Status: ![[s.base#V]]\n\n## Activity",
        );
        let found = owner_findings(&Profile::default(), &[(path, &embed), wiki]);
        assert!(
            found[0].message.contains("names no wiki"),
            "{}",
            found[0].message
        );
        let after = apply(&found[0]);
        assert!(
            after.contains("> **[[house]]**\n> Status: ![[s.base#V]]"),
            "{after}"
        );
        // A wiki elsewhere with the same tail is another note.
        let other = block("dossiers/old/house-x");
        assert_eq!(
            owner_findings(&Profile::default(), &[(path, &other), wiki]).len(),
            1
        );
    }

    #[test]
    fn events_outside_a_wiki_are_unassigned() {
        let unassigned = |path: &str, files: &[(&str, &str)]| {
            let mut all = vec![(path, BUTTONS)];
            all.extend_from_slice(files);
            let snap = Snapshot {
                entries: all
                    .iter()
                    .map(|(p, _)| Entry {
                        path: (*p).into(),
                        kind: EntryKind::File,
                    })
                    .collect(),
                notes: all
                    .iter()
                    .map(|(p, t)| (p.to_string(), t.to_string()))
                    .collect(),
                today: Date::new(2026, 12, 2).unwrap(),
                time: None,
                snippets: BTreeMap::new(),
                bases: Default::default(),
                peers: Default::default(),
                base: None,
            };
            check(&Profile::default(), &snap)
                .into_iter()
                .filter(|f| f.rule == UNASSIGNED)
                .map(|f| {
                    assert!(f.fix.is_none());
                    f.message
                })
                .collect::<Vec<_>>()
        };
        let inbox = unassigned(PATH, &[("inbox/inbox.md", "")]);
        assert_eq!(inbox.len(), 1);
        assert!(inbox[0].contains("in inbox"), "{}", inbox[0]);
        assert!(inbox[0].contains("Assign to dossier"));
        // Straight under an area root, or at the vault root.
        let root = "dossiers/20261202-call/20261202-call.md";
        assert_eq!(unassigned(root, &[("dossiers/dossiers.md", "")]).len(), 1);
        let top = unassigned("20261202-call/20261202-call.md", &[]);
        assert!(
            top[0].contains("the vault root") || top[0].contains("in "),
            "{top:?}"
        );
        // A plain folder note inside a dossier keeps the event assigned.
        let deep = "dossiers/garden/20261025-bronnen/99-work/20261202-call/20261202-call.md";
        assert!(
            unassigned(
                deep,
                &[
                    ("dossiers/garden/garden.md", ""),
                    (
                        "dossiers/garden/20261025-bronnen/20261025-bronnen.md",
                        "---\ntype: reference\nevent_date: '2026-10-25'\n---\n"
                    ),
                    (
                        "dossiers/garden/20261025-bronnen/99-work/99-work.md",
                        "---\ntype: reference\n---\n"
                    ),
                ]
            )
            .is_empty()
        );
        // A folder note in the inbox is no dossier.
        let sub = "inbox/mail/20261202-call/20261202-call.md";
        assert_eq!(
            unassigned(sub, &[("inbox/inbox.md", ""), ("inbox/mail/mail.md", "")]).len(),
            1
        );
        // In a dossier or contact wiki, also in a package's sources.
        let dossier = "dossiers/house/20261202-call/20261202-call.md";
        assert!(unassigned(dossier, &[("dossiers/house/house.md", "")]).is_empty());
        let contact = "contacts/people/ann/20261202-call/20261202-call.md";
        assert!(unassigned(contact, &[("contacts/people/ann/ann.md", "")]).is_empty());
        let nested = "dossiers/house/20261111-quote/sources/20261202-call/20261202-call.md";
        assert!(
            unassigned(
                nested,
                &[
                    ("dossiers/house/house.md", ""),
                    ("dossiers/house/20261111-quote/20261111-quote.md", "")
                ]
            )
            .is_empty()
        );
    }

    #[test]
    fn a_second_fix_adds_no_second_block() {
        // Buttons below a section or a fence: found where they are added.
        for top in [
            "## Summary\n\nText.\n\n",
            "```\ncode\n```\n\n",
            "~~~\n## x\n~~~\n\n",
        ] {
            let note = BUTTONS.replace("# Call\n\n", &format!("# Call\n\n{top}"));
            let found = owner_findings(&Profile::default(), &[(PATH, &note)]);
            assert_eq!(found.len(), 1, "{top}");
            let once = apply(&found[0]);
            assert!(
                owner_findings(&Profile::default(), &[(PATH, &once)]).is_empty(),
                "{once}"
            );
        }
    }

    #[test]
    fn folders_do_not_make_the_owner_link_long_and_nested_packages_find_their_wiki() {
        let pkg = "dossiers/house/20261111-quote";
        let nested = format!("{pkg}/sources/20261110-mail/20261110-mail.md");
        let snap = Snapshot {
            entries: [
                ("dossiers", EntryKind::Folder),
                ("dossiers/house", EntryKind::Folder),
                ("dossiers/house/house.md", EntryKind::File),
                (pkg, EntryKind::Folder),
                (format!("{pkg}/20261111-quote.md").as_str(), EntryKind::File),
                (format!("{pkg}/sources").as_str(), EntryKind::Folder),
                (nested.as_str(), EntryKind::File),
            ]
            .iter()
            .map(|(p, kind)| Entry {
                path: p.to_string(),
                kind: *kind,
            })
            .collect(),
            notes: BTreeMap::from([(nested.clone(), BUTTONS.to_string())]),
            today: Date::new(2026, 12, 2).unwrap(),
            time: None,
            snippets: BTreeMap::new(),
            bases: Default::default(),
            peers: Default::default(),
            base: None,
        };
        let found: Vec<_> = check(&Profile::default(), &snap)
            .into_iter()
            .filter(|f| f.rule == OWNER)
            .collect();
        assert!(
            apply(&found[0]).contains("> **[[house]]**\n"),
            "{}",
            apply(&found[0])
        );
    }

    #[test]
    fn crlf_notes_keep_their_line_endings() {
        let note = BUTTONS.replace('\n', "\r\n");
        let found = owner_findings(&Profile::default(), &[(PATH, &note)]);
        let after = apply(&found[0]);
        assert!(!after.replace("\r\n", "").contains('\n'), "{after:?}");
        let moved = crate::move_note::set_event_owner(&after, "house", None);
        assert!(!moved.replace("\r\n", "").contains('\n'), "{moved:?}");
        assert!(moved.contains("> **[[house]]**\r\n"));
    }

    #[test]
    fn a_stub_with_an_owner_block_still_gets_its_source() {
        let stub = format!(
            "---\ntype: note\ncreated: 2026-12-02\nevent_date: 2026-12-02\n{REST}---\n\n# Call\n\n> [!navigation|shortcuts]\n> - [[inbox|Back]]\n\n> [!event-owner]\n> **[[inbox]]**\n"
        );
        let found = run(PATH, &stub);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].rule, SOURCE);
        assert!(found[0].fix.is_some());
    }

    #[test]
    fn a_new_capture_passes_every_rule() {
        let note = crate::template::event(
            &Profile::default(),
            &crate::template::Event {
                kind: "note",
                title: "Call",
                folder: "inbox/20261202-call",
                at: crate::date::DateTime {
                    date: Date::new(2026, 12, 2).unwrap(),
                    time: crate::date::Time { hour: 9, minute: 0 },
                },
                source: "Quick Note",
                status: None,
                owner: None,
                extra: &[],
                base: Some("/v"),
            },
        );
        let found = crate::rules::findings_for(
            &Profile::default(),
            &[(PATH, &note), ("inbox/inbox.md", "# Inbox\n")],
            Some("/v"),
        );
        let mine: Vec<_> = found.iter().filter(|f| f.path == PATH).collect();
        assert!(mine.iter().all(|f| f.rule != OWNER), "{mine:#?}");
    }

    #[test]
    fn wikis_are_not_events() {
        assert!(run("dossiers/topic/topic.md", "# Topic\n").is_empty());
    }
}
