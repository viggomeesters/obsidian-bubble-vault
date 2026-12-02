//! Wikilinks: finding them outside code, and planning the link updates a
//! rename needs.

use std::collections::BTreeMap;

use crate::writeset::Change;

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
    let mut fence: Option<(u8, usize)> = None;
    let mut offset = 0;
    for (index, line) in text.split('\n').enumerate() {
        let start_of_line = offset;
        offset += line.len() + 1;
        let trimmed = line.trim_start();
        if let Some((ch, len)) = fence_marker(trimmed) {
            match fence {
                None => fence = Some((ch, len)),
                Some((open, open_len))
                    if open == ch
                        && len >= open_len
                        && trimmed.trim_end().bytes().all(|b| b == ch) =>
                {
                    fence = None
                }
                Some(_) => {}
            }
            continue;
        }
        if fence.is_some() {
            continue;
        }
        scan_line(line, start_of_line, index + 1, &mut out);
    }
    out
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

pub(crate) fn fence_marker(line: &str) -> Option<(u8, usize)> {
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

/// The link updates a note rename needs, as `Replace` changes on the notes
/// after the rename (a note that links to itself is planned at its new path).
///
/// A bare `[[stem]]` is only updated when no other note has that stem, so a
/// link that pointed elsewhere is never redirected. `notes` maps vault paths
/// to note text.
pub fn rename_updates(notes: &BTreeMap<String, String>, from: &str, to: &str) -> Vec<Change> {
    let old_stem = stem(from);
    let old_path = without_md(from);
    let new_stem = stem(to);
    let new_path = without_md(to);
    if old_path == new_path {
        return Vec::new();
    }
    let unique = notes.keys().filter(|p| stem(p) == old_stem).count() <= 1;
    let mut out = Vec::new();
    for (path, text) in notes {
        let after = rewrite_links(text, |link| {
            let target = without_md(link.target);
            let new_target = if target.contains('/') {
                (target.trim_start_matches('/') == old_path).then_some(new_path)
            } else {
                (unique && target == old_stem).then_some(new_stem)
            }?;
            Some(link.render(new_target, link.alias))
        });
        if &after != text {
            out.push(Change::Replace {
                path: if path == from {
                    to.to_string()
                } else {
                    path.clone()
                },
                before: text.clone(),
                after,
            });
        }
    }
    out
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
    fn rename_updates_bare_and_path_links() {
        let mut notes = BTreeMap::new();
        notes.insert("x/old.md".to_string(), "self [[old]]\n".to_string());
        notes.insert(
            "y.md".to_string(),
            "[[old]] [[x/old#H|label]] [[other]]\n".to_string(),
        );
        let changes = rename_updates(&notes, "x/old.md", "x/new.md");
        assert_eq!(
            changes,
            vec![
                Change::Replace {
                    path: "x/new.md".into(),
                    before: "self [[old]]\n".into(),
                    after: "self [[new]]\n".into(),
                },
                Change::Replace {
                    path: "y.md".into(),
                    before: "[[old]] [[x/old#H|label]] [[other]]\n".into(),
                    after: "[[new]] [[x/new#H|label]] [[other]]\n".into(),
                },
            ]
        );
    }

    #[test]
    fn ambiguous_bare_links_stay() {
        let mut notes = BTreeMap::new();
        notes.insert("a/old.md".to_string(), String::new());
        notes.insert("b/old.md".to_string(), String::new());
        notes.insert("c.md".to_string(), "[[old]] [[a/old]]".to_string());
        let changes = rename_updates(&notes, "a/old.md", "a/new.md");
        assert_eq!(changes.len(), 1);
        assert!(
            matches!(&changes[0], Change::Replace { after, .. } if after == "[[old]] [[a/new]]")
        );
    }
}
