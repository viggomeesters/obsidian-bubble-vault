//! Event rules: the frontmatter of dated event notes.
//!
//! - `event-frontmatter`: an event lacks `type`, `category`, `created`,
//!   `event_date`, `activity_contract` or one of the event classes in
//!   `cssclasses` (`templates` in the profile). The fix adds what is missing
//!   and keeps every other field: `type: note`, the category for its type,
//!   the date from the note's name, and the classes after the ones present.
//! - `event-source`: an event lacks `source`. Report only: the source
//!   cannot be derived.

use super::folders::dated;
use super::layout::{NoteKind, note_kind};
use super::{Finding, Snapshot, finding, split};
use crate::date::Date;
use crate::frontmatter::{self, yaml_string};
use crate::profile::Profile;
use crate::writeset::{Change, WriteSet};

pub const FRONTMATTER: &str = "event-frontmatter";
pub const SOURCE: &str = "event-source";

pub fn check(profile: &Profile, snapshot: &Snapshot) -> Vec<Finding> {
    let mut out = Vec::new();
    for (path, text) in &snapshot.notes {
        if note_kind(profile, path) != Some(NoteKind::Event) {
            continue;
        }
        let (_, name) = split(path.strip_suffix(".md").unwrap_or(path));
        let date = dated(name)
            .and_then(|(d, _)| Date::parse(&format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..])).ok());
        fields(profile, path, text, date, &mut out);
        if frontmatter::get(text, "source").is_none() {
            out.extend(finding(
                profile,
                SOURCE,
                path,
                None,
                "Event has no source: add `source:` (where it came from).",
                None,
            ));
        }
    }
    out
}

fn fields(profile: &Profile, path: &str, text: &str, date: Option<Date>, out: &mut Vec<Finding>) {
    let t = &profile.templates;
    let task = frontmatter::get(text, "type").as_deref() == Some("task");
    let date = date.map(|d| d.to_string());
    let category = yaml_string(if task {
        &t.task_category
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
    let mut names: Vec<_> = missing.iter().map(|(k, _)| format!("`{k}`")).collect();
    if !lacking.is_empty() {
        let list: Vec<&str> = lacking.iter().map(|c| c.as_str()).collect();
        names.push(format!(
            "the event classes {} in `cssclasses`",
            list.join(", ")
        ));
    }
    if names.is_empty() {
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
            if lacking.is_empty() {
                return Some(note);
            }
            let mut all = have.clone();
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
        format!("Event frontmatter misses {}.", names.join(", ")),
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
            base: None,
        };
        check(&Profile::default(), &snap)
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
    fn no_frontmatter_gets_a_block_and_source_is_reported() {
        let found = run(PATH, "# Call\n");
        let rules: Vec<_> = found.iter().map(|f| f.rule).collect();
        assert_eq!(rules, [FRONTMATTER, SOURCE]);
        assert!(
            apply(&found[0])
                .starts_with("---\ntype: note\ncategory: \"source\"\ncreated: 2026-12-02\n")
        );
        assert!(found[1].fix.is_none());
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
    fn wikis_are_not_events() {
        assert!(run("dossiers/topic/topic.md", "# Topic\n").is_empty());
    }
}
