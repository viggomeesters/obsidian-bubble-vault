//! Wiki rules: the frontmatter of wikis.
//!
//! - `wiki-frontmatter`: a wiki lacks `type` or one of the wiki classes in
//!   `cssclasses` (`templates` in the profile), or its `type` differs from
//!   the template of its `category`. The fix adds what is missing, from the
//!   wiki's template, and keeps every other field; a wrong type is reported
//!   only.
//! - `wiki-bases-missing`: a wiki whose template has `events` or `tasks`
//!   blocks lacks its own `<name>-events.base` or `<name>-taken.base`, the
//!   embed of it or the button to its list. The fix creates the Base,
//!   embeds it and adds the button.
//! - `wiki-locations-missing`, `wiki-toc-missing`: a wiki whose template has
//!   that block lacks it. The fix inserts it at its place in the template's
//!   order.
//!
//! A folder note inside a dated event package (a sources or attachments
//! folder of that event) is no wiki of its own; these rules skip it.

use super::layout::after_buttons;
use super::layout::{NoteKind, in_event_package, note_kind};
use super::{EntryKind, Finding, Snapshot, finding, split};
use crate::frontmatter;
use crate::profile::{Profile, WikiTemplate};
use crate::template::{base_buttons, base_files, block_span, insert_blocks, wiki_template};
use crate::writeset::{Change, WriteSet};

pub const FRONTMATTER: &str = "wiki-frontmatter";
pub const BASES: &str = "wiki-bases-missing";
pub const LOCATIONS: &str = "wiki-locations-missing";
pub const TOC: &str = "wiki-toc-missing";

pub fn check(profile: &Profile, snapshot: &Snapshot) -> Vec<Finding> {
    let mut out = Vec::new();
    for (path, text) in &snapshot.notes {
        if note_kind(profile, path) == Some(NoteKind::Wiki) && !in_event_package(path) {
            fields(profile, path, text, &mut out);
            let folder = split(path).0;
            let template = wiki_template(
                profile,
                folder,
                frontmatter::get(text, "category").as_deref(),
                frontmatter::get(text, "type").as_deref(),
            );
            if let Some(t) = template {
                bases(profile, snapshot, t, path, text, &mut out);
                for (rule, kind) in [(LOCATIONS, "locations"), (TOC, "toc")] {
                    block(profile, t, rule, kind, path, text, &mut out);
                }
            }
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

fn replace(path: &str, before: &str, after: String) -> Change {
    Change::Replace {
        path: path.to_string(),
        before: before.to_string(),
        after,
    }
}

fn block(
    profile: &Profile,
    t: &WikiTemplate,
    rule: &'static str,
    kind: &str,
    path: &str,
    text: &str,
    out: &mut Vec<Finding>,
) {
    let folder = split(path).0;
    let lines: Vec<&str> = text.split('\n').collect();
    if !t.blocks.iter().any(|b| b == kind) || block_span(&lines, kind, folder).is_some() {
        return;
    }
    let after = insert_blocks(profile, &t.blocks, text, folder, &[kind]);
    let name = if kind == "toc" {
        "table of contents (`wiki-toc`)"
    } else {
        "locations block"
    };
    out.extend(finding(
        profile,
        rule,
        path,
        None,
        format!("The {name} of a {} wiki is missing.", t.category),
        Some(WriteSet::single(replace(path, text, after))),
    ));
}

fn bases(
    profile: &Profile,
    snapshot: &Snapshot,
    t: &WikiTemplate,
    path: &str,
    text: &str,
    out: &mut Vec<Finding>,
) {
    let folder = split(path).0;
    let exists = |file: &str| {
        snapshot
            .entries
            .iter()
            .any(|e| e.kind == EntryKind::File && e.path == file)
    };
    let mut changes = Vec::new();
    let mut names = Vec::new();
    for (file, content) in base_files(profile, &t.blocks, folder) {
        let full = format!("{folder}/{file}");
        if !exists(&full) {
            // The message names no file, so it stays the same when the wiki
            // is renamed.
            let what = if file.ends_with("-events.base") {
                "events"
            } else {
                "tasks"
            };
            names.push(format!("its own {what} Base"));
            changes.push(Change::Create {
                path: full,
                content,
            });
        }
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let missing: Vec<&str> = ["events", "tasks"]
        .into_iter()
        .filter(|k| t.blocks.iter().any(|b| b == k) && block_span(&lines, k, folder).is_none())
        .collect();
    let mut after = insert_blocks(profile, &t.blocks, text, folder, &missing);
    if !missing.is_empty() {
        names.push("the embed of its Bases".to_string());
    }
    // The buttons to the lists go at the end of the shortcuts callout; without
    // one, `shortcuts` adds it first.
    let lines: Vec<String> = after.split('\n').map(String::from).collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let end = after_buttons(&refs);
    let has_shortcuts = refs[..end].iter().any(|l| {
        l.trim()
            .to_ascii_lowercase()
            .starts_with(super::layout::SHORTCUTS_HEAD)
    });
    if has_shortcuts {
        let wanted: Vec<String> = base_buttons(profile, &t.blocks, folder)
            .into_iter()
            .filter(|b| {
                let base = b.split('#').next().unwrap_or(b).trim_start_matches("> - ");
                !refs[..end]
                    .iter()
                    .any(|l| l.starts_with('>') && l.contains(base))
            })
            .collect();
        if !wanted.is_empty() {
            names.push("the buttons to its lists".to_string());
            let mut new: Vec<String> = lines[..end].to_vec();
            new.extend(wanted);
            new.extend(lines[end..].iter().cloned());
            after = new.join("\n");
        }
    }
    if names.is_empty() {
        return;
    }
    if after != text {
        changes.push(replace(path, text, after));
    }
    out.extend(finding(
        profile,
        BASES,
        path,
        None,
        format!("The wiki misses {}.", names.join(", ")),
        Some(WriteSet { changes }),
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
            .into_iter()
            .filter(|f| f.rule == FRONTMATTER)
            .collect()
    }

    /// Every finding for a wiki note and the files next to it.
    fn all(files: &[(&str, &str)]) -> Vec<Finding> {
        let snap = Snapshot {
            entries: files
                .iter()
                .map(|(p, _)| Entry {
                    path: p.to_string(),
                    kind: EntryKind::File,
                })
                .collect(),
            notes: BTreeMap::from([(files[0].0.to_string(), files[0].1.to_string())]),
            today: Date::new(2026, 12, 2).unwrap(),
            time: None,
            snippets: BTreeMap::new(),
            base: None,
        };
        check(&Profile::default(), &snap)
    }

    /// Apply every change of a fix to the note, returning the new text and
    /// the created files.
    fn applied(f: &Finding, text: &str) -> (String, Vec<String>) {
        let mut note = text.to_string();
        let mut made = Vec::new();
        for c in &f.fix.as_ref().unwrap().changes {
            match c {
                Change::Replace { after, .. } => note = after.clone(),
                Change::Create { path, .. } => made.push(path.clone()),
                other => panic!("{other:?}"),
            }
        }
        (note, made)
    }

    #[test]
    fn missing_blocks_are_reported_and_fixed_in_order() {
        const P: &str = "dossiers/garden/garden.md";
        let note = format!(
            "---\ntype: collection\ncategory: dossier\ncssclasses: {CLASSES}\n---\n\n# Garden\n\n> [!navigation|shortcuts]\n> - [[dossiers/dossiers|Back]]\n\n```wiki-toc\n```\n\n## Start\n\nText.\n"
        );
        let found = all(&[(P, &note)]);
        let rules: Vec<_> = found.iter().map(|f| f.rule).collect();
        assert_eq!(rules, [BASES, LOCATIONS]);
        let (note, made) = applied(&found[0], &note);
        assert_eq!(
            made,
            [
                "dossiers/garden/garden-events.base",
                "dossiers/garden/garden-taken.base"
            ]
        );
        // The locations block goes after the task embed, before the toc.
        let found = all(&[
            (P, &note),
            ("dossiers/garden/garden-events.base", ""),
            ("dossiers/garden/garden-taken.base", ""),
        ]);
        assert_eq!(found.len(), 1, "{found:#?}");
        let (note, _) = applied(&found[0], &note);
        assert!(
            note.ends_with("> - [[dossiers/dossiers|Back]]\n> - [[garden-events.base#Events|Events →]]\n> - [[garden-taken.base#All tasks|Tasks →]]\n\n> [!info|event-summary] Event notes\n>\n> ![[garden-events.base#Event notes]]\n\n> [!info|event-summary] Tasks\n>\n> ![[garden-taken.base#Task summary]]\n\n> [!navigation|locations]\n\n```wiki-toc\n```\n\n## Start\n\nText.\n"),
            "{note}"
        );
    }

    #[test]
    fn contacts_have_no_locations_and_existing_bases_are_kept() {
        const P: &str = "contacts/people/ada/ada.md";
        let note = format!(
            "---\ntype: entity\ncategory: person\ncssclasses: {CLASSES}\n---\n# Ada\n> [!navigation|shortcuts]\n> - [[contacts/people/people|Back]]\n> - [[ada-events.base#Events|Events →]]\n> - [[ada-taken.base#All tasks|Tasks →]]\n\n> [!info|event-summary] Event notes\n> ![[ada-events.base#Event notes]]\n\n> [!info|event-summary] Tasks\n> ![[ada-taken.base#Task summary]]\n"
        );
        let files = [
            (P, note.as_str()),
            ("contacts/people/ada/ada-events.base", ""),
            ("contacts/people/ada/ada-taken.base", ""),
        ];
        let rules: Vec<_> = all(&files).iter().map(|f| f.rule).collect();
        assert_eq!(rules, [TOC]);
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
    fn folder_notes_inside_an_event_package_are_no_wiki() {
        let bare = "---\ntype: reference\ncategory: general\n---\n";
        // Sources and rooms of a dated event package: no wiki findings.
        for path in [
            "dossiers/moving/20260720-valuation/sources/sources.md",
            "dossiers/moving/20261129-interior/16-kitchen/16-kitchen.md",
            "dossiers/moving/20261129-interior/00-general/sources/sources.md",
        ] {
            assert!(all(&[(path, bare)]).is_empty(), "{path}");
        }
        // A wiki outside a package still gets them.
        for path in [
            "dossiers/moving/moving.md",
            "dossiers/moving/kitchen/kitchen.md",
        ] {
            assert!(
                all(&[(path, bare)]).iter().any(|f| f.rule == FRONTMATTER),
                "{path}"
            );
        }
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
