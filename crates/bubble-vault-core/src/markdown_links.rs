//! Markdown links: `[text](path)` and `![alt](path)` to notes and
//! attachments, with or without angle brackets (`[x](<a b.png>)`).
//!
//! Wikilinks are [`crate::links`]'s job. This module finds Markdown links
//! outside code, resolves their destination like Obsidian does and writes a
//! destination anew after a move, in the form it had.

use std::collections::BTreeMap;

use crate::links::{Fences, LinkIndex, code_span_end, new_target, without_md};

/// One Markdown link in a note. Offsets are byte offsets into the note text
/// and cover the destination only, angle brackets included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdLink<'a> {
    /// One-based line number.
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub embed: bool,
    /// The destination was written between `<` and `>`.
    pub angle: bool,
    /// The destination as written, without angle brackets.
    pub dest: &'a str,
}

impl MdLink<'_> {
    /// The destination's path, percent-decoded, and its `#fragment` as
    /// written (with the `#`). `None` for an external URL (`https:`,
    /// `mailto:`, `obsidian:` …) or a link to a heading in the same note.
    pub fn target(&self) -> Option<(String, &str)> {
        let (path, fragment) = match self.dest.find('#') {
            Some(at) => self.dest.split_at(at),
            None => (self.dest, ""),
        };
        if path.is_empty() || path.contains(':') || path.starts_with("//") {
            return None;
        }
        Some((decode(path), fragment))
    }
}

/// Every Markdown link outside fenced code and inline code.
pub fn markdown_links(text: &str) -> Vec<MdLink<'_>> {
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

fn scan_line<'a>(line: &'a str, base: usize, number: usize, out: &mut Vec<MdLink<'a>>) {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'`' => {
                i = code_span_end(bytes, i);
                continue;
            }
            b'\\' => {
                i += 2;
                continue;
            }
            b'[' if bytes.get(i + 1) == Some(&b'[') => {
                // A wikilink: skip it whole.
                i = line[i + 2..]
                    .find("]]")
                    .map_or(i + 2, |close| i + 2 + close + 2);
                continue;
            }
            b'[' => {
                if let Some((link, next)) = parse_link(line, i, base, number) {
                    out.push(link);
                    i = next;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }
}

/// The link whose text opens at `open` (a `[`), and the offset after it.
fn parse_link<'a>(
    line: &'a str,
    open: usize,
    base: usize,
    number: usize,
) -> Option<(MdLink<'a>, usize)> {
    let bytes = line.as_bytes();
    let close = open + 1 + line[open + 1..].find([']', '['])?;
    if bytes[close] != b']' || bytes.get(close + 1) != Some(&b'(') {
        return None;
    }
    let mut start = close + 2;
    while bytes.get(start) == Some(&b' ') {
        start += 1;
    }
    let (dest, end, angle) = if bytes.get(start) == Some(&b'<') {
        let len = line[start + 1..].find(['>', '<'])?;
        let gt = start + 1 + len;
        if bytes[gt] != b'>' {
            return None;
        }
        (&line[start + 1..gt], gt + 1, true)
    } else {
        // Up to white space or the `)` that closes the link; balanced
        // parentheses belong to the path.
        let mut depth = 0usize;
        let mut j = start;
        while j < bytes.len() {
            match bytes[j] {
                b' ' | b'\t' => break,
                b'(' => depth += 1,
                b')' if depth == 0 => break,
                b')' => depth -= 1,
                _ => {}
            }
            j += 1;
        }
        (&line[start..j], j, false)
    };
    // A title may follow; the link must still close on this line.
    let rest = &line[end..];
    let trimmed = rest.trim_start();
    let close_at = if trimmed.starts_with(')') {
        end + (rest.len() - trimmed.len())
    } else if trimmed.starts_with(['"', '\'', '(']) && rest.len() != trimmed.len() {
        end + rest.find(')')?
    } else {
        return None;
    };
    if dest.is_empty() {
        return None;
    }
    let embed = open > 0 && bytes[open - 1] == b'!';
    Some((
        MdLink {
            line: number,
            start: base + start,
            end: base + end,
            embed,
            angle,
            dest,
        },
        close_at + 1,
    ))
}

/// Replace link destinations in `text`; `rewrite` returns the new
/// destination text (angle brackets included), or `None` to keep it.
pub fn rewrite_destinations(
    text: &str,
    mut rewrite: impl FnMut(&MdLink<'_>) -> Option<String>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for link in markdown_links(text) {
        if let Some(new) = rewrite(&link) {
            out.push_str(&text[last..link.start]);
            out.push_str(&new);
            last = link.end;
        }
    }
    out.push_str(&text[last..]);
    out
}

/// How a destination named its file, kept when it is written anew.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// Relative to the note's folder (`img.png`, `../x/a.md`).
    Relative,
    /// From the vault root, with or without a leading `/`.
    Root { slash: bool },
    /// By name or path tail, as a wikilink resolves.
    Short,
}

/// Exact vault paths, matched without regard to case.
pub struct PathIndex<'a> {
    by_path: BTreeMap<String, Vec<&'a str>>,
}

impl<'a> PathIndex<'a> {
    pub fn new(paths: impl IntoIterator<Item = &'a str>) -> Self {
        let mut by_path: BTreeMap<String, Vec<&'a str>> = BTreeMap::new();
        for path in paths {
            by_path.entry(path.to_lowercase()).or_default().push(path);
        }
        PathIndex { by_path }
    }

    /// The one path equal to `path`, or to `path.md`.
    fn exact(&self, path: &str) -> Option<&'a str> {
        let lower = path.to_lowercase();
        [lower.clone(), format!("{lower}.md")].iter().find_map(|p| {
            match self.by_path.get(p).map(Vec::as_slice) {
                Some([one]) => Some(*one),
                _ => None,
            }
        })
    }
}

/// The file a destination path in the note at `source` points to: relative
/// to the note's folder first, then from the vault root, then by name like
/// a wikilink.
pub fn resolve<'a>(
    paths: &PathIndex<'a>,
    names: &LinkIndex<'a>,
    source: &str,
    target: &str,
) -> Option<(&'a str, Style)> {
    if let Some(rooted) = target.strip_prefix('/') {
        let path = normalize("", rooted)?;
        return paths.exact(&path).map(|f| (f, Style::Root { slash: true }));
    }
    if let Some(path) = normalize(parent(source), target)
        && let Some(file) = paths.exact(&path)
    {
        return Some((file, Style::Relative));
    }
    if let Some(path) = normalize("", target)
        && let Some(file) = paths.exact(&path)
    {
        return Some((file, Style::Root { slash: false }));
    }
    let plain = !target.split('/').any(|p| p == "." || p == "..");
    plain
        .then(|| names.resolve(target))
        .flatten()
        .map(|f| (f, Style::Short))
}

/// The destination path for `dest` from the note at `source`, in `style`
/// and keeping `old`'s `.md` and `./`.
pub fn render_path(
    names_after: &LinkIndex<'_>,
    style: Style,
    old: &str,
    source: &str,
    dest: &str,
) -> String {
    let keep_md = old.to_lowercase().ends_with(".md");
    let dest_form = if keep_md { dest } else { without_md(dest) };
    match style {
        Style::Short => new_target(names_after, old, dest),
        Style::Root { slash } => {
            let slash = if slash { "/" } else { "" };
            format!("{slash}{dest_form}")
        }
        Style::Relative => {
            let rel = relative(parent(source), dest_form);
            if old.starts_with("./") && !rel.starts_with("../") {
                format!("./{rel}")
            } else {
                rel
            }
        }
    }
}

/// A destination written back: between angle brackets when it was, else
/// percent-encoded where Markdown needs it.
pub fn render_dest(link: &MdLink<'_>, path: &str, fragment: &str) -> String {
    if link.angle && !path.contains(['<', '>', '\n']) {
        return format!("<{path}{fragment}>");
    }
    let mut out = String::with_capacity(path.len() + fragment.len());
    let bytes = path.as_bytes();
    for (i, c) in path.char_indices() {
        match c {
            ' ' => out.push_str("%20"),
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '%' if bytes.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
                && bytes.get(i + 2).is_some_and(u8::is_ascii_hexdigit) =>
            {
                out.push_str("%25")
            }
            c => out.push(c),
        }
    }
    out.push_str(fragment);
    out
}

/// `%XX` escapes decoded; the text as it is when the result is not UTF-8.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = text.get(i + 1..i + 3)
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// The folder of a vault path; the root is `""`.
fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// `target` joined to `dir` with `.` and `..` worked out; `None` when it
/// leaves the vault or is empty.
fn normalize(dir: &str, target: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The path from folder `dir` to the vault path `to`.
fn relative(dir: &str, to: &str) -> String {
    let from: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    let to_parts: Vec<&str> = to.split('/').collect();
    let common = from
        .iter()
        .zip(&to_parts)
        .take_while(|(a, b)| a == b)
        .count()
        // Keep the file name.
        .min(to_parts.len() - 1);
    let mut out: Vec<&str> = vec![".."; from.len() - common];
    out.extend(&to_parts[common..]);
    out.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_links_outside_code_and_wikilinks() {
        let text = "[a](x/n.md) ![i](<a b.png>) [[w]](no) `[c](code)`\n```\n[f](fenced.md)\n```\n[t](p.md \"T\") [h](#Head) [u](https://e.org) [p](a(1).md)\n";
        let links = markdown_links(text);
        let dests: Vec<_> = links.iter().map(|l| l.dest).collect();
        assert_eq!(
            dests,
            [
                "x/n.md",
                "a b.png",
                "p.md",
                "#Head",
                "https://e.org",
                "a(1).md"
            ]
        );
        assert!(links[1].embed && links[1].angle);
        assert_eq!(&text[links[1].start..links[1].end], "<a b.png>");
        assert_eq!(links[2].line, 5);
        assert_eq!(links[3].target(), None);
        assert_eq!(links[4].target(), None);
    }

    #[test]
    fn unclosed_links_are_not_links() {
        assert!(markdown_links("[a](b c [d](<e) [f] (g)\n").is_empty());
    }

    #[test]
    fn decodes_and_encodes_spaces() {
        let link = &markdown_links("[a](my%20file.md#H)")[0];
        assert_eq!(link.target(), Some(("my file.md".into(), "#H")));
        assert_eq!(
            render_dest(link, "new place/my file.md", "#H"),
            "new%20place/my%20file.md#H"
        );
        let angle = &markdown_links("[a](<my file.md>)")[0];
        assert_eq!(render_dest(angle, "x/my file.md", ""), "<x/my file.md>");
    }

    #[test]
    fn resolves_relative_root_and_short() {
        let files = ["a/b/n.md", "a/img.png", "top.md", "x/uniq.md"];
        let paths = PathIndex::new(files);
        let names = LinkIndex::new(files);
        let r = |t| resolve(&paths, &names, "a/b/n.md", t);
        assert_eq!(r("../img.png"), Some(("a/img.png", Style::Relative)));
        assert_eq!(r("n.md"), Some(("a/b/n.md", Style::Relative)));
        assert_eq!(r("/top.md"), Some(("top.md", Style::Root { slash: true })));
        assert_eq!(
            r("a/img.png"),
            Some(("a/img.png", Style::Root { slash: false }))
        );
        assert_eq!(r("uniq.md"), Some(("x/uniq.md", Style::Short)));
        assert_eq!(r("../../../x.md"), None);
        assert_eq!(r("gone.md"), None);
    }

    #[test]
    fn relative_paths() {
        assert_eq!(relative("a/b", "a/c/d.md"), "../c/d.md");
        assert_eq!(relative("", "a/d.md"), "a/d.md");
        assert_eq!(relative("a", "a/d.md"), "d.md");
        assert_eq!(relative("a/b", "x.md"), "../../x.md");
        assert_eq!(relative("a/b", "a/b"), "../b");
    }
}
