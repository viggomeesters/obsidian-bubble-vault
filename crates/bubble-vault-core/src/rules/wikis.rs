//! Wiki rules: the frontmatter of wikis.
//!
//! - `wiki-frontmatter`: a wiki lacks `type` or one of the wiki classes in
//!   `cssclasses` (`templates` in the profile), or its `type` differs from
//!   the template of its `category`. The fix adds what is missing, from the
//!   wiki's template, and keeps every other field; a wrong type is reported
//!   only.

use super::layout::{NoteKind, note_kind};
use super::{Finding, Snapshot, finding, split};
use crate::frontmatter;
use crate::profile::Profile;
use crate::template::wiki_template;
use crate::writeset::{Change, WriteSet};

pub const FRONTMATTER: &str = "wiki-frontmatter";

pub fn check(profile: &Profile, snapshot: &Snapshot) -> Vec<Finding> {
    let mut out = Vec::new();
    for (path, text) in &snapshot.notes {
        if note_kind(profile, path) == Some(NoteKind::Wiki) {
            fields(profile, path, text, &mut out);
        }
    }
    out
}

fn fields(profile: &Profile, path: &str, text: &str, out: &mut Vec<Finding>) {
    let folder = split(path).0;
    let category = frontmatter::get(text, "category");
    let kind = frontmatter::get(text, "type");
    let template = wiki_template(profile, folder, category.as_deref(), kind.as_deref());
    let mut names = Vec::new();
    let mut wrong = None;
    match (&kind, template) {
        (None, Some(_)) => names.push("`type`".to_string()),
        (Some(have), Some(t))
            if category.as_deref() == Some(t.category.as_str()) && *have != t.kind =>
        {
            wrong = Some(format!(
                "`type` is `{have}`, a {} wiki is `{}`",
                t.category, t.kind
            ));
        }
        _ => {}
    }
    let have = frontmatter::list(text, "cssclasses").unwrap_or_default();
    let lacking: Vec<&str> = profile
        .templates
        .wiki_cssclasses
        .iter()
        .filter(|c| !have.contains(c))
        .map(String::as_str)
        .collect();
    if !lacking.is_empty() {
        names.push(format!(
            "the wiki classes {} in `cssclasses`",
            lacking.join(", ")
        ));
    }
    if names.is_empty() && wrong.is_none() {
        return;
    }
    let mut parts = Vec::new();
    if !names.is_empty() {
        parts.push(format!("Wiki frontmatter misses {}.", names.join(", ")));
    }
    parts.extend(wrong.map(|w| format!("{w}.")));
    // A fix only for what is missing, when no key is present with an empty
    // or block value (that would be overwritten) and the block parses.
    let blocked = kind.is_none() && frontmatter::has(text, "type");
    let fix = (!names.is_empty() && !blocked)
        .then(|| {
            let mut note = text.to_string();
            if kind.is_none() {
                note = frontmatter::set(&note, "type", Some(&template?.kind)).ok()?;
            }
            if !lacking.is_empty() {
                let mut all = have.clone();
                all.extend(lacking.iter().map(|c| c.to_string()));
                note = frontmatter::set(&note, "cssclasses", Some(&frontmatter::flow_list(&all)))
                    .ok()?;
            }
            Some(WriteSet::single(Change::Replace {
                path: path.to_string(),
                before: text.to_string(),
                after: note,
            }))
        })
        .flatten();
    out.extend(finding(
        profile,
        FRONTMATTER,
        path,
        None,
        parts.join(" "),
        fix,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::date::Date;
    use crate::rules::{Entry, EntryKind};
    use std::collections::BTreeMap;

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

    const CLASSES: &str = "[folder-note, vault-navigation, vault-dashboard, vault-wiki, vault-wiki-direct, vault-wiki-events]";

    #[test]
    fn complete_wiki_is_clean() {
        let note =
            format!("---\ntype: collection\ncategory: dossier\ncssclasses: {CLASSES}\n---\n");
        assert!(run("dossiers/garden/garden.md", &note).is_empty());
        // A project without category is fine too.
        let note = format!("---\ntype: project\ncssclasses: {CLASSES}\n---\n");
        assert!(run("dossiers/app/app.md", &note).is_empty());
    }

    #[test]
    fn missing_type_and_classes_come_from_the_template() {
        let found = run(
            "contacts/people/ada/ada.md",
            "---\nname: Ada\ncssclasses: [extra, vault-wiki]\n---\n# Ada\n",
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].rule, FRONTMATTER);
        assert_eq!(
            apply(&found[0]),
            "---\nname: Ada\ncssclasses: [extra, vault-wiki, folder-note, vault-navigation, vault-dashboard, vault-wiki-direct, vault-wiki-events]\ntype: entity\n---\n# Ada\n"
        );
        assert!(run("contacts/people/ada/ada.md", &apply(&found[0])).is_empty());
        // Elsewhere the first template (dossier) applies.
        let found = run("dossiers/garden/garden.md", "# Garden\n");
        assert!(apply(&found[0]).contains("type: collection\n"));
    }

    #[test]
    fn wrong_type_for_the_category_is_reported_only() {
        let note = format!("---\ntype: reference\ncategory: person\ncssclasses: {CLASSES}\n---\n");
        let found = run("dossiers/ada/ada.md", &note);
        assert_eq!(found.len(), 1);
        assert!(
            found[0].message.contains("`entity`"),
            "{}",
            found[0].message
        );
        assert!(found[0].fix.is_none());
    }
}
