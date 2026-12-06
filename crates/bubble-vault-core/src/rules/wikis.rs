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
//! - `wiki-base-views`: an embed or link with a view anchor to the wiki's
//!   own Base (`![[x-events.base#View]]`) names a view the Base lacks. The
//!   fix renames the anchor when one view matches it loosely (case, spaces
//!   and hyphens aside). With `bases_from` in the template, an own Base
//!   whose views differ from the reference wiki's is one finding; its fix
//!   copies the reference Base and sets the wiki's anchors as the reference
//!   wiki's, keeping the labels.
//! - `wiki-project-meta-missing`: a wiki whose template has the
//!   `project-meta` block has a field of `templates.project_meta` in its
//!   frontmatter that no project-meta bar shows. The fix adds it in the
//!   bar's style (a titled callout per field, or `**Label** value` on the
//!   one line), with the value from the frontmatter.
//!
//! A folder note inside a dated event package (a sources or attachments
//! folder of that event) is no wiki of its own; these rules skip it.

use std::collections::{BTreeMap, BTreeSet};

use super::layout::{NoteKind, after_buttons, in_event_package, meta_field, note_kind};
use super::{EntryKind, Finding, Snapshot, callout_head, finding, split};
use crate::bases::{
    Anchor, align_anchors, anchors, copy_reference, normalised, reference, reference_note,
    rename_anchors, unique_match, view_names, wiki_base_files,
};
use crate::frontmatter;
use crate::profile::{Profile, WikiTemplate};
use crate::template::{
    base_buttons, block_span, events_base, insert_blocks, project_meta_label, project_meta_value,
    tasks_base, wiki_template, within,
};
use crate::writeset::{Change, WriteSet};

pub const FRONTMATTER: &str = "wiki-frontmatter";
pub const BASES: &str = "wiki-bases-missing";
pub const LOCATIONS: &str = "wiki-locations-missing";
pub const TOC: &str = "wiki-toc-missing";
pub const BASE_VIEWS: &str = "wiki-base-views";
pub const PROJECT_META: &str = "wiki-project-meta-missing";

pub fn check(profile: &Profile, snapshot: &Snapshot) -> Vec<Finding> {
    let mut out = Vec::new();
    let wikis = || wiki_texts(profile, snapshot);
    // The project-meta fields each wiki with a bar shows: the house design.
    // Per field the number of wikis showing it, and the number of wikis
    // with a bar, so each wiki can leave out its own share.
    let shown: BTreeMap<&str, BTreeSet<String>> = wikis()
        .filter_map(|(p, t)| {
            let bars = bars(profile, t);
            (!bars.is_empty()).then(|| {
                (
                    p.as_str(),
                    bars.into_iter().flat_map(|b| b.fields).collect(),
                )
            })
        })
        .collect();
    // The bar style of the house design: titled callouts (one per field)
    // when most wikis with a bar have them, else the one-line bar.
    let (titled, one_line) = wikis().fold((0usize, 0usize), |(t, o), (_, text)| {
        let bars = bars(profile, text);
        match (bars.is_empty(), bars.iter().any(|b| b.titled)) {
            (true, _) => (t, o),
            (false, true) => (t + 1, o),
            (false, false) => (t, o + 1),
        }
    });
    let titled_house = titled > one_line;
    let mut showing: BTreeMap<&str, usize> = BTreeMap::new();
    for fields in shown.values() {
        for f in fields {
            *showing.entry(f.as_str()).or_default() += 1;
        }
    }
    let peers = peers(profile, snapshot);
    for (path, text) in &snapshot.notes {
        if note_kind(profile, path) == Some(NoteKind::Wiki) && !in_event_package(path) {
            fields(profile, &peers, path, text, &mut out);
            let folder = split(path).0;
            let template = wiki_template(
                profile,
                folder,
                frontmatter::get(text, "category").as_deref(),
                frontmatter::get(text, "type").as_deref(),
            );
            if let Some(t) = template {
                bases(profile, snapshot, t, path, text, &mut out);
                base_views(profile, snapshot, t, path, text, &mut out);
                for (rule, kind) in [(LOCATIONS, "locations"), (TOC, "toc")] {
                    block(profile, t, rule, kind, path, text, &mut out);
                }
                // A field that no other wiki with a bar shows is not part of
                // the house design; without other wikis with bars every
                // field counts.
                let own = shown.get(path.as_str());
                let others = shown.len() - usize::from(own.is_some());
                let house = |f: &str| {
                    let mine = own.is_some_and(|o| o.contains(f));
                    others == 0 || showing.get(f).copied().unwrap_or(0) > usize::from(mine)
                };
                project_meta(profile, t, path, text, &house, titled_house, &mut out);
            }
        }
    }
    out
}

/// Every wiki the snapshot knows: those in `notes`, and the reduced
/// `peers` that `notes` does not hold.
fn wiki_texts<'s>(
    profile: &'s Profile,
    snapshot: &'s Snapshot,
) -> impl Iterator<Item = (&'s String, &'s String)> {
    snapshot
        .notes
        .iter()
        .chain(
            snapshot
                .peers
                .iter()
                .filter(|(p, _)| !snapshot.notes.contains_key(*p)),
        )
        .filter(|(p, _)| note_kind(profile, p) == Some(NoteKind::Wiki) && !in_event_package(p))
}

/// A wiki reduced to what the rules comparing wikis read: its `category`
/// (the category of a template folder) and its project-meta callouts, head
/// and body lines (the house design). The rest is left out, so a check on
/// one note can carry every other wiki cheaply.
pub fn peer_text(text: &str) -> String {
    let mut out = frontmatter::get(text, "category").map_or_else(String::new, |c| {
        format!("---\ncategory: {}\n---\n", frontmatter::yaml_string(&c))
    });
    let mut inside = false;
    for line in frontmatter::body(text).unwrap_or(text).split('\n') {
        if let Some((_, meta)) = callout_head(line) {
            inside = meta == "project-meta";
        } else if !line.starts_with('>') {
            inside = false;
        }
        if inside {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// The template whose (non-empty) folder lies closest around `folder`,
/// that folder itself excluded (its folder note indexes the wikis).
fn folder_template<'a>(profile: &'a Profile, folder: &str) -> Option<&'a WikiTemplate> {
    profile
        .templates
        .wiki
        .iter()
        .filter(|t| within(folder, &t.folder) && folder != t.folder.trim_matches('/'))
        .max_by_key(|t| t.folder.trim_matches('/').len())
}

/// Per template folder: the wikis in it and those with its template's
/// category.
type Peers<'a> = BTreeMap<&'a str, (usize, usize)>;

fn peers<'a>(profile: &'a Profile, snapshot: &Snapshot) -> Peers<'a> {
    let mut out = Peers::new();
    for (path, text) in wiki_texts(profile, snapshot) {
        if let Some(t) = folder_template(profile, split(path).0) {
            let entry = out.entry(t.folder.as_str()).or_default();
            entry.0 += 1;
            if frontmatter::get(text, "category").as_deref() == Some(t.category.as_str()) {
                entry.1 += 1;
            }
        }
    }
    out
}

fn fields(profile: &Profile, peers: &Peers, path: &str, text: &str, out: &mut Vec<Finding>) {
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
    // A category no template has, in the folder of a template whose
    // category most other wikis there have: probably the folder's category
    // under another name. Where the other wikis share that unknown category
    // too (index wikis among contacts, say), it is the folder's own design.
    let all = &profile.templates.wiki;
    let stray = category
        .as_deref()
        .filter(|c| !all.iter().any(|t| t.category == *c))
        .and_then(|c| {
            let t = folder_template(profile, folder)?;
            // This wiki counts in the total, never in the matches.
            let (total, matching) = peers.get(t.folder.as_str()).copied().unwrap_or_default();
            (matching * 2 > total.saturating_sub(1)).then_some(())?;
            Some(format!(
                "`category` is `{c}`, which no wiki template has; the template of `{}` is `{}`",
                t.folder.trim_matches('/'),
                t.category
            ))
        });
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
    if names.is_empty() && wrong.is_none() && stray.is_none() {
        return;
    }
    let mut parts = Vec::new();
    if !names.is_empty() {
        parts.push(format!("Wiki frontmatter misses {}.", names.join(", ")));
    }
    parts.extend(wrong.map(|w| format!("{w}.")));
    parts.extend(stray.map(|w| format!("{w}.")));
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
    // The views of the Bases this fix creates, to set new anchors by.
    let mut created = BTreeMap::new();
    for (file, content) in wiki_base_files(profile, t, folder, &snapshot.bases) {
        let full = format!("{folder}/{file}");
        if !exists(&full) {
            created.insert(file.clone(), view_names(&content).unwrap_or_default());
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
    if !created.is_empty() {
        after = align_anchors(
            &after,
            folder,
            &created,
            reference_wiki(snapshot, t, folder),
        );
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

/// The reference wiki's text and folder, when the template has one other
/// than this wiki and the snapshot holds its note.
fn reference_wiki<'s>(
    snapshot: &'s Snapshot,
    t: &'s WikiTemplate,
    folder: &str,
) -> Option<(&'s str, &'s str)> {
    let (ref_folder, _) = reference(t).filter(|(f, _)| *f != folder)?;
    let text = snapshot.notes.get(&reference_note(t)?)?;
    Some((text.as_str(), ref_folder))
}

/// True when an anchor's link points at the wiki's own Base `name`.
fn own(a: &Anchor, folder: &str, name: &str) -> bool {
    a.file == name || a.file == format!("{folder}/{name}")
}

fn base_views(
    profile: &Profile,
    snapshot: &Snapshot,
    t: &WikiTemplate,
    path: &str,
    text: &str,
    out: &mut Vec<Finding>,
) {
    let folder = split(path).0;
    // The own Bases the snapshot holds whose views can be read: file name →
    // views. A Base whose `views:` this reader cannot follow is unknown and
    // gets no finding.
    let mut views: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for name in [events_base(folder), tasks_base(folder)] {
        if let Some(names) = snapshot
            .bases
            .get(&format!("{folder}/{name}"))
            .and_then(|b| view_names(b))
        {
            views.insert(name, names);
        }
    }
    if views.is_empty() {
        return;
    }
    // Against the reference wiki: Bases whose views differ get its copy, but
    // only when the copy loses no own view and can be made safely; otherwise
    // the difference is reported without a fix.
    let mut copies = Vec::new();
    let mut parts = Vec::new();
    let mut safe = true;
    if let Some((ref_folder, _)) = reference(t).filter(|(f, _)| *f != folder) {
        for (name, ref_name) in [
            (events_base(folder), events_base(ref_folder)),
            (tasks_base(folder), tasks_base(ref_folder)),
        ] {
            let (Some(have), Some(theirs)) = (
                views.get(&name),
                snapshot.bases.get(&format!("{ref_folder}/{ref_name}")),
            ) else {
                continue;
            };
            let Some(wanted) = view_names(theirs) else {
                continue;
            };
            if *have == wanted {
                continue;
            }
            parts.push(format!(
                "`{name}` has the views {}, the reference wiki's has {}",
                list(have),
                list(&wanted)
            ));
            let theirs_norm: Vec<String> = wanted.iter().map(|v| normalised(v)).collect();
            let subset = have.iter().all(|v| theirs_norm.contains(&normalised(v)));
            match copy_reference(theirs, ref_folder, folder) {
                Some(copy) if subset => copies.push((name, copy, wanted)),
                _ => safe = false,
            }
        }
    }
    if !parts.is_empty() {
        let fix = safe.then(|| {
            let mut changes = Vec::new();
            // Only the copied Bases' anchors move; valid ones stay.
            let mut copied = BTreeMap::new();
            for (name, copy, wanted) in &copies {
                let full = format!("{folder}/{name}");
                changes.push(replace(&full, &snapshot.bases[&full], copy.clone()));
                copied.insert(name.clone(), wanted.clone());
            }
            let after = align_anchors(text, folder, &copied, reference_wiki(snapshot, t, folder));
            if after != text {
                changes.push(replace(path, text, after));
            }
            WriteSet { changes }
        });
        out.extend(finding(
            profile,
            BASE_VIEWS,
            path,
            None,
            format!(
                "The wiki's own Bases differ from the reference wiki `{}`: {}.",
                t.bases_from.trim_matches('/'),
                parts.join("; ")
            ),
            fix,
        ));
        // The anchors follow with the copy; broken ones show after the fix.
        return;
    }
    // Anchors to an own Base that name a view it lacks, per line.
    let mut broken: BTreeMap<usize, Vec<(&Anchor, Option<String>)>> = BTreeMap::new();
    let found = anchors(text);
    for a in &found {
        let Some((_, have)) = views.iter().find(|(name, _)| own(a, folder, name)) else {
            continue;
        };
        if !have.contains(&a.view) {
            broken
                .entry(a.line)
                .or_default()
                .push((a, unique_match(have, &a.view)));
        }
    }
    for (line, items) in broken {
        let message = items
            .iter()
            .map(|(a, to)| {
                let have = &views[a.name()];
                match to {
                    Some(to) => format!(
                        "`{}#{}` names a view `{}` lacks; it has `{to}`",
                        a.file,
                        a.view,
                        a.name()
                    ),
                    None => format!(
                        "`{}#{}` names a view `{}` lacks (views: {})",
                        a.file,
                        a.view,
                        a.name(),
                        list(have)
                    ),
                }
            })
            .collect::<Vec<_>>()
            .join("; ");
        let fix = items
            .iter()
            .map(|(a, to)| Some((*a, to.clone()?)))
            .collect::<Option<Vec<_>>>()
            .map(|renames| WriteSet::single(replace(path, text, rename_anchors(text, &renames))));
        out.extend(finding(
            profile,
            BASE_VIEWS,
            path,
            Some(line + 1),
            format!("{message}."),
            fix,
        ));
    }
}

fn list(names: &[String]) -> String {
    if names.is_empty() {
        return "none".to_string();
    }
    names
        .iter()
        .map(|n| format!("`{n}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A project-meta bar of the wiki.
struct Bar {
    /// One past its last line.
    end: usize,
    /// `> [!info|project-meta] Label` with the value below it.
    titled: bool,
    /// The fields of `templates.project_meta` it shows.
    fields: Vec<String>,
    /// Every part is such a field the frontmatter holds.
    rendered: bool,
}

fn bars(profile: &Profile, text: &str) -> Vec<Bar> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        if callout_head(line).is_none_or(|(_, meta)| meta != "project-meta") {
            continue;
        }
        let start = i;
        while i < lines.len() && lines[i].starts_with('>') && callout_head(lines[i]).is_none() {
            i += 1;
        }
        let body: Vec<&str> = lines[start..i]
            .iter()
            .map(|l| l[1..].trim().trim_end_matches('\r'))
            .filter(|l| !l.is_empty())
            .collect();
        let title = line
            .split_once(']')
            .map_or("", |(_, t)| t.trim_start_matches(['-', '+']).trim());
        let title_field = meta_field(profile, &format!("**{title}**"));
        let item = |l: &str| ["- ", "* ", "+ "].iter().any(|m| l.starts_with(m));
        let titled = title_field.is_some()
            && body.len() == 1
            && !item(body[0])
            && !body[0].starts_with("**")
            && !body[0].contains(" · ");
        let parts: Vec<&str> = body
            .iter()
            .flat_map(|l| {
                ["- ", "* ", "+ "]
                    .iter()
                    .find_map(|m| l.strip_prefix(m))
                    .unwrap_or(l)
                    .split(" · ")
            })
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect();
        let (fields, rendered) = if titled {
            (vec![title_field.unwrap_or_default().to_string()], false)
        } else {
            let fields: Vec<String> = parts
                .iter()
                .filter_map(|p| meta_field(profile, p))
                .map(String::from)
                .collect();
            let rendered = parts.iter().all(|p| {
                meta_field(profile, p).is_some_and(|f| frontmatter::get(text, f).is_some())
            });
            (fields, rendered)
        };
        out.push(Bar {
            end: i,
            titled,
            fields,
            rendered,
        });
    }
    out
}

fn project_meta(
    profile: &Profile,
    t: &WikiTemplate,
    path: &str,
    text: &str,
    house: &dyn Fn(&str) -> bool,
    titled_house: bool,
    out: &mut Vec<Finding>,
) {
    if !t.blocks.iter().any(|b| b == "project-meta") {
        return;
    }
    let bars = bars(profile, text);
    let shown: Vec<&str> = bars
        .iter()
        .flat_map(|b| b.fields.iter().map(String::as_str))
        .collect();
    let missing: Vec<(&str, String)> = profile
        .templates
        .project_meta
        .iter()
        .filter(|f| !shown.contains(&f.as_str()) && house(f))
        .filter_map(|f| Some((f.as_str(), frontmatter::get(text, f)?)))
        .collect();
    if missing.is_empty() {
        return;
    }
    let folder = split(path).0;
    let lines: Vec<&str> = text.split('\n').collect();
    // `months`: write a `YYYY-MM` value out as a month ("oktober 2026"),
    // as the house design does; only for a wiki that has no bar yet.
    let titled_callouts = |missing: &[(&str, String)], months: bool| -> Vec<String> {
        let mut new = Vec::new();
        for (i, (field, value)) in missing.iter().enumerate() {
            if i > 0 {
                new.push(String::new());
            }
            new.push(format!(
                "> [!info|project-meta] {}",
                project_meta_label(profile, field)
            ));
            let shown = project_meta_value(profile, value);
            let shown = match months {
                true => crate::date::Date::month_year(&shown, profile.locale).unwrap_or(shown),
                false => shown,
            };
            new.push(format!("> {shown}"));
        }
        new
    };
    let after = if bars.is_empty() {
        let placed = insert_blocks(profile, &t.blocks, text, folder, &["project-meta"]);
        let placed_lines: Vec<&str> = placed.split('\n').collect();
        match block_span(&placed_lines, "project-meta", folder) {
            // The house design has a titled callout per field: put those
            // where the one-line bar would go.
            Some((start, end)) if titled_house => {
                let mut new: Vec<String> = placed_lines[..start]
                    .iter()
                    .map(|l| l.to_string())
                    .collect();
                new.extend(titled_callouts(&missing, true));
                new.extend(placed_lines[end..].iter().map(|l| l.to_string()));
                new.join("\n")
            }
            _ => placed,
        }
    } else if let Some(last) = bars.iter().rev().find(|b| b.titled) {
        // A titled callout per field, after the last bar.
        let mut new: Vec<String> = lines[..last.end].iter().map(|l| l.to_string()).collect();
        new.push(String::new());
        new.extend(titled_callouts(&missing, false));
        new.extend(lines[last.end..].iter().map(|l| l.to_string()));
        new.join("\n")
    } else if bars.iter().all(|b| b.rendered) {
        // `project-meta-format` renders this bar from the frontmatter.
        return;
    } else {
        // Manual text on the one line: add the fields at its end.
        let bar = bars.iter().find(|b| !b.rendered).unwrap_or(&bars[0]);
        let mut new: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        let last = (0..bar.end)
            .rev()
            .find(|&i| new[i].starts_with('>') && !new[i][1..].trim().is_empty())
            .filter(|&i| callout_head(&new[i]).is_none());
        let added: Vec<String> = missing
            .iter()
            .map(|(f, v)| {
                format!(
                    "**{}** {}",
                    project_meta_label(profile, f),
                    project_meta_value(profile, v)
                )
            })
            .collect();
        match last {
            Some(i) => {
                let cr = if new[i].ends_with('\r') { "\r" } else { "" };
                let line = new[i].trim_end_matches('\r').trim_end().to_string();
                new[i] = format!("{line} · {}{cr}", added.join(" · "));
            }
            None => new.insert(bar.end, format!("> {}", added.join(" · "))),
        }
        new.join("\n")
    };
    let names: Vec<String> = missing.iter().map(|(f, _)| format!("`{f}`")).collect();
    out.extend(finding(
        profile,
        PROJECT_META,
        path,
        None,
        format!(
            "The project-meta bar does not show {} from the frontmatter.",
            names.join(", ")
        ),
        (after != text).then(|| WriteSet::single(replace(path, text, after))),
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
            bases: Default::default(),
            peers: Default::default(),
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
            bases: Default::default(),
            peers: Default::default(),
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
    /// The findings of `rule` for wiki notes (`notes`) and Bases (`bases`).
    fn with_bases(
        profile: &Profile,
        rule: &str,
        notes: &[(&str, &str)],
        bases: &[(&str, &str)],
    ) -> Vec<Finding> {
        let snap = Snapshot {
            entries: notes
                .iter()
                .chain(bases)
                .map(|(p, _)| Entry {
                    path: p.to_string(),
                    kind: EntryKind::File,
                })
                .collect(),
            notes: notes
                .iter()
                .map(|(p, t)| (p.to_string(), t.to_string()))
                .collect(),
            today: Date::new(2026, 12, 2).unwrap(),
            time: None,
            snippets: BTreeMap::new(),
            bases: bases
                .iter()
                .map(|(p, t)| (p.to_string(), t.to_string()))
                .collect(),
            base: None,
            peers: BTreeMap::new(),
        };
        check(profile, &snap)
            .into_iter()
            .filter(|f| f.rule == rule)
            .collect()
    }

    /// The text a fix writes to `path`.
    fn written(f: &Finding, path: &str) -> String {
        f.fix
            .as_ref()
            .unwrap()
            .changes
            .iter()
            .find_map(|c| match c {
                Change::Replace { path: p, after, .. } if p == path => Some(after.clone()),
                Change::Create { path: p, content } if p == path => Some(content.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no change to {path}"))
    }

    fn views(names: &[&str]) -> String {
        let mut out = "filters:\n  and:\n    - file.ext == \"md\"\nviews:\n".to_string();
        for n in names {
            out.push_str(&format!(
                "  - type: table\n    name: {n}\n    order:\n      - file.name\n"
            ));
        }
        out
    }

    #[test]
    fn base_view_anchors_are_renamed_when_one_view_matches() {
        const P: &str = "dossiers/garden/garden.md";
        let note = format!(
            "---\ntype: collection\ncategory: dossier\ncssclasses: {CLASSES}\n---\n# Garden\n> [!navigation|shortcuts]\n> - [[garden-events.base#Events|Events →]]\n> - [[garden-taken.base#Taken|Taken →]]\n\n> [!info|event-summary] Event notes\n> ![[garden-events.base#eventnotes]]\n"
        );
        let events = views(&["Events", "Event notes"]);
        let tasks = views(&["Alle dossiertaken", "Taaksamenvatting"]);
        let bases = [
            ("dossiers/garden/garden-events.base", events.as_str()),
            ("dossiers/garden/garden-taken.base", tasks.as_str()),
        ];
        let found = with_bases(&Profile::default(), BASE_VIEWS, &[(P, &note)], &bases);
        assert_eq!(found.len(), 2, "{found:#?}");
        // `Taken` matches no view: reported only, with the views it has.
        assert_eq!(found[0].line, Some(9));
        assert!(found[0].fix.is_none());
        assert!(
            found[0]
                .message
                .contains("`Alle dossiertaken`, `Taaksamenvatting`")
        );
        // `eventnotes` matches `Event notes` loosely: renamed.
        assert_eq!(found[1].line, Some(12));
        let fixed = written(&found[1], P);
        assert!(
            fixed.ends_with("> ![[garden-events.base#Event notes]]\n"),
            "{fixed}"
        );
        let again = with_bases(&Profile::default(), BASE_VIEWS, &[(P, &fixed)], &bases);
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].line, Some(9));
        // A wiki whose anchors all name views is clean; Bases left out of
        // the snapshot are not checked.
        let clean = fixed.replace("#Taken|", "#Alle dossiertaken|");
        assert!(with_bases(&Profile::default(), BASE_VIEWS, &[(P, &clean)], &bases).is_empty());
        assert!(with_bases(&Profile::default(), BASE_VIEWS, &[(P, &note)], &[]).is_empty());
    }

    const REFERENCE_PROFILE: &str = "[[templates.wiki]]\ncategory = \"work\"\ntype = \"project\"\nfolder = \"dossiers\"\nfrontmatter = \"layer: wiki\"\nblocks = [\"events\", \"tasks\"]\nbases_from = \"dossiers/ref\"\n";

    const REF_WIKI: &str = "---\ntype: project\ncategory: work\n---\n# Ref\n> [!navigation|shortcuts]\n> - [[ref-events.base#Events|Events →]]\n> - [[ref-taken.base#Alle dossiertaken|Taken →]]\n\n> [!info|event-summary] Eventnotes\n>\n> ![[ref-events.base#Event notes]]\n\n> [!info|event-summary] Taken\n>\n> ![[ref-taken.base#Taaksamenvatting]]\n";

    fn reference_bases() -> [(String, String); 2] {
        let events = format!(
            "filters:\n  and:\n    - file.path == \"dossiers/ref/ref.md\" || file.folder == \"dossiers/ref/\" + file.name\n{}",
            views(&["Events", "Event notes"]).replacen(
                "filters:\n  and:\n    - file.ext == \"md\"\n",
                "",
                1
            )
        );
        let tasks = format!(
            "filters:\n  and:\n    - file.inFolder(\"dossiers/ref\")\n{}",
            views(&["Alle dossiertaken", "Open dossiertaken", "Taaksamenvatting"]).replacen(
                "filters:\n  and:\n    - file.ext == \"md\"\n",
                "",
                1
            )
        );
        [
            ("dossiers/ref/ref-events.base".into(), events),
            ("dossiers/ref/ref-taken.base".into(), tasks),
        ]
    }

    #[test]
    fn bases_unlike_the_reference_wiki_are_copied_with_its_anchors() {
        let profile = Profile::from_toml(REFERENCE_PROFILE).unwrap();
        const P: &str = "dossiers/sales/sales.md";
        let note = "---\ntype: project\ncategory: work\n---\n# Sales\n> [!navigation|shortcuts]\n> - [[sales-events.base#Events|Events →]]\n> - [[sales-taken.base#Alle taken|Mijn taken →]]\n\n> [!info|event-summary] Eventnotes\n>\n> ![[sales-events.base#Eventnotes]]\n\n> [!info|event-summary] Taken\n>\n> ![[sales-taken.base#Taaksamenvatting]]\n";
        let [(re, ref_events), (rt, ref_tasks)] = reference_bases();
        // Every own view is one of the reference's (loosely): the copy
        // loses nothing.
        let own_events = views(&["Events", "Eventnotes"]);
        let own_tasks = views(&["Alle dossiertaken", "Taaksamenvatting"]);
        let bases = [
            (re.as_str(), ref_events.as_str()),
            (rt.as_str(), ref_tasks.as_str()),
            ("dossiers/sales/sales-events.base", own_events.as_str()),
            ("dossiers/sales/sales-taken.base", own_tasks.as_str()),
        ];
        let notes = [(P, note), ("dossiers/ref/ref.md", REF_WIKI)];
        let found = with_bases(&profile, BASE_VIEWS, &notes, &bases);
        // One finding for the wiki, none for the reference wiki itself.
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!((found[0].path.as_str(), found[0].line), (P, None));
        let events = written(&found[0], "dossiers/sales/sales-events.base");
        let tasks = written(&found[0], "dossiers/sales/sales-taken.base");
        assert!(events.contains(
            "file.path == \"dossiers/sales/sales.md\" || file.folder == \"dossiers/sales/\""
        ));
        assert!(tasks.contains("file.inFolder(\"dossiers/sales\")"));
        assert!(!events.contains("ref") && !tasks.contains("ref"));
        assert_eq!(
            crate::bases::view_names(&tasks).unwrap(),
            ["Alle dossiertaken", "Open dossiertaken", "Taaksamenvatting"]
        );
        let wiki = written(&found[0], P);
        assert!(
            wiki.contains("> - [[sales-taken.base#Alle dossiertaken|Mijn taken →]]\n"),
            "{wiki}"
        );
        assert!(
            wiki.contains("> ![[sales-events.base#Event notes]]\n"),
            "{wiki}"
        );
        assert!(wiki.contains("> ![[sales-taken.base#Taaksamenvatting]]\n"));
        // After the fix: clean.
        let bases = [
            (re.as_str(), ref_events.as_str()),
            (rt.as_str(), ref_tasks.as_str()),
            ("dossiers/sales/sales-events.base", events.as_str()),
            ("dossiers/sales/sales-taken.base", tasks.as_str()),
        ];
        let notes = [(P, wiki.as_str()), ("dossiers/ref/ref.md", REF_WIKI)];
        assert!(with_bases(&profile, BASE_VIEWS, &notes, &bases).is_empty());
    }

    #[test]
    fn base_copies_keep_own_views_and_valid_anchors() {
        let profile = Profile::from_toml(REFERENCE_PROFILE).unwrap();
        const P: &str = "dossiers/sales/sales.md";
        let [(re, ref_events), (rt, ref_tasks)] = reference_bases();
        // Only the events Base deviates; the tasks button and the `#Events`
        // embed are valid and stay as they are.
        let note = "---\ntype: project\ncategory: work\n---\n# Sales\n> [!navigation|shortcuts]\n> - [[sales-taken.base#Open dossiertaken|Open →]]\n\n> ![[sales-events.base#Events]]\n> ![[sales-events.base#Eventnotes]]\n";
        let own_events = views(&["Events", "Eventnotes"]);
        let bases = [
            (re.as_str(), ref_events.as_str()),
            (rt.as_str(), ref_tasks.as_str()),
            ("dossiers/sales/sales-events.base", own_events.as_str()),
            (
                "dossiers/sales/sales-taken.base",
                ref_tasks.replace("dossiers/ref", "dossiers/sales").leak(),
            ),
        ];
        let notes = [(P, note), ("dossiers/ref/ref.md", REF_WIKI)];
        let found = with_bases(&profile, BASE_VIEWS, &notes, &bases);
        assert_eq!(found.len(), 1, "{found:#?}");
        let wiki = written(&found[0], P);
        assert_eq!(
            wiki,
            note.replace("#Eventnotes]]", "#Event notes]]"),
            "only the anchor to the missing view moves"
        );
        assert_eq!(found[0].fix.as_ref().unwrap().changes.len(), 2);
        // An own view the reference lacks: reported, not overwritten.
        let extra = views(&["Events", "Eventnotes", "Mijn eigen"]);
        let bases_extra = [
            bases[0],
            bases[1],
            ("dossiers/sales/sales-events.base", extra.as_str()),
            bases[3],
        ];
        let found = with_bases(&profile, BASE_VIEWS, &notes, &bases_extra);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].fix.is_none());
        assert!(
            found[0].message.contains("`Mijn eigen`"),
            "{}",
            found[0].message
        );
        // A reference whose copy would keep its own name: reported only.
        let odd = ref_events.replace("views:", "formulas:\n  x: '\"ref\" + \"-x\"'\nviews:");
        let odd = odd.replace(
            "formulas:\n  x: '\"ref\" + \"-x\"'",
            "formulas:\n  x: file.name.startsWith(\"ref \")",
        );
        let bases_odd = [(re.as_str(), odd.as_str()), bases[1], bases[2], bases[3]];
        let found = with_bases(&profile, BASE_VIEWS, &notes, &bases_odd);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].fix.is_none());
        // Views this reader cannot follow: unknown, no finding.
        let flow = "views:\n  - {type: table, name: X}\n";
        let bases_flow = [
            bases[0],
            bases[1],
            ("dossiers/sales/sales-events.base", flow),
            bases[3],
        ];
        assert!(with_bases(&profile, BASE_VIEWS, &notes, &bases_flow).is_empty());
    }

    #[test]
    fn missing_bases_are_copied_from_the_reference_wiki() {
        let profile = Profile::from_toml(REFERENCE_PROFILE).unwrap();
        const P: &str = "dossiers/sales/sales.md";
        let note = "---\ntype: project\ncategory: work\n---\n# Sales\n> [!navigation|shortcuts]\n> - [[dossiers/dossiers|Back]]\n";
        let [(re, ref_events), (rt, ref_tasks)] = reference_bases();
        let bases = [
            (re.as_str(), ref_events.as_str()),
            (rt.as_str(), ref_tasks.as_str()),
        ];
        let notes = [(P, note), ("dossiers/ref/ref.md", REF_WIKI)];
        let found = with_bases(&profile, BASES, &notes, &bases);
        assert_eq!(found.len(), 1, "{found:#?}");
        let tasks = written(&found[0], "dossiers/sales/sales-taken.base");
        assert_eq!(
            tasks,
            crate::bases::copy_reference(&ref_tasks, "dossiers/ref", "dossiers/sales").unwrap()
        );
        let wiki = written(&found[0], P);
        assert!(
            wiki.contains("> - [[sales-taken.base#Alle dossiertaken|Tasks →]]\n"),
            "{wiki}"
        );
        assert!(
            wiki.contains("> ![[sales-events.base#Event notes]]\n"),
            "{wiki}"
        );
        // Only the Bases missing, the blocks all there with other view
        // names: the created Bases come with aligned anchors.
        let fixed = written(&found[0], P);
        let off = fixed
            .replace("#Alle dossiertaken|", "#Alle taken|")
            .replace("#Event notes]]", "#Eventnotes]]");
        assert_ne!(off, fixed);
        let notes = [(P, off.as_str()), ("dossiers/ref/ref.md", REF_WIKI)];
        let found = with_bases(&profile, BASES, &notes, &bases);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(written(&found[0], P), fixed);
        // A new wiki copies them the same way.
        let t = crate::template::wiki_template(&profile, "dossiers", None, None);
        let files: BTreeMap<String, String> = reference_bases().into_iter().collect();
        let (new, made) = crate::bases::new_wiki(
            &profile,
            t,
            "dossiers/sales",
            note.replace(
                "Back]]",
                "Back]]\n> - [[sales-taken.base#Alle taken|Taken →]]",
            ),
            &files,
            Some(REF_WIKI),
        );
        assert!(
            new.contains("[[sales-taken.base#Alle dossiertaken|Taken →]]"),
            "{new}"
        );
        assert_eq!(made[1].1, tasks);
        // Without the reference Bases, the built-in ones.
        let (_, made) = crate::bases::new_wiki(
            &profile,
            t,
            "dossiers/sales",
            String::new(),
            &BTreeMap::new(),
            None,
        );
        assert!(made[1].1.contains("Alle taken") || made[1].1.contains("All tasks"));
    }

    const META_PROFILE: &str = "locale = \"nl\"\n[templates]\nproject_meta = [\"project-month\", \"program\"]\n[templates.project_meta_labels]\nproject-month = \"Startmaand\"\nprogram = \"Programma\"\n";

    #[test]
    fn peers_are_reduced_and_give_the_vault_result_for_one_note() {
        let web = "---\ntype: project\nproject-month: 2026-09\ncategory: dossier\n---\n# Web\n> [!navigation|shortcuts]\n> - [[dossiers/dossiers|Back]]\n> - [[missing-note]]\n\n> [!info|project-meta] Startmaand\n> september 2026\n> [!info|other] Other\n> no\n\n## Body\n[[gone]] text\n";
        assert_eq!(
            peer_text(web),
            "---\ncategory: \"dossier\"\n---\n> [!info|project-meta] Startmaand\n> september 2026\n"
        );
        assert_eq!(
            peer_text("---\ncategory: \"a: b\"\n---\n"),
            "---\ncategory: \"a: b\"\n---\n"
        );
        assert_eq!(peer_text("# No frontmatter\n"), "");
        let profile = Profile::from_toml(META_PROFILE).unwrap();
        const P: &str = "dossiers/app/app.md";
        let app = "---\ntype: project\nproject-month: 2026-10\nprogram: Communications\n---\n# App\n> [!navigation|shortcuts]\n> - [[dossiers/dossiers|Back]]\n> - [[dossiers/web/web|Web]]\n\n> [!info|project-meta] Startmaand\n> oktober 2026\n";
        let notes = [
            (P, app),
            ("dossiers/web/web.md", web),
            ("dossiers/dossiers.md", "# Dossiers\n"),
        ];
        let snap = |notes: &[(&str, &str)], peers: &[(&str, String)]| Snapshot {
            entries: ["dossiers", "dossiers/app", "dossiers/web"]
                .iter()
                .map(|p| Entry {
                    path: p.to_string(),
                    kind: EntryKind::Folder,
                })
                .chain(
                    ["dossiers/dossiers.md", P, "dossiers/web/web.md"]
                        .iter()
                        .map(|p| Entry {
                            path: p.to_string(),
                            kind: EntryKind::File,
                        }),
                )
                .collect(),
            notes: notes
                .iter()
                .map(|(p, t)| (p.to_string(), t.to_string()))
                .collect(),
            today: Date::new(2026, 12, 2).unwrap(),
            time: None,
            snippets: BTreeMap::new(),
            bases: BTreeMap::new(),
            base: None,
            peers: peers
                .iter()
                .map(|(p, t)| (p.to_string(), t.clone()))
                .collect(),
        };
        let mine = |s: &Snapshot| -> Vec<(String, String)> {
            crate::rules::check_all(&profile, s)
                .into_iter()
                .filter(|f| f.path == P)
                .map(|f| (f.id(), f.message))
                .collect()
        };
        let vault = mine(&snap(&notes, &[]));
        let peers: Vec<(&str, String)> =
            notes[1..].iter().map(|(p, t)| (*p, peer_text(t))).collect();
        let scoped = snap(&notes[..1], &peers);
        assert_eq!(mine(&scoped), vault);
        // The house design leaves `program` out; alone the note would get it.
        assert!(!vault.iter().any(|(id, _)| id.starts_with(PROJECT_META)));
        assert!(
            mine(&snap(&notes[..1], &[]))
                .iter()
                .any(|(id, _)| id.starts_with(PROJECT_META))
        );
        // Nothing is reported on a peer, also not its broken links.
        assert!(
            crate::rules::check_all(&profile, &scoped)
                .iter()
                .all(|f| f.path == P || !f.path.starts_with("dossiers/web")),
        );
        // A note in `notes` wins over its peer text.
        let both = snap(&notes, &peers);
        assert_eq!(mine(&both), vault);
    }

    #[test]
    fn titled_project_bars_get_a_callout_per_missing_field() {
        let profile = Profile::from_toml(META_PROFILE).unwrap();
        const P: &str = "dossiers/app/app.md";
        let note = "---\ntype: project\nproject-month: 2026-10\nprogram: Communications\n---\n# App\n> [!navigation|shortcuts]\n> - [[dossiers/dossiers|Back]]\n\n> [!info|project-meta] Startmaand\n> oktober 2026\n\n## Start\n";
        let found = with_bases(&profile, PROJECT_META, &[(P, note)], &[]);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].message.contains("`program`"));
        let fixed = written(&found[0], P);
        assert!(
            fixed.contains("> [!info|project-meta] Startmaand\n> oktober 2026\n\n> [!info|project-meta] Programma\n> Communications\n\n## Start\n"),
            "{fixed}"
        );
        assert!(with_bases(&profile, PROJECT_META, &[(P, &fixed)], &[]).is_empty());
        // An empty field is no missing field.
        let empty = note.replace("program: Communications", "program:");
        assert!(with_bases(&profile, PROJECT_META, &[(P, &empty)], &[]).is_empty());
        // Other wikis show a Programma bar: the house design has it.
        const PEER: &str = "dossiers/web/web.md";
        let peer = "---\ntype: project\nprogram: Sales\n---\n# Web\n> [!info|project-meta] Programma\n> Sales\n";
        assert_eq!(
            with_bases(&profile, PROJECT_META, &[(P, note), (PEER, peer)], &[]).len(),
            1
        );
        // Other wikis with bars, none of them for `program` (or for any
        // known field): a vault that does not show it, so no finding.
        let peer = "---\ntype: project\nproject-month: 2026-09\n---\n# Web\n> [!info|project-meta] Startmaand\n> september 2026\n";
        assert!(with_bases(&profile, PROJECT_META, &[(P, note), (PEER, peer)], &[]).is_empty());
        let peer = "---\ntype: project\n---\n# Web\n> [!info|project-meta] Kaart vastgelegd\n> 2026-07-03\n";
        assert!(with_bases(&profile, PROJECT_META, &[(P, note), (PEER, peer)], &[]).is_empty());
    }

    #[test]
    fn a_wiki_without_bar_gets_the_house_bar_style() {
        let profile = Profile::from_toml(META_PROFILE).unwrap();
        const P: &str = "dossiers/app/app.md";
        const PEER: &str = "dossiers/web/web.md";
        let note = "---\ntype: project\nproject-month: 2026-10\nprogram: Communications\n---\n# App\n> [!navigation|shortcuts]\n> - [[dossiers/dossiers|Back]]\n\n## Start\n";
        // Most other wikis have a titled callout per field: so does the fix.
        let titled = "---\ntype: project\nproject-month: 2026-09\nprogram: Sales\n---\n# Web\n> [!info|project-meta] Startmaand\n> september 2026\n\n> [!info|project-meta] Programma\n> Sales\n";
        let found = with_bases(&profile, PROJECT_META, &[(P, note), (PEER, titled)], &[]);
        assert_eq!(found.len(), 1, "{found:#?}");
        let fixed = written(&found[0], P);
        assert!(
            fixed.contains("> [!info|project-meta] Startmaand\n> oktober 2026\n\n> [!info|project-meta] Programma\n> Communications\n"),
            "{fixed}"
        );
        assert!(!fixed.contains("**Startmaand**"), "{fixed}");
        assert!(with_bases(&profile, PROJECT_META, &[(P, &fixed), (PEER, titled)], &[]).is_empty());
        // Most other wikis have the one-line bar: so does the fix.
        let one_line = "---\ntype: project\nproject-month: 2026-09\nprogram: Sales\n---\n# Web\n> [!info|project-meta] Project\n> **Startmaand** september 2026 · **Programma** Sales\n";
        let found = with_bases(&profile, PROJECT_META, &[(P, note), (PEER, one_line)], &[]);
        assert_eq!(found.len(), 1, "{found:#?}");
        let fixed = written(&found[0], P);
        assert!(fixed.contains("**Startmaand**"), "{fixed}");
        assert!(
            !fixed.contains("> [!info|project-meta] Startmaand"),
            "{fixed}"
        );
    }

    #[test]
    fn one_line_project_bars_get_the_missing_part() {
        let profile = Profile::from_toml(META_PROFILE).unwrap();
        const P: &str = "dossiers/app/app.md";
        let note = "---\ntype: project\nproject-month: 2026-10\nprogram: Communications\n---\n# App\n> [!navigation|shortcuts]\n> - [[dossiers/dossiers|Back]]\n\n> [!info|project-meta] Project\n> **Startmaand** 2026-10 · Intern\n\n## Start\n";
        let found = with_bases(&profile, PROJECT_META, &[(P, note)], &[]);
        assert_eq!(found.len(), 1, "{found:#?}");
        let fixed = written(&found[0], P);
        assert!(
            fixed.contains("> **Startmaand** 2026-10 · Intern · **Programma** Communications\n"),
            "{fixed}"
        );
        assert!(with_bases(&profile, PROJECT_META, &[(P, &fixed)], &[]).is_empty());
        // A bar rendered from the frontmatter alone is `project-meta-format`'s.
        let rendered = note.replace(" · Intern", "");
        assert!(with_bases(&profile, PROJECT_META, &[(P, &rendered)], &[]).is_empty());
        // No bar: it is inserted from the frontmatter.
        let none = note.replace(
            "> [!info|project-meta] Project\n> **Startmaand** 2026-10 · Intern\n\n",
            "",
        );
        let found = with_bases(&profile, PROJECT_META, &[(P, &none)], &[]);
        let fixed = written(&found[0], P);
        assert!(
            fixed.contains("> [!info|project-meta] Project\n> **Startmaand** 2026-10 · **Programma** Communications\n"),
            "{fixed}"
        );
    }

    #[test]
    fn a_category_without_template_in_a_template_folder_is_mentioned() {
        let note = format!("---\ntype: entity\ncategory: contact\ncssclasses: {CLASSES}\n---\n");
        let person = format!("---\ntype: entity\ncategory: person\ncssclasses: {CLASSES}\n---\n");
        let profile = Profile::default();
        let both = |other: &str| {
            with_bases(
                &profile,
                FRONTMATTER,
                &[
                    ("contacts/people/ada/ada.md", &note),
                    ("contacts/people/bo/bo.md", other),
                ],
                &[],
            )
        };
        let found = both(&person);
        assert_eq!(found.len(), 1);
        assert!(
            found[0].message.contains("`category` is `contact`"),
            "{}",
            found[0].message
        );
        assert!(found[0].fix.is_none());
        // The other wikis there share the unknown category: the folder's
        // own design, no mention; nor for a wiki without peers.
        assert!(both(&note).is_empty());
        assert!(run("contacts/people/ada/ada.md", &note).is_empty());
        // The folder note of the template folder indexes it: no mention.
        let found = with_bases(
            &profile,
            FRONTMATTER,
            &[
                ("contacts/people/people.md", &note),
                ("contacts/people/bo/bo.md", &person),
            ],
            &[],
        );
        assert!(found.is_empty(), "{found:#?}");
        // Outside a template folder (a work wiki in dossiers): no mention.
        let work = format!("---\ntype: project\ncategory: work\ncssclasses: {CLASSES}\n---\n");
        assert!(run("dossiers/app/app.md", &work).is_empty());
    }
}
