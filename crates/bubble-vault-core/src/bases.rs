//! A wiki's own Bases: the names of their views, the links a wiki has to
//! them (`![[x-events.base#View]]`, `[[x-taken.base#View|Label]]`) and the
//! copies of a reference wiki's Bases (`bases_from` of a wiki template).

use std::collections::BTreeMap;

use crate::profile::{Profile, WikiTemplate};
use crate::rules::split;
use crate::template::{base_files, events_base, tasks_base};

/// The names of the views of a Base (`name:` of each item under `views:`),
/// in order, without quotes.
pub fn view_names(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut inside = false;
    // The indent of the `- ` that starts a view item.
    let mut item: Option<usize> = None;
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            inside = line.trim_end() == "views:";
            item = None;
            continue;
        }
        if !inside {
            continue;
        }
        let rest = line.trim_start();
        let (key_indent, entry) = match rest.strip_prefix("- ") {
            Some(after) if item.is_none_or(|i| i == indent) => {
                item = Some(indent);
                (indent + 2, after.trim_start())
            }
            _ => (indent, rest),
        };
        if item.is_some_and(|i| key_indent == i + 2)
            && let Some(name) = entry.strip_prefix("name:")
        {
            out.push(unquote(name.trim()));
        }
    }
    out
}

fn unquote(value: &str) -> String {
    for q in ['"', '\''] {
        if let Some(inner) = value.strip_prefix(q).and_then(|v| v.strip_suffix(q)) {
            return inner.to_string();
        }
    }
    value.to_string()
}

/// A view name compared loosely: lowercase, without spaces and hyphens
/// (`Event notes`, `Eventnotes` and `event-notes` are one name).
pub fn normalised(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .flat_map(char::to_lowercase)
        .collect()
}

/// A link with a view anchor to a `.base` file, inside one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchor {
    /// Zero-based line.
    pub line: usize,
    /// Byte range of the view name in the line.
    pub start: usize,
    pub end: usize,
    /// The link target before `#`, as written.
    pub file: String,
    pub view: String,
    /// `![[…]]` rather than `[[…]]`.
    pub embed: bool,
}

impl Anchor {
    /// The Base's file name (the target's last part).
    pub fn name(&self) -> &str {
        split(&self.file).1
    }
}

/// Every link to a `.base` file with a `#View` anchor, outside code fences.
pub fn anchors(text: &str) -> Vec<Anchor> {
    let mut out = Vec::new();
    let mut fence = false;
    for (n, line) in text.split('\n').enumerate() {
        if line.trim_start().starts_with("```") {
            fence = !fence;
            continue;
        }
        if fence {
            continue;
        }
        let mut from = 0;
        while let Some(open) = line[from..].find("[[").map(|i| from + i) {
            let inner_start = open + 2;
            let Some(close) = line[inner_start..].find("]]").map(|i| inner_start + i) else {
                break;
            };
            from = close + 2;
            let inner = &line[inner_start..close];
            let target = inner.split('|').next().unwrap_or(inner);
            let Some((file, view)) = target.split_once('#') else {
                continue;
            };
            if !file.trim().ends_with(".base") || view.trim().is_empty() {
                continue;
            }
            let lead = view.len() - view.trim_start().len();
            let start = inner_start + file.len() + 1 + lead;
            out.push(Anchor {
                line: n,
                start,
                end: start + view.trim().len(),
                file: file.trim().to_string(),
                view: view.trim().to_string(),
                embed: open > 0 && line.as_bytes()[open - 1] == b'!',
            });
        }
    }
    out
}

/// The text with the anchors' view names replaced (anchor, new name).
pub fn rename_anchors(text: &str, renames: &[(&Anchor, String)]) -> String {
    let mut lines: Vec<String> = text.split('\n').map(String::from).collect();
    let mut sorted: Vec<&(&Anchor, String)> = renames.iter().collect();
    // From the end of each line, so earlier ranges stay valid.
    sorted.sort_by_key(|(a, _)| std::cmp::Reverse((a.line, a.start)));
    for (a, name) in sorted {
        if let Some(line) = lines.get_mut(a.line)
            && line.get(a.start..a.end) == Some(a.view.as_str())
        {
            line.replace_range(a.start..a.end, name);
        }
    }
    lines.join("\n")
}

/// The reference wiki of a template: (folder, name), when it has one.
pub fn reference(t: &WikiTemplate) -> Option<(&str, &str)> {
    let folder = t.bases_from.trim_matches('/');
    (!folder.is_empty()).then(|| (folder, split(folder).1))
}

/// The reference wiki's note: `<folder>/<name>.md`.
pub fn reference_note(t: &WikiTemplate) -> Option<String> {
    reference(t).map(|(folder, name)| format!("{folder}/{name}.md"))
}

/// The paths of the reference wiki's Bases for the template's blocks.
pub fn reference_bases(t: &WikiTemplate) -> Vec<String> {
    let Some((folder, _)) = reference(t) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if t.blocks.iter().any(|b| b == "events") {
        out.push(format!("{folder}/{}", events_base(folder)));
    }
    if t.blocks.iter().any(|b| b == "tasks") {
        out.push(format!("{folder}/{}", tasks_base(folder)));
    }
    out
}

/// True when `text[at..]` does not continue a path or name (the next
/// character is no letter, digit, `-` or `_`).
fn ends_name(text: &str, at: usize) -> bool {
    text[at..]
        .chars()
        .next()
        .is_none_or(|c| !(c.is_alphanumeric() || c == '-' || c == '_'))
}

/// True when `text[..at]` does not continue a name (the character before
/// is no letter, digit, `-` or `_`; `/` is fine).
fn starts_name(text: &str, at: usize) -> bool {
    text[..at]
        .chars()
        .next_back()
        .is_none_or(|c| !(c.is_alphanumeric() || c == '-' || c == '_'))
}

/// Replace whole occurrences of `from` (not part of a longer name).
fn replace_whole(text: &str, from: &str, to: &str, needs_start: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = 0;
    let mut search = 0;
    while let Some(i) = text[search..].find(from).map(|i| search + i) {
        let end = i + from.len();
        if ends_name(text, end) && (!needs_start || starts_name(text, i)) {
            out.push_str(&text[rest..i]);
            out.push_str(to);
            rest = end;
        }
        search = end;
    }
    out.push_str(&text[rest..]);
    out
}

/// A reference Base copied for the wiki in `folder`: the reference folder
/// path and the reference wiki's name in its files (`<name>.md`,
/// `<name>-events.base`, `<name>-taken.base`) become the wiki's.
pub fn copy_reference(text: &str, ref_folder: &str, folder: &str) -> String {
    let (ref_name, name) = (split(ref_folder).1, split(folder).1);
    let text = replace_whole(text, ref_folder, folder, true);
    let mut text = text;
    for suffix in [".md", "-events.base", "-taken.base"] {
        text = replace_whole(
            &text,
            &format!("{ref_name}{suffix}"),
            &format!("{name}{suffix}"),
            true,
        );
    }
    text
}

/// The wiki's own Bases (file name, content) for the template's blocks: a
/// copy of the reference wiki's Base when the template has `bases_from` and
/// `files` (vault path → text) holds it, else the built-in Base.
pub fn wiki_base_files(
    profile: &Profile,
    t: &WikiTemplate,
    folder: &str,
    files: &BTreeMap<String, String>,
) -> Vec<(String, String)> {
    let reference = reference(t).filter(|(f, _)| *f != folder);
    base_files(profile, &t.blocks, folder)
        .into_iter()
        .map(|(file, content)| {
            let copied = reference.and_then(|(ref_folder, _)| {
                let ref_file = if file.ends_with("-events.base") {
                    events_base(ref_folder)
                } else {
                    tasks_base(ref_folder)
                };
                files
                    .get(&format!("{ref_folder}/{ref_file}"))
                    .map(|text| copy_reference(text, ref_folder, folder))
            });
            (file, copied.unwrap_or(content))
        })
        .collect()
}

/// The wiki text with its anchors to its own Bases (`names`: file name →
/// the views the Base will have) set as the reference wiki's: for each
/// anchor, the one view the reference wiki uses for that Base and that kind
/// of link (embed or button); else the name kept when the Base has it; else
/// the one view that matches it loosely. Labels stay as they are.
pub fn align_anchors(
    text: &str,
    folder: &str,
    names: &BTreeMap<String, Vec<String>>,
    reference_text: Option<(&str, &str)>,
) -> String {
    let own = anchors(text);
    let theirs = reference_text.map(|(t, _)| anchors(t)).unwrap_or_default();
    let ref_folder = reference_text.map_or("", |(_, f)| f);
    let mut renames = Vec::new();
    for a in &own {
        let Some(views) = names.get(a.name()) else {
            continue;
        };
        // The same Base of the reference: events for events, tasks for tasks.
        let ref_name = if a.name() == events_base(folder) {
            events_base(ref_folder)
        } else if a.name() == tasks_base(folder) {
            tasks_base(ref_folder)
        } else {
            String::new()
        };
        let mut used: Vec<&str> = theirs
            .iter()
            .filter(|r| !ref_name.is_empty() && r.name() == ref_name && r.embed == a.embed)
            .map(|r| r.view.as_str())
            .filter(|v| views.iter().any(|n| n == v))
            .collect();
        used.dedup();
        let wanted = if used.len() == 1 {
            Some(used[0].to_string())
        } else if views.contains(&a.view) {
            None
        } else {
            unique_match(views, &a.view)
        };
        if let Some(w) = wanted.filter(|w| *w != a.view) {
            renames.push((a, w));
        }
    }
    rename_anchors(text, &renames)
}

/// A new wiki's note and Bases: the Bases of [`wiki_base_files`] and the
/// note's anchors set by them and by the reference wiki (`reference_text`,
/// its note), as [`align_anchors`] does.
pub fn new_wiki(
    profile: &Profile,
    t: Option<&WikiTemplate>,
    folder: &str,
    note: String,
    files: &BTreeMap<String, String>,
    reference_text: Option<&str>,
) -> (String, Vec<(String, String)>) {
    let Some(t) = t else {
        return (note, Vec::new());
    };
    let bases = wiki_base_files(profile, t, folder, files);
    let names = bases
        .iter()
        .map(|(file, content)| (file.clone(), view_names(content)))
        .collect();
    let reference = reference(t)
        .filter(|(f, _)| *f != folder)
        .and_then(|(f, _)| Some((reference_text?, f)));
    (align_anchors(&note, folder, &names, reference), bases)
}

/// The one view whose name matches `view` loosely; `None` for none or more.
pub fn unique_match(views: &[String], view: &str) -> Option<String> {
    let want = normalised(view);
    let mut hits = views.iter().filter(|v| normalised(v) == want);
    match (hits.next(), hits.next()) {
        (Some(one), None) => Some(one.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TASKS: &str = "filters:\n  and:\n    - file.ext == \"md\"\nviews:\n  - type: table\n    name: Alle dossiertaken\n    filters:\n      and:\n        - formula.dossiertaak\n    sort:\n      - property: work_date\n        direction: ASC\n  - type: table\n    name: \"Open dossiertaken\"\n  - name: Taaksamenvatting\n    type: table\n";

    #[test]
    fn views_are_read_from_the_views_list() {
        assert_eq!(
            view_names(TASKS),
            ["Alle dossiertaken", "Open dossiertaken", "Taaksamenvatting"]
        );
        assert!(view_names("filters:\n  name: x\n").is_empty());
    }

    #[test]
    fn anchors_find_embeds_and_buttons() {
        let text = "> - [[a-taken.base#Alle taken|Taken →]]\n> ![[a-events.base#Event notes]]\n```\n![[a-events.base#Code]]\n```\n[[a.md#Kop]]";
        let found = anchors(text);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].view, "Alle taken");
        assert!(!found[0].embed);
        assert_eq!(
            &text.split('\n').next().unwrap()[found[0].start..found[0].end],
            "Alle taken"
        );
        assert!(found[1].embed);
        let renamed = rename_anchors(text, &[(&found[0], "Alle dossiertaken".into())]);
        assert!(renamed.starts_with("> - [[a-taken.base#Alle dossiertaken|Taken →]]\n"));
    }

    #[test]
    fn reference_copies_get_the_wiki_folder_and_name() {
        let base = "- file.path == \"dossiers/ai-minuut/ai-minuut.md\" || file.folder == \"dossiers/ai-minuut/\" + file.name\n- file.inFolder(\"dossiers/ai-minuut\")\n- link(\"ai-minuut-taken.base\")\n- \"dossiers/ai-minuut-old/x\" and ai-minuutje\n";
        assert_eq!(
            copy_reference(base, "dossiers/ai-minuut", "dossiers/ai-voor-sales"),
            "- file.path == \"dossiers/ai-voor-sales/ai-voor-sales.md\" || file.folder == \"dossiers/ai-voor-sales/\" + file.name\n- file.inFolder(\"dossiers/ai-voor-sales\")\n- link(\"ai-voor-sales-taken.base\")\n- \"dossiers/ai-minuut-old/x\" and ai-minuutje\n"
        );
    }

    #[test]
    fn loose_matches_must_be_unique() {
        let views = vec!["Events".to_string(), "Event notes".to_string()];
        assert_eq!(
            unique_match(&views, "Eventnotes").as_deref(),
            Some("Event notes")
        );
        assert_eq!(
            unique_match(&views, "event-notes").as_deref(),
            Some("Event notes")
        );
        assert_eq!(unique_match(&views, "Taken"), None);
        let twice = vec!["Event notes".to_string(), "Eventnotes".to_string()];
        assert_eq!(unique_match(&twice, "event notes"), None);
    }
}
