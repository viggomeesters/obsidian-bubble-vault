//! `navigation-tile-style`: all tiles of a navigation page look the same.
//! CSS rules in active snippets that style one tile on its own
//! (`a[data-href…]` under `.vault-dashboard` or `.vault-navigation`) are
//! reported on the navigation page that shows the tile; rules that point at
//! no existing note are reported on the snippet as dead CSS. The fix backs
//! up the snippet and removes only those selectors.

use std::collections::{BTreeMap, BTreeSet};

use super::css::{self, Selector};
use super::layout::{NoteKind, note_kind};
use super::navigation::tile_block;
use super::{EntryKind, Finding, Snapshot, finding};
use crate::links::{LinkIndex, wikilinks, without_md};
use crate::profile::{Profile, RuleMode};
use crate::writeset::{Change, WriteSet};

pub const TILE_STYLE: &str = "navigation-tile-style";

/// The containers whose links are navigation tiles.
const CONTAINERS: [&str; 2] = [".vault-dashboard", ".vault-navigation"];

/// A per-link selector in a snippet.
struct Hit<'a> {
    snippet: &'a str,
    selector: Selector,
    op: &'a str,
    value: &'a str,
}

impl Hit<'_> {
    fn matches(&self, href: &str) -> bool {
        fits(self.op, self.value, href)
    }
}

/// Does `href` fit the attribute selector `[data-href<op>"value"]`?
fn fits(op: &str, value: &str, href: &str) -> bool {
    match op {
        "$=" => href.ends_with(value),
        "^=" => href.starts_with(value),
        "*=" => href.contains(value),
        _ => href == value,
    }
}

/// The operator and value of the `a[data-href…]` in a selector.
fn data_href(selector: &str) -> Option<(&str, &str)> {
    let at = selector.find("a[data-href")? + "a[data-href".len();
    let rest = &selector[at..];
    let quote = rest.find(['"', '\''])?;
    let op = rest[..quote].trim();
    if !matches!(op, "=" | "$=" | "^=" | "*=" | "~=" | "|=") {
        return None;
    }
    let q = rest.as_bytes()[quote] as char;
    let value = &rest[quote + 1..];
    let end = value.find(q)?;
    Some((op, &value[..end]))
}

/// A short, stable tag of a text, for backup names.
fn tag(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:08x}", hash >> 32)
}

/// Said on a finding whose snippet another finding fixes first; once that fix
/// lands, the finding gets its own fix and loses this hint.
pub const WAIT_HINT: &str = " Fix the other finding on this snippet first, then check again.";

/// The fix of a finding on `path`: only for a sheet that parses cleanly,
/// and only for the first finding on that sheet (later ones would edit a
/// text the first fix has changed; a new check offers them again).
fn plan(
    fixed: &mut BTreeSet<String>,
    path: &str,
    css: &str,
    gone: &[&Selector],
) -> (Option<WriteSet>, &'static str) {
    if !css::balanced(css) {
        return (
            None,
            " The snippet has an unclosed block, comment or string; fix it by hand.",
        );
    }
    if !fixed.insert(path.to_string()) {
        return (None, WAIT_HINT);
    }
    (Some(fix(path, css, gone)), "")
}

/// The fix: a backup of the snippet, then the snippet without `gone`.
fn fix(path: &str, css: &str, gone: &[&Selector]) -> WriteSet {
    let stem = path.strip_suffix(".css").unwrap_or(path);
    WriteSet {
        changes: vec![
            Change::Create {
                path: format!("{stem}.{}.css.bak", tag(css)),
                content: css.to_string(),
            },
            Change::Replace {
                path: path.to_string(),
                before: css.to_string(),
                after: css::remove(css, gone),
            },
        ],
    }
}

fn lines(hits: &[&Hit<'_>]) -> String {
    let set: BTreeSet<usize> = hits.iter().map(|h| h.selector.line).collect();
    short(set.iter().map(ToString::to_string).collect())
}

/// A list of at most five items, then how many more.
fn short(items: Vec<String>) -> String {
    const MAX: usize = 5;
    if items.len() <= MAX {
        return items.join(", ");
    }
    format!("{} and {} more", items[..MAX].join(", "), items.len() - MAX)
}

pub fn check(profile: &Profile, snapshot: &Snapshot) -> Vec<Finding> {
    let mut out = Vec::new();
    if profile.rule_mode(TILE_STYLE) == RuleMode::Off || snapshot.snippets.is_empty() {
        return out;
    }
    let mut hits: Vec<Hit<'_>> = Vec::new();
    for (path, sheet) in &snapshot.snippets {
        for rule in css::rules(sheet) {
            for selector in rule.selectors {
                let text = &sheet[selector.start..selector.end];
                if !CONTAINERS.iter().any(|c| text.contains(c)) {
                    continue;
                }
                if let Some((op, value)) = data_href(text) {
                    hits.push(Hit {
                        snippet: path,
                        selector,
                        op,
                        value,
                    });
                }
            }
        }
    }
    if hits.is_empty() {
        return out;
    }

    let files: Vec<&str> = snapshot
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .map(|e| e.path.as_str())
        .collect();
    let index = LinkIndex::new(files.iter().copied());

    let mut fixed: BTreeSet<String> = BTreeSet::new();
    // Tiles on navigation pages: each styled tile is reported on its page.
    let mut on_tiles: BTreeSet<usize> = BTreeSet::new();
    for (page, text) in &snapshot.notes {
        if note_kind(profile, page) != Some(NoteKind::Navigation) {
            continue;
        }
        let page_lines: Vec<&str> = text.split('\n').collect();
        let Some((start, end)) = tile_block(&page_lines) else {
            continue;
        };
        // Per snippet: the tiles hit and the hits.
        let mut per: BTreeMap<&str, (Vec<&str>, Vec<usize>, usize)> = BTreeMap::new();
        for link in wikilinks(text) {
            let row = link.line - 1;
            if row <= start || row >= end {
                continue;
            }
            let resolved = index.resolve(link.target).map(without_md);
            for (n, hit) in hits.iter().enumerate() {
                if hit.matches(link.target) || resolved.is_some_and(|r| hit.matches(r)) {
                    let entry =
                        per.entry(hit.snippet)
                            .or_insert((Vec::new(), Vec::new(), link.line));
                    if !entry.0.contains(&link.target) {
                        entry.0.push(link.target);
                    }
                    if !entry.1.contains(&n) {
                        entry.1.push(n);
                    }
                    on_tiles.insert(n);
                }
            }
        }
        for (snippet, (tiles, found, line)) in per {
            let mine: Vec<&Hit<'_>> = found.iter().map(|&n| &hits[n]).collect();
            let gone: Vec<&Selector> = mine.iter().map(|h| &h.selector).collect();
            let (fix, note) = plan(&mut fixed, snippet, &snapshot.snippets[snippet], &gone);
            out.extend(finding(
                profile,
                TILE_STYLE,
                page,
                Some(line),
                format!(
                    "{} styled on {} own by {snippet} (line {}); all tiles of a page share one colour and icon.{note}",
                    tiles.join(", "),
                    if tiles.len() == 1 { "its" } else { "their" },
                    lines(&mine),
                ),
                fix,
            ));
        }
    }

    // Dead CSS: a per-link rule that fits no note or folder in the vault.
    let stems: Vec<&str> = files.iter().map(|f| without_md(f)).collect();
    let folders: Vec<&str> = snapshot
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::Folder)
        .map(|e| e.path.as_str())
        .collect();
    let mut dead: BTreeMap<&str, Vec<&Hit<'_>>> = BTreeMap::new();
    for (n, hit) in hits.iter().enumerate() {
        if on_tiles.contains(&n) {
            continue;
        }
        let alive = match hit.op {
            "=" => index.resolve(hit.value).is_some() || folders.contains(&hit.value),
            _ => {
                // `*="/raw/raw#"`: the part before a fragment names the note.
                let value = hit.value.split('#').next().unwrap_or(hit.value);
                stems
                    .iter()
                    .chain(folders.iter())
                    .any(|p| fits(hit.op, value, p) || fits(hit.op, value, &format!("{p}/")))
            }
        };
        if !alive {
            dead.entry(hit.snippet).or_default().push(hit);
        }
    }
    for (snippet, found) in dead {
        let gone: Vec<&Selector> = found.iter().map(|h| &h.selector).collect();
        let values: Vec<String> = found.iter().map(|h| h.value.to_string()).collect();
        let (fix, note) = plan(&mut fixed, snippet, &snapshot.snippets[snippet], &gone);
        out.extend(finding(
            profile,
            TILE_STYLE,
            snippet,
            Some(found[0].selector.line),
            format!(
                "Dead tile CSS on line {}: no note matches {}.{note}",
                lines(&found),
                short(values)
            ),
            fix,
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Entry;
    use crate::rules::folders::test_day;

    const PAGE: &str = "# Dossiers\n\n> [!navigation]\n> - [[dossiers/garden/garden|Garden]]\n> - [[dossiers/house/house|House]]\n";
    const SNIPPET: &str = ".obsidian/snippets/tiles.css";

    fn snap(css: &str) -> Snapshot {
        let files = [
            "dossiers/dossiers.md",
            "dossiers/garden/garden.md",
            "dossiers/house/house.md",
        ];
        Snapshot {
            entries: ["dossiers", "dossiers/garden", "dossiers/house"]
                .iter()
                .map(|p| Entry {
                    path: p.to_string(),
                    kind: EntryKind::Folder,
                })
                .chain(files.iter().map(|p| Entry {
                    path: p.to_string(),
                    kind: EntryKind::File,
                }))
                .collect(),
            notes: [("dossiers/dossiers.md".to_string(), PAGE.to_string())].into(),
            today: test_day(),
            time: None,
            base: None,
            snippets: [(SNIPPET.to_string(), css.to_string())].into(),
            bases: Default::default(),
            peers: Default::default(),
        }
    }

    fn run(css: &str) -> Vec<Finding> {
        check(&Profile::default(), &snap(css))
    }

    #[test]
    fn generic_tile_style_is_fine() {
        let css = ".vault-dashboard .callout[data-callout=\"navigation\"] a { color: blue; }\n";
        assert!(run(css).is_empty());
    }

    #[test]
    fn per_link_rule_is_reported_on_the_page() {
        let css = ".vault-dashboard a { color: blue; }\n.vault-dashboard a[data-href$=\"/house/house\"],\n.other a[data-href=\"x\"] { color: red; }\n";
        let f = run(css);
        assert_eq!(f.len(), 1, "{f:?}");
        assert_eq!(f[0].path, "dossiers/dossiers.md");
        assert_eq!(f[0].line, Some(5));
        assert!(
            f[0].message.contains("tiles.css (line 2)"),
            "{}",
            f[0].message
        );
        let changes = &f[0].fix.as_ref().unwrap().changes;
        assert!(
            matches!(&changes[0], Change::Create { path, content } if path.starts_with(".obsidian/snippets/tiles.") && path.ends_with(".css.bak") && content == css)
        );
        let Change::Replace { after, .. } = &changes[1] else {
            panic!()
        };
        assert_eq!(
            after,
            ".vault-dashboard a { color: blue; }\n.other a[data-href=\"x\"] { color: red; }\n"
        );
    }

    #[test]
    fn dead_rules_are_reported_on_the_snippet() {
        let css = "/* old */\n.vault-dashboard a[data-href=\"15-projects/old/old\"] { color: red; }\n.other { color: green; }\n";
        let f = run(css);
        assert_eq!(f.len(), 1, "{f:?}");
        let dead = f.iter().find(|f| f.path == SNIPPET).unwrap();
        assert_eq!(dead.line, Some(2));
        let Change::Replace { after, .. } = &dead.fix.as_ref().unwrap().changes[1] else {
            panic!()
        };
        assert_eq!(after, "/* old */\n.other { color: green; }\n");
    }

    #[test]
    fn unbalanced_sheet_is_reported_without_fix() {
        let css =
            ".vault-dashboard a[data-href$=\"/house/house\"] { color: red; }\n.x { color: blue;\n";
        let f = run(css);
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(f[0].fix.is_none());
        assert!(f[0].message.contains("unclosed"));
    }

    #[test]
    fn one_fix_per_snippet() {
        let css = ".vault-dashboard a[data-href$=\"/house/house\"] { color: red; }\n.vault-dashboard a[data-href=\"gone/gone\"] { color: red; }\n";
        let f = run(css);
        assert_eq!(f.len(), 2, "{f:?}");
        assert_eq!(f.iter().filter(|f| f.fix.is_some()).count(), 1);
    }
}
