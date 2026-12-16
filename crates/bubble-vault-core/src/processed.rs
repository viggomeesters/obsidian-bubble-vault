//! Mark a source as processed into a wiki: `wiki_status`, `wiki_processed_on`
//! and `wiki_target` on the source. The wiki itself is not touched: a wiki is
//! the readable knowledge document and gets no Activity bubbles.

use crate::date::Date;
use crate::frontmatter::{self, yaml_string};
use crate::writeset::Change;

/// True when the event at `path` still waits to be processed into its
/// wiki: its `wiki_status` is not `processed`, or it changed (`updated`)
/// after `wiki_processed_on`. False for a note that is no event.
/// `value(key)` gives a frontmatter value as plain text.
pub fn pending(
    profile: &crate::profile::Profile,
    path: &str,
    value: impl Fn(&str) -> Option<String>,
) -> bool {
    use crate::rules::layout::{NoteKind, note_kind};
    if note_kind(profile, path) != Some(NoteKind::Event) {
        return false;
    }
    let plain = |key: &str| value(key).map(|v| v.trim().trim_matches(['"', '\'']).to_string());
    // An event that needs no wiki processing (see `api::WIKI_SKIP`).
    if plain("wiki_status").is_some_and(|v| v.eq_ignore_ascii_case(crate::api::WIKI_SKIP)) {
        return false;
    }
    if !plain("wiki_status").is_some_and(|v| v.eq_ignore_ascii_case("processed")) {
        return true;
    }
    let day = |key: &str| plain(key).map(|v| v.chars().take(10).collect::<String>());
    matches!((day("updated"), day("wiki_processed_on")), (Some(u), Some(p)) if u > p)
}

/// One `processed` request. Paths are vault-relative.
#[derive(Debug)]
pub struct Processed<'a> {
    /// The source note and its text.
    pub note: &'a str,
    pub text: &'a str,
    /// The wiki note.
    pub wiki: &'a str,
    /// A heading in the wiki the source went into.
    pub heading: Option<&'a str>,
    /// The day it was processed.
    pub on: Date,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ProcessedError {
    SameNote,
    BadHeading(String),
    Frontmatter(String),
}

impl std::fmt::Display for ProcessedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SameNote => write!(f, "a wiki cannot be processed into itself"),
            Self::BadHeading(h) => {
                write!(f, "heading may not hold [, ], |, # or a line break: {h}")
            }
            Self::Frontmatter(e) => write!(f, "{e}"),
        }
    }
}

/// The name a wikilink uses for `path`: its file name without `.md`.
pub fn link_name(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_suffix(".md").unwrap_or(name)
}

/// The `wiki_target` value: `"[[wiki]]"` or `"[[wiki#Heading]]"`.
pub fn target(wiki: &str, heading: Option<&str>) -> Result<String, ProcessedError> {
    let name = link_name(wiki);
    Ok(match heading.map(str::trim).filter(|h| !h.is_empty()) {
        Some(h) => {
            if h.contains(['[', ']', '|', '#', '\n', '\r']) {
                return Err(ProcessedError::BadHeading(h.to_string()));
            }
            format!("[[{name}#{h}]]")
        }
        None => format!("[[{name}]]"),
    })
}

/// The change to the source's frontmatter; none when every field is already
/// in place, so a repeat plans nothing.
pub fn plan(p: &Processed<'_>) -> Result<Vec<Change>, ProcessedError> {
    if p.note == p.wiki {
        return Err(ProcessedError::SameNote);
    }
    let target = target(p.wiki, p.heading)?;
    let mut text = p.text.to_string();
    let fields = [
        ("wiki_status", "processed".to_string()),
        ("wiki_processed_on", p.on.to_string()),
        ("wiki_target", target),
    ];
    for (key, value) in &fields {
        if frontmatter::get(&text, key).as_deref() != Some(value.as_str()) {
            text = frontmatter::set(&text, key, Some(&yaml_string(value)))
                .map_err(|e| ProcessedError::Frontmatter(e.to_string()))?;
        }
    }
    let mut changes = Vec::new();
    if text != p.text {
        changes.push(Change::Replace {
            path: p.note.to_string(),
            before: p.text.to_string(),
            after: text,
        });
    }
    Ok(changes)
}

#[cfg(test)]
mod tests {
    #[test]
    fn pending_events_follow_status_and_later_changes() {
        let p = crate::profile::Profile::default();
        let ev = "dossiers/house/20261201-call/20261201-call.md";
        let fm = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| {
                pairs
                    .iter()
                    .find(|(a, _)| *a == k)
                    .map(|(_, v)| v.to_string())
            }
        };
        assert!(pending(&p, ev, fm(&[])));
        assert!(pending(&p, ev, fm(&[("wiki_status", "pending")])));
        assert!(!pending(&p, ev, fm(&[("wiki_status", "processed")])));
        assert!(!pending(&p, ev, fm(&[("wiki_status", "skip")])));
        assert!(!pending(
            &p,
            ev,
            fm(&[("wiki_status", "\"skip\""), ("updated", "2026-12-05")])
        ));
        assert!(!pending(
            &p,
            ev,
            fm(&[
                ("wiki_status", "processed"),
                ("updated", "'2026-12-01'"),
                ("wiki_processed_on", "2026-12-02")
            ])
        ));
        assert!(pending(
            &p,
            ev,
            fm(&[
                ("wiki_status", "processed"),
                ("updated", "2026-12-05"),
                ("wiki_processed_on", "2026-12-02")
            ])
        ));
        assert!(!pending(&p, "dossiers/house/house.md", fm(&[])));
        assert!(!pending(&p, "archive/20261201-x/20261201-x.md", fm(&[])));
    }

    use super::*;

    const SRC: &str = "---\ntype: event\nwiki_status: pending\n---\n\n# Call\n";
    fn request<'a>(text: &'a str, heading: Option<&'a str>) -> Processed<'a> {
        Processed {
            note: "inbox/20261201-call/20261201-call.md",
            text,
            wiki: "dossiers/house/house.md",
            heading,
            on: Date::parse("2026-12-05").unwrap(),
        }
    }

    fn after(c: &Change) -> &str {
        match c {
            Change::Replace { after, .. } => after,
            _ => panic!("not a replace"),
        }
    }

    #[test]
    fn sets_the_fields_and_leaves_the_wiki_alone() {
        let changes = plan(&request(SRC, Some("Roof"))).unwrap();
        assert_eq!(changes.len(), 1, "only the source changes");
        assert!(
            matches!(&changes[0], Change::Replace { path, .. } if path == "inbox/20261201-call/20261201-call.md")
        );
        let src = after(&changes[0]);
        assert!(src.contains("wiki_status: \"processed\"\n"), "{src}");
        assert!(src.contains("wiki_processed_on: \"2026-12-05\"\n"), "{src}");
        assert!(src.contains("wiki_target: \"[[house#Roof]]\"\n"), "{src}");

        // Again: nothing to do.
        assert!(plan(&request(src, Some("Roof"))).unwrap().is_empty());
        // Into another heading: only the target changes.
        let moved = plan(&request(src, None)).unwrap();
        assert_eq!(moved.len(), 1);
        assert!(after(&moved[0]).contains("wiki_target: \"[[house]]\"\n"));
    }

    #[test]
    fn quoted_values_count_as_set() {
        let src = "---\nwiki_status: processed\nwiki_processed_on: '2026-12-05'\nwiki_target: '[[house]]'\n---\n";
        assert!(plan(&request(src, None)).unwrap().is_empty());
    }

    #[test]
    fn refuses_itself_and_bad_headings() {
        let mut same = request(SRC, None);
        same.note = same.wiki;
        assert_eq!(plan(&same), Err(ProcessedError::SameNote));
        assert!(matches!(
            plan(&request(SRC, Some("a]]b"))),
            Err(ProcessedError::BadHeading(_))
        ));
    }
}
