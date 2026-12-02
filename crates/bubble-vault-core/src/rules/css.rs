//! A small CSS scanner: the style rules of a stylesheet with their selectors,
//! enough to find and remove single selectors. Comments and strings are
//! skipped; at-rules with a block (`@media`, `@supports`, …) are entered.

/// One selector of a style rule, as a byte range into the sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Selector {
    pub start: usize,
    pub end: usize,
    /// One-based line of the selector's first character.
    pub line: usize,
}

/// A style rule: its selectors and the byte range from the first selector
/// to the closing brace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Rule {
    pub start: usize,
    pub end: usize,
    pub selectors: Vec<Selector>,
}

/// Skip a comment or string at `i`; the index after it, or `None`.
fn skip(bytes: &[u8], i: usize) -> Option<usize> {
    match bytes[i] {
        b'/' if bytes.get(i + 1) == Some(&b'*') => {
            let mut j = i + 2;
            while j + 1 < bytes.len() && !(bytes[j] == b'*' && bytes[j + 1] == b'/') {
                j += 1;
            }
            Some((j + 2).min(bytes.len()))
        }
        q @ (b'"' | b'\'') => {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] != q {
                j += if bytes[j] == b'\\' { 2 } else { 1 };
            }
            Some((j + 1).min(bytes.len()))
        }
        _ => None,
    }
}

/// The end of the block whose `{` is at `open`: the index after its `}`.
fn block_end(bytes: &[u8], open: usize) -> usize {
    let mut depth = 0;
    let mut i = open;
    while i < bytes.len() {
        if let Some(next) = skip(bytes, i) {
            i = next;
            continue;
        }
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

fn line_of(css: &str, at: usize) -> usize {
    css.as_bytes()[..at].iter().filter(|b| **b == b'\n').count() + 1
}

/// Split a prelude into selectors on top-level commas, trimmed.
fn selectors(css: &str, from: usize, to: usize) -> Vec<Selector> {
    let bytes = css.as_bytes();
    let mut out = Vec::new();
    let mut push = |a: usize, b: usize| {
        let text = &css[a..b];
        let lead = text.len() - text.trim_start().len();
        let trail = text.len() - text.trim_end().len();
        let (s, e) = (a + lead, b - trail);
        // A comment in front belongs to no selector.
        if s < e {
            out.push(Selector {
                start: s,
                end: e,
                line: line_of(css, s),
            });
        }
    };
    let mut depth = 0;
    let mut start = from;
    let mut i = from;
    while i < to {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let next = skip(bytes, i).unwrap_or(to).min(to);
            if css[start..i].trim().is_empty() {
                start = next;
            }
            i = next;
            continue;
        }
        if let Some(next) = skip(bytes, i) {
            i = next;
            continue;
        }
        match bytes[i] {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b',' if depth == 0 => {
                push(start, i);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    push(start, to);
    out
}

/// Every style rule in `css[from..to]`, descending into at-rule blocks.
fn scan(css: &str, from: usize, to: usize, out: &mut Vec<Rule>) {
    let bytes = css.as_bytes();
    let mut i = from;
    let mut start = from;
    while i < to {
        if let Some(next) = skip(bytes, i) {
            // A comment before a prelude is not part of it.
            if bytes[i] == b'/' && css[start..i].trim().is_empty() {
                start = next;
            }
            i = next;
            continue;
        }
        match bytes[i] {
            b';' | b'}' => {
                // `@import …;` or a stray brace.
                i += 1;
                start = i;
            }
            b'{' => {
                let end = block_end(bytes, i).min(to);
                let prelude = css[start..i].trim_start();
                if prelude.starts_with('@') {
                    scan(css, i + 1, end.saturating_sub(1), out);
                } else {
                    let selectors = selectors(css, start, i);
                    if let Some(first) = selectors.first() {
                        out.push(Rule {
                            start: first.start,
                            end,
                            selectors,
                        });
                    }
                }
                i = end;
                start = i;
            }
            _ => i += 1,
        }
    }
}

/// Every block is closed and every comment and string ends: only then are
/// the ranges from [`rules`] safe to edit.
pub(crate) fn balanced(css: &str) -> bool {
    let bytes = css.as_bytes();
    let mut depth = 0i32;
    let mut i = 0;
    while i < bytes.len() {
        if let Some(next) = skip(bytes, i) {
            let closed = match bytes[i] {
                b'/' => next >= i + 4 && &bytes[next - 2..next] == b"*/",
                q => next >= i + 2 && bytes[next - 1] == q,
            };
            if !closed {
                return false;
            }
            i = next;
            continue;
        }
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
        i += 1;
    }
    depth == 0
}

pub(crate) fn rules(css: &str) -> Vec<Rule> {
    let mut out = Vec::new();
    scan(css, 0, css.len(), &mut out);
    out
}

/// The sheet without the given selectors (byte ranges from [`rules`]). A
/// rule that loses every selector goes as a whole, with its line.
pub(crate) fn remove(css: &str, gone: &[&Selector]) -> String {
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    for rule in rules(css) {
        let keep: Vec<&Selector> = rule
            .selectors
            .iter()
            .filter(|s| !gone.iter().any(|g| g.start == s.start))
            .collect();
        if keep.len() == rule.selectors.len() {
            continue;
        }
        if keep.is_empty() {
            // Take the whole line(s) when the rule stands alone on them.
            let line_start = css[..rule.start].rfind('\n').map_or(0, |p| p + 1);
            let mut end = rule.end;
            let rest = &css[end..];
            let to_eol = rest.find('\n').map_or(rest.len(), |p| p + 1);
            let alone =
                css[line_start..rule.start].trim().is_empty() && rest[..to_eol].trim().is_empty();
            let start = if alone {
                end += to_eol;
                line_start
            } else {
                rule.start
            };
            edits.push((start, end, String::new()));
        } else {
            let last = rule.selectors.last().map_or(rule.start, |s| s.end);
            let list: Vec<&str> = keep.iter().map(|s| &css[s.start..s.end]).collect();
            edits.push((rule.start, last, list.join(",\n")));
        }
    }
    let mut out = css.to_string();
    for (start, end, text) in edits.into_iter().rev() {
        out.replace_range(start..end, &text);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: &str = "/* tiles */\n.a, .b[x=\"1,2\"] { color: red; }\n@media (min-width: 1px) {\n  .c { color: blue; }\n}\n.d {}\n";

    #[test]
    fn finds_rules_and_selectors() {
        let r = rules(SHEET);
        let sel: Vec<Vec<&str>> = r
            .iter()
            .map(|r| r.selectors.iter().map(|s| &SHEET[s.start..s.end]).collect())
            .collect();
        assert_eq!(
            sel,
            vec![vec![".a", ".b[x=\"1,2\"]"], vec![".c"], vec![".d"]]
        );
        assert_eq!(r[1].selectors[0].line, 4);
    }

    #[test]
    fn removes_one_selector_or_a_whole_rule() {
        let r = rules(SHEET);
        let b = &r[0].selectors[1];
        assert_eq!(
            remove(SHEET, &[b]),
            "/* tiles */\n.a { color: red; }\n@media (min-width: 1px) {\n  .c { color: blue; }\n}\n.d {}\n"
        );
        let c = &r[1].selectors[0];
        assert_eq!(
            remove(SHEET, &[c]),
            "/* tiles */\n.a, .b[x=\"1,2\"] { color: red; }\n@media (min-width: 1px) {\n}\n.d {}\n"
        );
    }

    #[test]
    fn unclosed_blocks_are_not_balanced() {
        assert!(balanced(SHEET));
        assert!(!balanced(".a { color: red;\n.b { color: blue; }\n"));
        assert!(!balanced(".a { content: \"x; }\n"));
        assert!(!balanced("/* open\n.a {}\n"));
        assert!(!balanced(".a {} }\n"));
    }
}
