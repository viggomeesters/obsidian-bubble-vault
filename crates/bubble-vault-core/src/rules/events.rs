//! Event rules: the frontmatter of dated event notes.
//!
//! - `event-frontmatter`: an event lacks `type`, `created` or `event_date`
//!   (tasks need no `event_date`). The fix adds the missing keys: `type: note`
//!   and the date from the note's name.
//! - `event-source`: an event lacks `source`. Report only: the source
//!   cannot be derived.

use super::folders::dated;
use super::layout::{NoteKind, note_kind};
use super::{Finding, Snapshot, finding, split};
use crate::date::Date;
use crate::frontmatter;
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
    let task = frontmatter::get(text, "type").as_deref() == Some("task");
    let date = date.map(|d| d.to_string());
    let wanted: [(&str, Option<&str>); 3] = [
        ("type", Some("note")),
        ("created", date.as_deref()),
        ("event_date", date.as_deref()),
    ];
    let missing: Vec<_> = wanted
        .iter()
        .filter(|(key, _)| !(task && *key == "event_date"))
        .filter(|(key, _)| frontmatter::get(text, key).is_none())
        .collect();
    if missing.is_empty() {
        return;
    }
    let names: Vec<_> = missing.iter().map(|(k, _)| format!("`{k}`")).collect();
    // A fix only when every missing value is known, no key is present with
    // an empty or block value (that would be overwritten) and the block parses.
    let blocked = missing.iter().any(|(key, _)| frontmatter::has(text, key));
    let after = (!blocked)
        .then(|| {
            missing
                .iter()
                .try_fold(text.to_string(), |note, (key, value)| {
                    frontmatter::set(&note, key, Some((*value)?)).ok()
                })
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

    #[test]
    fn complete_event_is_clean() {
        let note = "---\ntype: note\ncreated: 2026-12-02\nevent_date: 2026-12-02\nsource: mail\n---\n# Call\n";
        assert!(run(PATH, note).is_empty());
    }

    #[test]
    fn missing_fields_are_fixed_from_the_name() {
        let found = run(PATH, "---\nsource: mail\n---\n# Call\n");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].rule, FRONTMATTER);
        assert!(!found[0].auto);
        assert_eq!(
            apply(&found[0]),
            "---\nsource: mail\ntype: note\ncreated: 2026-12-02\nevent_date: 2026-12-02\n---\n# Call\n"
        );
    }

    #[test]
    fn existing_values_are_kept_and_tasks_need_no_event_date() {
        let note = "---\ntype: task\ncreated: \"2026-11-30\"\nsource: mail\n---\n";
        assert!(run(PATH, note).is_empty());
    }

    #[test]
    fn no_frontmatter_gets_a_block_and_source_is_reported() {
        let found = run(PATH, "# Call\n");
        let rules: Vec<_> = found.iter().map(|f| f.rule).collect();
        assert_eq!(rules, [FRONTMATTER, SOURCE]);
        assert!(apply(&found[0]).starts_with("---\ntype: note\ncreated: 2026-12-02\n"));
        assert!(found[1].fix.is_none());
    }

    #[test]
    fn invalid_date_in_name_reports_without_fix() {
        let path = "inbox/20261340-x/20261340-x.md";
        let found = run(path, "---\ntype: note\nsource: x\n---\n");
        assert_eq!(found.len(), 1);
        assert!(found[0].fix.is_none());
    }

    #[test]
    fn block_values_are_never_overwritten() {
        let note = "---\ntype:\n  - meeting\n  - call\nsource: x\n---\n";
        let found = run(PATH, note);
        assert_eq!(found.len(), 1);
        assert!(found[0].fix.is_none());
    }

    #[test]
    fn crlf_is_kept_and_skipped_folders_are_ignored() {
        let found = run(PATH, "---\r\nsource: x\r\n---\r\n");
        assert!(apply(&found[0]).contains("type: note\r\ncreated: 2026-12-02\r\n"));
        assert!(run("archive/20261202-x/20261202-x.md", "# X\n").is_empty());
        assert!(run("system/20261202-x/20261202-x.md", "# X\n").is_empty());
    }

    #[test]
    fn wikis_are_not_events() {
        assert!(run("dossiers/topic/topic.md", "# Topic\n").is_empty());
    }
}
