//! Layout rules for folder notes: the navigation buttons and wiki blocks.
//!
//! - `shortcuts`: a folder note has a `[!navigation|shortcuts]` callout that
//!   starts with a Back button to the parent folder note (the home note for
//!   area roots) and, when the vault folder is known, a Finder button.
//! - `wiki-blocks`: a wiki contains every block of `layout.wiki_blocks`;
//!   folder notes inside a dated event package are skipped.
//! - `internal-link-in-locations`: the `[!navigation|locations]` block holds
//!   external places only (Finder, GitHub, websites). A wikilink there moves
//!   into the text as a bare link, under the relations heading.
//! - `project-meta-format`: the `[!info|project-meta]` bar holds its fields
//!   on one line, separated by ` · `, without bullets. When every part of it
//!   is a field of `templates.project_meta` that the frontmatter holds (or
//!   the bar is empty), it is rendered from the frontmatter; manual text
//!   next to frontmatter fields is reported and left alone.

use super::folders::dated;
use super::{EntryKind, Finding, Snapshot, callout_lines, finding, is_skipped, split};
use crate::date::Date;
use crate::links::{LinkIndex, link_to, wikilinks, without_md};
use crate::profile::{FinderMode, Locale, Profile};
use crate::writeset::{Change, WriteSet};

pub const SHORTCUTS: &str = "shortcuts";
pub const WIKI_BLOCKS: &str = "wiki-blocks";
pub const LOCATIONS: &str = "internal-link-in-locations";
pub const PROJECT_META: &str = "project-meta-format";

pub(crate) const SHORTCUTS_HEAD: &str = "> [!navigation|shortcuts]";

/// The kind of a folder note, from its folder and name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteKind {
    /// The folder note of an area root or a configured navigation folder.
    Navigation,
    /// The folder note of a dossier, contact or other topic.
    Wiki,
    /// The note of a dated event package.
    Event,
    /// A daily note: `YYYY-MM-DD.md` directly in the daily folder. It has an
    /// Activity timeline like an event, but no package, owner or wiki.
    Daily,
}

impl NoteKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Navigation => "navigation",
            Self::Wiki => "wiki",
            Self::Event => "event",
            Self::Daily => "daily",
        }
    }
}

/// The date of the daily note at `path`: a note named `YYYY-MM-DD.md`
/// directly in the daily folder. `None` for any other note.
pub fn daily_date(profile: &Profile, path: &str) -> Option<Date> {
    let daily = profile.folders.daily.trim_matches('/');
    if daily.is_empty() || is_skipped(path, &profile.folders.ignore) {
        return None;
    }
    let (folder, name) = split(path.strip_suffix(".md")?);
    (folder == daily).then(|| Date::parse(name).ok()).flatten()
}

/// The kind of the note at `path`; `None` for notes that are not folder
/// notes or daily notes, and for hidden, ignored and system notes.
pub fn note_kind(profile: &Profile, path: &str) -> Option<NoteKind> {
    if daily_date(profile, path).is_some() {
        return Some(NoteKind::Daily);
    }
    let system = profile.folders.system.trim_matches('/');
    if is_skipped(path, &profile.folders.ignore)
        || path == system
        || path.starts_with(&format!("{system}/"))
        // A raw package note holds a source, not a wiki or an event.
        || crate::rules::layers::package_of(profile, path).is_some()
    {
        return None;
    }
    let stem = path.strip_suffix(".md")?;
    let (folder, name) = split(stem);
    if folder.is_empty() || split(folder).1 != name {
        return None;
    }
    let navigation = profile
        .layout
        .navigation
        .iter()
        .any(|n| n.trim_matches('/') == folder);
    // A dated name is an event wherever it lives, also at the root.
    Some(if dated(name).is_some() {
        NoteKind::Event
    } else if !folder.contains('/') || navigation {
        NoteKind::Navigation
    } else {
        NoteKind::Wiki
    })
}

/// True when the folder note at `path` lies inside a dated event package:
/// a folder of sources or attachments belonging to that event, not a wiki
/// of its own. Any folder segment of the path counts, the note's own folder
/// included; "dated" is the name shape of [`dated`], not a real date. Wiki
/// rules skip it.
pub(crate) fn in_event_package(path: &str) -> bool {
    split(path).0.split('/').any(|part| dated(part).is_some())
}

/// True when the folder note at `path` is a wiki of its own: a
/// [`NoteKind::Wiki`] outside any event package. A folder note inside an
/// event package ([`in_event_package`]) belongs to that event: it owns no
/// events, captures or tasks and gets no wiki prompt.
pub fn is_wiki(profile: &Profile, path: &str) -> bool {
    note_kind(profile, path) == Some(NoteKind::Wiki) && !in_event_package(path)
}

/// `folder` cut off before its first dated segment: the folder an event
/// package lives in, or `folder` itself when no segment is dated.
pub(crate) fn above_event_package(folder: &str) -> &str {
    let mut end = 0;
    for part in folder.split('/') {
        if dated(part).is_some() {
            return folder[..end].trim_end_matches('/');
        }
        end += part.len() + 1;
    }
    folder
}

/// The note the Back button of a folder note points at, without `.md`.
pub(crate) fn back_target(profile: &Profile, folder: &str) -> String {
    let parent = split(folder).0;
    if parent.is_empty() {
        profile.layout.home.clone()
    } else {
        format!("{parent}/{}", split(parent).1)
    }
}

/// A `file://` URL for a folder inside the vault.
pub(crate) fn finder_url(base: &str, folder: &str) -> String {
    let full = format!("{}/{folder}", base.trim_end_matches('/'));
    let mut out = String::from("file://");
    for c in full.chars() {
        match c {
            ' ' => out.push_str("%20"),
            '%' => out.push_str("%25"),
            '#' => out.push_str("%23"),
            '?' => out.push_str("%3F"),
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            _ => out.push(c),
        }
    }
    out
}

/// True when `line` is a Finder button to `folder` under some vault root:
/// `> - [Finder](file://<root>/<folder>)` where `<root>` is an absolute path
/// (or empty, for a vault at `/`) without `.`, `..` or empty segments. The
/// root itself cannot be checked on another host, so any such root counts.
fn finder_points_at(line: &str, folder: &str) -> bool {
    let Some(url) = line
        .trim_end()
        .strip_prefix("> - [Finder](")
        .and_then(|rest| rest.strip_suffix(')'))
    else {
        return false;
    };
    let Some(path) = url.strip_prefix("file://") else {
        return false;
    };
    // `finder_url` of an empty base gives the encoded `/<folder>` tail.
    let tail = &finder_url("", folder)["file://".len()..];
    let Some(root) = path.strip_suffix(tail) else {
        return false;
    };
    if root.is_empty() {
        return true;
    }
    // `/a/b` on Unix, `/C:/a` or `C:/a` on Windows.
    let rest = match root.strip_prefix('/') {
        Some(rest) => rest,
        None => {
            let b = root.as_bytes();
            if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
                root
            } else {
                return false;
            }
        }
    };
    let lower = rest.to_ascii_lowercase();
    !["%2e", "%2f", "%5c", "\\", "?", "#"]
        .iter()
        .any(|bad| lower.contains(bad))
        && rest
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

pub fn check(profile: &Profile, snapshot: &Snapshot) -> Vec<Finding> {
    let mut out = Vec::new();
    let files: Vec<&str> = snapshot
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .map(|e| e.path.as_str())
        .collect();
    // The home note at its exact path, as `navigation-content` finds it.
    let home = format!("{}.md", profile.layout.home.trim_matches('/'));
    let has_home = files.contains(&home.as_str());
    let system = profile.folders.system.trim_matches('/');
    for (path, text) in &snapshot.notes {
        if path.ends_with(".md")
            && !is_skipped(path, &profile.folders.ignore)
            && !path.starts_with(&format!("{system}/"))
        {
            locations(profile, &files, path, text, &mut out);
            project_meta(profile, path, text, &mut out);
        }
        let Some(kind) = note_kind(profile, path) else {
            continue;
        };
        // A daily is a loose file: no buttons, no blocks.
        if kind == NoteKind::Daily {
            continue;
        }
        let folder = split(path).0;
        shortcuts(profile, snapshot, has_home, path, folder, text, &mut out);
        if kind == NoteKind::Wiki && !in_event_package(path) {
            blocks(profile, path, folder, text, &mut out);
        }
    }
    out
}

/// Where the body starts: after the front matter and the `#` title.
fn body_start(lines: &[&str]) -> usize {
    let mut i = 0;
    if lines.first().is_some_and(|l| l.trim_end() == "---") {
        i = 1;
        while i < lines.len() && lines[i].trim_end() != "---" {
            i += 1;
        }
        i = (i + 1).min(lines.len());
    }
    let mut j = i;
    while j < lines.len() && lines[j].trim().is_empty() {
        j += 1;
    }
    if j < lines.len() && lines[j].starts_with("# ") {
        j + 1
    } else {
        i
    }
}

/// The shortcuts callout as (first line, one past the last line).
/// Where blocks below the buttons go: after the shortcuts callout, or
/// after the title when there is none.
pub(crate) fn after_buttons(lines: &[&str]) -> usize {
    shortcuts_span(lines).map_or_else(|| body_start(lines), |(_, end)| end)
}

fn shortcuts_span(lines: &[&str]) -> Option<(usize, usize)> {
    let start = lines
        .iter()
        .position(|l| l.trim().to_ascii_lowercase().starts_with(SHORTCUTS_HEAD))?;
    let mut end = start + 1;
    while end < lines.len() && lines[end].starts_with('>') {
        end += 1;
    }
    Some((start, end))
}

/// True for an item that is a Back button in some other form: a link to the
/// back target, an item labelled like the Back button, or a `←` item.
fn is_back(item: &str, target: &str, label: &str) -> bool {
    if item.contains('←') {
        return true;
    }
    let target_name = split(target).1;
    wikilinks(item).iter().any(|link| {
        let t = without_md(link.target);
        t == target || t == target_name || link.alias == Some(label)
    })
}

fn shortcuts(
    profile: &Profile,
    snapshot: &Snapshot,
    has_home: bool,
    path: &str,
    folder: &str,
    text: &str,
    out: &mut Vec<Finding>,
) {
    let Some((message, line, after)) = fixed_shortcuts(
        profile,
        snapshot.base.as_deref(),
        has_home,
        folder,
        text,
        None,
    ) else {
        return;
    };
    out.extend(finding(
        profile,
        SHORTCUTS,
        path,
        Some(line),
        message,
        Some(WriteSet::single(Change::Replace {
            path: path.to_string(),
            before: text.to_string(),
            after,
        })),
    ));
}

/// The text of a note in `folder` with its navigation buttons set right:
/// (message, one-based line, new text), or `None` when they already are.
/// `base` is the vault's folder on disk. `moved_from` is the folder the note
/// was in before a move: without `base`, a Finder button to that folder is
/// pointed at `folder`. `has_home` tells whether the home note exists: an
/// area root (a folder note directly under the vault root) has no Back
/// button to require without one, so its other items are left as they are.
pub(crate) fn fixed_shortcuts(
    profile: &Profile,
    base: Option<&str>,
    has_home: bool,
    folder: &str,
    text: &str,
    moved_from: Option<&str>,
) -> Option<(String, usize, String)> {
    let needs_back = has_home || !split(folder).0.is_empty();
    let target = back_target(profile, folder);
    let label = &profile.layout.back;
    let back = needs_back.then(|| format!("> - [[{target}|{label}]]"));
    let mode = profile.layout.finder;
    let base = base.filter(|_| mode != FinderMode::Off);
    let finder = base.map(|base| format!("> - [Finder]({})", finder_url(base, folder)));

    let lines: Vec<&str> = text.split('\n').collect();
    let (message, line, after) = match shortcuts_span(&lines) {
        None => {
            if back.is_none() && finder.is_none() {
                return None;
            }
            let at = body_start(&lines);
            let mut block = vec![String::new(), SHORTCUTS_HEAD.to_string()];
            block.extend(back.clone());
            block.extend(finder.clone());
            let mut new: Vec<String> = lines[..at].iter().map(|l| l.to_string()).collect();
            new.extend(block);
            let rest = &lines[at..];
            if rest.first().is_some_and(|l| !l.trim().is_empty()) || rest.is_empty() {
                new.push(String::new());
            }
            new.extend(rest.iter().map(|l| l.to_string()));
            (
                "Navigation buttons are missing.".to_string(),
                at + 1,
                new.join("\n"),
            )
        }
        Some((start, end)) => {
            let items = &lines[start + 1..end];
            let old_finder = items
                .iter()
                .find(|l| l.trim_start_matches(['>', ' ']).starts_with("- [Finder]("));
            let rest = items.iter().filter(|l| {
                let item = l.trim_start_matches(['>', ' ']);
                !(item.starts_with("- [Finder](")
                    || back.is_some() && is_back(item, &target, label))
            });
            let new_finder = match (&finder, old_finder) {
                // Another host's vault root is fine; only the folder counts.
                (Some(_), Some(old))
                    if mode == FinderMode::RelativeCheck && finder_points_at(old, folder) =>
                {
                    Some(old.to_string())
                }
                (Some(f), _) => Some(f.clone()),
                (None, Some(f)) => Some(match moved_from {
                    Some(from) => moved_finder(f, from, folder),
                    None => f.to_string(),
                }),
                (None, None) => None,
            };
            let wanted: Vec<String> = match &back {
                Some(back) => std::iter::once(back.clone())
                    .chain(new_finder)
                    .chain(rest.map(|l| l.to_string()))
                    .collect(),
                // No Back button to put first: the items keep their order and
                // the Finder button its place (first when it is new).
                None => {
                    let mut wanted: Vec<String> = Vec::new();
                    let mut new_finder = new_finder;
                    for l in items {
                        if l.trim_start_matches(['>', ' ']).starts_with("- [Finder](") {
                            wanted.extend(new_finder.take());
                        } else {
                            wanted.push(l.to_string());
                        }
                    }
                    if let Some(f) = new_finder {
                        wanted.insert(0, f);
                    }
                    wanted
                }
            };
            if wanted.iter().map(String::as_str).eq(items.iter().copied()) {
                return None;
            }
            let message =
                if back.is_none() || items.first().map(|l| l.trim_end()) == back.as_deref() {
                    "Finder button is missing or out of date.".to_string()
                } else if items
                    .iter()
                    .any(|l| is_back(l.trim_start_matches(['>', ' ']), &target, label))
                {
                    format!("Back button should be [[{target}|{label}]].")
                } else {
                    "Back button is missing.".to_string()
                };
            let mut new: Vec<String> = lines[..=start].iter().map(|l| l.to_string()).collect();
            new.extend(wanted);
            new.extend(lines[end..].iter().map(|l| l.to_string()));
            (message, start + 1, new.join("\n"))
        }
    };
    Some((message, line, after))
}

/// A Finder button line to the folder `from`, pointed at `to` instead.
fn moved_finder(line: &str, from: &str, to: &str) -> String {
    // `finder_url` of an empty base gives the encoded `/<folder>` tail.
    let tail = |folder: &str| finder_url("", folder)["file://".len()..].to_string();
    let (old, new) = (format!("{})", tail(from)), format!("{})", tail(to)));
    match line.rfind(&old) {
        Some(i) if line[i..].trim_end() == old => format!("{}{new}", &line[..i]),
        _ => line.to_string(),
    }
}

pub(crate) fn fill(template: &str, folder: &str) -> String {
    template
        .replace("{folder}", folder)
        .replace("{name}", split(folder).1)
}

fn blocks(profile: &Profile, path: &str, folder: &str, text: &str, out: &mut Vec<Finding>) {
    let missing: Vec<String> = profile
        .layout
        .wiki_blocks
        .iter()
        .filter(|b| !text.contains(&fill(&b.find, folder)))
        .map(|b| fill(b.text.trim_end(), folder))
        .collect();
    if missing.is_empty() {
        return;
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let at = after_buttons(&lines);
    let mut new: Vec<String> = lines[..at].iter().map(|l| l.to_string()).collect();
    for block in &missing {
        new.push(String::new());
        new.push(block.clone());
    }
    let rest = &lines[at..];
    if rest.first().is_some_and(|l| !l.trim().is_empty()) || rest.is_empty() {
        new.push(String::new());
    }
    new.extend(rest.iter().map(|l| l.to_string()));
    out.extend(finding(
        profile,
        WIKI_BLOCKS,
        path,
        Some(at + 1),
        format!(
            "{} wiki {} missing.",
            missing.len(),
            if missing.len() == 1 {
                "block is"
            } else {
                "blocks are"
            }
        ),
        Some(WriteSet::single(Change::Replace {
            path: path.to_string(),
            before: text.to_string(),
            after: new.join("\n"),
        })),
    ));
}

/// The heading that collects links to related notes.
pub(crate) fn relations_heading(locale: Locale) -> &'static str {
    match locale {
        Locale::En => "Relations",
        Locale::Nl => "Relaties",
    }
}

/// True when a quote line holds nothing but list markers, separators and
/// spaces.
fn is_empty_item(line: &str) -> bool {
    line.chars()
        .all(|c| c.is_whitespace() || matches!(c, '>' | '-' | '*' | '+' | '·' | '|' | ','))
}

/// A Markdown heading line (`#` to `######` and a space).
fn is_heading(line: &str) -> bool {
    let hashes = line.len() - line.trim_start_matches('#').len();
    (1..=6).contains(&hashes) && line[hashes..].starts_with(' ')
}

fn is_list_item(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ")
}

/// A locations item after links were taken out: the quote and list markers
/// stay, separators left at the start, end or doubled in the middle go.
fn tidy_item(line: &str) -> String {
    let body = line.trim_start_matches(|c: char| c == '>' || c.is_whitespace());
    let mut prefix_len = line.len() - body.len();
    for marker in ["- ", "* ", "+ "] {
        if body.starts_with(marker) {
            prefix_len += marker.len();
            break;
        }
    }
    let (prefix, content) = line.split_at(prefix_len);
    // Split on `·` and `|` outside brackets and parentheses.
    let mut parts: Vec<&str> = Vec::new();
    let mut sep: Option<char> = None;
    let mut depth = 0i32;
    let mut from = 0;
    for (at, c) in content.char_indices() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => depth -= 1,
            '·' | '|' if depth <= 0 => {
                sep.get_or_insert(c);
                parts.push(&content[from..at]);
                from = at + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&content[from..]);
    let kept: Vec<&str> = parts
        .iter()
        .map(|p| p.trim_matches(|c: char| c.is_whitespace() || c == ','))
        .filter(|p| !p.is_empty())
        .collect();
    let joint = format!(" {} ", sep.unwrap_or('·'));
    let prefix = prefix.trim_end();
    let body = kept.join(&joint);
    match (prefix.is_empty(), body.is_empty()) {
        (true, _) => body,
        (false, true) => prefix.to_string(),
        (false, false) => format!("{prefix} {body}"),
    }
}

fn locations(profile: &Profile, files: &[&str], path: &str, text: &str, out: &mut Vec<Finding>) {
    let heads = callout_lines(text);
    let in_locations = |line: usize| {
        heads
            .get(line - 1)
            .and_then(|h| h.as_ref())
            .is_some_and(|(kind, meta)| kind == "navigation" && meta == "locations")
    };
    let links: Vec<_> = wikilinks(text)
        .into_iter()
        .filter(|l| !l.embed && in_locations(l.line))
        .collect();
    let Some(first) = links.first() else {
        return;
    };
    let index = LinkIndex::new(files.iter().copied());
    // The bare link each moved link becomes; skip it when the text outside
    // the locations block already links to the same note.
    let elsewhere: Vec<_> = wikilinks(text)
        .into_iter()
        .filter(|l| !in_locations(l.line))
        .collect();
    let mut wanted: Vec<String> = Vec::new();
    for link in &links {
        let resolved = index.resolve(link.target);
        let bare = match resolved {
            Some(file) => link_to(files, file),
            None => without_md(link.target).to_string(),
        };
        let present = elsewhere.iter().any(|l| match resolved {
            Some(file) => index.resolve(l.target) == Some(file),
            None => l.target.eq_ignore_ascii_case(link.target),
        });
        let item = format!("[[{bare}]]");
        if !present && !wanted.contains(&item) {
            wanted.push(item);
        }
    }

    // Take the links out of their lines; drop lines left empty. Lines are
    // handled without their `\r`, which goes back on at the end.
    let crlf = text.contains("\r\n");
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let mut offset = 0;
    let starts: Vec<usize> = text
        .split('\n')
        .map(|l| {
            let at = offset;
            offset += l.len() + 1;
            at
        })
        .collect();
    for link in links.iter().rev() {
        let line = link.line - 1;
        let from = link.start - starts[line];
        let to = link.end - starts[line];
        lines[line].replace_range(from..to, "");
    }
    let cr: Vec<bool> = lines.iter().map(|l| l.ends_with('\r')).collect();
    for line in &mut lines {
        if line.ends_with('\r') {
            line.pop();
        }
    }
    let mut drop = vec![false; lines.len()];
    for link in &links {
        let line = link.line - 1;
        if is_empty_item(&lines[line]) {
            drop[line] = true;
        } else {
            lines[line] = tidy_item(&lines[line]);
        }
    }
    // A locations block with no items left goes, with one blank line.
    let mut i = 0;
    while i < lines.len() {
        let is_head = super::callout_head(&lines[i])
            .is_some_and(|(k, m)| k == "navigation" && m == "locations");
        if !is_head {
            i += 1;
            continue;
        }
        let mut end = i + 1;
        while end < lines.len() && lines[end].starts_with('>') && heads[end] == heads[i] {
            end += 1;
        }
        let empty = (i + 1..end).all(|j| drop[j] || is_empty_item(&lines[j]));
        if empty {
            for d in &mut drop[i..end] {
                *d = true;
            }
            if end < lines.len() && lines[end].trim().is_empty() {
                drop[end] = true;
            } else if i > 0 && lines[i - 1].trim().is_empty() {
                drop[i - 1] = true;
            }
        }
        i = end;
    }
    // Each kept line with its own ending; new lines get the note's ending.
    let mut new: Vec<(String, bool)> = lines
        .into_iter()
        .zip(cr)
        .zip(&drop)
        .filter(|(_, d)| !**d)
        .map(|(l, _)| l)
        .collect();
    let line = |text: String| (text, crlf);

    if !wanted.is_empty() {
        let heading = format!("## {}", relations_heading(profile.locale));
        let activity = format!("## {}", profile.activity.heading);
        let items: Vec<(String, bool)> = wanted.iter().map(|w| line(format!("- {w}"))).collect();
        match new.iter().position(|(l, _)| l.trim_end() == heading) {
            Some(at) => {
                // At the end of the section's own text, before any heading
                // (also a deeper subsection).
                let end = new[at + 1..]
                    .iter()
                    .position(|(l, _)| is_heading(l))
                    .map_or(new.len(), |p| at + 1 + p);
                let mut last = end;
                while last > at + 1 && new[last - 1].0.trim().is_empty() {
                    last -= 1;
                }
                let mut insert = Vec::new();
                // A list continues; after the heading or a paragraph comes a
                // blank line first.
                if !is_list_item(&new[last - 1].0) {
                    insert.push(line(String::new()));
                }
                insert.extend(items);
                if last < new.len() && !new[last].0.trim().is_empty() {
                    insert.push(line(String::new()));
                }
                new.splice(last..last, insert);
            }
            None => {
                let at = new
                    .iter()
                    .position(|(l, _)| l.trim_end() == activity)
                    .unwrap_or(new.len());
                // Trailing empty string = the final newline; insert before it.
                let at = if at == new.len() && new.last().is_some_and(|(l, _)| l.is_empty()) {
                    at - 1
                } else {
                    at
                };
                let mut block = Vec::new();
                if at > 0 && !new[at - 1].0.trim().is_empty() {
                    block.push(line(String::new()));
                }
                block.push(line(heading));
                block.push(line(String::new()));
                block.extend(items);
                if at < new.len() && !new[at].0.is_empty() {
                    block.push(line(String::new()));
                }
                // Appended to a note without a final newline: the old last
                // line now ends in one, the new last line does not.
                if at == new.len() {
                    if let Some(prev) = new.last_mut() {
                        prev.1 = crlf;
                    }
                    if let Some(last) = block.last_mut() {
                        last.1 = false;
                    }
                }
                new.splice(at..at, block);
            }
        }
    }
    let after: Vec<String> = new
        .into_iter()
        .map(|(l, cr)| if cr { format!("{l}\r") } else { l })
        .collect();
    let count = links.len();
    out.extend(finding(
        profile,
        LOCATIONS,
        path,
        Some(first.line),
        format!(
            "{count} internal {} in the locations block; locations are for Finder, GitHub and websites.",
            if count == 1 { "link" } else { "links" }
        ),
        Some(WriteSet::single(Change::Replace {
            path: path.to_string(),
            before: text.to_string(),
            after: after.join("\n"),
        })),
    ));
}

/// The text of a list item without its marker, or `None` for other lines.
fn list_item(text: &str) -> Option<&str> {
    let t = text.trim_start();
    ["- ", "* ", "+ "].iter().find_map(|m| t.strip_prefix(m))
}

/// The frontmatter field a bar part such as `**Status** active` shows,
/// when its label is the label of a `templates.project_meta` field (the
/// profile's or locale's label, a built-in label of another locale, the
/// label from its name, or the name).
pub(crate) fn meta_field<'a>(profile: &'a Profile, part: &str) -> Option<&'a str> {
    let label = part.strip_prefix("**")?.split_once("**")?.0.trim();
    let fields = &profile.templates.project_meta;
    // The label the bar renders wins; then an older label of the field: a
    // built-in one of any locale, the one from its name, or the name.
    fields
        .iter()
        .find(|f| crate::template::project_meta_label(profile, f).eq_ignore_ascii_case(label))
        .or_else(|| {
            fields.iter().find(|f| {
                crate::template::known_labels(f).any(|l| l.eq_ignore_ascii_case(label))
                    || crate::template::meta_label(f).eq_ignore_ascii_case(label)
                    || f.eq_ignore_ascii_case(label)
            })
        })
        .map(String::as_str)
}

fn project_meta(profile: &Profile, path: &str, text: &str, out: &mut Vec<Finding>) {
    let rendered = crate::template::project_meta_line(profile, text);
    let lines: Vec<&str> = text.split('\n').collect();
    let mut new: Vec<String> = Vec::with_capacity(lines.len());
    let mut first = None;
    let mut filled = false;
    let mut manual = None;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        new.push(line.to_string());
        i += 1;
        let is_meta = super::callout_head(line).is_some_and(|(_, meta)| meta == "project-meta");
        if !is_meta {
            continue;
        }
        let start = i;
        while i < lines.len()
            && lines[i].starts_with('>')
            && super::callout_head(lines[i]).is_none()
        {
            i += 1;
        }
        let body: Vec<&str> = lines[start..i]
            .iter()
            .map(|l| l[1..].trim().trim_end_matches('\r'))
            .filter(|l| !l.is_empty())
            .collect();
        let parts: Vec<&str> = body
            .iter()
            .flat_map(|l| list_item(l).unwrap_or(l).split(" · "))
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect();
        let cr = if line.ends_with('\r') { "\r" } else { "" };
        // A titled bar (`> [!info|project-meta] Startmaand` with the value
        // below it) shows one field the frontmatter holds: keep it as is.
        let title = line
            .split_once(']')
            .map_or("", |(_, t)| t.trim_start_matches(['-', '+']).trim());
        let titled = !title.is_empty()
            && body.len() == 1
            && list_item(body[0]).is_none()
            && !body[0].starts_with("**")
            && !body[0].contains(" · ")
            && meta_field(profile, &format!("**{title}**"))
                .is_some_and(|f| crate::frontmatter::get(text, f).is_some());
        if titled {
            new.extend(lines[start..i].iter().map(|l| l.to_string()));
            continue;
        }
        // Every part is a field the note's frontmatter holds: the bar is
        // rendered from the frontmatter.
        let from_frontmatter = parts.iter().all(|p| {
            meta_field(profile, p).is_some_and(|f| crate::frontmatter::get(text, f).is_some())
        });
        let current = rendered.as_deref().is_some_and(|r| body == [r]);
        if current {
            // Already the bar the frontmatter gives.
        } else if let Some(rendered) = rendered.as_deref().filter(|_| from_frontmatter) {
            first.get_or_insert(start + 1);
            filled = true;
            new.push(format!("> {rendered}{cr}"));
            continue;
        } else if body.len() > 1 || body.iter().any(|l| list_item(l).is_some()) {
            first.get_or_insert(start + 1);
            new.push(format!("> {}{cr}", parts.join(" · ")));
            continue;
        } else if rendered.is_some() {
            manual.get_or_insert(start + 1);
        }
        new.extend(lines[start..i].iter().map(|l| l.to_string()));
    }
    if let Some(line) = first {
        let message = if filled {
            "The project-meta bar shows the frontmatter fields of `templates.project_meta` on one line, separated by ` · `."
        } else {
            "The project-meta bar holds its fields on one line, separated by ` · `, without bullets."
        };
        out.extend(finding(
            profile,
            PROJECT_META,
            path,
            Some(line),
            message.to_string(),
            Some(WriteSet::single(Change::Replace {
                path: path.to_string(),
                before: text.to_string(),
                after: new.join("\n"),
            })),
        ));
    }
    if let Some(line) = manual {
        out.extend(finding(
            profile,
            PROJECT_META,
            path,
            Some(line),
            "The project-meta bar holds text that does not come from the frontmatter fields of `templates.project_meta`, so it is not rendered from the frontmatter; move that text to the frontmatter, or edit the bar by hand.".to_string(),
            None,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::WikiBlock;
    use crate::rules::folders::test_day;
    use crate::rules::{Entry, EntryKind};

    fn snap(path: &str, text: &str, base: Option<&str>) -> Snapshot {
        Snapshot {
            entries: vec![Entry {
                path: path.into(),
                kind: EntryKind::File,
            }],
            notes: [(path.to_string(), text.to_string())].into(),
            today: test_day(),
            time: None,
            snippets: Default::default(),
            bases: Default::default(),
            peers: Default::default(),
            base: base.map(str::to_string),
        }
    }

    fn fixed(f: &Finding) -> String {
        match &f.fix.as_ref().unwrap().changes[0] {
            Change::Replace { after, .. } => after.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_dated_note_in_the_daily_folder_is_a_daily() {
        let p = Profile::default();
        let date = crate::date::Date::parse("2026-12-02").ok();
        assert_eq!(note_kind(&p, "daily/2026-12-02.md"), Some(NoteKind::Daily));
        assert_eq!(daily_date(&p, "daily/2026-12-02.md"), date);
        // Not a date, deeper, elsewhere or ignored: a plain note.
        for path in [
            "daily/2026-13-02.md",
            "daily/notes.md",
            "daily/2026/2026-12-02.md",
            "inbox/2026-12-02.md",
        ] {
            assert_eq!(note_kind(&p, path), None, "{path}");
        }
        assert_eq!(note_kind(&p, "daily/daily.md"), Some(NoteKind::Navigation));
        // No buttons or blocks are asked of it.
        let s = snap("daily/2026-12-02.md", "## Today\n\nText.\n", None);
        assert!(check(&p, &s).is_empty());
        let mut ignored = Profile::default();
        ignored.folders.ignore = vec!["daily".into()];
        assert_eq!(note_kind(&ignored, "daily/2026-12-02.md"), None);
    }

    #[test]
    fn kinds_follow_folder_and_name() {
        let p = Profile::default();
        assert_eq!(
            note_kind(&p, "dossiers/dossiers.md"),
            Some(NoteKind::Navigation)
        );
        assert_eq!(note_kind(&p, "dossiers/x/x.md"), Some(NoteKind::Wiki));
        assert_eq!(
            note_kind(&p, "dossiers/x/20261202-a/20261202-a.md"),
            Some(NoteKind::Event)
        );
        assert_eq!(note_kind(&p, "dossiers/x/other.md"), None);
        assert_eq!(note_kind(&p, "HOME.md"), None);
        assert_eq!(
            note_kind(&p, "20261202-a/20261202-a.md"),
            Some(NoteKind::Event)
        );
        assert_eq!(note_kind(&p, "system/system.md"), None);
        let mut p = Profile::default();
        p.layout.navigation = vec!["contacts/people".into()];
        assert_eq!(
            note_kind(&p, "contacts/people/people.md"),
            Some(NoteKind::Navigation)
        );
    }

    fn relative() -> Profile {
        let mut p = Profile::default();
        p.layout.finder = FinderMode::RelativeCheck;
        p
    }

    fn note_with_finder(url: &str) -> String {
        format!(
            "# X\n\n> [!navigation|shortcuts]\n> - [[dossiers/dossiers|Back]]\n> - [Finder]({url})\n\nBody\n"
        )
    }

    #[test]
    fn relative_check_accepts_the_button_of_another_host() {
        let path = "dossiers/my x/my x.md";
        // Written on host A, checked on host A and on host B.
        let text = note_with_finder("file:///home/a/vault/dossiers/my%20x");
        for base in ["/home/a/vault", "/Volumes/b/Vault", "C:/sync/vault"] {
            let out = check(&relative(), &snap(path, &text, Some(base)));
            assert!(out.is_empty(), "{base}: {out:#?}");
        }
        for url in [
            "file:///dossiers/my%20x",
            "file:///C:/v/dossiers/my%20x",
            "file://C:/v/dossiers/my%20x",
        ] {
            let text = note_with_finder(url);
            let out = check(&relative(), &snap(path, &text, Some("/home/b")));
            assert!(out.is_empty(), "{url}: {out:#?}");
        }
        // The default mode still wants this host's root.
        let out = check(
            &Profile::default(),
            &snap(path, &text, Some("/Volumes/b/Vault")),
        );
        assert_eq!(out.len(), 1);
        assert_eq!(
            fixed(&out[0]),
            note_with_finder("file:///Volumes/b/Vault/dossiers/my%20x")
        );
    }

    #[test]
    fn relative_check_rewrites_a_wrong_folder_with_this_host() {
        let path = "dossiers/x/x.md";
        for url in [
            "file:///home/a/vault/dossiers/y",
            "file:///home/a/vault/dossiers/x/sub",
            "file:///home/a/other/../vault/dossiers/x",
            "file:///home/a/./vault/dossiers/x",
            "file:///home/a/%2E%2E/dossiers/x",
            "file:///home//dossiers/x",
            "file:///home/a#/dossiers/x",
            "file:///home/a?q/dossiers/x",
            "file:///home/a%2Fb/dossiers/x",
            "file://relative/dossiers/x",
            "file://dossiers/x",
            "https://example.org/dossiers/x",
        ] {
            let text = note_with_finder(url);
            let out = check(&relative(), &snap(path, &text, Some("/home/b/vault")));
            assert_eq!(out.len(), 1, "{url}");
            assert_eq!(out[0].message, "Finder button is missing or out of date.");
            assert_eq!(
                fixed(&out[0]),
                note_with_finder("file:///home/b/vault/dossiers/x"),
                "{url}"
            );
        }
        // A missing button is written with this host's root.
        let text = "# X\n\n> [!navigation|shortcuts]\n> - [[dossiers/dossiers|Back]]\n\nBody\n";
        let out = check(&relative(), &snap(path, text, Some("/home/b/vault")));
        assert_eq!(
            fixed(&out[0]),
            note_with_finder("file:///home/b/vault/dossiers/x")
        );
    }

    #[test]
    fn finder_off_neither_adds_nor_checks_the_button() {
        let mut p = Profile::default();
        p.layout.finder = FinderMode::Off;
        let path = "dossiers/x/x.md";
        let stale = note_with_finder("file:///elsewhere/dossiers/y");
        assert!(check(&p, &snap(path, &stale, Some("/v"))).is_empty());
        let bare = "# X\n\n> [!navigation|shortcuts]\n> - [[dossiers/dossiers|Back]]\n\nBody\n";
        assert!(check(&p, &snap(path, bare, Some("/v"))).is_empty());
        assert!(!crate::template::shortcuts(&p, "dossiers/x", Some("/v")).contains("Finder"));
    }

    #[test]
    fn wrong_back_button_is_replaced_and_other_items_kept() {
        let text = "---\na: 1\n---\n\n# X\n\n> [!navigation|shortcuts]\n> - [[dossiers]]\n> - [Finder](file:///v/dossiers/x)\n> - [[x-taken.base#Alle|Taken →]]\n\nBody\n";
        let out = check(
            &Profile::default(),
            &snap("dossiers/x/x.md", text, Some("/v")),
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].rule, SHORTCUTS);
        assert!(out[0].message.starts_with("Back button should be"));
        assert_eq!(
            fixed(&out[0]),
            "---\na: 1\n---\n\n# X\n\n> [!navigation|shortcuts]\n> - [[dossiers/dossiers|Back]]\n> - [Finder](file:///v/dossiers/x)\n> - [[x-taken.base#Alle|Taken →]]\n\nBody\n"
        );
    }

    #[test]
    fn titled_or_folded_header_is_recognised() {
        let text = "# X\n\n> [!navigation|shortcuts]- Go\n> - [[dossiers]]\n";
        let out = check(&Profile::default(), &snap("dossiers/x/x.md", text, None));
        assert_eq!(
            fixed(&out[0]),
            "# X\n\n> [!navigation|shortcuts]- Go\n> - [[dossiers/dossiers|Back]]\n"
        );
    }

    #[test]
    fn arrow_item_is_a_back_button() {
        let text = "# X\n\n> [!navigation|shortcuts]\n> - [[dossiers/dossiers|← dossiers]]\n";
        let out = check(&Profile::default(), &snap("dossiers/x/x.md", text, None));
        assert_eq!(
            fixed(&out[0]),
            "# X\n\n> [!navigation|shortcuts]\n> - [[dossiers/dossiers|Back]]\n"
        );
    }

    /// `snap` with the default home note `HOME.md` in the tree.
    fn snap_with_home(path: &str, text: &str, base: Option<&str>) -> Snapshot {
        let mut s = snap(path, text, base);
        s.entries.push(Entry {
            path: "HOME.md".into(),
            kind: EntryKind::File,
        });
        s
    }

    #[test]
    fn missing_callout_is_inserted_after_the_title() {
        let text = "---\na: 1\n---\n\n# Inbox\n\nBody\n";
        let out = check(
            &Profile::default(),
            &snap_with_home("inbox/inbox.md", text, Some("/my vault")),
        );
        assert_eq!(out[0].message, "Navigation buttons are missing.");
        assert_eq!(
            fixed(&out[0]),
            "---\na: 1\n---\n\n# Inbox\n\n> [!navigation|shortcuts]\n> - [[HOME|Back]]\n> - [Finder](file:///my%20vault/inbox)\n\nBody\n"
        );
    }

    #[test]
    fn area_root_needs_a_back_button_when_the_home_note_exists() {
        let text = "# Inbox\n\n> [!navigation|shortcuts]\n> - [Finder](file:///v/inbox)\n";
        let out = check(
            &Profile::default(),
            &snap_with_home("inbox/inbox.md", text, Some("/v")),
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].message, "Back button is missing.");
        assert_eq!(
            fixed(&out[0]),
            "# Inbox\n\n> [!navigation|shortcuts]\n> - [[HOME|Back]]\n> - [Finder](file:///v/inbox)\n"
        );
    }

    #[test]
    fn area_root_needs_no_back_button_without_a_home_note() {
        let p = Profile::default();
        let text = "# Inbox\n\n> [!navigation|shortcuts]\n> - [Finder](file:///v/inbox)\n";
        assert!(check(&p, &snap("inbox/inbox.md", text, Some("/v"))).is_empty());
        // Without any buttons only the Finder button is added, and nothing
        // at all when there is no Finder button to add.
        let bare = "# Inbox\n\nBody\n";
        assert!(check(&p, &snap("inbox/inbox.md", bare, None)).is_empty());
        let out = check(&p, &snap("inbox/inbox.md", bare, Some("/v")));
        assert_eq!(
            fixed(&out[0]),
            "# Inbox\n\n> [!navigation|shortcuts]\n> - [Finder](file:///v/inbox)\n\nBody\n"
        );
        // A wrong Finder button is still reported; other items stay.
        let stale = "# Inbox\n\n> [!navigation|shortcuts]\n> - [[HOME|Back]]\n> - [Finder](file:///v/old)\n";
        let out = check(&p, &snap("inbox/inbox.md", stale, Some("/v")));
        assert_eq!(out[0].message, "Finder button is missing or out of date.");
        assert_eq!(
            fixed(&out[0]),
            "# Inbox\n\n> [!navigation|shortcuts]\n> - [[HOME|Back]]\n> - [Finder](file:///v/inbox)\n"
        );
        // The standard callout from before the home note went away passes.
        let old = "# Inbox\n\n> [!navigation|shortcuts]\n> - [[HOME|Back]]\n> - [Finder](file:///v/inbox)\n";
        assert!(check(&p, &snap("inbox/inbox.md", old, Some("/v"))).is_empty());
        // Deeper folder notes still need their Back button.
        let dossier = "# X\n\n> [!navigation|shortcuts]\n> - [Finder](file:///v/dossiers/x)\n";
        let out = check(&p, &snap("dossiers/x/x.md", dossier, Some("/v")));
        assert_eq!(out[0].message, "Back button is missing.");
    }

    #[test]
    fn event_goes_back_to_its_owner_and_clean_notes_pass() {
        let path = "dossiers/x/20261202-a/20261202-a.md";
        let text = "# A\n\n> [!navigation|shortcuts]\n> - [[dossiers/x/x|Back]]\n";
        assert!(check(&Profile::default(), &snap(path, text, None)).is_empty());
    }

    #[test]
    fn missing_wiki_blocks_go_after_the_shortcuts() {
        let mut p = Profile::default();
        p.layout.wiki_blocks = vec![
            WikiBlock {
                find: "events.base".into(),
                text:
                    "> [!info|event-summary] Event notes\n>\n> ![[vault-events.base#Event notes]]\n"
                        .into(),
            },
            WikiBlock {
                find: "tasks.base".into(),
                text: "> [!info|event-summary] Tasks\n>\n> ![[vault-tasks.base#Summary]]".into(),
            },
        ];
        let text = "# X\n\n> [!navigation|shortcuts]\n> - [[dossiers/dossiers|Back]]\n\n> [!info|event-summary] Event notes\n>\n> ![[vault-events.base#Event notes]]\n\n## Activity\n";
        let out = check(&p, &snap("dossiers/x/x.md", text, None));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].rule, WIKI_BLOCKS);
        assert_eq!(
            fixed(&out[0]),
            "# X\n\n> [!navigation|shortcuts]\n> - [[dossiers/dossiers|Back]]\n\n> [!info|event-summary] Tasks\n>\n> ![[vault-tasks.base#Summary]]\n\n> [!info|event-summary] Event notes\n>\n> ![[vault-events.base#Event notes]]\n\n## Activity\n"
        );
    }

    #[test]
    fn wiki_blocks_skip_folder_notes_inside_an_event_package() {
        let mut p = Profile::default();
        p.layout.wiki_blocks = vec![WikiBlock {
            find: "tasks.base".into(),
            text: "> [!info|event-summary] Tasks\n>\n> ![[vault-tasks.base#Summary]]".into(),
        }];
        let blocks = |path: &str, back: &str| {
            let text = format!("# X\n\n> [!navigation|shortcuts]\n> - [[{back}|Back]]\n");
            check(&p, &snap(path, &text, None))
                .into_iter()
                .filter(|f| f.rule == WIKI_BLOCKS)
                .count()
        };
        assert_eq!(
            blocks(
                "dossiers/x/20261129-interior/16-kitchen/16-kitchen.md",
                "dossiers/x/20261129-interior/20261129-interior"
            ),
            0
        );
        assert_eq!(blocks("dossiers/x/kitchen/kitchen.md", "dossiers/x/x"), 1);
    }

    #[test]
    fn locations_keep_external_links() {
        let p = Profile::default();
        let text = "# A\n\n> [!navigation|locations]\n> - [Finder](file:///x) · [GitHub](https://github.com/x)\n";
        let s = snap("dossiers/a/a.md", text, None);
        assert!(check(&p, &s).iter().all(|f| f.rule != LOCATIONS));
    }

    #[test]
    fn locations_move_internal_links_to_relations() {
        let p = Profile::default();
        let text = "# A\n\n> [!navigation|locations]\n> - [GitHub](https://github.com/x) · [[b]]\n> - [[c]]\n\nBody.\n\n## Activity\n";
        let mut s = snap("dossiers/a/a.md", text, None);
        for f in ["dossiers/b/b.md", "dossiers/c/c.md"] {
            s.entries.push(Entry {
                path: f.into(),
                kind: EntryKind::File,
            });
        }
        let f: Vec<_> = check(&p, &s)
            .into_iter()
            .filter(|f| f.rule == LOCATIONS)
            .collect();
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].line, Some(4));
        assert_eq!(
            fixed(&f[0]),
            "# A\n\n> [!navigation|locations]\n> - [GitHub](https://github.com/x)\n\nBody.\n\n## Relations\n\n- [[b]]\n- [[c]]\n\n## Activity\n"
        );
    }

    #[test]
    fn locations_block_goes_when_empty() {
        let p = Profile::default();
        let text = "# A\n\n> [!navigation|locations]\n> - [[b]]\n\nSee [[b]].\n";
        let f: Vec<_> = check(&p, &snap("dossiers/a/a.md", text, None))
            .into_iter()
            .filter(|f| f.rule == LOCATIONS)
            .collect();
        assert_eq!(fixed(&f[0]), "# A\n\nSee [[b]].\n");
    }

    #[test]
    fn project_meta_goes_on_one_line() {
        let p = Profile::default();
        let ok =
            "# A\n\n> [!info|project-meta] Project\n> **Start** October 2026 · **Status** active\n";
        assert!(
            check(&p, &snap("dossiers/a/a.md", ok, None))
                .iter()
                .all(|f| f.rule != PROJECT_META)
        );
        let text = "# A\n\n> [!info|project-meta] Project\n> - **Start** October 2026\n> - **Status** active\n\nBody.\n";
        let f: Vec<_> = check(&p, &snap("dossiers/a/a.md", text, None))
            .into_iter()
            .filter(|f| f.rule == PROJECT_META)
            .collect();
        assert_eq!(f[0].line, Some(4));
        assert_eq!(
            fixed(&f[0]),
            "# A\n\n> [!info|project-meta] Project\n> **Start** October 2026 · **Status** active\n\nBody.\n"
        );
    }

    fn meta_findings(text: &str) -> Vec<Finding> {
        check(&Profile::default(), &snap("dossiers/a/a.md", text, None))
            .into_iter()
            .filter(|f| f.rule == PROJECT_META)
            .collect()
    }

    #[test]
    fn project_meta_is_rendered_from_the_frontmatter() {
        let fm = "---\nstatus: active\nstart: \"2026-10-01\"\nclient: Acme\n---\n";
        // Already the rendered bar: nothing to report.
        let ok = format!(
            "{fm}# A\n\n> [!info|project-meta] Project\n> **Status** active · **Start** 2026-10-01\n"
        );
        assert!(meta_findings(&ok).is_empty());
        // Outdated values, another order or bullets: rendered again.
        for bar in [
            "> **Status** done · **Start** 2026-09-01",
            "> **Start** 2026-10-01 · **Status** active",
            "> - **status** active\n> - **Start** 2026-10-01",
            "",
        ] {
            let text = format!("{fm}# A\n\n> [!info|project-meta] Project\n{bar}\n\nBody.\n");
            let text = text.replace("Project\n\n\n", "Project\n\n");
            let f = meta_findings(&text);
            assert_eq!(f.len(), 1, "{bar}");
            assert_eq!(
                fixed(&f[0]),
                format!(
                    "{fm}# A\n\n> [!info|project-meta] Project\n> **Status** active · **Start** 2026-10-01\n\nBody.\n"
                ),
                "{bar}"
            );
        }
        // A field the frontmatter lacks is left out.
        let text = "---\nstatus: active\n---\n# A\n\n> [!info|project-meta] Project\n";
        let f = meta_findings(text);
        assert_eq!(
            fixed(&f[0]),
            "---\nstatus: active\n---\n# A\n\n> [!info|project-meta] Project\n> **Status** active\n"
        );
    }

    #[test]
    fn project_meta_with_manual_text_is_reported_not_overwritten() {
        let fm = "---\nstatus: active\nstart: 2026-10-01\n---\n";
        for bar in [
            "**Status** active · **Client** Acme",
            // Start has a value in the frontmatter, Phase does not.
            "**Phase** two",
        ] {
            let text = format!("{fm}# A\n\n> [!info|project-meta] Project\n> {bar}\n");
            let f = meta_findings(&text);
            assert_eq!(f.len(), 1, "{bar}");
            assert!(f[0].fix.is_none(), "{bar}");
        }
        // A part whose field the frontmatter lacks is manual text too.
        let text = "---\nstatus: active\n---\n# A\n\n> [!info|project-meta] Project\n> **Status** active · **Start** October\n";
        let f = meta_findings(text);
        assert_eq!(f.len(), 1);
        assert!(f[0].fix.is_none());
        // Bullets with manual text: only joined on one line.
        let text = format!(
            "{fm}# A\n\n> [!info|project-meta] Project\n> - **Client** Acme\n> - **Status** active\n"
        );
        let f = meta_findings(&text);
        assert_eq!(
            fixed(&f[0]),
            format!(
                "{fm}# A\n\n> [!info|project-meta] Project\n> **Client** Acme · **Status** active\n"
            )
        );
        // Without any of the fields in the frontmatter the bar is left alone.
        assert!(
            meta_findings("# A\n\n> [!info|project-meta] Project\n> **Client** Acme\n").is_empty()
        );
    }

    fn meta_findings_with(p: &Profile, text: &str) -> Vec<Finding> {
        check(p, &snap("dossiers/a/a.md", text, None))
            .into_iter()
            .filter(|f| f.rule == PROJECT_META)
            .collect()
    }

    #[test]
    fn titled_project_meta_bars_are_kept() {
        let p = Profile::from_toml(
            "locale = \"nl\"\n[templates]\nproject_meta = [\"project-month\", \"program\"]\n[templates.project_meta_labels]\nproject-month = \"Startmaand\"\nprogram = \"Programma\"",
        )
        .unwrap();
        let fm = "---\ntype: project\nproject-month: 2026-09\nprogram: Smart Data Platform\n---\n";
        let bars = "> [!info|project-meta]- Startmaand\n> september 2026\n\n> [!info|project-meta] Programma\n> Smart Data Platform\n";
        let mut out = Vec::new();
        project_meta(&p, "dossiers/sdp/sdp.md", &format!("{fm}{bars}"), &mut out);
        assert!(out.is_empty(), "{out:?}");
        // A title that names no field the frontmatter holds is still manual.
        let mut out = Vec::new();
        let other = "> [!info|project-meta] Budget\n> 10k\n";
        project_meta(&p, "dossiers/sdp/sdp.md", &format!("{fm}{other}"), &mut out);
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(out[0].fix.is_none());
    }

    #[test]
    fn project_meta_uses_the_labels_of_the_locale() {
        let p = Profile::from_toml(
            "locale = \"nl\"\n[templates]\nproject_meta = [\"status\", \"client\", \"project-code\", \"owner\", \"end\", \"phase\"]",
        )
        .unwrap();
        let fm = "---\nstatus: active\nclient: Acme\nproject-code: AC-1\nowner: Sam\nend: 2027-01\nphase: two\n---\n";
        let want = format!(
            "{fm}# A\n\n> [!info|project-meta] Project\n> **Status** active · **Klant** Acme · **Projectcode** AC-1 · **Eigenaar** Sam · **Einde** 2027-01 · **Phase** two\n"
        );
        assert!(meta_findings_with(&p, &want).is_empty());
        // English labels of the same fields: rendered in the locale.
        let text = format!(
            "{fm}# A\n\n> [!info|project-meta] Project\n> **Status** active · **Client** Acme · **Project code** AC-1 · **Owner** Sam · **End** 2027-01 · **Phase** two\n"
        );
        let f = meta_findings_with(&p, &text);
        assert_eq!(f.len(), 1);
        assert_eq!(fixed(&f[0]), want);
        // English keeps the labels from the field names.
        let en = Profile::from_toml(
            "[templates]\nproject_meta = [\"status\", \"client\", \"project-code\"]",
        )
        .unwrap();
        assert_eq!(
            crate::template::project_meta_line(&en, fm).unwrap(),
            "**Status** active · **Client** Acme · **Project code** AC-1"
        );
    }

    #[test]
    fn project_meta_uses_the_labels_and_values_of_the_profile() {
        let p = Profile::from_toml(
            "locale = \"nl\"\n[templates.project_meta_labels]\nstart = \"Gestart\"\n[templates.project_meta_values]\nactive = \"actief\"",
        )
        .unwrap();
        let fm = "---\nstatus: active\nstart: 2026-12\n---\n";
        // The mapped label and value are accepted.
        let ok = format!(
            "{fm}# A\n\n> [!info|project-meta] Project\n> **Status** actief · **Gestart** 2026-12\n"
        );
        assert!(meta_findings_with(&p, &ok).is_empty());
        let ok = String::from(
            "---\nstatus: active\n---\n# A\n\n> [!info|project-meta] Project\n> **Status** actief\n",
        );
        assert!(meta_findings_with(&p, &ok).is_empty());
        // The raw value, or the label from the name: rendered, not kept.
        for bar in [
            "**Status** active · **Gestart** 2026-12",
            "**Status** actief · **Start** 2026-12",
        ] {
            let text = format!("{fm}# A\n\n> [!info|project-meta] Project\n> {bar}\n");
            let f = meta_findings_with(&p, &text);
            assert_eq!(f.len(), 1, "{bar}");
            assert_eq!(fixed(&f[0]), ok_bar(fm), "{bar}");
        }
        // The frontmatter stays the source.
        let f = meta_findings_with(
            &p,
            &format!("{fm}# A\n\n> [!info|project-meta] Project\n> **Status** klaar\n"),
        );
        assert!(fixed(&f[0]).starts_with(fm));
    }

    fn ok_bar(fm: &str) -> String {
        format!(
            "{fm}# A\n\n> [!info|project-meta] Project\n> **Status** actief · **Gestart** 2026-12\n"
        )
    }

    #[test]
    fn project_meta_fixes_a_built_in_label_after_a_profile_label() {
        let p = Profile::from_toml(
            "locale = \"nl\"\n[templates]\nproject_meta = [\"status\", \"client\"]\n[templates.project_meta_labels]\nclient = \"Opdrachtgever\"",
        )
        .unwrap();
        let fm = "---\nstatus: active\nclient: Acme\n---\n";
        let want = format!(
            "{fm}# A\n\n> [!info|project-meta] Project\n> **Status** active · **Opdrachtgever** Acme\n"
        );
        assert!(meta_findings_with(&p, &want).is_empty());
        // The nl and en built-in labels still map to the field, so they get a fix.
        for old in ["Klant", "Client"] {
            let text = format!(
                "{fm}# A\n\n> [!info|project-meta] Project\n> **Status** active · **{old}** Acme\n"
            );
            let f = meta_findings_with(&p, &text);
            assert_eq!(f.len(), 1, "{old}");
            assert_eq!(fixed(&f[0]), want, "{old}");
        }
    }

    #[test]
    fn project_meta_labels_and_values_are_checked_on_load() {
        for bad in [
            "[templates.project_meta_labels]\n\"a b\" = \"X\"",
            "[templates.project_meta_labels]\nstatus = \"\"",
            "[templates.project_meta_labels]\nstatus = \"A · B\"",
            "[templates.project_meta_values]\nactive = \"**x**\"",
            "[templates.project_meta_labels]\nstatus = \"Foo*\"",
            "[templates.project_meta_values]\n\" active\" = \"actief\"",
            // Two fields with one label.
            "locale = \"nl\"\n[templates]\nproject_meta = [\"status\", \"client\", \"owner\"]\n[templates.project_meta_labels]\nowner = \"Klant\"",
        ] {
            assert!(Profile::from_toml(bad).is_err(), "{bad}");
        }
    }

    fn locations_fix(text: &str) -> String {
        let p = Profile::default();
        let mut s = snap("dossiers/a/a.md", text, None);
        s.entries.push(Entry {
            path: "dossiers/house/house.md".into(),
            kind: EntryKind::File,
        });
        let f: Vec<_> = check(&p, &s)
            .into_iter()
            .filter(|f| f.rule == LOCATIONS)
            .collect();
        fixed(&f[0])
    }

    #[test]
    fn locations_separators_are_tidied_anywhere() {
        let fix = |item: &str| {
            let text = format!(
                "# A\n\n> [!navigation|locations]\n> - {item}\n\nBody.\n\n## Relations\n\n- [[house]]\n"
            );
            locations_fix(&text).lines().nth(3).unwrap().to_string()
        };
        assert_eq!(
            fix("[[house]] · [Finder](file:///x)"),
            "> - [Finder](file:///x)"
        );
        assert_eq!(
            fix("[Finder](file:///x) · [[house]] · [Web](https://x.org)"),
            "> - [Finder](file:///x) · [Web](https://x.org)"
        );
        assert_eq!(
            fix("[Finder](file:///x) · [[house]]"),
            "> - [Finder](file:///x)"
        );
        assert_eq!(
            fix("[[house]] | [Finder](file:///x)"),
            "> - [Finder](file:///x)"
        );
    }

    #[test]
    fn locations_keep_crlf() {
        let text = "# A\r\n\r\n> [!navigation|locations]\r\n> - [[house]] · [Finder](file:///x)\r\n\r\nBody.\r\n";
        assert_eq!(
            locations_fix(text),
            "# A\r\n\r\n> [!navigation|locations]\r\n> - [Finder](file:///x)\r\n\r\nBody.\r\n\r\n## Relations\r\n\r\n- [[house]]\r\n"
        );
        let open = "# A\r\n\r\n> [!navigation|locations]\r\n> - [[house]] · [Finder](file:///x)";
        assert_eq!(
            locations_fix(open),
            "# A\r\n\r\n> [!navigation|locations]\r\n> - [Finder](file:///x)\r\n\r\n## Relations\r\n\r\n- [[house]]"
        );
    }

    #[test]
    fn locations_go_before_a_relations_subsection() {
        let text = "# A\n\n> [!navigation|locations]\n> - [[house]] · [Finder](file:///x)\n\n## Relations\n\nSome words.\n\n### Family\n\n- [[ann]]\n";
        assert_eq!(
            locations_fix(text),
            "# A\n\n> [!navigation|locations]\n> - [Finder](file:///x)\n\n## Relations\n\nSome words.\n\n- [[house]]\n\n### Family\n\n- [[ann]]\n"
        );
        let list = "# A\n\n> [!navigation|locations]\n> - [[house]] · [Finder](file:///x)\n\n## Relations\n- [[ann]]\n### Family\n";
        assert_eq!(
            locations_fix(list),
            "# A\n\n> [!navigation|locations]\n> - [Finder](file:///x)\n\n## Relations\n- [[ann]]\n- [[house]]\n\n### Family\n"
        );
    }

    #[test]
    fn wiki_and_folder_above_an_event_package() {
        let p = Profile::default();
        assert!(is_wiki(&p, "dossiers/house/house.md"));
        assert!(!is_wiki(&p, "dossiers/house/20261129-x/kitchen/kitchen.md"));
        assert_eq!(above_event_package("dossiers/house"), "dossiers/house");
        assert_eq!(
            above_event_package("dossiers/house/20261129-x/kitchen"),
            "dossiers/house"
        );
        assert_eq!(above_event_package("20261129-x/kitchen"), "");
    }
}
