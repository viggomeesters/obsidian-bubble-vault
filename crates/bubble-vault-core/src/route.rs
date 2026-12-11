//! Route a capture to its owner: the one dossier or contact wiki whose name
//! the text says outright.
//!
//! Precision over recall. An owner counts only when one of its names (the
//! folder slug with hyphens as spaces, the wiki title, the frontmatter
//! `name`, its `aliases` or its `route_keywords`) occurs in the text as
//! whole words, compared without case and accents. A name inside a longer
//! name of another owner does not count, so `garden` does not compete with
//! `garden party`. Exactly one owner left routes the capture there; none or
//! several leave it in the inbox with a suggestion. Full-text ranking
//! (`find`) only ever suggests; it never routes.

use crate::frontmatter;
use crate::move_note::owner_wiki;
use crate::profile::Profile;
use crate::rules::{Entry, EntryKind};

/// Where a name of an owner comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Field {
    Slug,
    Title,
    Name,
    Alias,
    Keyword,
}

impl Field {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Slug => "slug",
            Self::Title => "title",
            Self::Name => "name",
            Self::Alias => "alias",
            Self::Keyword => "route_keyword",
        }
    }
}

/// An owner wiki and the names it can be routed by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    /// The wiki folder, vault-relative.
    pub folder: String,
    /// Its names, in field order.
    pub names: Vec<(Field, String)>,
    /// `false` when the wiki opts out with `route: false`: it is never
    /// routed to, but may still be suggested.
    pub routable: bool,
}

impl Owner {
    /// The owner in `folder` with the names its wiki note `text` gives: the
    /// folder slug, the first `# ` heading, `name`, `aliases` and
    /// `route_keywords`; `route: false` opts out of routing.
    pub fn from_note(folder: &str, text: &str) -> Self {
        let folder = folder.trim_matches('/').to_string();
        let slug = folder.rsplit('/').next().unwrap_or(&folder).to_string();
        let mut names = vec![(Field::Slug, slug.replace('-', " "))];
        if let Some(title) = heading(text) {
            names.push((Field::Title, title));
        }
        if let Some(name) = frontmatter::get(text, "name") {
            names.push((Field::Name, name));
        }
        for alias in frontmatter::list(text, "aliases").unwrap_or_default() {
            names.push((Field::Alias, alias));
        }
        for keyword in frontmatter::list(text, "route_keywords").unwrap_or_default() {
            names.push((Field::Keyword, keyword));
        }
        let routable = !frontmatter::get(text, "route")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("false"));
        Self {
            folder,
            names,
            routable,
        }
    }
}

/// The first `# ` heading of the note body, outside code fences.
fn heading(text: &str) -> Option<String> {
    let mut fence: Option<&str> = None;
    for line in frontmatter::body(text).unwrap_or(text).lines() {
        let t = line.trim_start();
        let mark = ["```", "~~~"].into_iter().find(|m| t.starts_with(m));
        match (fence, mark) {
            (None, Some(m)) => fence = Some(m),
            (Some(open), Some(m)) if open == m => fence = None,
            (Some(_), _) => {}
            (None, None) => {
                if let Some(h) = line.strip_prefix("# ") {
                    let h = h.trim();
                    return (!h.is_empty()).then(|| h.to_string());
                }
            }
        }
    }
    None
}

/// Every owner wiki folder among `entries` (dossier and contact wikis, see
/// [`owner_wiki`]), sorted.
pub fn owner_folders(profile: &Profile, entries: &[Entry]) -> Vec<String> {
    let mut out: Vec<String> = entries
        .iter()
        .filter(|e| e.kind == EntryKind::File && owner_wiki(profile, &e.path))
        .filter_map(|e| e.path.rsplit_once('/').map(|(d, _)| d.to_string()))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Every owner among `entries` that a capture can be routed to, with its
/// names, `read` giving a note's text (an unreadable wiki keeps only its
/// slug). A folder that holds other owners (a group such as
/// `contacts/people`) is an index, not a subject, and is left out.
pub fn owners<'t>(
    profile: &Profile,
    entries: &[Entry],
    read: impl Fn(&str) -> Option<&'t str>,
) -> Vec<Owner> {
    let all = owner_folders(profile, entries);
    all.iter()
        .filter(|f| !all.iter().any(|o| o.starts_with(&format!("{f}/"))))
        .map(|folder| {
            let name = folder.rsplit('/').next().unwrap_or(folder);
            let text = read(&format!("{folder}/{name}.md")).unwrap_or("");
            Owner::from_note(folder, text)
        })
        .collect()
}

/// One name of an owner found in the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    /// The owner's folder.
    pub owner: String,
    pub field: Field,
    /// The name as the owner spells it.
    pub term: String,
    /// The first word of the text it covers, counted from 0.
    pub start: usize,
    /// How many words it covers.
    pub words: usize,
}

/// What [`decide`] makes of a capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    /// The owner the capture goes to; `None` keeps it in the inbox.
    pub owner: Option<String>,
    /// Why, in one line.
    pub reason: String,
    /// The names that count, first occurrence of each, in text order.
    pub matches: Vec<Match>,
    /// For a capture that stays in the inbox: the likeliest owner.
    pub suggested: Option<String>,
}

/// The words of `text`: lower case, accents folded, split at anything
/// that is not a letter or digit (an apostrophe too, so `Alex's` holds
/// `alex`). Combining accents are dropped.
pub fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    for ch in text.chars() {
        if ('\u{300}'..='\u{36f}').contains(&ch) {
            continue;
        }
        if ch == '\'' || ch == '’' {
            if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
            continue;
        }
        for c in crate::slug::fold(ch).flat_map(char::to_lowercase) {
            if c.is_alphanumeric() {
                word.push(c);
            } else if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// Shortest name that counts, in letters and digits: a one-letter name
/// would match far too much.
const NAME_MIN: usize = 2;
/// Shortest one-word name that counts: a two-letter word (`ai`) is too
/// common to route on. Names of several words are not affected.
const WORD_MIN: usize = 3;

/// A word no name holds: it stands where a URL, mail address or code span
/// was cut, so a name never matches across it.
const GAP: &str = "\u{0}";

/// The words of a capture text, without URLs (`scheme://…` up to
/// whitespace), mail addresses and inline code spans; each cut leaves a
/// [`GAP`]. Wikilinks stay.
fn text_words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (i, part) in without_code(text).split('\u{0}').enumerate() {
        if i > 0 {
            out.push(GAP.to_string());
        }
        for token in part.split_whitespace() {
            if is_url(token) || is_mail(token) {
                out.push(GAP.to_string());
            } else {
                out.extend(words(token));
            }
        }
    }
    out
}

/// `text` with each inline code span (a run of backticks up to the same
/// run) replaced by a NUL; an unclosed run stays as text.
fn without_code(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('`') {
        out.push_str(&rest[..at]);
        let run = rest[at..].chars().take_while(|c| *c == '`').count();
        let ticks = &rest[at..at + run];
        let after = &rest[at + run..];
        // The closing run has exactly as many backticks.
        let close = after.match_indices(ticks).find(|(i, _)| {
            !after[i + run..].starts_with('`') && (*i == 0 || !after[..*i].ends_with('`'))
        });
        match close {
            Some((i, _)) => {
                out.push('\u{0}');
                rest = &after[i + run..];
            }
            None => {
                out.push_str(ticks);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A token with `scheme://` in it.
fn is_url(token: &str) -> bool {
    token.find("://").is_some_and(|i| {
        let scheme = token[..i].rsplit(|c: char| !c.is_ascii_alphanumeric() && !"+.-".contains(c));
        scheme.into_iter().next().is_some_and(|s| !s.is_empty())
    })
}

/// A token that looks like a mail address: `local@domain.tld`.
fn is_mail(token: &str) -> bool {
    token.split_once('@').is_some_and(|(local, domain)| {
        let domain = domain.trim_end_matches(|c: char| !c.is_alphanumeric());
        local.chars().last().is_some_and(char::is_alphanumeric)
            && domain.contains('.')
            && !domain.starts_with('.')
    })
}

/// Decide where a capture with `text` goes among `owners`.
pub fn decide(text: &str, owners: &[Owner]) -> Decision {
    let text_words = text_words(text);
    let mut found: Vec<Match> = Vec::new();
    for owner in owners {
        for (field, term) in &owner.names {
            let needle = words(term);
            let size: usize = needle.iter().map(|w| w.chars().count()).sum();
            let short = size < NAME_MIN || (needle.len() == 1 && size < WORD_MIN);
            if needle.is_empty() || short || needle.len() > text_words.len() {
                continue;
            }
            for start in 0..=text_words.len() - needle.len() {
                if text_words[start..start + needle.len()] == needle[..] {
                    found.push(Match {
                        owner: owner.folder.clone(),
                        field: *field,
                        term: term.clone(),
                        start,
                        words: needle.len(),
                    });
                }
            }
        }
    }
    // A name inside a longer name of another owner does not count.
    let inside = |m: &Match| {
        found.iter().any(|o| {
            o.owner != m.owner
                && o.words > m.words
                && o.start <= m.start
                && o.start + o.words >= m.start + m.words
        })
    };
    let mut kept: Vec<Match> = found.iter().filter(|m| !inside(m)).cloned().collect();
    kept.sort_by(|a, b| {
        (a.start, std::cmp::Reverse(a.words), &a.owner, a.field).cmp(&(
            b.start,
            std::cmp::Reverse(b.words),
            &b.owner,
            b.field,
        ))
    });
    // One entry per owner and name (the same words through two fields, or
    // the same name twice, count once).
    let mut matches: Vec<Match> = Vec::new();
    for m in kept {
        let same = matches.iter().any(|k| {
            k.owner == m.owner
                && ((k.start == m.start && k.words == m.words) || words(&k.term) == words(&m.term))
        });
        if !same {
            matches.push(m);
        }
    }
    let mut named: Vec<&str> = matches.iter().map(|m| m.owner.as_str()).collect();
    named.sort();
    named.dedup();
    match named.as_slice() {
        [] => Decision {
            owner: None,
            reason: "no owner named in the text".to_string(),
            matches,
            suggested: None,
        },
        [one] => {
            let owner = one.to_string();
            let first = matches
                .iter()
                .find(|m| m.owner == owner)
                .expect("a named owner has a match");
            let reason = format!(
                "the text names {owner}: \"{}\" ({})",
                first.term,
                first.field.as_str()
            );
            let routable = owners.iter().any(|o| o.folder == owner && o.routable);
            if routable {
                Decision {
                    reason,
                    owner: Some(owner),
                    matches,
                    suggested: None,
                }
            } else {
                Decision {
                    reason: format!("{reason}, which has route: false"),
                    owner: None,
                    matches,
                    suggested: Some(owner),
                }
            }
        }
        several => {
            let list = several
                .iter()
                .map(|o| {
                    let m = matches.iter().find(|m| m.owner == *o).expect("named");
                    format!("{o} (\"{}\")", m.term)
                })
                .collect::<Vec<_>>()
                .join(", ");
            let suggested = best(&matches, several);
            Decision {
                owner: None,
                reason: format!("the text names several owners: {list}"),
                matches,
                suggested,
            }
        }
    }
}

/// The likeliest of several named owners: the most distinct names, then the
/// longest name, then the earliest, then by folder.
fn best(matches: &[Match], named: &[&str]) -> Option<String> {
    named
        .iter()
        .min_by_key(|o| {
            let mine: Vec<&Match> = matches.iter().filter(|m| m.owner == **o).collect();
            let longest = mine.iter().map(|m| m.words).max().unwrap_or(0);
            let first = mine.iter().map(|m| m.start).min().unwrap_or(usize::MAX);
            (
                std::cmp::Reverse(mine.len()),
                std::cmp::Reverse(longest),
                first,
                **o,
            )
        })
        .map(|o| o.to_string())
}

/// The deepest owner folder that holds `path`, if any.
pub fn owner_of<'a>(owners: &'a [Owner], path: &str) -> Option<&'a str> {
    owners
        .iter()
        .map(|o| o.folder.as_str())
        .filter(|f| path.starts_with(&format!("{f}/")))
        .max_by_key(|f| f.len())
}

impl Decision {
    /// For a capture that stays in the inbox without a suggestion yet: the
    /// owner of the first of `hits` (note paths, best first, as `find`
    /// ranks them) that lies in an owner. It suggests; it never routes.
    pub fn suggest_from_hits<'a>(
        &mut self,
        owners: &[Owner],
        hits: impl IntoIterator<Item = &'a str>,
    ) {
        if self.owner.is_some() || self.suggested.is_some() {
            return;
        }
        if let Some(owner) = hits.into_iter().find_map(|p| owner_of(owners, p)) {
            self.reason = format!("{}; best full-text hit is in {owner}", self.reason);
            self.suggested = Some(owner.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owner(folder: &str, note: &str) -> Owner {
        Owner::from_note(folder, note)
    }

    fn sample() -> Vec<Owner> {
        vec![
            owner("dossiers/gardening", "# Gardening\n"),
            owner("dossiers/anime", "# Anime\n"),
            owner(
                "contacts/people/alex-example",
                "---\nname: Alex Example\naliases: [Lex]\n---\n\n# Alex Example\n",
            ),
            owner(
                "dossiers/garden-party",
                "---\nroute_keywords:\n  - summer party\n---\n\n# Garden party\n",
            ),
            owner("dossiers/cafe", "# Café Société\n"),
        ]
    }

    #[test]
    fn one_named_owner_routes() {
        let d = decide("Buy seeds for gardening this weekend", &sample());
        assert_eq!(d.owner.as_deref(), Some("dossiers/gardening"));
        assert_eq!(d.matches.len(), 1);
        assert_eq!(d.matches[0].field, Field::Slug);
        assert!(d.reason.contains("dossiers/gardening"), "{}", d.reason);
        assert_eq!(d.suggested, None);
    }

    #[test]
    fn nothing_named_stays_in_the_inbox() {
        let d = decide("Renew the passport", &sample());
        assert_eq!(d.owner, None);
        assert!(d.matches.is_empty());
        assert_eq!(d.suggested, None);
        assert_eq!(d.reason, "no owner named in the text");
    }

    #[test]
    fn several_named_owners_stay_in_the_inbox_with_a_suggestion() {
        let d = decide("Ask Alex Example (Lex) about the gardening plan", &sample());
        assert_eq!(d.owner, None);
        assert_eq!(
            d.suggested.as_deref(),
            Some("contacts/people/alex-example"),
            "two names beat one"
        );
        assert!(d.reason.contains("several owners"), "{}", d.reason);
        let owners: Vec<&str> = d.matches.iter().map(|m| m.owner.as_str()).collect();
        assert_eq!(
            owners,
            [
                "contacts/people/alex-example",
                "contacts/people/alex-example",
                "dossiers/gardening"
            ]
        );
    }

    #[test]
    fn a_name_inside_a_longer_name_of_another_owner_does_not_count() {
        let owners = vec![
            owner("dossiers/garden", "# Garden\n"),
            owner("dossiers/garden-party", "# Garden party\n"),
        ];
        let d = decide("Plan the garden party", &owners);
        assert_eq!(d.owner.as_deref(), Some("dossiers/garden-party"));
        assert!(d.matches.iter().all(|m| m.owner == "dossiers/garden-party"));
        // On its own the shorter name still counts.
        let d = decide("Water the garden", &owners);
        assert_eq!(d.owner.as_deref(), Some("dossiers/garden"));
        // Both, at different places: two owners.
        let d = decide("Garden first, then the garden party", &owners);
        assert_eq!(d.owner, None);
        assert_eq!(d.suggested.as_deref(), Some("dossiers/garden-party"));
    }

    #[test]
    fn case_and_accents_do_not_matter() {
        let d = decide("Lunch at CAFE SOCIETE", &sample());
        assert_eq!(d.owner.as_deref(), Some("dossiers/cafe"));
        // Decomposed accents too.
        let d = decide("Lunch at Cafe\u{301}", &sample());
        assert_eq!(d.owner.as_deref(), Some("dossiers/cafe"));
    }

    #[test]
    fn aliases_names_and_route_keywords_route() {
        let d = decide("Call lex tomorrow", &sample());
        assert_eq!(d.owner.as_deref(), Some("contacts/people/alex-example"));
        assert_eq!(d.matches[0].field, Field::Alias);
        let d = decide("Invitations for the Summer Party", &sample());
        assert_eq!(d.owner.as_deref(), Some("dossiers/garden-party"));
        assert_eq!(d.matches[0].field, Field::Keyword);
        // The slug with hyphens as spaces, and a possessive.
        let d = decide("Alex Example's birthday", &sample());
        assert_eq!(d.owner.as_deref(), Some("contacts/people/alex-example"));
        assert_eq!(d.matches.len(), 1, "slug, title and name are one match");
    }

    #[test]
    fn only_whole_words_count() {
        let d = decide("Animeren van de video", &sample());
        assert_eq!(d.owner, None, "anime is no match in animeren");
        let d = decide("Gardenings", &sample());
        assert_eq!(d.owner, None);
        let d = decide("New anime season", &sample());
        assert_eq!(d.owner.as_deref(), Some("dossiers/anime"));
    }

    #[test]
    fn very_short_names_are_ignored() {
        let owners = vec![owner("dossiers/x", "---\naliases: [a]\n---\n# X\n")];
        assert_eq!(decide("a x b", &owners).owner, None);
        // A one-word name needs three letters: `ai` never routes alone.
        let owners = vec![
            owner("dossiers/ai", "---\naliases: [ML]\n---\n# AI\n"),
            owner("dossiers/ai-tools", "# AI tools\n"),
            owner("dossiers/tea", "# Tea\n"),
        ];
        let d = decide("ask the ai about ml", &owners);
        assert_eq!((d.owner, d.matches.len()), (None, 0));
        // Several words are not affected, a three-letter slug still routes.
        let d = decide("compare ai tools", &owners);
        assert_eq!(d.owner.as_deref(), Some("dossiers/ai-tools"));
        assert_eq!(
            decide("green tea", &owners).owner.as_deref(),
            Some("dossiers/tea")
        );
    }

    #[test]
    fn route_false_only_suggests() {
        let owners = vec![
            owner(
                "dossiers/gardening",
                "---\nroute: false\n---\n# Gardening\n",
            ),
            owner("dossiers/anime", "# Anime\n"),
        ];
        assert!(!owners[0].routable && owners[1].routable);
        let d = decide("gardening tools", &owners);
        assert_eq!(d.owner, None);
        assert_eq!(d.suggested.as_deref(), Some("dossiers/gardening"));
        assert!(d.reason.contains("route: false"), "{}", d.reason);
        let d = decide("gardening anime", &owners);
        assert_eq!(d.owner, None);
    }

    #[test]
    fn urls_mail_and_code_do_not_name_owners() {
        let owners = vec![
            owner("dossiers/mail", "# Mail\n"),
            owner("dossiers/garden-party", "# Garden party\n"),
        ];
        for text in [
            "read https://x.example/mail later",
            "<https://x.example/mail>",
            "write to mail@x.example",
            "run `mail --check` now",
            "run ``mail ` x`` now",
            "garden https://x.example party",
            "garden `x` party",
        ] {
            let d = decide(text, &owners);
            assert_eq!((d.owner, d.matches.len()), (None, 0), "{text}");
        }
        assert_eq!(
            decide("see [[mail]]", &owners).owner.as_deref(),
            Some("dossiers/mail")
        );
        assert_eq!(
            decide("an open `mail tick", &owners).owner.as_deref(),
            Some("dossiers/mail")
        );
    }

    #[test]
    fn heading_skips_code_fences() {
        let text = "---\na: b\n---\n```\n# not this\n```\n~~~md\n# nor this\n~~~\n# Real title\n# Second\n";
        assert_eq!(heading(text).as_deref(), Some("Real title"));
        assert_eq!(heading("```\n# inside\n"), None);
    }

    #[test]
    fn full_text_hits_only_suggest() {
        let owners = sample();
        let mut d = decide("Renew the passport", &owners);
        d.suggest_from_hits(
            &owners,
            [
                "inbox/20261201-x/20261201-x.md",
                "dossiers/anime/20261130-y/20261130-y.md",
            ],
        );
        assert_eq!(d.owner, None);
        assert_eq!(d.suggested.as_deref(), Some("dossiers/anime"));
        assert!(d.reason.contains("full-text"), "{}", d.reason);
        // A routed capture keeps its owner and gets no suggestion.
        let mut d = decide("anime", &owners);
        d.suggest_from_hits(&owners, ["dossiers/gardening/gardening.md"]);
        assert_eq!(d.owner.as_deref(), Some("dossiers/anime"));
        assert_eq!(d.suggested, None);
    }

    #[test]
    fn owners_come_from_dossiers_and_contacts() {
        let p = Profile::default();
        let entries: Vec<Entry> = [
            "dossiers/dossiers.md",
            "dossiers/gardening/gardening.md",
            "dossiers/gardening/20261201-x/20261201-x.md",
            "contacts/people/people.md",
            "contacts/people/alex-example/alex-example.md",
            "inbox/inbox.md",
            "notes/loose.md",
        ]
        .iter()
        .map(|p| Entry {
            path: p.to_string(),
            kind: EntryKind::File,
        })
        .collect();
        assert_eq!(
            owner_folders(&p, &entries),
            [
                "contacts/people",
                "contacts/people/alex-example",
                "dossiers/gardening"
            ]
        );
        let all = owners(&p, &entries, |path| {
            (path == "dossiers/gardening/gardening.md").then_some("# Kitchen garden\n")
        });
        let folders: Vec<&str> = all.iter().map(|o| o.folder.as_str()).collect();
        assert_eq!(
            folders,
            ["contacts/people/alex-example", "dossiers/gardening"],
            "a group of owners is no routing target"
        );
        assert_eq!(
            all[1].names[1],
            (Field::Title, "Kitchen garden".to_string())
        );
        assert_eq!(all[0].names.len(), 1, "an unread wiki keeps its slug");
    }
}
