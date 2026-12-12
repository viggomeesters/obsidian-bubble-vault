//! Reading and writing one frontmatter key. Every other line of the note
//! stays byte-for-byte as it was.

#[derive(Debug, PartialEq, Eq)]
pub enum FrontmatterError {
    /// The key is not a plain frontmatter key.
    BadKey(String),
    /// The note opens a frontmatter block that never closes.
    Unclosed,
}

impl std::fmt::Display for FrontmatterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadKey(key) => write!(
                f,
                "'{key}' is not a plain frontmatter key (letters, digits, - and _)"
            ),
            Self::Unclosed => write!(f, "the frontmatter block is not closed with ---"),
        }
    }
}

impl std::error::Error for FrontmatterError {}

/// True for a key made of ASCII letters, digits, `-` and `_`.
pub fn is_plain_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Lines of the note with their byte ranges, line ending included.
fn lines(note: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start = 0;
    for line in note.split_inclusive('\n') {
        out.push((start, line));
        start += line.len();
    }
    out
}

fn bare(line: &str) -> &str {
    line.trim_end_matches(['\n', '\r'])
}

/// The index of the closing `---` line, when the note has frontmatter.
fn closing(lines: &[(usize, &str)]) -> Result<Option<usize>, FrontmatterError> {
    match lines.first() {
        Some((_, first)) if bare(first.trim_start_matches('\u{feff}')).trim_end() == "---" => {}
        _ => return Ok(None),
    }
    lines
        .iter()
        .skip(1)
        .position(|(_, l)| matches!(bare(l).trim_end(), "---" | "..."))
        .map(|i| Some(i + 1))
        .ok_or(FrontmatterError::Unclosed)
}

/// Where the value starts when `line` holds `key`, written plain (`key:`) or
/// quoted (`"key":`, `'key':`); `None` for any other line.
pub fn value_start(line: &str, key: &str) -> Option<usize> {
    let line = bare(line);
    let name = [("", ""), ("\"", "\""), ("'", "'")]
        .iter()
        .find_map(|(open, shut)| {
            line.strip_prefix(open)?
                .strip_prefix(key)?
                .strip_prefix(shut)
                .map(|rest| line.len() - rest.len())
        })?;
    let rest = line[name..].strip_prefix(':')?;
    (rest.is_empty() || rest.starts_with([' ', '\t'])).then_some(name + 1)
}

/// The key's own line, where its value starts, and how many continuation
/// lines follow it (indented lines and `- ` list items of a block value).
fn find(lines: &[(usize, &str)], close: usize, key: &str) -> Option<(usize, usize, usize)> {
    let (index, start) =
        (1..close).find_map(|i| value_start(lines[i].1, key).map(|start| (i, start)))?;
    // Blank lines belong to the value only when more of it follows (a
    // block scalar with an empty line).
    let rest = &lines[index + 1..close];
    let part = |l: &str| l.starts_with([' ', '\t']) || l == "-" || l.starts_with("- ");
    let mut more = 0;
    for (n, (_, l)) in rest.iter().enumerate() {
        let l = bare(l);
        if part(l) && !l.trim().is_empty() {
            more = n + 1;
        } else if !l.trim().is_empty() {
            break;
        }
    }
    Some((index, start, more))
}

/// The note after its frontmatter (the whole note without one); `None`
/// when the block is not closed.
pub fn body(note: &str) -> Option<&str> {
    let lines = lines(note);
    match closing(&lines).ok()? {
        Some(close) => Some(
            lines
                .get(close + 1)
                .map_or("", |(start, _)| &note[*start..]),
        ),
        None => Some(note),
    }
}

/// True when the key is in the frontmatter, whatever its value.
pub fn has(note: &str, key: &str) -> bool {
    let lines = lines(note);
    matches!(closing(&lines), Ok(Some(close)) if find(&lines, close, key).is_some())
}

/// The value of a key as a plain string: quotes removed, a trailing
/// comment dropped. `None` when the key is missing or its value is empty or
/// spans several lines.
pub fn get(note: &str, key: &str) -> Option<String> {
    let lines = lines(note);
    let close = closing(&lines).ok()??;
    let (index, start, _) = find(&lines, close, key)?;
    let raw = bare(lines[index].1)[start..].trim();
    let value = unquote(raw);
    (!value.is_empty()).then_some(value)
}

fn unquote(raw: &str) -> String {
    if let Some(inner) = raw.strip_prefix('\'') {
        let end = inner.rfind('\'').unwrap_or(inner.len());
        return inner[..end].replace("''", "'");
    }
    if let Some(inner) = raw.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r') => out.push('\r'),
                    Some('u') => {
                        let hex: String = chars.by_ref().take(4).collect();
                        if let Some(ch) =
                            u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
                        {
                            out.push(ch);
                        }
                    }
                    Some(other) => out.push(other),
                    None => {}
                },
                c => out.push(c),
            }
        }
        return out;
    }
    // A plain scalar ends at ` #`, where a comment starts.
    match raw.find(" #") {
        Some(i) => raw[..i].trim_end().to_string(),
        None => raw.to_string(),
    }
}

/// Set `key` to an already rendered YAML scalar, or remove it with `None`.
/// A missing key is added at the end of the block; a note without
/// frontmatter gets a block. The note's line ending is kept.
pub fn set(note: &str, key: &str, value: Option<&str>) -> Result<String, FrontmatterError> {
    if !is_plain_key(key) {
        return Err(FrontmatterError::BadKey(key.to_string()));
    }
    let eol = if note.contains("\r\n") { "\r\n" } else { "\n" };
    let lines = lines(note);
    let new_line = value.map(|v| format!("{key}: {v}{eol}"));
    let Some(close) = closing(&lines)? else {
        return Ok(match new_line {
            // A byte-order mark stays the first character of the file.
            Some(line) => match note.strip_prefix('\u{feff}') {
                Some(rest) => format!("\u{feff}---{eol}{line}---{eol}{rest}"),
                None => format!("---{eol}{line}---{eol}{note}"),
            },
            None => note.to_string(),
        });
    };
    let (start, end) = match find(&lines, close, key) {
        Some((index, _, more)) => {
            let last = index + more;
            (lines[index].0, lines[last].0 + lines[last].1.len())
        }
        None if new_line.is_none() => return Ok(note.to_string()),
        None => (lines[close].0, lines[close].0),
    };
    let mut out = String::with_capacity(note.len() + 32);
    out.push_str(&note[..start]);
    if let Some(line) = new_line {
        out.push_str(&line);
    }
    out.push_str(&note[end..]);
    Ok(out)
}

/// The items of a list key: a flow list `[a, b]`, a block list of `- a`
/// lines, or one plain value. `None` when the key is missing. Quotes are
/// removed; empty items are dropped.
pub fn list(note: &str, key: &str) -> Option<Vec<String>> {
    let lines = lines(note);
    let close = closing(&lines).ok()??;
    let (index, start, more) = find(&lines, close, key)?;
    let raw = bare(lines[index].1)[start..].trim();
    let mut items: Vec<String> = Vec::new();
    if let Some(inner) = raw.strip_prefix('[') {
        let inner = inner.rsplit_once(']').map_or(inner, |(i, _)| i);
        items.extend(flow_items(inner));
    } else if !raw.is_empty() {
        items.push(unquote(raw));
    }
    for (_, line) in &lines[index + 1..index + 1 + more] {
        if let Some(item) = bare(line).trim_start().strip_prefix('-') {
            items.push(unquote(item.trim()));
        }
    }
    items.retain(|i| !i.is_empty());
    Some(items)
}

/// The items of the inside of a flow list, split at commas outside quotes
/// (`["Doe, John", b]` is two items). A malformed item (an unclosed quote,
/// or text after the closing quote) is dropped.
fn flow_items(inner: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut item = String::new();
    let mut quote: Option<char> = None;
    let mut chars = inner.chars().peekable();
    let push = |item: &mut String, out: &mut Vec<String>| {
        let raw = std::mem::take(item);
        let raw = raw.trim();
        if let Some(q) = raw.chars().next().filter(|c| *c == '"' || *c == '\'') {
            // The item must end with its closing quote.
            let closed = raw.len() >= 2 && raw.ends_with(q) && {
                let body = &raw[1..raw.len() - 1];
                if q == '"' {
                    // The last quote is not escaped.
                    body.chars().rev().take_while(|c| *c == '\\').count() % 2 == 0
                        && !unescaped_quote(body)
                } else {
                    !body.replace("''", "").contains('\'')
                }
            };
            if !closed {
                return;
            }
        }
        out.push(unquote(raw));
    };
    while let Some(c) = chars.next() {
        match quote {
            Some('"') => {
                item.push(c);
                if c == '\\' {
                    if let Some(n) = chars.next() {
                        item.push(n);
                    }
                } else if c == '"' {
                    quote = None;
                }
            }
            Some(_) => {
                item.push(c);
                if c == '\'' {
                    if chars.peek() == Some(&'\'') {
                        item.push(chars.next().unwrap_or('\''));
                    } else {
                        quote = None;
                    }
                }
            }
            None if c == ',' => push(&mut item, &mut out),
            None => {
                if (c == '"' || c == '\'') && item.trim().is_empty() {
                    quote = Some(c);
                }
                item.push(c);
            }
        }
    }
    push(&mut item, &mut out);
    out
}

/// Whether a double-quoted body holds a `"` that is not escaped.
fn unescaped_quote(body: &str) -> bool {
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '"' => return true,
            _ => {}
        }
    }
    false
}

/// A flow list `[a, b]` of plain items.
pub fn flow_list<S: AsRef<str>>(items: &[S]) -> String {
    let items: Vec<&str> = items.iter().map(AsRef::as_ref).collect();
    format!("[{}]", items.join(", "))
}

/// A double-quoted YAML scalar on one line.
pub fn yaml_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "---\ntype: task\nstatus: \"🔴 to-do\" # open\ntags:\n  - a\n- b\ndue: '2026-12-05'\n---\n\n# Title\nstatus: body\n";

    #[test]
    fn reads_values() {
        assert_eq!(get(NOTE, "status").as_deref(), Some("🔴 to-do"));
        assert_eq!(get(NOTE, "due").as_deref(), Some("2026-12-05"));
        assert_eq!(get(NOTE, "type").as_deref(), Some("task"));
        assert_eq!(get(NOTE, "tags"), None);
        assert_eq!(get(NOTE, "stat"), None);
        assert_eq!(get("# no frontmatter\nstatus: x\n", "status"), None);
        assert_eq!(
            get("---\na: it''s # x\n---\n", "a").as_deref(),
            Some("it''s")
        );
        assert_eq!(get("---\na: 'it''s'\n---\n", "a").as_deref(), Some("it's"));
        assert_eq!(
            get("---\na: \"q\\\"x\\u00e9\"\n---\n", "a").as_deref(),
            Some("q\"xé")
        );
    }

    #[test]
    fn replaces_one_key_only() {
        let out = set(NOTE, "status", Some("\"🟢 done\"")).unwrap();
        assert_eq!(out, NOTE.replace("\"🔴 to-do\" # open", "\"🟢 done\""));
        // A block value is replaced with its items.
        let out = set(NOTE, "tags", Some("x")).unwrap();
        assert!(
            out.contains("type: task\nstatus: \"🔴 to-do\" # open\ntags: x\ndue:"),
            "{out}"
        );
    }

    #[test]
    fn adds_and_removes_keys() {
        let out = set(NOTE, "work_date", Some("2026-12-04")).unwrap();
        assert!(
            out.contains("due: '2026-12-05'\nwork_date: 2026-12-04\n---\n"),
            "{out}"
        );
        let out = set(NOTE, "due", None).unwrap();
        assert!(out.contains("- b\n---\n"), "{out}");
        assert_eq!(set(NOTE, "missing", None).unwrap(), NOTE);
        assert_eq!(
            set("# T\n", "status", Some("x")).unwrap(),
            "---\nstatus: x\n---\n# T\n"
        );
        // A byte-order mark stays in front of the new block.
        assert_eq!(
            set("\u{feff}# T\n", "status", Some("x")).unwrap(),
            "\u{feff}---\nstatus: x\n---\n# T\n"
        );
        assert_eq!(set("# T\n", "status", None).unwrap(), "# T\n");
    }

    #[test]
    fn quoted_keys_are_found() {
        let note = "---\n\"type\": \"note\"\n'tags': [a, b]\n\"typed\": x\n\"bad': y\n---\n";
        assert!(has(note, "type"));
        assert_eq!(get(note, "type").as_deref(), Some("note"));
        assert_eq!(list(note, "tags").unwrap(), ["a", "b"]);
        assert!(!has(note, "bad"));
        assert_eq!(get(note, "typ"), None);
        let out = set(note, "type", Some("task")).unwrap();
        assert!(out.starts_with("---\ntype: task\n'tags'"), "{out}");
        assert_eq!(set(note, "tags", None).unwrap().matches("tags").count(), 0);
        let crlf = "---\r\n\"a\": é1\r\n'b':\r\n  - x\r\n---\r\n";
        assert_eq!(get(crlf, "a").as_deref(), Some("é1"));
        assert_eq!(list(crlf, "b").unwrap(), ["x"]);
        assert_eq!(
            set(crlf, "b", Some("y")).unwrap(),
            "---\r\n\"a\": é1\r\nb: y\r\n---\r\n"
        );
    }

    #[test]
    fn reads_flow_block_and_plain_lists() {
        let note = "---\na: [x, \"y\", ]\nb:\n  - p\n  - 'q'\nc: one\nd:\n---\n";
        assert_eq!(list(note, "a").unwrap(), ["x", "y"]);
        assert_eq!(list(note, "b").unwrap(), ["p", "q"]);
        assert_eq!(list(note, "c").unwrap(), ["one"]);
        assert_eq!(list(note, "d").unwrap(), Vec::<String>::new());
        assert_eq!(list(note, "e"), None);
        let quoted =
            "---\na: [\"Doe, John\", 'O''Brien, Pat', plain, \"bad, x\"y]\nb: [\"open, c]\n---\n";
        assert_eq!(
            list(quoted, "a").unwrap(),
            ["Doe, John", "O'Brien, Pat", "plain"],
            "commas in quotes stay, a malformed item is dropped"
        );
        assert_eq!(list(quoted, "b").unwrap(), Vec::<String>::new());
        assert_eq!(flow_list(&["x", "y"]), "[x, y]");
    }

    #[test]
    fn keeps_crlf_and_refuses_bad_input() {
        let note = "---\r\na: 1\r\n---\r\nbody\r\n";
        assert_eq!(
            set(note, "b", Some("2")).unwrap(),
            "---\r\na: 1\r\nb: 2\r\n---\r\nbody\r\n"
        );
        assert_eq!(get(note, "a").as_deref(), Some("1"));
        assert!(matches!(
            set(note, "a b", None),
            Err(FrontmatterError::BadKey(_))
        ));
        assert_eq!(
            set("---\na: 1\n", "a", None),
            Err(FrontmatterError::Unclosed)
        );
        // Whitespace after a fence still makes it a fence.
        assert_eq!(
            set("--- \na: 1\n---  \nbody\n---\n", "b", Some("2")).unwrap(),
            "--- \na: 1\nb: 2\n---  \nbody\n---\n"
        );
    }
}

#[cfg(test)]
mod block_value_tests {
    use super::*;

    #[test]
    fn removing_a_block_value_takes_its_empty_lines() {
        let note = "---\na: 1\nhistory:\n  x:\n    summary: |\n      one\n\n      two\n\nb: 2\n---\nbody\n";
        assert_eq!(
            set(note, "history", None).unwrap(),
            "---\na: 1\n\nb: 2\n---\nbody\n"
        );
        // A blank line before the next key stays.
        let note = "---\nlist:\n- a\n\nb: 2\n---\n";
        assert_eq!(set(note, "list", None).unwrap(), "---\n\nb: 2\n---\n");
    }
}
