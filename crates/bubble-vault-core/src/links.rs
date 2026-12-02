//! Wikilinks: finding them outside code, and planning the link updates a
//! rename needs.

use std::collections::BTreeMap;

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
            // Skip an inline code span: a run of n backticks up to the next
            // run of exactly n.
            let run = bytes[i..].iter().take_while(|b| **b == b'`').count();
            let mut j = i + run;
            let mut closed = None;
            while j < bytes.len() {
                if bytes[j] == b'`' {
                    let r = bytes[j..].iter().take_while(|b| **b == b'`').count();
                    if r == run {
                        closed = Some(j + r);
                        break;
                    }
                    j += r;
                } else {
                    j += 1;
                }
            }
            i = closed.unwrap_or(i + run);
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

fn fence_marker(line: &str) -> Option<(u8, usize)> {
    let ch = *line.as_bytes().first()?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let len = line.bytes().take_while(|b| *b == ch).count();
    (len >= 3).then_some((ch, len))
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
}

/// The shortest link target for `dest` among `files`: the bare name when
/// that resolves to `dest`, else the full path. `.md` is left off.
pub fn link_to(files: &[&str], dest: &str) -> String {
    let extra = (!files.contains(&dest)).then_some(dest);
    let index = LinkIndex::new(files.iter().copied().chain(extra));
    let short = stem(dest);
    if index.resolve(short) == Some(dest) {
        short.to_string()
    } else {
        without_md(dest).to_string()
    }
}

/// The link updates a set of moves needs (`moves` maps old file paths to new
/// ones; a folder rename moves every file below it). Returns `Replace`
/// changes at each note's path after the moves.
///
/// A link is updated when it resolved to a file that moved, or to a file
/// that stays but is now ambiguous. The new link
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
    let mut out = Vec::new();
    for (path, text) in notes {
        let after = rewrite_links(text, |link| {
            let source = old.resolve(link.target)?;
            let dest = moved(source);
            // A link to a file that stays put only changes when it no
            // longer resolves; a link to a moved file is written anew, so a
            // case-only rename shows in the link too.
            if dest == source && new.resolve(link.target) == Some(source) {
                return None;
            }
            Some(link.render(&new_target(&new, link.target, &dest), link.alias))
        });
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

/// The link updates the renames in `plan` need, as `Replace` changes to add
/// after them. The renames run in order, so a later rename may use a path an
/// earlier one made. Refuses a folder that holds a hidden folder.
pub fn plan_link_updates(snapshot: &Snapshot, plan: &WriteSet) -> Result<Vec<Change>, String> {
    let files: Vec<&str> = snapshot
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .map(|e| e.path.as_str())
        .collect();
    // Every file's path before the plan → its path after the plan's renames.
    let mut current: Vec<(&str, String)> = files.iter().map(|f| (*f, f.to_string())).collect();
    for change in &plan.changes {
        let Change::Rename { from, to } = change else {
            continue;
        };
        if let Some(hidden) = hidden_folder_inside(snapshot, from) {
            return Err(format!(
                "{from} holds the hidden folder {hidden}; move it by hand"
            ));
        }
        let prefix = format!("{from}/");
        for (_, path) in &mut current {
            if path == from {
                *path = to.clone();
            } else if let Some(rest) = path.strip_prefix(&prefix) {
                *path = format!("{to}/{rest}");
            }
        }
    }
    let moves: BTreeMap<String, String> = current
        .into_iter()
        .filter(|(old, new)| old != new)
        .map(|(old, new)| (old.to_string(), new))
        .collect();
    if moves.is_empty() {
        return Ok(Vec::new());
    }
    Ok(rename_updates(&files, &snapshot.notes, &moves))
}

/// The shortest form of `dest` that keeps the shape of `old_target`.
fn new_target(index: &LinkIndex<'_>, old_target: &str, dest: &str) -> String {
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
}
