//! Wikilinks: finding them outside code, and planning the link updates a
//! rename needs.

use std::collections::BTreeMap;

use crate::markdown_links::{self, PathIndex, Style};
use crate::rules::{EntryKind, Snapshot};
use crate::writeset::{Change, WriteSet};

/// One `[[target#fragment|alias]]` in a note. Offsets are byte offsets into
/// the note text and cover the brackets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link<'a> {
    /// One-based line number.
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub embed: bool,
    pub target: &'a str,
    /// `#heading` or `#^block`, including the `#`.
    pub fragment: &'a str,
    /// The alias, without the `|`.
    pub alias: Option<&'a str>,
    /// The pipe was written as `\|` (inside a table).
    pub escaped_pipe: bool,
}

impl Link<'_> {
    /// The link written back with a new target and alias.
    pub fn render(&self, target: &str, alias: Option<&str>) -> String {
        let bang = if self.embed { "!" } else { "" };
        let pipe = if self.escaped_pipe { "\\|" } else { "|" };
        match alias {
            Some(a) => format!("{bang}[[{target}{}{pipe}{a}]]", self.fragment),
            None => format!("{bang}[[{target}{}]]", self.fragment),
        }
    }
}

/// Every wikilink outside fenced code and inline code.
pub fn wikilinks(text: &str) -> Vec<Link<'_>> {
    let mut out = Vec::new();
    let mut fences = Fences::default();
    let mut offset = 0;
    for (index, line) in text.split('\n').enumerate() {
        let start_of_line = offset;
        offset += line.len() + 1;
        if !fences.is_code(line) {
            scan_line(line, start_of_line, index + 1, &mut out);
        }
    }
    out
}

/// Tracks fenced code blocks line by line, also inside quotes and callouts
/// (`> ````).
#[derive(Default)]
pub(crate) struct Fences {
    open: Option<(u8, usize)>,
}

impl Fences {
    /// True while a fence is open.
    pub(crate) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// True when `line` is a fence marker or sits inside a fence.
    pub(crate) fn is_code(&mut self, line: &str) -> bool {
        let body = strip_quotes(line);
        let Some((ch, len)) = fence_marker(body) else {
            return self.open.is_some();
        };
        match self.open {
            None => self.open = Some((ch, len)),
            Some((open, open_len))
                if open == ch && len >= open_len && body.trim_end().bytes().all(|b| b == ch) =>
            {
                self.open = None
            }
            Some(_) => {}
        }
        true
    }
}

/// A line without its indent and its `>` quote markers.
fn strip_quotes(line: &str) -> &str {
    let mut rest = line.trim_start();
    while let Some(inner) = rest.strip_prefix('>') {
        rest = inner.trim_start();
    }
    rest
}

fn scan_line<'a>(line: &'a str, base: usize, number: usize, out: &mut Vec<Link<'a>>) {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            i = code_span_end(bytes, i);
            continue;
        }
        if bytes[i] == b'[' && bytes.get(i + 1) == Some(&b'[') {
            let inner_start = i + 2;
            let Some(close) = line[inner_start..].find("]]") else {
                break;
            };
            let inner = &line[inner_start..inner_start + close];
            let end = inner_start + close + 2;
            if !inner.is_empty() && !inner.contains('[') {
                let embed = i > 0 && bytes[i - 1] == b'!';
                let start = if embed { i - 1 } else { i };
                let (head, alias, escaped_pipe) = match inner.split_once('|') {
                    Some((h, a)) => match h.strip_suffix('\\') {
                        Some(h) => (h, Some(a), true),
                        None => (h, Some(a), false),
                    },
                    None => (inner, None, false),
                };
                let (target, fragment) = match head.find('#') {
                    Some(at) => head.split_at(at),
                    None => (head, ""),
                };
                out.push(Link {
                    line: number,
                    start: base + start,
                    end: base + end,
                    embed,
                    target,
                    fragment,
                    alias,
                    escaped_pipe,
                });
            }
            i = end;
            continue;
        }
        i += 1;
    }
}

/// Where scanning goes on after the backtick run at `i`: past the inline
/// code span it opens (a run of n backticks up to the next run of exactly
/// n), or past the run when nothing closes it.
pub(crate) fn code_span_end(bytes: &[u8], i: usize) -> usize {
    let run = bytes[i..].iter().take_while(|b| **b == b'`').count();
    let mut j = i + run;
    while j < bytes.len() {
        if bytes[j] == b'`' {
            let r = bytes[j..].iter().take_while(|b| **b == b'`').count();
            if r == run {
                return j + r;
            }
            j += r;
        } else {
            j += 1;
        }
    }
    i + run
}

fn fence_marker(line: &str) -> Option<(u8, usize)> {
    let ch = *line.as_bytes().first()?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let len = line.bytes().take_while(|b| *b == ch).count();
    // CommonMark: the info string of a backtick fence holds no backtick, so
    // ```` ```` code ```` ```` is inline code, not a fence.
    let info_ok = ch != b'`' || !line[len..].contains('`');
    (len >= 3 && info_ok).then_some((ch, len))
}

/// Replace links in `text`; `rewrite` returns the new link text, or `None`
/// to keep a link as it is.
pub fn rewrite_links(text: &str, mut rewrite: impl FnMut(&Link<'_>) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for link in wikilinks(text) {
        if let Some(new) = rewrite(&link) {
            out.push_str(&text[last..link.start]);
            out.push_str(&new);
            last = link.end;
        }
    }
    out.push_str(&text[last..]);
    out
}

/// A vault path without its `.md` extension.
pub fn without_md(path: &str) -> &str {
    path.strip_suffix(".md").unwrap_or(path)
}

/// The file name of a vault path without `.md`.
pub fn stem(path: &str) -> &str {
    without_md(path.rsplit('/').next().unwrap_or(path))
}

/// Finds the file a link points to. Like Obsidian it ignores case, makes
/// `.md` optional and accepts the tail of a path (`[[b/note]]` for
/// `a/b/note.md`). A link that could mean more than one file resolves to
/// nothing, so we never guess.
pub struct LinkIndex<'a> {
    /// Lowercased file name → paths with that name.
    by_name: BTreeMap<String, Vec<&'a str>>,
}

impl<'a> LinkIndex<'a> {
    pub fn new(files: impl IntoIterator<Item = &'a str>) -> Self {
        let mut by_name: BTreeMap<String, Vec<&'a str>> = BTreeMap::new();
        for path in files {
            let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
            by_name.entry(name).or_default().push(path);
        }
        LinkIndex { by_name }
    }

    pub fn resolve(&self, target: &str) -> Option<&'a str> {
        let wanted = target.trim_start_matches('/').to_lowercase();
        let name = wanted.rsplit('/').next().unwrap_or(&wanted);
        if name.is_empty() {
            return None;
        }
        let as_note = format!("{name}.md");
        let mut candidates: Vec<&'a str> = [name, as_note.as_str()]
            .iter()
            .filter_map(|n| self.by_name.get(*n))
            .flatten()
            .copied()
            .collect();
        if wanted.contains('/') {
            let note = format!("{wanted}.md");
            let lower = |p: &str| p.to_lowercase();
            let exact: Vec<&'a str> = candidates
                .iter()
                .copied()
                .filter(|p| lower(p) == wanted || lower(p) == note)
                .collect();
            if exact.len() == 1 {
                return Some(exact[0]);
            }
            let (tail, tail_note) = (format!("/{wanted}"), format!("/{note}"));
            candidates.retain(|p| {
                let p = lower(p);
                p == wanted || p == note || p.ends_with(&tail) || p.ends_with(&tail_note)
            });
        }
        (candidates.len() == 1).then(|| candidates[0])
    }

    /// The shortest link target for `dest` as if `dest` were in the index:
    /// the bare name when that resolves to `dest`, else the full path. `.md`
    /// is left off. One lookup, so a caller with many links builds the index
    /// once instead of per link.
    pub fn link_to(&self, dest: &str) -> String {
        let short = stem(dest);
        let unique = !short.is_empty()
            && match self.resolve(short) {
                Some(found) => found == dest,
                // No file or several files by that name: `dest` alone is
                // unique only when the index has no file of that name.
                None => !self.has_name(short),
            };
        if unique {
            short.to_string()
        } else {
            without_md(dest).to_string()
        }
    }

    /// True when a file is named `name` or `name.md`, ignoring case.
    fn has_name(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        self.by_name.contains_key(&name) || self.by_name.contains_key(&format!("{name}.md"))
    }
}

/// The shortest link target for `dest` among `files`: the bare name when
/// that resolves to `dest`, else the full path. `.md` is left off.
pub fn link_to(files: &[&str], dest: &str) -> String {
    LinkIndex::new(files.iter().copied()).link_to(dest)
}

/// The link updates a set of moves needs (`moves` maps old file paths to new
/// ones; a folder rename moves every file below it). Returns `Replace`
/// changes at each note's path after the moves.
///
/// A wikilink is updated when it resolved to a file that moved, or to a file
/// that stays but is now ambiguous. Markdown links (`[x](a/b.md)`,
/// `[x](<a b.png>)`) are updated too, keeping their form: relative to the
/// note, from the vault root or by name, angle brackets or `%20`. The new link
/// keeps the old form where it can: as many path parts, `.md` or not; it
/// falls back to the full path when the short form would be ambiguous. Links
/// that never resolved are left alone. `files` lists every file in the vault
/// before the moves; `notes` maps note paths to their text.
pub fn rename_updates(
    files: &[&str],
    notes: &BTreeMap<String, String>,
    moves: &BTreeMap<String, String>,
) -> Vec<Change> {
    let moved = |p: &str| -> String { moves.get(p).cloned().unwrap_or_else(|| p.to_string()) };
    let after_moves: Vec<String> = files.iter().map(|f| moved(f)).collect();
    let old = LinkIndex::new(files.iter().copied());
    let new = LinkIndex::new(after_moves.iter().map(String::as_str));
    let paths = PathIndex::new(files.iter().copied());
    let mut out = Vec::new();
    for (path, text) in notes {
        let after = rewrite_moved_links(text, path, &old, &new, &paths, &moved);
        if &after != text {
            out.push(Change::Replace {
                path: moved(path),
                before: text.clone(),
                after,
            });
        }
    }
    out
}

/// `text`, the file at `path` before the moves, with every wikilink to a
/// moved file written anew (see [`rename_updates`]). In a note, Markdown
/// links are written anew too: those to a moved file, and relative ones in
/// a note that moves itself.
fn rewrite_moved_links(
    text: &str,
    path: &str,
    old: &LinkIndex<'_>,
    new: &LinkIndex<'_>,
    paths: &PathIndex<'_>,
    moved: &dyn Fn(&str) -> String,
) -> String {
    let text = rewrite_links(text, |link| {
        let source = old.resolve(link.target)?;
        let dest = moved(source);
        // A link to a file that stays put only changes when it no
        // longer resolves; a link to a moved file is written anew, so a
        // case-only rename shows in the link too.
        if dest == source && new.resolve(link.target) == Some(source) {
            return None;
        }
        Some(link.render(&new_target(new, link.target, &dest), link.alias))
    });
    if !path.to_lowercase().ends_with(".md") {
        return text;
    }
    let source_after = moved(path);
    markdown_links::rewrite_destinations(&text, |link| {
        let (target, fragment) = link.target()?;
        let (file, style) = markdown_links::resolve(paths, old, path, &target)?;
        let dest = moved(file);
        if dest == file {
            let stays = match style {
                Style::Short => new.resolve(&target) == Some(file),
                Style::Relative => source_after == path,
                Style::Root { .. } => true,
            };
            if stays {
                return None;
            }
        }
        let rendered = markdown_links::render_path(new, style, &target, &source_after, &dest);
        (rendered != target).then(|| markdown_links::render_dest(link, &rendered, fragment))
    })
}

/// A hidden folder inside `folder`, whose files the snapshot does not list,
/// so links to them could not be checked when `folder` moves.
pub fn hidden_folder_inside<'a>(snapshot: &'a Snapshot, folder: &str) -> Option<&'a str> {
    let prefix = format!("{folder}/");
    snapshot
        .entries
        .iter()
        .find(|e| {
            e.kind == EntryKind::Folder
                && e.path
                    .strip_prefix(&prefix)
                    .is_some_and(|rest| rest.split('/').any(|p| p.starts_with('.')))
        })
        .map(|e| e.path.as_str())
}

/// The renames in `plan`, checked: a folder that holds a hidden folder is
/// refused, since its files are not listed.
fn plan_renames<'a>(
    snapshot: &Snapshot,
    plan: &'a WriteSet,
) -> Result<Vec<(&'a str, &'a str)>, String> {
    let mut renames = Vec::new();
    for change in &plan.changes {
        let Change::Rename { from, to } = change else {
            continue;
        };
        if let Some(hidden) = hidden_folder_inside(snapshot, from) {
            return Err(format!(
                "{from} holds the hidden folder {hidden}; move it by hand"
            ));
        }
        renames.push((from.as_str(), to.as_str()));
    }
    Ok(renames)
}

/// Where `path` ends up after `renames`, run in order: a later rename may
/// use a path an earlier one made.
fn relocate(renames: &[(&str, &str)], path: &str) -> String {
    let mut path = path.to_string();
    for (from, to) in renames {
        if path == *from {
            path = to.to_string();
        } else if let Some(rest) = path.strip_prefix(&format!("{from}/")) {
            path = format!("{to}/{rest}");
        }
    }
    path
}

/// Every file in the snapshot, and its path before → after `renames` for
/// the files that move.
fn file_moves<'a>(
    snapshot: &'a Snapshot,
    renames: &[(&str, &str)],
) -> (Vec<&'a str>, BTreeMap<String, String>) {
    let files: Vec<&str> = snapshot
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .map(|e| e.path.as_str())
        .collect();
    let moves = files
        .iter()
        .map(|f| (f.to_string(), relocate(renames, f)))
        .filter(|(old, new)| old != new)
        .collect();
    (files, moves)
}

/// The link updates the renames in `plan` need, as `Replace` changes to add
/// after them. The renames run in order, so a later rename may use a path an
/// earlier one made. Refuses a folder that holds a hidden folder.
pub fn plan_link_updates(snapshot: &Snapshot, plan: &WriteSet) -> Result<Vec<Change>, String> {
    let renames = plan_renames(snapshot, plan)?;
    let (files, moves) = file_moves(snapshot, &renames);
    if moves.is_empty() {
        return Ok(Vec::new());
    }
    Ok(rename_updates(&files, &snapshot.notes, &moves))
}

/// Files besides the snapshot's notes whose links a move may update. The
/// caller reads them; `.obsidian` and other hidden folders never belong here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkScope {
    /// `.base` and `.canvas` files outside ignored folders, by path.
    pub others: BTreeMap<String, String>,
    /// Notes, `.base` and `.canvas` files inside ignored folders, by path.
    pub ignored: BTreeMap<String, String>,
    /// Update the links in `ignored` too; else they are only reported.
    pub include_ignored: bool,
}

/// The extra link updates of [`plan_scope_updates`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScopeUpdates {
    pub changes: Vec<Change>,
    /// Files in ignored folders with links to a moved file that were left
    /// as they are (without `include_ignored`).
    pub skipped: Vec<String>,
}

/// The link updates the renames in `plan` need in the files of `scope`, as
/// `Replace` changes to add after the plan (the snapshot's notes are
/// [`plan_link_updates`]'s job).
///
/// - Notes: wikilinks and Markdown links, as in [`rename_updates`].
/// - `.base`: wikilinks, and quoted strings that name a moved file or
///   folder, such as `file.inFolder("a/b")`, `file.path == "a/b/c.md"` or
///   `"a/b/" + file.name`.
/// - `.canvas`: wikilinks, and JSON strings that name a moved file or
///   folder (the `file` fields of file nodes).
pub fn plan_scope_updates(
    snapshot: &Snapshot,
    plan: &WriteSet,
    scope: &LinkScope,
) -> Result<ScopeUpdates, String> {
    let renames = plan_renames(snapshot, plan)?;
    let (files, moves) = file_moves(snapshot, &renames);
    let mut out = ScopeUpdates::default();
    if moves.is_empty() {
        return Ok(out);
    }
    let moved = |p: &str| -> String { moves.get(p).cloned().unwrap_or_else(|| p.to_string()) };
    let after_moves: Vec<String> = files.iter().map(|f| moved(f)).collect();
    let old = LinkIndex::new(files.iter().copied());
    let new = LinkIndex::new(after_moves.iter().map(String::as_str));
    let paths = PathIndex::new(files.iter().copied());
    let known: BTreeMap<&str, EntryKind> = snapshot
        .entries
        .iter()
        .map(|e| (e.path.as_str(), e.kind))
        .collect();
    // A quoted vault path, `.md` optional and a trailing `/` kept, where
    // the renames take it; `None` when it does not move. A name without a
    // `/` (a root file or folder) could be any value, such as a status, so
    // it counts only right after `inFolder(` or as a canvas `"file":`.
    let path_string = |before: &str, inner: &str, quote: char| -> Option<String> {
        if inner.contains(['\\', '\n']) {
            return None;
        }
        let (core, slash) = match inner.strip_suffix('/') {
            Some(core) => (core, "/"),
            None => (inner, ""),
        };
        if core.is_empty() {
            return None;
        }
        let before = before.trim_end();
        if !inner.contains('/')
            && !before.ends_with("inFolder(")
            && !before
                .strip_suffix(':')
                .is_some_and(|b| b.trim_end().ends_with("\"file\""))
        {
            return None;
        }
        let as_note = format!("{core}.md");
        let (path, bare) = if known.contains_key(core) {
            (core, false)
        } else if known.get(as_note.as_str()) == Some(&EntryKind::File) {
            (as_note.as_str(), true)
        } else {
            return None;
        };
        let dest = relocate(&renames, path);
        if dest == path || dest.contains(['\\', quote]) {
            return None;
        }
        let dest = if bare { without_md(&dest) } else { &dest };
        Some(format!("{dest}{slash}"))
    };
    let mut texts: Vec<(&String, &String, bool)> =
        scope.others.iter().map(|(p, t)| (p, t, false)).collect();
    texts.extend(scope.ignored.iter().map(|(p, t)| (p, t, true)));
    for (path, text, ignored) in texts {
        let links = rewrite_moved_links(text, path, &old, &new, &paths, &moved);
        let after = if path.ends_with(".base") {
            rewrite_quoted(&links, &['"', '\''], &path_string)
        } else if path.ends_with(".canvas") {
            rewrite_quoted(&links, &['"'], &path_string)
        } else {
            links
        };
        if &after == text {
            continue;
        }
        if ignored && !scope.include_ignored {
            out.skipped.push(path.clone());
            continue;
        }
        out.changes.push(Change::Replace {
            path: moved(path),
            before: text.clone(),
            after,
        });
    }
    Ok(out)
}

/// `text` with every string between two `quotes` that `rewrite` (given the
/// text before the opening quote) gives a new value for replaced. A quote that opens no such string is passed over one
/// character at a time, so a string inside a string of the other quote
/// (`'file.inFolder("a")'`) is found too.
fn rewrite_quoted(
    text: &str,
    quotes: &[char],
    rewrite: &dyn Fn(&str, &str, char) -> Option<String>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut i = 0;
    while let Some((at, quote)) = text[i..]
        .char_indices()
        .find(|(_, c)| quotes.contains(c))
        .map(|(at, c)| (i + at, c))
    {
        let open = at + 1;
        let found = text[open..]
            .find(quote)
            .and_then(|len| Some((len, rewrite(&text[..at], &text[open..open + len], quote)?)));
        match found {
            Some((len, new)) => {
                out.push_str(&text[last..open]);
                out.push_str(&new);
                last = open + len;
                i = open + len + 1;
            }
            None => i = open,
        }
    }
    out.push_str(&text[last..]);
    out
}

/// The shortest form of `dest` that keeps the shape of `old_target`.
pub(crate) fn new_target(index: &LinkIndex<'_>, old_target: &str, dest: &str) -> String {
    let base = if old_target.to_lowercase().ends_with(".md") {
        dest
    } else {
        without_md(dest)
    };
    if old_target.starts_with('/') {
        return format!("/{base}");
    }
    let depth = old_target.split('/').count();
    let parts: Vec<&str> = base.split('/').collect();
    let short = parts[parts.len().saturating_sub(depth)..].join("/");
    if index.resolve(&short) == Some(dest) {
        short
    } else {
        base.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_link_to_treats_dest_as_indexed() {
        let files = ["a/note.md", "b/other.md", "c/twin.md", "d/twin.md"];
        let index = LinkIndex::new(files);
        // In the index and unique by name.
        assert_eq!(index.link_to("a/note.md"), "note");
        // In the index but ambiguous.
        assert_eq!(index.link_to("c/twin.md"), "c/twin");
        // Not in the index, name free: unique once added.
        assert_eq!(index.link_to("e/new.md"), "new");
        // Not in the index, name taken: ambiguous once added.
        assert_eq!(index.link_to("e/other.md"), "e/other");
        for dest in [
            "a/note.md",
            "c/twin.md",
            "e/new.md",
            "e/other.md",
            "B/OTHER.md",
        ] {
            let extra: Vec<&str> = files
                .iter()
                .copied()
                .chain((!files.contains(&dest)).then_some(dest))
                .collect();
            let rebuilt = LinkIndex::new(extra.iter().copied());
            let old = if rebuilt.resolve(stem(dest)) == Some(dest) {
                stem(dest).to_string()
            } else {
                without_md(dest).to_string()
            };
            assert_eq!(index.link_to(dest), old, "{dest}");
        }
    }

    #[test]
    fn finds_links_outside_code() {
        let text = "See [[a]] and ![[img.png|300]].\n`[[not]]` [[b#Head|B]]\n```\n[[code]]\n```\n| [[c\\|C]] |\n";
        let links = wikilinks(text);
        let targets: Vec<_> = links.iter().map(|l| l.target).collect();
        assert_eq!(targets, ["a", "img.png", "b", "c"]);
        assert!(links[1].embed);
        assert_eq!(links[2].fragment, "#Head");
        assert_eq!(links[2].alias, Some("B"));
        assert!(links[3].escaped_pipe);
        assert_eq!(&text[links[2].start..links[2].end], "[[b#Head|B]]");
        assert_eq!(links[2].line, 2);
    }

    #[test]
    fn fences_inside_quotes_hide_links() {
        let text = "> ```\n> [[code]]\n> ```\n> [[real]]\n";
        let targets: Vec<_> = wikilinks(text).iter().map(|l| l.target).collect();
        assert_eq!(targets, ["real"]);
    }

    #[test]
    fn backticks_in_the_info_string_make_no_fence() {
        let text = "> ```` > <!-- x --> ````\n> [[real]]\n> ```js\n> [[code]]\n> ```\n";
        let targets: Vec<_> = wikilinks(text).iter().map(|l| l.target).collect();
        assert_eq!(targets, ["real"]);
    }

    fn notes(list: &[(&str, &str)]) -> BTreeMap<String, String> {
        list.iter()
            .map(|(p, t)| (p.to_string(), t.to_string()))
            .collect()
    }

    fn moves(list: &[(&str, &str)]) -> BTreeMap<String, String> {
        notes(list)
    }

    fn afters(changes: &[Change]) -> Vec<(String, String)> {
        changes
            .iter()
            .map(|c| match c {
                Change::Replace { path, after, .. } => (path.clone(), after.clone()),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn resolves_case_partial_paths_and_ambiguity() {
        let index = LinkIndex::new(["a/b/Note.md", "x/dup.md", "y/dup.md", "img/p.png"]);
        assert_eq!(index.resolve("note"), Some("a/b/Note.md"));
        assert_eq!(index.resolve("B/NOTE"), Some("a/b/Note.md"));
        assert_eq!(index.resolve("/a/b/note.md"), Some("a/b/Note.md"));
        assert_eq!(index.resolve("dup"), None);
        assert_eq!(index.resolve("x/dup"), Some("x/dup.md"));
        assert_eq!(index.resolve("p.png"), Some("img/p.png"));
        assert_eq!(index.resolve("c/note"), None);
    }

    #[test]
    fn rename_updates_bare_partial_and_path_links() {
        let n = notes(&[
            ("x/old.md", "self [[old]]\n"),
            (
                "y.md",
                "[[Old]] [[x/old#H|label]] [[X/OLD.md]] [[other]] [[gone]]\n",
            ),
        ]);
        let changes = rename_updates(
            &["x/old.md", "y.md"],
            &n,
            &moves(&[("x/old.md", "x/new.md")]),
        );
        assert_eq!(
            afters(&changes),
            [
                ("x/new.md".into(), "self [[new]]\n".into()),
                (
                    "y.md".into(),
                    "[[new]] [[x/new#H|label]] [[x/new.md]] [[other]] [[gone]]\n".into()
                ),
            ]
        );
    }

    #[test]
    fn ambiguous_bare_links_stay() {
        let n = notes(&[("c.md", "[[old]] [[a/old]]")]);
        let files = ["a/old.md", "b/old.md", "c.md"];
        let changes = rename_updates(&files, &n, &moves(&[("a/old.md", "a/new.md")]));
        assert_eq!(
            afters(&changes),
            [("c.md".into(), "[[old]] [[a/new]]".into())]
        );
    }

    #[test]
    fn rename_into_a_taken_name_writes_full_paths() {
        // Renaming a/old to a/dup makes [[dup]] ambiguous: both the moved
        // note and the existing b/dup get their full path.
        let n = notes(&[("c.md", "[[old]] [[dup]]")]);
        let files = ["a/old.md", "b/dup.md", "c.md"];
        let changes = rename_updates(&files, &n, &moves(&[("a/old.md", "a/dup.md")]));
        assert_eq!(
            afters(&changes),
            [("c.md".into(), "[[a/dup]] [[b/dup]]".into())]
        );
    }

    #[test]
    fn case_only_rename_updates_links() {
        let n = notes(&[("c.md", "[[Plan-B]] [[d/Plan-B|p]]")]);
        let changes = rename_updates(
            &["d/Plan-B.md", "c.md"],
            &n,
            &moves(&[("d/Plan-B.md", "d/plan-b.md")]),
        );
        assert_eq!(
            afters(&changes),
            [("c.md".into(), "[[plan-b]] [[d/plan-b|p]]".into())]
        );
    }

    #[test]
    fn folder_moves_update_attachments_and_embeds() {
        let n = notes(&[("n.md", "![[f/img.png]] [[f/sub/a]] [[a]] ![[img.png]]")]);
        let files = ["f/img.png", "f/sub/a.md", "n.md"];
        let changes = rename_updates(
            &files,
            &n,
            &moves(&[("f/img.png", "g/img.png"), ("f/sub/a.md", "g/sub/a.md")]),
        );
        assert_eq!(
            afters(&changes),
            [(
                "n.md".into(),
                "![[g/img.png]] [[g/sub/a]] [[a]] ![[img.png]]".into()
            )]
        );
    }

    #[test]
    fn markdown_links_follow_moves_in_their_form() {
        let n = notes(&[
            (
                "d/plan.md",
                "[img](map.png) ![s](<sub/a b.png>) [web](https://e.org/x.md) [top](/top.md) [h](#H)\n",
            ),
            (
                "other.md",
                "[p](d/plan.md#Goal) [p2](<d/plan.md>) [p3](plan.md) [s](d/sub/a%20b.png) `[c](d/plan.md)`\n",
            ),
        ]);
        let files = [
            "d/plan.md",
            "d/map.png",
            "d/sub/a b.png",
            "top.md",
            "other.md",
        ];
        // Package the note: it moves into its own folder, the files stay.
        let changes = rename_updates(&files, &n, &moves(&[("d/plan.md", "d/plan/plan.md")]));
        assert_eq!(
            afters(&changes),
            [
                (
                    "d/plan/plan.md".into(),
                    "[img](../map.png) ![s](<../sub/a b.png>) [web](https://e.org/x.md) [top](/top.md) [h](#H)\n".into()
                ),
                (
                    "other.md".into(),
                    "[p](d/plan/plan.md#Goal) [p2](<d/plan/plan.md>) [p3](plan.md) [s](d/sub/a%20b.png) `[c](d/plan.md)`\n".into()
                ),
            ]
        );
    }

    #[test]
    fn markdown_links_get_encoded_when_a_space_appears() {
        let n = notes(&[("n.md", "[a](x/a.md) [b](<x/a.md>)\n")]);
        let changes = rename_updates(
            &["x/a.md", "n.md"],
            &n,
            &moves(&[("x/a.md", "new place/a.md")]),
        );
        assert_eq!(
            afters(&changes),
            [(
                "n.md".into(),
                "[a](new%20place/a.md) [b](<new place/a.md>)\n".into()
            )]
        );
    }

    #[test]
    fn markdown_links_in_a_folder_that_moves_whole_stay() {
        let n = notes(&[("f/n.md", "[a](sub/a.md) [b](../b.md)\n")]);
        let files = ["f/n.md", "f/sub/a.md", "b.md"];
        let changes = rename_updates(
            &files,
            &n,
            &moves(&[("f/n.md", "g/n.md"), ("f/sub/a.md", "g/sub/a.md")]),
        );
        assert!(changes.is_empty(), "{changes:?}");
    }

    fn scope_snapshot(paths: &[&str]) -> Snapshot {
        use crate::rules::Entry;
        Snapshot {
            entries: paths
                .iter()
                .map(|p| Entry {
                    path: p.trim_end_matches('/').to_string(),
                    kind: if p.ends_with('/') {
                        EntryKind::Folder
                    } else {
                        EntryKind::File
                    },
                })
                .collect(),
            notes: BTreeMap::new(),
            today: crate::date::Date::parse("2026-12-02").unwrap(),
            time: None,
            base: None,
            snippets: BTreeMap::new(),
            bases: Default::default(),
            peers: Default::default(),
        }
    }

    fn house_scope() -> (Snapshot, WriteSet) {
        let snap = scope_snapshot(&[
            "dossiers/",
            "dossiers/house/",
            "dossiers/house/house.md",
            "dossiers/house/tasks.base",
            "dossiers/house/sub/",
            "dossiers/house/sub/plan.md",
            "boards/",
            "boards/house.canvas",
            "boards/all.base",
            "archive/",
            "archive/old.md",
            "archive/old.base",
        ]);
        let plan = WriteSet {
            changes: vec![Change::Rename {
                from: "dossiers/house".into(),
                to: "dossiers/home".into(),
            }],
        };
        (snap, plan)
    }

    #[test]
    fn base_files_get_paths_filters_and_links_updated() {
        let (snap, plan) = house_scope();
        let base = "filters:\n  and:\n    - file.inFolder(\"dossiers/house\")\n    - 'file.path == \"dossiers/house/sub/plan.md\"'\n    - file.folder == \"dossiers/house/\" + file.name\n    - file.inFolder(\"dossiers\")\n    - note.wiki == \"[[dossiers/house/house]]\"\n    - file.name == \"house\"\n";
        let scope = LinkScope {
            others: notes(&[
                ("boards/all.base", base),
                (
                    "dossiers/house/tasks.base",
                    "filters: file.inFolder('dossiers/house/sub')\n",
                ),
            ]),
            ..LinkScope::default()
        };
        let out = plan_scope_updates(&snap, &plan, &scope).unwrap();
        assert!(out.skipped.is_empty());
        assert_eq!(
            afters(&out.changes),
            [
                (
                    "boards/all.base".into(),
                    "filters:\n  and:\n    - file.inFolder(\"dossiers/home\")\n    - 'file.path == \"dossiers/home/sub/plan.md\"'\n    - file.folder == \"dossiers/home/\" + file.name\n    - file.inFolder(\"dossiers\")\n    - note.wiki == \"[[dossiers/home/house]]\"\n    - file.name == \"house\"\n".into()
                ),
                (
                    "dossiers/home/tasks.base".into(),
                    "filters: file.inFolder('dossiers/home/sub')\n".into()
                ),
            ]
        );
    }

    #[test]
    fn canvas_files_get_file_fields_and_links_updated() {
        let (snap, plan) = house_scope();
        let canvas = r#"{"nodes":[{"id":"1","type":"file","file":"dossiers/house/sub/plan.md"},{"id":"2","type":"text","text":"See [[sub/plan]] and \"dossiers/house\""},{"id":"3","type":"file","file":"boards/all.base"}],"edges":[]}"#;
        let scope = LinkScope {
            others: notes(&[("boards/house.canvas", canvas)]),
            ..LinkScope::default()
        };
        let out = plan_scope_updates(&snap, &plan, &scope).unwrap();
        assert_eq!(
            afters(&out.changes),
            [(
                "boards/house.canvas".into(),
                r#"{"nodes":[{"id":"1","type":"file","file":"dossiers/home/sub/plan.md"},{"id":"2","type":"text","text":"See [[sub/plan]] and \"dossiers/house\""},{"id":"3","type":"file","file":"boards/all.base"}],"edges":[]}"#.into()
            )]
        );
    }

    #[test]
    fn root_names_change_only_where_they_are_paths() {
        let snap = scope_snapshot(&["todo.md", "inbox/", "board.canvas", "all.base"]);
        let plan = WriteSet {
            changes: vec![
                Change::Rename {
                    from: "todo.md".into(),
                    to: "todo/todo.md".into(),
                },
                Change::Rename {
                    from: "inbox".into(),
                    to: "in".into(),
                },
            ],
        };
        let base =
            "filters: status == \"todo\" && file.inFolder( \"inbox\")\nviews:\n  - name: 'inbox'\n";
        let canvas = r#"{"nodes":[{"id":"todo","file": "todo.md","color":"inbox"}]}"#;
        let scope = LinkScope {
            others: notes(&[("all.base", base), ("board.canvas", canvas)]),
            ..LinkScope::default()
        };
        let out = plan_scope_updates(&snap, &plan, &scope).unwrap();
        assert_eq!(
            afters(&out.changes),
            [
                (
                    "all.base".into(),
                    "filters: status == \"todo\" && file.inFolder( \"in\")\nviews:\n  - name: 'inbox'\n".into()
                ),
                (
                    "board.canvas".into(),
                    r#"{"nodes":[{"id":"todo","file": "todo/todo.md","color":"inbox"}]}"#.into()
                ),
            ]
        );
    }

    #[test]
    fn ignored_files_are_reported_unless_included() {
        let (snap, plan) = house_scope();
        let mut scope = LinkScope {
            ignored: notes(&[
                ("archive/old.md", "[[dossiers/house/house]] [[elsewhere]]\n"),
                (
                    "archive/old.base",
                    "filters: file.inFolder(\"dossiers/house\")\n",
                ),
            ]),
            ..LinkScope::default()
        };
        let out = plan_scope_updates(&snap, &plan, &scope).unwrap();
        assert!(out.changes.is_empty());
        assert_eq!(out.skipped, ["archive/old.base", "archive/old.md"]);
        scope.include_ignored = true;
        let out = plan_scope_updates(&snap, &plan, &scope).unwrap();
        assert!(out.skipped.is_empty());
        assert_eq!(
            afters(&out.changes),
            [
                (
                    "archive/old.base".into(),
                    "filters: file.inFolder(\"dossiers/home\")\n".into()
                ),
                (
                    "archive/old.md".into(),
                    "[[dossiers/home/house]] [[elsewhere]]\n".into()
                ),
            ]
        );
    }

    #[test]
    fn scope_files_without_moved_paths_stay() {
        let (snap, _) = house_scope();
        let plan = WriteSet {
            changes: vec![Change::Rename {
                from: "boards".into(),
                to: "maps".into(),
            }],
        };
        let scope = LinkScope {
            others: notes(&[(
                "dossiers/house/tasks.base",
                "filters: file.inFolder(\"dossiers/house\")\n",
            )]),
            ..LinkScope::default()
        };
        let out = plan_scope_updates(&snap, &plan, &scope).unwrap();
        assert_eq!(out, ScopeUpdates::default());
    }
}
