//! `event-sections`: above its Activity section an event holds only the
//! `##` sections the profile lists (`activity.event_sections`). The fix
//! turns every other section into a bubble on the note's date, so nothing
//! of it is lost and it takes its place in the timeline.

use std::collections::BTreeSet;

use super::folders::dated;
use super::notes::{is_section_heading, prose_lines};
use super::{Finding, Snapshot, finding};
use crate::activity::{Bubble, Provenance, Speaker, render_bubble_with, render_day_header};
use crate::date::{Date, DateTime, Time};
use crate::frontmatter;
use crate::profile::Profile;
use crate::writeset::{Change, WriteSet};

pub const RULE: &str = "event-sections";

/// The `[[note#Heading]]` links of the snapshot, as (note name, heading),
/// both lowercase. A fix that removes a linked heading would break them.
pub(super) fn heading_links(snapshot: &Snapshot) -> BTreeSet<(String, String)> {
    let mut out = BTreeSet::new();
    for (path, text) in &snapshot.notes {
        let own = stem(path);
        let mut add = |target: &str, headings: &str| {
            let note = if target.trim().is_empty() {
                own.clone()
            } else {
                stem(target.trim())
            };
            for heading in headings.split('#') {
                out.insert((note.clone(), anchor(heading)));
            }
        };
        // Wikilinks and embeds; a table writes the alias pipe as `\|`.
        let mut rest = text.as_str();
        while let Some(at) = rest.find("[[") {
            rest = &rest[at + 2..];
            let Some(end) = rest.find("]]") else { break };
            let inner = rest[..end].split('|').next().unwrap_or("");
            let inner = inner.strip_suffix('\\').unwrap_or(inner);
            rest = &rest[end + 2..];
            if let Some((target, headings)) = inner.split_once('#') {
                add(target, headings);
            }
        }
        // Markdown links: `[text](path.md#Heading)`, percent-encoded.
        let mut rest = text.as_str();
        while let Some(at) = rest.find("](") {
            rest = &rest[at + 2..];
            let Some(end) = rest.find(')') else { break };
            let inner = rest[..end]
                .trim()
                .trim_start_matches('<')
                .trim_end_matches('>');
            rest = &rest[end + 1..];
            if inner.contains("://") {
                continue;
            }
            if let Some((target, headings)) = inner.split_once('#') {
                add(&percent_decode(target), &percent_decode(headings));
            }
        }
    }
    out
}

/// A link anchor the way Obsidian matches it: block ids as they are,
/// headings without the characters a link cannot hold, spaces collapsed,
/// lowercase.
fn anchor(text: &str) -> String {
    let text = text.trim();
    if text.starts_with('^') {
        return text.to_lowercase();
    }
    text.replace([':', '#', '|', '^', '[', ']', '%', '\\'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Whether a line leaves a comment open: what remains after removing
/// the `<!-- -->` and `%% %%` pairs closed on it still holds a marker.
fn open_comment(line: &str) -> bool {
    let mut rest = line.to_string();
    for (open, close) in [("<!--", "-->"), ("%%", "%%")] {
        while let Some(a) = rest.find(open) {
            let Some(b) = rest[a + open.len()..].find(close) else {
                break;
            };
            rest.replace_range(a..a + open.len() + b + close.len(), "");
        }
    }
    rest.contains("<!--") || rest.contains("-->") || rest.contains("%%")
}

/// `Two%20Words` → `Two Words`; anything malformed stays as it is.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// "a/b/Note.md" → "note".
fn stem(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_suffix(".md").unwrap_or(name).to_lowercase()
}

/// A heading's name without closing hashes: `## Notes ##` → `Notes`.
fn section_name(rest: &str) -> &str {
    let name = rest.trim();
    let bare = name.trim_end_matches('#');
    if bare.len() < name.len() && (bare.is_empty() || bare.ends_with(' ')) {
        bare.trim_end()
    } else {
        name
    }
}

/// Report the sections above Activity that the profile does not allow in
/// the event at `path`. A note without an Activity section is left to the
/// other rules.
pub(super) fn check_note(
    profile: &Profile,
    path: &str,
    text: &str,
    linked: &BTreeSet<(String, String)>,
    out: &mut Vec<Finding>,
) {
    let heading = format!("## {}", profile.activity.heading);
    let lines = prose_lines(text);
    let Some(act) = lines.iter().position(|(_, l)| l.trim_end() == heading) else {
        return;
    };
    // The `##` headings above Activity, as (index in `lines`, name).
    let sections: Vec<(usize, &str)> = lines[..act]
        .iter()
        .enumerate()
        .filter_map(|(i, (_, l))| l.strip_prefix("## ").map(|rest| (i, section_name(rest))))
        .collect();
    let allowed = &profile.activity.event_sections;
    let extra: Vec<(usize, &str)> = sections
        .iter()
        .filter(|(_, name)| !allowed.iter().any(|a| a == name))
        .copied()
        .collect();
    let Some(&(first, _)) = extra.first() else {
        return;
    };
    let quoted = |names: &mut dyn Iterator<Item = &str>| {
        names
            .map(|n| format!("\"{n}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let message = format!(
        "{} above {}: an event holds only {} there.",
        quoted(&mut extra.iter().map(|(_, n)| *n)),
        profile.activity.heading,
        if allowed.is_empty() {
            "bubbles".to_string()
        } else {
            quoted(&mut allowed.iter().map(String::as_str))
        }
    );
    // A heading other notes link to stays until those links are changed.
    // The note answers to its name and its aliases.
    let mut names = vec![stem(path)];
    for key in ["aliases", "alias"] {
        names.extend(
            frontmatter::list(text, key)
                .unwrap_or_default()
                .iter()
                .map(|a| a.trim().to_lowercase()),
        );
    }
    let is_linked = |anchor_text: &str| {
        let a = anchor(anchor_text);
        names
            .iter()
            .any(|n| linked.contains(&(n.clone(), a.clone())))
    };
    let fix = (!extra.iter().any(|(_, name)| is_linked(name)))
        .then(|| {
            plan(
                profile,
                path,
                text,
                &Layout {
                    lines: &lines,
                    act,
                    sections: &sections,
                    extra: &extra,
                },
                &is_linked,
            )
        })
        .flatten()
        .map(|after| {
            WriteSet::single(Change::Replace {
                path: path.to_string(),
                before: text.to_string(),
                after,
            })
        });
    out.extend(finding(
        profile,
        RULE,
        path,
        Some(lines[first].0),
        message,
        fix,
    ));
}

/// The date the bubbles get: `event_date`, else `created`, else the date in
/// the note's name. Never today: a section belongs to the event's day.
fn note_date(path: &str, text: &str) -> Option<Date> {
    let field = |key: &str| {
        let value = frontmatter::get(text, key)?;
        let day = value.get(..10)?;
        let rest = &value[10..];
        if rest.starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        Date::parse(day).ok()
    };
    field("event_date")
        .or_else(|| field("created"))
        .or_else(|| {
            let name = path.strip_suffix(".md")?.rsplit('/').next()?;
            let (d, _) = dated(name)?;
            Date::parse(&format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..])).ok()
        })
}

/// Where the sections sit in a note's prose lines.
#[derive(Clone, Copy)]
struct Layout<'a> {
    lines: &'a [(usize, &'a str)],
    /// Index of the Activity heading in `lines`.
    act: usize,
    /// The `##` headings above Activity, as (index in `lines`, name).
    sections: &'a [(usize, &'a str)],
    /// The sections the profile does not allow.
    extra: &'a [(usize, &'a str)],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// Right after the day header at this line: the day already exists.
    After(usize),
    /// A new day before the header at this line, the first later day.
    Before(usize),
    /// A new day at the end of the note.
    End,
}

/// The note with each extra section moved into a bubble of the profile's
/// author, with an unknown time (`—`), under the day of [`note_date`]. The
/// bubble opens with the section's heading in bold and holds its text as
/// written. `None` (report only) when the note has no date, Activity is not
/// the last section, a comment is open above Activity, a section holds a
/// callout start without its `>`, a `#` heading or a day or message callout
/// of its own, a day header has no readable date or a bubble cannot be
/// written.
fn plan(
    profile: &Profile,
    path: &str,
    text: &str,
    layout: &Layout,
    is_linked: &dyn Fn(&str) -> bool,
) -> Option<String> {
    let Layout {
        lines,
        act,
        sections,
        extra,
    } = *layout;
    if lines[act + 1..].iter().any(|(_, l)| is_section_heading(l)) {
        return None;
    }
    let date = note_date(path, text)?;
    let chunks: Vec<&str> = text.split_inclusive('\n').collect();
    let bare = |i: usize| chunks[i].trim_end_matches(['\n', '\r']);
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let callout_head = |line: &str| {
        let t = line.trim_start_matches(|c: char| c == '>' || c.is_whitespace());
        [
            &profile.activity.day_callout,
            &profile.activity.message_callout,
        ]
        .iter()
        .any(|name| t.starts_with(&format!("[!{name}|")))
    };
    // Zero-based raw line of the Activity heading.
    let act_raw = lines[act].0 - 1;
    // A comment over more than one line may span a section or hide the
    // day the bubbles go to; one closed on its own line is harmless.
    if text.lines().any(open_comment) {
        return None;
    }
    let at = DateTime {
        date,
        time: Time { hour: 0, minute: 0 },
    };
    let provenance = Provenance {
        time_unknown: true,
        invocation: None,
    };
    let mut removed = vec![false; chunks.len()];
    let mut bubbles = Vec::new();
    for &(i, name) in extra {
        let start = lines[i].0 - 1;
        // A section ends at the next `##` heading above Activity.
        let end = sections
            .iter()
            .find(|(j, _)| *j > i)
            .map_or(act_raw, |(j, _)| lines[*j].0 - 1);
        let body: Vec<&str> = (start + 1..end).map(bare).collect();
        // A bare `[!` line would open a callout inside the bubble; a `#`
        // or setext title would leave the note's structure; a linked
        // sub-heading or block id would lose its link.
        let prose: Vec<&str> = lines[i + 1..]
            .iter()
            .take_while(|(n, _)| *n - 1 < end)
            .map(|(_, l)| l.trim_end_matches('\r'))
            .collect();
        if body
            .iter()
            .any(|l| callout_head(l) || l.trim_start().starts_with("[!"))
        {
            return None;
        }
        let mut previous = "";
        for &line in &prose {
            let indent = line.len() - line.trim_start_matches(' ').len();
            let t = line.trim_start_matches(' ');
            if indent <= 3 {
                let hashes = t.len() - t.trim_start_matches('#').len();
                let after = &t[hashes..];
                if (1..=6).contains(&hashes)
                    && (after.is_empty() || after.starts_with([' ', '\t']))
                    && (hashes <= 2 || is_linked(section_name(after)))
                {
                    return None;
                }
                let underline = t.trim_end();
                if !previous.trim().is_empty()
                    && !underline.is_empty()
                    && (underline.chars().all(|c| c == '=') || underline.chars().all(|c| c == '-'))
                {
                    return None;
                }
            }
            if let Some(id) = line
                .split_whitespace()
                .last()
                .filter(|w| w.starts_with('^') && w.len() > 1)
                && is_linked(id)
            {
                return None;
            }
            previous = line;
        }
        if let Some(from) = body.iter().position(|l| !l.trim().is_empty()) {
            let to = body.iter().rposition(|l| !l.trim().is_empty())?;
            let text = format!("**{name}**\n\n{}", body[from..=to].join("\n"));
            let bubble = Bubble {
                at,
                speaker: Speaker::Human,
                author: &profile.author,
                source: "Note to Bubbles",
                text: &text,
            };
            bubbles.push(render_bubble_with(profile, &bubble, &provenance).ok()?);
        }
        removed[start..end].iter_mut().for_each(|r| *r = true);
    }
    let day_prefix = format!("> [!{}|", profile.activity.day_callout);
    // Day headers outside code fences, by zero-based raw line.
    let mut days = Vec::new();
    for &(n, line) in &lines[act + 1..] {
        if let Some(rest) = line.trim_end_matches('\r').strip_prefix(&day_prefix) {
            let (value, _) = rest.split_once(']')?;
            days.push((n - 1, Date::parse(value).ok()?));
        }
    }
    let place = if bubbles.is_empty() {
        None
    } else if let Some(&(k, _)) = days.iter().find(|(_, d)| *d == date) {
        Some(Place::After(k))
    } else if let Some(&(k, _)) = days.iter().find(|(_, d)| *d > date) {
        Some(Place::Before(k))
    } else {
        Some(Place::End)
    };
    let block = bubbles
        .iter()
        .map(|b| b.replace('\n', newline))
        .collect::<Vec<_>>()
        .join(&format!("{newline}{newline}"));
    let header = render_day_header(profile, date);
    // A new day needs a blank line before it, or it joins a callout.
    let gap = |out: &mut String| {
        let blank = out.is_empty()
            || out.ends_with("\n\n")
            || out.ends_with("\r\n\r\n")
            || !out.ends_with('\n');
        if !blank {
            out.push_str(newline);
        }
    };
    let mut out = String::with_capacity(text.len() + block.len() + 64);
    for (k, chunk) in chunks.iter().enumerate() {
        if place == Some(Place::Before(k)) {
            gap(&mut out);
            out.push_str(&format!(
                "{header}{newline}{newline}{block}{newline}{newline}"
            ));
        }
        if !removed[k] {
            out.push_str(chunk);
        }
        if place == Some(Place::After(k)) {
            if !chunk.ends_with('\n') {
                out.push_str(newline);
            }
            out.push_str(newline);
            out.push_str(&block);
            out.push_str(newline);
            if chunks.get(k + 1).is_some_and(|c| !c.trim().is_empty()) {
                out.push_str(newline);
            }
        }
    }
    if place == Some(Place::End) {
        let kept = out.trim_end_matches(['\n', '\r']).len();
        out.truncate(kept);
        out.push_str(&format!(
            "{newline}{newline}{header}{newline}{newline}{block}{newline}"
        ));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::folders::test_day;
    use crate::rules::{Entry, EntryKind, Snapshot};

    const PATH: &str = "e/20261112-x/20261112-x.md";

    fn run_with(profile: &Profile, note: &str) -> Vec<Finding> {
        run_notes(profile, note, &[])
    }

    fn run_notes(profile: &Profile, note: &str, others: &[(&str, &str)]) -> Vec<Finding> {
        let mut notes: std::collections::BTreeMap<String, String> =
            [(PATH.to_string(), note.to_string())].into();
        let mut entries = vec![Entry {
            path: PATH.into(),
            kind: EntryKind::File,
        }];
        for (path, text) in others {
            notes.insert(path.to_string(), text.to_string());
            entries.push(Entry {
                path: path.to_string(),
                kind: EntryKind::File,
            });
        }
        let snapshot = Snapshot {
            entries,
            notes: notes.into_iter().collect(),
            today: test_day(),
            time: Some(Time {
                hour: 9,
                minute: 30,
            }),
            base: None,
            snippets: Default::default(),
            bases: Default::default(),
            peers: Default::default(),
        };
        crate::rules::check_all(profile, &snapshot)
            .into_iter()
            .filter(|f| f.rule == RULE)
            .collect()
    }

    fn run(note: &str) -> Vec<Finding> {
        run_with(&Profile::default(), note)
    }

    fn apply(f: &Finding) -> String {
        match &f.fix.as_ref().expect("a fix").changes[0] {
            Change::Replace { after, .. } => after.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn bubble(heading: &str, body: &str) -> String {
        let quoted: Vec<String> = body
            .lines()
            .map(|l| {
                if l.is_empty() {
                    ">".to_string()
                } else {
                    format!("> {l}")
                }
            })
            .collect();
        let author = Profile::default().author;
        format!(
            "> [!activity-message|human] {author}\n> **{heading}**\n>\n{}\n>\n> *— · {author} · Note to Bubbles*",
            quoted.join("\n")
        )
    }

    const OLD_DAY: &str = "> [!activity-day|2026-11-12] Thursday 12 November 2026";
    const LATER_DAY: &str = "> [!activity-day|2026-12-03] 2026-12-03";
    const LATER_BUBBLE: &str = "> [!activity-message|agent] Bot\n> Task.\n>\n> *— · Bot · Mail*";

    #[test]
    fn allowed_sections_pass() {
        let note = "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Context\n\nWhy.\n\n## Activity\n";
        assert!(run(note).is_empty());
    }

    #[test]
    fn extra_section_moves_before_a_later_day() {
        let note = format!(
            "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Context\n\nWhy.\n\n## Result\n\nPaid.\n\n| a | b |\n| - | - |\n\n## Activity\n\n{LATER_DAY}\n\n{LATER_BUBBLE}\n"
        );
        let found = run(&note);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].line, Some(11));
        assert!(
            found[0].message.contains("\"Result\""),
            "{}",
            found[0].message
        );
        let after = apply(&found[0]);
        let moved = bubble("Result", "Paid.\n\n| a | b |\n| - | - |");
        assert_eq!(
            after,
            format!(
                "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Context\n\nWhy.\n\n## Activity\n\n{OLD_DAY}\n\n{moved}\n\n{LATER_DAY}\n\n{LATER_BUBBLE}\n"
            )
        );
        assert!(run(&after).is_empty(), "{after}");
    }

    #[test]
    fn same_day_goes_on_top_of_that_day() {
        let note = format!(
            "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## A\n\nOne.\n\n## B\n\nTwo.\n\n## Activity\n\n{OLD_DAY}\n\n{LATER_BUBBLE}\n"
        );
        let after = apply(&run(&note)[0]);
        let (a, b) = (bubble("A", "One."), bubble("B", "Two."));
        assert_eq!(
            after,
            format!(
                "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Activity\n\n{OLD_DAY}\n\n{a}\n\n{b}\n\n{LATER_BUBBLE}\n"
            )
        );
    }

    #[test]
    fn no_later_day_appends_a_day_and_created_is_the_fallback() {
        let note =
            "---\ncreated: 2026-11-12\n---\n\n# X\n\n## Notes\n\nSome text.\n\n## Activity\n";
        let after = apply(&run(note)[0]);
        let moved = bubble("Notes", "Some text.");
        assert_eq!(
            after,
            format!(
                "---\ncreated: 2026-11-12\n---\n\n# X\n\n## Activity\n\n{OLD_DAY}\n\n{moved}\n"
            )
        );
    }

    #[test]
    fn the_name_gives_the_date_when_frontmatter_has_none() {
        let note = "# X\n\n## Notes\n\nSome text.\n\n## Activity\n";
        let after = apply(&run(note)[0]);
        assert!(after.contains(OLD_DAY), "{after}");
    }

    #[test]
    fn an_empty_section_is_only_removed() {
        let note = "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Empty\n\n## Activity\n\nx\n";
        let after = apply(&run(note)[0]);
        assert_eq!(
            after,
            "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Activity\n\nx\n"
        );
    }

    #[test]
    fn crlf_is_kept() {
        let note = "---\r\nevent_date: 2026-11-12\r\n---\r\n\r\n# X\r\n\r\n## Notes\r\n\r\nText.\r\n\r\n## Activity\r\n";
        let after = apply(&run(note)[0]);
        assert!(!after.replace("\r\n", "").contains('\n'), "{after:?}");
        assert!(after.contains("> **Notes**\r\n"), "{after:?}");
    }

    #[test]
    fn risky_notes_are_reported_without_a_fix() {
        // A section that holds a bubble of its own.
        let note = format!(
            "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Old\n\n{LATER_BUBBLE}\n\n## Activity\n"
        );
        assert!(run(&note)[0].fix.is_none());
        // Activity is not the last section.
        let note =
            "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Old\n\nx\n\n## Activity\n\n## After\n";
        assert!(run(note)[0].fix.is_none());
        // An unreadable day header.
        let note = "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Old\n\nx\n\n## Activity\n\n> [!activity-day|soon] Soon\n";
        assert!(run(note)[0].fix.is_none());
    }

    #[test]
    fn headings_in_code_and_non_events_are_left_alone() {
        let note = "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Context\n\n```\n## Not a section\n```\n\n## Activity\n";
        assert!(run(note).is_empty());
        let mut profile = Profile::default();
        profile.activity.event_sections = vec!["Context".into(), "Broncontext".into()];
        let note =
            "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Broncontext\n\nBron.\n\n## Activity\n";
        assert!(run_with(&profile, note).is_empty());
    }

    #[test]
    fn more_risky_notes_are_reported_without_a_fix() {
        let base = |extra: &str, activity: &str| {
            format!(
                "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Context\n\n[[#Result]] x\n\n## Result\n\n{extra}\n\n## Activity\n{activity}"
            )
        };
        // A heading the note itself links to.
        assert!(run(&base("Paid.", ""))[0].fix.is_none());
        let unlinked =
            |extra: &str, activity: &str| base(extra, activity).replace("[[#Result]] ", "");
        assert!(run(&unlinked("Paid.", ""))[0].fix.is_some());
        // A bare callout start, a comment, a `#` title.
        for body in [
            "[!note] Hi",
            "<!-- open\n\nshut -->",
            "%%\nhidden\n%%",
            "# Title",
        ] {
            assert!(run(&unlinked(body, ""))[0].fix.is_none(), "{body}");
        }
    }

    #[test]
    fn links_from_other_notes_count() {
        let snapshot = Snapshot {
            entries: Vec::new(),
            notes: [(
                "a/Other.md".to_string(),
                "See [[20261112-x#Result|here]] and [[x/Y.md#One#Two]].".to_string(),
            )]
            .into(),
            today: test_day(),
            time: None,
            base: None,
            snippets: Default::default(),
            bases: Default::default(),
            peers: Default::default(),
        };
        let links = heading_links(&snapshot);
        assert!(links.contains(&("20261112-x".into(), "result".into())));
        assert!(links.contains(&("y".into(), "one".into())));
        assert!(links.contains(&("y".into(), "two".into())));
    }

    #[test]
    fn closing_hashes_and_fenced_day_headers() {
        let note =
            "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Context ##\n\nWhy.\n\n## Activity\n";
        assert!(run(note).is_empty());
        // A day header inside a code fence is no day: the bubble gets its own.
        let note = "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Notes\n\nText.\n\n## Activity\n\n```\n> [!activity-day|2026-12-03] x\n```\n";
        let after = apply(&run(note)[0]);
        let fence = after.find("```").unwrap();
        assert!(after.find(OLD_DAY).unwrap() > fence, "{after}");
    }

    #[test]
    fn every_link_form_to_a_removed_heading_keeps_the_section() {
        let note = "---\naliases: [Payday]\nevent_date: 2026-11-12\n---\n\n# X\n\n## Q: result\n\n### Sub\n\nPaid. ^abc\n\n## Activity\n";
        let p = Profile::default();
        assert!(run_notes(&p, note, &[])[0].fix.is_some());
        for link in [
            "| [[20261112-x#Q result\\|r]] |",
            "[r](20261112-x.md#Q%20result)",
            "[r](e/20261112-x/20261112-x.md#Q%20result)",
            "[[Payday#Q result]]",
            "[[20261112-x#Sub]]",
            "[[20261112-x#^abc]]",
        ] {
            let found = run_notes(&p, note, &[("o/Other.md", link)]);
            assert!(found[0].fix.is_none(), "{link}");
        }
    }

    #[test]
    fn hidden_titles_and_comments_anywhere_keep_the_note() {
        let base = |body: &str, activity: &str| {
            format!(
                "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Notes\n\n{body}\n\n## Activity\n{activity}"
            )
        };
        for body in ["  # Indented", "Title\n=====", "Title\n---"] {
            assert!(run(&base(body, ""))[0].fix.is_none(), "{body}");
        }
        assert!(
            run(&base("x", &format!("\n%%\n{OLD_DAY}\n%%\n")))[0]
                .fix
                .is_none()
        );
        // A comment closed on its own line is fine.
        assert!(
            run(&base("x <!-- meta --> y %% note %%", ""))[0]
                .fix
                .is_some()
        );
        // An unlinked sub-heading moves along.
        assert!(run(&base("### Sub\n\nx", ""))[0].fix.is_some());
    }

    #[test]
    fn closing_hashes_leave_the_bubble_title_bare() {
        let note =
            "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Notes ##\n\nText.\n\n## Activity\n";
        let after = apply(&run(note)[0]);
        assert!(after.contains("> **Notes**\n"), "{after}");
    }
}
