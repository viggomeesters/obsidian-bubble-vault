//! A wiki's own Bases: the names of their views, the links a wiki has to
//! them (`![[x-events.base#View]]`, `[[x-taken.base#View|Label]]`) and the
//! copies of a reference wiki's Bases (`bases_from` of a wiki template).

use std::collections::BTreeMap;

use crate::profile::{Profile, WikiTemplate};
use crate::rules::split;
use crate::template::{base_files, events_base, tasks_base};

/// The names of the views of a Base (`name:` of each item under `views:`),
/// in order, without quotes; `None` when none can be read (no `views:` or a
/// form this reader does not know), so callers treat the Base as unknown.
pub fn view_names(text: &str) -> Option<Vec<String>> {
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
        // A list at indent 0 (`views:` then `- type: table`) stays inside.
        let top_item = indent == 0 && inside && line.starts_with("- ");
        if indent == 0 && !top_item {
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
    (!out.is_empty()).then_some(out)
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

/// Every link to a `.base` file with a `#View` anchor, outside fenced code
/// (``` and ~~~, also in callouts) and inline code spans.
pub fn anchors(text: &str) -> Vec<Anchor> {
    let mut starts = vec![0];
    starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    let mut out = Vec::new();
    for link in crate::links::wikilinks(text) {
        let Some(view) = link.fragment.strip_prefix('#') else {
            continue;
        };
        let file = link.target.trim();
        if !file.ends_with(".base") || view.trim().is_empty() || view.starts_with('^') {
            continue;
        }
        let line = link.line - 1;
        let open = link.start - starts[line] + usize::from(link.embed);
        let lead = view.len() - view.trim_start().len();
        let start = open + 2 + link.target.len() + 1 + lead;
        out.push(Anchor {
            line,
            start,
            end: start + view.trim().len(),
            file: file.to_string(),
            view: view.trim().to_string(),
            embed: link.embed,
        });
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
/// path, the reference wiki's name in its files (`<name>.md`,
/// `<name>-events.base`, `<name>-taken.base`) and as a whole quoted string
/// (`note.entity.contains("<name>")`) become the wiki's, escaped as a
/// string in a Bases expression. `None` when the reference name still
/// occurs as a whole name afterwards: the copy would still filter on the
/// reference wiki, so it is not offered.
pub fn copy_reference(text: &str, ref_folder: &str, folder: &str) -> Option<String> {
    let (ref_name, name) = (split(ref_folder).1, split(folder).1);
    let mut text = replace_whole(text, &expr(ref_folder), &expr(folder), true);
    for suffix in [".md", "-events.base", "-taken.base"] {
        text = replace_whole(
            &text,
            &expr(&format!("{ref_name}{suffix}")),
            &expr(&format!("{name}{suffix}")),
            true,
        );
    }
    for q in ['"', '\''] {
        text = text.replace(
            &format!("{q}{}{q}", expr(ref_name)),
            &format!("{q}{}{q}", expr(name)),
        );
    }
    let left = ref_name != name && {
        let needle = expr(ref_name);
        text.match_indices(&needle)
            .any(|(i, _)| starts_name(&text, i) && ends_name(&text, i + needle.len()))
    };
    (!left).then_some(text)
}

/// A string inside a Bases expression (as the built-in Bases write it).
fn expr(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The wiki's own Bases (file name, content) for the template's blocks: a
/// copy of the reference wiki's Base when the template has `bases_from` and
/// `files` (vault path → text) holds it and the copy is safe (see
/// [`copy_reference`]), else the built-in Base.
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
                    .and_then(|text| copy_reference(text, ref_folder, folder))
            });
            (file, copied.unwrap_or(content))
        })
        .collect()
}

/// The wiki text with its anchors to its own Bases (`names`: file name →
/// the views the Base will have) repaired: an anchor whose view the Base
/// has stays; else the one view the reference wiki uses for that Base and
/// that kind of link (embed or button); else the one view that matches it
/// loosely. Only links to `<folder>/<file>` or the bare file count. Labels
/// stay as they are.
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
        if a.file != a.name() && a.file != format!("{folder}/{}", a.name()) {
            continue;
        }
        if views.contains(&a.view) {
            continue;
        }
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
            .filter(|r| {
                !ref_name.is_empty()
                    && r.name() == ref_name
                    && (r.file == ref_name || r.file == format!("{ref_folder}/{ref_name}"))
                    && r.embed == a.embed
            })
            .map(|r| r.view.as_str())
            .filter(|v| views.iter().any(|n| n == v))
            .collect();
        used.sort_unstable();
        used.dedup();
        let wanted = if used.len() == 1 {
            Some(used[0].to_string())
        } else {
            unique_match(views, &a.view)
        };
        if let Some(w) = wanted {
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
        .map(|(file, content)| (file.clone(), view_names(content).unwrap_or_default()))
        .collect();
    let reference = reference(t)
        .filter(|(f, _)| *f != folder)
        .and_then(|(f, _)| Some((reference_text?, f)));
    let note = align_anchors(&note, folder, &names, reference);
    let note = match reference {
        Some((ref_text, ref_folder)) => align_titles(&note, folder, ref_text, ref_folder),
        None => note,
    };
    (note, bases)
}

/// The title of the callout (`> [!kind] Title`) around the first line that
/// embeds `![[<base>…`: (index of the callout's first line, title).
fn embed_title<'a>(lines: &[&'a str], folder: &str, base: &str) -> Option<(usize, &'a str)> {
    let (bare, full) = (format!("![[{base}"), format!("![[{folder}/{base}"));
    let at = lines
        .iter()
        .position(|l| l.starts_with('>') && (l.contains(&bare) || l.contains(&full)))?;
    let start = (0..=at)
        .rev()
        .take_while(|&i| lines[i].starts_with('>'))
        .find(|&i| lines[i].starts_with("> [!"))?;
    let head = lines[start];
    // A fold marker (`]-`, `]+`) belongs to the callout, not to its title.
    let title = head[head.find(']')? + 1..]
        .trim_start_matches(['-', '+'])
        .trim();
    Some((start, title))
}

/// The wiki text with the titles of its Base callouts (the events and tasks
/// summaries) set to the reference wiki's titles for the same Bases, so a
/// copied wiki reads like its reference. A callout the reference lacks, one
/// without a title there or one whose title names the reference wiki keeps
/// its title.
pub fn align_titles(text: &str, folder: &str, reference_text: &str, ref_folder: &str) -> String {
    let theirs: Vec<&str> = reference_text.lines().collect();
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    for (own, refs) in [
        (events_base(folder), events_base(ref_folder)),
        (tasks_base(folder), tasks_base(ref_folder)),
    ] {
        let ref_name = split(ref_folder).1;
        let Some((_, title)) = embed_title(&theirs, ref_folder, &refs)
            .filter(|(_, t)| !t.is_empty() && !t.to_lowercase().contains(&ref_name.to_lowercase()))
        else {
            continue;
        };
        let view: Vec<&str> = lines.iter().map(String::as_str).collect();
        let Some((at, _)) = embed_title(&view, folder, &own) else {
            continue;
        };
        let head = &lines[at];
        let Some(close) = head.find(']') else {
            continue;
        };
        // Keep the wiki's own fold marker, if any.
        let fold: String = head[close + 1..]
            .chars()
            .take_while(|c| matches!(c, '-' | '+'))
            .collect();
        lines[at] = format!("{}{fold} {title}", &head[..=close]);
    }
    let mut out = lines.join("\n");
    if text.ends_with('\n') {
        out.push('\n');
    }
    out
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
    fn titles_follow_the_reference_wiki() {
        let reference = "# Ref\n\n> [!info|event-summary] Eventnotes\n>\n> ![[ref-events.base#Event notes]]\n\n> [!info|event-summary] Dossiertaken\n>\n> ![[ref-taken.base#Taaksamenvatting]]\n";
        let note = "# New\n\n> [!info|event-summary] Eventnotes\n>\n> ![[new-events.base#Event notes]]\n\n> [!info|event-summary] Taken\n>\n> ![[new-taken.base#Taaksamenvatting]]\n\n> [!info|event-summary] Taken\n> los\n";
        let out = align_titles(note, "dossiers/new", reference, "dossiers/ref");
        assert_eq!(
            out,
            note.replacen(
                "] Taken\n>\n> ![[new-taken",
                "] Dossiertaken\n>\n> ![[new-taken",
                1
            )
        );
        // A folded reference callout with a full-path embed: title only.
        let folded = "> [!info|event-summary]- Dossiertaken\n> ![[dossiers/ref/ref-taken.base#Taaksamenvatting]]\n";
        let mine = "> [!info|event-summary] Taken\n> ![[new-taken.base#Taaksamenvatting]]\n";
        assert_eq!(
            align_titles(mine, "dossiers/new", folded, "dossiers/ref"),
            "> [!info|event-summary] Dossiertaken\n> ![[new-taken.base#Taaksamenvatting]]\n"
        );
        // A title naming the reference wiki is not copied.
        let named = "> [!info|event-summary] Taken Ref\n> ![[ref-taken.base#Taaksamenvatting]]\n";
        assert_eq!(
            align_titles(mine, "dossiers/new", named, "dossiers/ref"),
            mine
        );
        // No reference callout: the title stays.
        assert_eq!(
            align_titles(note, "dossiers/new", "# Ref\n", "dossiers/ref"),
            note
        );
    }

    #[test]
    fn views_are_read_from_the_views_list() {
        assert_eq!(
            view_names(TASKS).unwrap(),
            ["Alle dossiertaken", "Open dossiertaken", "Taaksamenvatting"]
        );
        assert_eq!(view_names("filters:\n  name: x\n"), None);
        // A list at indent 0 under `views:`.
        assert_eq!(
            view_names("views:\n- type: table\n  name: Events\n  sort:\n    - property: x\n- type: table\n  name: \"Event notes\"\nfilters:\n  name: no\n").unwrap(),
            ["Events", "Event notes"]
        );
        // `views:` present but nothing readable: unknown, not empty.
        assert_eq!(view_names("views: []\n"), None);
        assert_eq!(view_names("views:\n  - {type: table, name: X}\n"), None);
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
        // Inline code spans and ~~~ fences (also inside a callout) hide links.
        let code = "Zie `![[a-events.base#Eventnotes]]` en ``[[a-taken.base#X]]``.\n~~~\n[[a-taken.base#Y]]\n~~~\n> ~~~\n> ![[a-events.base#Z]]\n> ~~~\nNa ![[a-events.base#Echt]]";
        let found = anchors(code);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].view, "Echt");
        assert_eq!(
            &code.split('\n').next_back().unwrap()[found[0].start..found[0].end],
            "Echt"
        );
    }

    #[test]
    fn valid_anchors_stay_when_one_base_is_copied() {
        // The reference: one embed of its events Base, one button to its
        // tasks Base. Only the events Base is copied.
        let reference =
            "![[ref-events.base#Event notes]]\n- [[ref-taken.base#Alle dossiertaken|Taken]]\n";
        let wiki = "- [[sales-taken.base#Open dossiertaken|Open]]\n![[sales-events.base#Events]]\n![[sales-events.base#Eventnotes]]\n![[other/sales-events.base#Eventnotes]]\n";
        let names = BTreeMap::from([(
            "sales-events.base".to_string(),
            vec!["Events".to_string(), "Event notes".to_string()],
        )]);
        let after = align_anchors(
            wiki,
            "dossiers/sales",
            &names,
            Some((reference, "dossiers/ref")),
        );
        assert_eq!(
            after,
            "- [[sales-taken.base#Open dossiertaken|Open]]\n![[sales-events.base#Events]]\n![[sales-events.base#Event notes]]\n![[other/sales-events.base#Eventnotes]]\n"
        );
    }

    #[test]
    fn reference_copies_get_the_wiki_folder_and_name() {
        let base = "- file.path == \"dossiers/ai-minuut/ai-minuut.md\" || file.folder == \"dossiers/ai-minuut/\" + file.name\n- file.inFolder(\"dossiers/ai-minuut\")\n- link(\"ai-minuut-taken.base\")\n- \"dossiers/ai-minuut-old/x\" and ai-minuutje\n";
        assert_eq!(
            copy_reference(base, "dossiers/ai-minuut", "dossiers/ai-voor-sales").unwrap(),
            "- file.path == \"dossiers/ai-voor-sales/ai-voor-sales.md\" || file.folder == \"dossiers/ai-voor-sales/\" + file.name\n- file.inFolder(\"dossiers/ai-voor-sales\")\n- link(\"ai-voor-sales-taken.base\")\n- \"dossiers/ai-minuut-old/x\" and ai-minuutje\n"
        );
    }

    #[test]
    fn reference_copies_replace_quoted_names_or_are_not_offered() {
        // Contact Bases filter on the bare slug.
        let base = "- note.entity.contains(\"yanniek-ter-beek\")\n- file.inFolder('contacts/people/yanniek-ter-beek')\n";
        assert_eq!(
            copy_reference(
                base,
                "contacts/people/yanniek-ter-beek",
                "contacts/people/ada"
            )
            .unwrap(),
            "- note.entity.contains(\"ada\")\n- file.inFolder('contacts/people/ada')\n"
        );
        // The name left in another form: no copy.
        let base = "- note.entity.contains(\"x\") || file.name.startsWith(\"yanniek-ter-beek \")\n";
        assert_eq!(
            copy_reference(
                base,
                "contacts/people/yanniek-ter-beek",
                "contacts/people/ada"
            ),
            None
        );
        // A folder with a quote is written escaped, as the built-in Bases do.
        let base = "- file.inFolder(\"dossiers/ref\")\n";
        assert_eq!(
            copy_reference(base, "dossiers/ref", "dossiers/say \"hi\"").unwrap(),
            "- file.inFolder(\"dossiers/say \\\"hi\\\"\")\n"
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
