//! Mark a source as processed into a wiki: `wiki_status`, `wiki_processed_on`
//! and `wiki_target` on the source, and a bubble on the wiki that links back.
//! The bubble carries an invocation id, so doing it again adds no second one.

use crate::activity::{ActivityError, Bubble, Provenance, add_bubble_with, has_invocation};
use crate::date::Date;
use crate::frontmatter::{self, yaml_string};
use crate::profile::Profile;
use crate::writeset::Change;

/// One `processed` request. Paths are vault-relative.
#[derive(Debug)]
pub struct Processed<'a> {
    /// The source note and its text.
    pub note: &'a str,
    pub text: &'a str,
    /// The wiki note and its text.
    pub wiki: &'a str,
    pub wiki_text: &'a str,
    /// A heading in the wiki the source went into.
    pub heading: Option<&'a str>,
    /// The day it was processed.
    pub on: Date,
    /// The bubble for the wiki; its text is made here, so `text` is ignored.
    pub bubble: Bubble<'a>,
    pub time_unknown: bool,
    /// The repeat-safe id of the bubble (see [`invocation`]).
    pub invocation: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ProcessedError {
    SameNote,
    BadHeading(String),
    Frontmatter(String),
    Activity(ActivityError),
}

impl std::fmt::Display for ProcessedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SameNote => write!(f, "a wiki cannot be processed into itself"),
            Self::BadHeading(h) => {
                write!(f, "heading may not hold [, ], |, # or a line break: {h}")
            }
            Self::Frontmatter(e) => write!(f, "{e}"),
            Self::Activity(e) => write!(f, "{e}"),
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

/// The bubble's invocation id for a source, from a digest of its link name
/// (so it survives a move): `processed:<first 16 hex>`.
pub fn invocation(digest_hex: &str) -> String {
    format!("processed:{}", &digest_hex[..digest_hex.len().min(16)])
}

/// The changes: the source's frontmatter, then the wiki's bubble. A part
/// that is already in place is left out, so a repeat plans nothing.
pub fn plan(profile: &Profile, p: &Processed<'_>) -> Result<Vec<Change>, ProcessedError> {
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
    let line = format!("Processed [[{}]]", link_name(p.note));
    let bubble = Bubble {
        text: &line,
        ..p.bubble
    };
    let provenance = Provenance {
        time_unknown: p.time_unknown,
        invocation: Some(p.invocation),
    };
    // The bubble is there once per source, whoever wrote it.
    let wiki_after = if has_invocation(p.wiki_text, p.invocation) {
        p.wiki_text.to_string()
    } else {
        add_bubble_with(profile, p.wiki_text, &bubble, &provenance)
            .map_err(ProcessedError::Activity)?
    };
    if wiki_after != p.wiki_text {
        changes.push(Change::Replace {
            path: p.wiki.to_string(),
            before: p.wiki_text.to_string(),
            after: wiki_after,
        });
    }
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::Speaker;
    use crate::date::DateTime;

    const SRC: &str = "---\ntype: event\nwiki_status: pending\n---\n\n# Call\n";
    const WIKI: &str = "---\ncategory: dossier\n---\n\n# House\n";

    fn request<'a>(text: &'a str, wiki_text: &'a str, heading: Option<&'a str>) -> Processed<'a> {
        Processed {
            note: "inbox/20261201-call/20261201-call.md",
            text,
            wiki: "dossiers/house/house.md",
            wiki_text,
            heading,
            on: Date::parse("2026-12-05").unwrap(),
            bubble: Bubble {
                at: DateTime::parse("2026-12-05T10:00").unwrap(),
                speaker: Speaker::Human,
                author: "Tester",
                source: "Processed",
                text: "",
            },
            time_unknown: false,
            invocation: "processed:0123456789abcdef",
        }
    }

    fn after(c: &Change) -> &str {
        match c {
            Change::Replace { after, .. } => after,
            _ => panic!("not a replace"),
        }
    }

    #[test]
    fn sets_the_fields_and_adds_one_bubble() {
        let profile = Profile::default();
        let changes = plan(&profile, &request(SRC, WIKI, Some("Roof"))).unwrap();
        assert_eq!(changes.len(), 2);
        let src = after(&changes[0]);
        assert!(src.contains("wiki_status: \"processed\"\n"), "{src}");
        assert!(src.contains("wiki_processed_on: \"2026-12-05\"\n"), "{src}");
        assert!(src.contains("wiki_target: \"[[house#Roof]]\"\n"), "{src}");
        let wiki = after(&changes[1]);
        assert!(wiki.contains("Processed [[20261201-call]]"), "{wiki}");

        // Again, at another time: nothing to do.
        let mut again = request(src, wiki, Some("Roof"));
        again.bubble.at = DateTime::parse("2026-12-06T09:00").unwrap();
        assert!(plan(&profile, &again).unwrap().is_empty());
        // By someone else: still no second bubble.
        let mut other = request(src, wiki, Some("Roof"));
        other.bubble.author = "Other";
        assert!(plan(&profile, &other).unwrap().is_empty());
        // Into another heading: only the target changes, no second bubble.
        let moved = plan(&profile, &request(src, wiki, None)).unwrap();
        assert_eq!(moved.len(), 1);
        assert!(after(&moved[0]).contains("wiki_target: \"[[house]]\"\n"));
    }

    #[test]
    fn quoted_values_count_as_set() {
        let src = "---\nwiki_status: processed\nwiki_processed_on: '2026-12-05'\nwiki_target: '[[house]]'\n---\n";
        let profile = Profile::default();
        let changes = plan(&profile, &request(src, WIKI, None)).unwrap();
        assert_eq!(changes.len(), 1, "only the bubble");
    }

    #[test]
    fn refuses_itself_and_bad_headings() {
        let profile = Profile::default();
        let mut same = request(SRC, WIKI, None);
        same.note = same.wiki;
        assert_eq!(plan(&profile, &same), Err(ProcessedError::SameNote));
        assert!(matches!(
            plan(&profile, &request(SRC, WIKI, Some("a]]b"))),
            Err(ProcessedError::BadHeading(_))
        ));
    }
}
