//! Note rules: the Activity section and link style.
//!
//! - `activity-not-last`: a `#` or `##` heading follows the Activity section.
//!   The fix moves everything from that heading to the end of the note, as
//!   it is, above the Activity heading; not when that part holds an open
//!   code fence or comment, or another Activity heading. In an event the
//!   sections become bubbles where they stand, below the bubbles there.
//! - `bubble-malformed`: callouts glued to the quote above them (Obsidian
//!   merges them), bubbles without a footer or before the first day header,
//!   and day headers out of order.
//! - `loose-activity-text`: text in the Activity section outside a bubble,
//!   and in an event also text above it (or in an event without one); the
//!   fix wraps it into bubbles, as Note to Bubbles does.
//! - `link-style`: wikilinks with an alias (unless `links.aliases` is
//!   `keep`), or with a folder path where the name alone is unique; and Markdown links (`[x](a.md)`) that point to
//!   no file or folder.

use std::collections::{BTreeMap, BTreeSet};

use super::layout::{LOCATIONS, NoteKind, note_kind};
use super::{EntryKind, Finding, Snapshot, callout_lines, finding, is_skipped};
use crate::date::{Date, DateTime, Time};
use crate::links::{Fences, LinkIndex, rewrite_links};
use crate::markdown_links::{PathIndex, markdown_links, resolve};
use crate::profile::{AliasMode, Profile, RuleMode};
use crate::to_bubbles::{Request, note_to_bubbles};
use crate::writeset::{Change, WriteSet};

pub const ACTIVITY: &str = "activity-not-last";
pub const BUBBLE: &str = "bubble-malformed";
pub const LINKS: &str = "link-style";
pub const LOOSE: &str = "loose-activity-text";

pub fn check(profile: &Profile, snapshot: &Snapshot) -> Vec<Finding> {
    let files = || {
        snapshot
            .entries
            .iter()
            .filter(|e| e.kind == EntryKind::File)
            .map(|e| e.path.as_str())
    };
    let index = LinkIndex::new(files());
    // Markdown links may name a folder too.
    let paths = PathIndex::new(snapshot.entries.iter().map(|e| e.path.as_str()));
    let system = profile.folders.system.trim_matches('/');
    let linked = super::event_sections::heading_links(snapshot);
    let mut out = Vec::new();
    for (path, text) in &snapshot.notes {
        if is_skipped(path, &profile.folders.ignore)
            || path.starts_with(&format!("{system}/"))
            || !path.ends_with(".md")
        {
            continue;
        }
        let at = snapshot.time.map(|time| DateTime {
            date: snapshot.today,
            time,
        });
        let event = note_kind(profile, path) == Some(NoteKind::Event);
        activity(profile, path, text, at, event.then_some(&linked), &mut out);
        if event {
            event_loose(profile, path, text, at, &mut out);
            let ctx = super::event_sections::LinkContext {
                time: snapshot.time,
                linked: &linked,
                notes: &snapshot.notes,
                index: &index,
                paths: &paths,
            };
            super::event_sections::check_note(profile, path, text, &ctx, &mut out);
        }
        links(profile, path, text, &index, &mut out);
        broken_markdown_links(profile, path, text, &paths, &index, &mut out);
    }
    out
}

/// Markdown links to a file or folder that is not there. A path into a
/// hidden folder is not listed, so it is never reported.
fn broken_markdown_links(
    profile: &Profile,
    path: &str,
    text: &str,
    paths: &PathIndex<'_>,
    index: &LinkIndex<'_>,
    out: &mut Vec<Finding>,
) {
    let broken: Vec<String> = markdown_links(text)
        .iter()
        .filter_map(|link| {
            let (target, _) = link.target()?;
            let hidden = target
                .split('/')
                .any(|p| p.starts_with('.') && p != "." && p != "..");
            (!hidden && resolve(paths, index, path, &target).is_none())
                .then(|| format!("line {}: {}", link.line, link.dest))
        })
        .collect();
    if broken.is_empty() {
        return;
    }
    // One finding per note, without a line, so its id differs from the
    // style finding's.
    out.extend(finding(
        profile,
        LINKS,
        path,
        None,
        format!(
            "{} Markdown {} to nothing: {}.",
            broken.len(),
            if broken.len() == 1 {
                "link points"
            } else {
                "links point"
            },
            broken.join(", ")
        ),
        None,
    ));
}

/// Lines outside front matter and code fences, as (line number, text).
pub(super) fn prose_lines(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut fences = Fences::default();
    let mut front_matter = false;
    for (index, line) in text.lines().enumerate() {
        if index == 0 && line.trim_end() == "---" {
            front_matter = true;
            continue;
        }
        if front_matter {
            if line.trim_end() == "---" {
                front_matter = false;
            }
            continue;
        }
        if !fences.is_code(line) {
            out.push((index + 1, line));
        }
    }
    out
}

/// `#` and `##` headings end the Activity section, as in `add_bubble`.
pub(super) fn is_section_heading(line: &str) -> bool {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    (hashes == 1 || hashes == 2) && line.as_bytes().get(hashes) == Some(&b' ')
}

pub(super) fn is_footer(line: &str) -> bool {
    line.trim_end()
        .strip_prefix("> *")
        .and_then(|rest| rest.strip_suffix('*'))
        .is_some_and(|inner| inner.split(" · ").count() == 3)
}

/// `text` with the lines from `tail` (1-based, a heading after Activity) to
/// the end moved above the Activity heading on line `start`. `None` when
/// that part leaves a code fence or comment open, or holds `heading` again;
/// in an event also when it holds a `#` heading, since everything above the
/// first `##` heading there counts as loose activity text.
fn activity_last(
    text: &str,
    start: usize,
    tail: usize,
    heading: &str,
    event: bool,
) -> Option<String> {
    let raw: Vec<&str> = text.split_inclusive('\n').collect();
    if start == 0 || tail <= start || tail > raw.len() {
        return None;
    }
    let (before, rest) = raw.split_at(start - 1);
    let (section, moved) = rest.split_at(tail - start);
    let moved = moved.concat();
    let mut fences = Fences::default();
    let mut tail_lines = moved.lines();
    if tail_lines.any(|l| {
        let code = fences.is_code(l);
        l.trim_end() == heading || (event && !code && l.starts_with("# "))
    }) || fences.is_code("")
        || moved.matches("%%").count() % 2 == 1
        || moved.matches("<!--").count() != moved.matches("-->").count()
    {
        return None;
    }
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = before.concat();
    let eol = ['\r', '\n'];
    out.push_str(moved.trim_end_matches(eol));
    out.push_str(nl);
    out.push_str(nl);
    out.push_str(section.concat().trim_end_matches(eol));
    out.push_str(nl);
    Some(out)
}

fn activity(
    profile: &Profile,
    path: &str,
    text: &str,
    at: Option<DateTime>,
    // The heading links of the vault when the note is an event.
    event_links: Option<&super::event_sections::HeadingLinks>,
    out: &mut Vec<Finding>,
) {
    let event = event_links.is_some();
    let heading = format!("## {}", profile.activity.heading);
    let lines = prose_lines(text);
    let Some(start) = lines.iter().position(|(_, l)| l.trim_end() == heading) else {
        return;
    };
    let rest = &lines[start + 1..];
    let end = rest
        .iter()
        .position(|(_, l)| is_section_heading(l))
        .unwrap_or(rest.len());
    if let Some((line, _)) = rest.get(end) {
        // An event's sections typed below its bubbles become bubbles there.
        let in_place = event_links.and_then(|linked| {
            super::event_sections::trailing_as_bubbles(
                profile,
                text,
                *line,
                linked,
                at.map(|at| at.time),
            )
        });
        let fix = in_place
            .or_else(|| activity_last(text, lines[start].0, *line, &heading, event))
            .map(|after| {
                WriteSet::single(Change::Replace {
                    path: path.to_string(),
                    before: text.to_string(),
                    after,
                })
            });
        out.extend(finding(
            profile,
            ACTIVITY,
            path,
            Some(*line),
            format!(
                "A heading follows {heading} on line {line}; Activity must be the last section."
            ),
            fix,
        ));
    }
    let section = &rest[..end];
    // An event's loose text is checked on the whole note (`event_loose`).
    if !event && let Some(first) = first_loose(section) {
        let to = section.last().map_or(first, |(n, _)| *n);
        loose(
            profile,
            path,
            text,
            first,
            Some((first - 1, to - 1)),
            at,
            out,
        );
    }

    let day_prefix = format!("> [!{}|", profile.activity.day_callout);
    let message_prefix = format!("> [!{}|", profile.activity.message_callout);
    let mut glued = Vec::new();
    // Problems per line, so each line gets one finding (and one id).
    let mut problems: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut last_day: Option<Date> = None;
    // Bubbles whose footer comes after lines that lost their `> `: the
    // lines to quote again (zero-based), by the bubble's line.
    let mut repairs: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    // Day headers that repeat the day before them (one-based lines).
    let mut repeats: BTreeSet<usize> = BTreeSet::new();
    // Bubbles that keep time, author and source in an older form: the note
    // with those moved into a footer line, by the bubble's line.
    let mut legacy: BTreeMap<usize, String> = BTreeMap::new();
    let raw: Vec<&str> = text.lines().collect();
    for (i, (number, line)) in section.iter().enumerate() {
        if !line.starts_with("> [!") {
            continue;
        }
        // The raw line above: a code line between two callouts glues them too.
        let quote_above = i > 0 && *number >= 2 && raw[number - 2].starts_with('>');
        if quote_above {
            glued.push(*number);
        }
        if let Some(rest) = line.strip_prefix(&day_prefix) {
            let date = rest.split_once(']').and_then(|(d, _)| Date::parse(d).ok());
            let problem = match (date, last_day) {
                (None, _) => Some("Day header has no valid YYYY-MM-DD date.".to_string()),
                (Some(d), Some(last)) if d <= last => Some(format!(
                    "Day {d} does not come after {last}; days must ascend."
                )),
                _ => None,
            };
            if date.is_some() && date == last_day {
                repeats.insert(*number);
            }
            last_day = date.or(last_day);
            if let Some(message) = problem {
                problems.entry(*number).or_default().push(message);
            }
        } else if line.starts_with(&message_prefix) {
            if last_day.is_none() {
                problems
                    .entry(*number)
                    .or_default()
                    .push("Bubble comes before the first day header.".into());
            }
            // The bubble's last line: the end of the run of quote lines,
            // stopping at the next callout. Walk the raw lines: code lines
            // inside a quoted fence are not in `section` but still belong
            // to the bubble, and a callout-looking code line starts nothing.
            let mut last = *line;
            let mut stop = raw.len();
            let mut prose = section[i + 1..].iter().peekable();
            for (index, l) in raw.iter().enumerate().skip(*number) {
                let is_prose = prose.next_if(|(n, _)| *n == index + 1).is_some();
                if !l.starts_with('>') || (is_prose && l.starts_with("> [!")) {
                    stop = index;
                    break;
                }
                // A footer-looking line inside code is no footer.
                last = if is_prose { l } else { "" };
            }
            if !is_footer(last) {
                problems
                    .entry(*number)
                    .or_default()
                    .push("Bubble has no footer line (> *time · author · source*).".into());
                if let Some(lines) = unquoted_to_footer(&raw, stop) {
                    repairs.insert(*number, lines);
                } else if let Some(after) = legacy_footer(text, number - 1, stop)
                    .or_else(|| short_footer(text, number - 1, stop, last))
                    .or_else(|| missing_footer(text, number - 1, stop))
                {
                    legacy.insert(*number, after);
                }
            }
        }
    }
    for (line, messages) in problems {
        // Quoting the lines again fixes the bubble only when the footer is
        // its one problem.
        let repeat = (messages.len() == 1 && repeats.contains(&line))
            .then(|| without_repeated_day(path, text, line));
        let fix = repeat.or_else(|| {
            repairs
                .get(&line)
                .filter(|_| messages.len() == 1)
                .map(|lines| {
                    let mut after = String::with_capacity(text.len() + lines.len() * 2);
                    for (index, chunk) in text.split_inclusive('\n').enumerate() {
                        if lines.contains(&index) {
                            after.push_str("> ");
                        }
                        after.push_str(chunk);
                    }
                    WriteSet::single(Change::Replace {
                        path: path.to_string(),
                        before: text.to_string(),
                        after,
                    })
                })
                .or_else(|| {
                    legacy
                        .get(&line)
                        .filter(|_| messages.len() == 1)
                        .map(|after| {
                            WriteSet::single(Change::Replace {
                                path: path.to_string(),
                                before: text.to_string(),
                                after: after.clone(),
                            })
                        })
                })
        });
        out.extend(finding(
            profile,
            BUBBLE,
            path,
            Some(line),
            messages.join(" "),
            fix,
        ));
    }
    if !glued.is_empty() {
        let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let mut after = String::with_capacity(text.len() + glued.len() * 2);
        for (index, chunk) in text.split_inclusive('\n').enumerate() {
            if glued.contains(&(index + 1)) {
                after.push_str(newline);
            }
            after.push_str(chunk);
        }
        let list: Vec<String> = glued.iter().map(ToString::to_string).collect();
        out.extend(finding(
            profile,
            BUBBLE,
            path,
            None,
            format!(
                "Callouts on line {} follow a quote line without a blank line; Obsidian merges them.",
                list.join(", ")
            ),
            Some(WriteSet::single(Change::Replace {
                path: path.to_string(),
                before: text.to_string(),
                after,
            })),
        ));
    }
}

/// `text` with a two-part footer completed: `*time · source*` gets the
/// header label as author, `*author · source*` (author equal to the label)
/// gets `—` for the unknown time, and `*author*` alone (equal to the label)
/// becomes `*— · author · —*`. `last` is the bubble's last prose line;
/// `None` when the footer is any other form, sits in code, is the bubble's
/// only line, or the result would still be no valid footer.
fn short_footer(text: &str, header: usize, stop: usize, last: &str) -> Option<String> {
    let chunks: Vec<&str> = text.split_inclusive('\n').collect();
    let bare = |i: usize| chunks[i].trim_end_matches(['\n', '\r']);
    let label = bare(header).split_once("] ")?.1.trim();
    let at = (header + 1..stop).rev().find(|&i| bare(i).trim() != ">")?;
    if last.is_empty() || bare(at).trim_end() != last.trim_end() {
        return None;
    }
    let inner = last.trim_end().strip_prefix("> *")?.strip_suffix('*')?;
    let parts: Vec<&str> = inner.split(" · ").map(str::trim).collect();
    // A footer with only the author names no time or source: both stay unknown.
    let (first, source) = match parts[..] {
        [first, source] => (first, source),
        [only] if only == label => (crate::zone::UNKNOWN_TIME, "—"),
        _ => return None,
    };
    let usable = |p: &str| {
        !p.is_empty()
            && !p.contains(['*', '`', '<', '>'])
            && !p.contains("{{")
            && !p.contains(" · ")
    };
    if !usable(first) || !usable(source) || !usable(label) {
        return None;
    }
    // A footer that is the bubble's only line would leave it without a body.
    if !(header + 1..at).any(|i| !matches!(bare(i).trim(), "" | ">")) {
        return None;
    }
    let clock = |p: &str| {
        p == "—"
            || (p.len() == 5
                && p.as_bytes()[2] == b':'
                && p.bytes()
                    .enumerate()
                    .all(|(i, b)| i == 2 || b.is_ascii_digit()))
    };
    let footer = if clock(first) {
        format!("> *{first} · {label} · {source}*")
    } else if first == label {
        format!("> *— · {label} · {source}*")
    } else {
        return None;
    };
    if !is_footer(&footer) {
        return None;
    }
    let newline = if chunks[at].ends_with("\r\n") {
        "\r\n"
    } else if chunks[at].ends_with('\n') {
        "\n"
    } else {
        ""
    };
    let mut after = String::with_capacity(text.len() + label.len() + 4);
    for (i, chunk) in chunks.iter().enumerate() {
        if i == at {
            after.push_str(&footer);
            after.push_str(newline);
        } else {
            after.push_str(chunk);
        }
    }
    Some(after)
}

/// The note with the time, author and source of the bubble whose header is
/// on `header` (zero-based) moved into a footer line after its last line
/// (`stop` is the first line after the bubble). Older writers kept them as
/// `<span class="activity-meta">time · source</span>` in the header, with
/// the header label as author, or as a `` > `time · author · source` `` line
/// right under the header. `None` for any other form, a missing part, or a
/// bubble that would be left without a body.
fn legacy_footer(text: &str, header: usize, stop: usize) -> Option<String> {
    let chunks: Vec<&str> = text.split_inclusive('\n').collect();
    let bare = |i: usize| chunks[i].trim_end_matches(['\n', '\r']);
    let head = bare(header);
    let mut dropped = BTreeSet::new();
    let mut new_head = None;
    let parts: Vec<&str> =
        if let Some((label, rest)) = head.split_once(" <span class=\"activity-meta\">") {
            let meta: Vec<&str> = rest.strip_suffix("</span>")?.split(" · ").collect();
            let author = label.split_once("] ")?.1;
            new_head = Some(label);
            match meta[..] {
                [time, source] => vec![time, author, source],
                _ => return None,
            }
        } else {
            if header + 1 >= stop {
                return None;
            }
            let meta = bare(header + 1).strip_prefix("> `")?.strip_suffix('`')?;
            dropped.insert(header + 1);
            if header + 2 < stop && bare(header + 2).trim_end() == ">" {
                dropped.insert(header + 2);
            }
            meta.split(" · ").collect()
        };
    let usable = |part: &&str| {
        let part = part.trim();
        !part.is_empty() && !part.contains(['*', '`', '<', '>']) && !part.contains("{{")
    };
    if parts.len() != 3 || !parts.iter().all(usable) {
        return None;
    }
    let body = (header + 1..stop).any(|i| !dropped.contains(&i) && bare(i).trim() != ">");
    if !body {
        return None;
    }
    if fence_left_open(
        (header + 1..stop)
            .filter(|i| !dropped.contains(i))
            .map(bare),
    ) {
        return None;
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let footer = format!(
        "> *{}*",
        parts
            .iter()
            .map(|p| p.trim())
            .collect::<Vec<_>>()
            .join(" · ")
    );
    if !is_footer(&footer) {
        return None;
    }
    let mut after = String::with_capacity(text.len() + footer.len() + 4);
    for (i, chunk) in chunks.iter().enumerate() {
        if dropped.contains(&i) {
            continue;
        }
        match new_head.filter(|_| i == header) {
            Some(label) => {
                after.push_str(label.trim_end());
                after.push_str(&chunk[head.len()..]);
            }
            None => after.push_str(chunk),
        }
        if i + 1 == stop {
            let ended = chunk.ends_with('\n');
            if !ended {
                after.push_str(newline);
            }
            if bare(i).trim() != ">" {
                after.push('>');
                after.push_str(newline);
            }
            after.push_str(&footer);
            if ended {
                after.push_str(newline);
            }
        }
    }
    Some(after)
}

/// Whether quoted lines leave a code fence open: a footer after them would
/// land inside the code. A fence closes on the same character, at least as
/// long, alone.
fn fence_left_open<'a>(lines: impl Iterator<Item = &'a str>) -> bool {
    let mut open: Option<(char, usize)> = None;
    for line in lines {
        let inner = line.strip_prefix('>').unwrap_or("").trim();
        let Some(mark) = inner.chars().next().filter(|c| matches!(c, '`' | '~')) else {
            continue;
        };
        let run = inner.chars().take_while(|&c| c == mark).count();
        if run < 3 || (mark == '`' && inner[run..].contains('`')) {
            continue;
        }
        match open {
            None => open = Some((mark, run)),
            Some((c, n)) if c == mark && run >= n && inner.len() == run => open = None,
            Some(_) => {}
        }
    }
    open.is_some()
}

/// The note with a footer added to the bubble whose header is on `header`
/// (zero-based; `stop` is the first line after the bubble) that has none:
/// only what is known, so the time and source are `—` and the author is
/// the header label, without any `<span>` after it. The header stays as it
/// is. `None` when the label is unusable, the bubble has no text, its last
/// line looks like a footer of another form, or a fence or comment in it
/// is still open.
fn missing_footer(text: &str, header: usize, stop: usize) -> Option<String> {
    let chunks: Vec<&str> = text.split_inclusive('\n').collect();
    let bare = |i: usize| chunks[i].trim_end_matches(['\n', '\r']);
    let label = bare(header).split_once("] ")?.1;
    // Metadata in an older form, or HTML after the date, needs a person.
    let (label, meta) = label.split_once(" <span").unwrap_or((label, ""));
    let label = label.trim();
    // A known time in the header must not become "—".
    let timed = meta
        .as_bytes()
        .windows(3)
        .any(|w| w[0].is_ascii_digit() && (w[1] == b':' || w[1] == b'.') && w[2].is_ascii_digit());
    if timed
        || label.contains("%%")
        || label.contains("==")
        || meta.contains(" · ")
        || !(meta.is_empty() || meta.ends_with("</span>"))
        || meta.matches('<').count() > 2
    {
        return None;
    }
    if header + 1 < stop && {
        let next = bare(header + 1);
        next.starts_with("> `") && next.contains(" · ")
    } {
        return None;
    }
    // A footer further on, after lines that left the quote, is no guess.
    let later = chunks[stop..]
        .iter()
        .map(|c| c.trim_end_matches(['\n', '\r']))
        .take_while(|l| !l.starts_with("> [!") && !l.starts_with('#'));
    // Loose text after the bubble would join the new footer, or belongs
    // to the bubble: a person decides.
    if later
        .clone()
        .any(|l| is_footer(l) || !(l.trim().is_empty() || l.starts_with('>')))
    {
        return None;
    }
    if label.is_empty()
        || label.contains(['*', '`', '<', '>', '[', ']'])
        || label.contains("{{")
        || label.contains(" · ")
    {
        return None;
    }
    let at = (header + 1..stop)
        .rev()
        .find(|&i| !matches!(bare(i).trim(), "" | ">"))?;
    let last = bare(at).trim_end();
    if last.starts_with("> *") && last.ends_with('*') && !last.ends_with("**") {
        return None;
    }
    let body: Vec<&str> = (header + 1..stop).map(bare).collect();
    let joined = body.join("\n");
    if fence_left_open(body.iter().copied())
        || joined.matches("<!--").count() != joined.matches("-->").count()
        || joined.matches("%%").count() % 2 == 1
    {
        return None;
    }
    let footer = format!("> *{} · {label} · —*", crate::zone::UNKNOWN_TIME);
    if !is_footer(&footer) {
        return None;
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut after = String::with_capacity(text.len() + footer.len() + 8);
    for (i, chunk) in chunks.iter().enumerate() {
        after.push_str(chunk);
        if i + 1 == stop {
            let ended = chunk.ends_with('\n');
            if !ended {
                after.push_str(newline);
            }
            if bare(i).trim() != ">" {
                after.push('>');
                after.push_str(newline);
            }
            after.push_str(&footer);
            if ended {
                after.push_str(newline);
            }
        }
    }
    Some(after)
}

/// The note without the day header on `line` (one-based) that repeats the
/// day before it: the header and the blank lines around it become one blank
/// line, so the bubbles join the day above.
fn without_repeated_day(path: &str, text: &str, line: usize) -> WriteSet {
    let chunks: Vec<&str> = text.split_inclusive('\n').collect();
    let blank = |i: usize| chunks[i].trim().is_empty();
    let header = line - 1;
    let mut from = header;
    while from > 0 && blank(from - 1) {
        from -= 1;
    }
    let mut to = header + 1;
    while to < chunks.len() && blank(to) {
        to += 1;
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut after = chunks[..from].concat();
    if from > 0 && to < chunks.len() {
        after.push_str(newline);
    }
    after.push_str(&chunks[to..].concat());
    WriteSet::single(Change::Replace {
        path: path.to_string(),
        before: text.to_string(),
        after,
    })
}

/// The lines (zero-based) from `from` on that lost their `> ` inside a
/// bubble: plain lines before the footer of the bubble, with only quote
/// lines between them. `None` when a blank line, heading, code fence or
/// callout comes first, or nothing lost its mark.
fn unquoted_to_footer(raw: &[&str], from: usize) -> Option<Vec<usize>> {
    let mut lines = Vec::new();
    let mut fenced = false;
    for (index, line) in raw.iter().enumerate().skip(from) {
        let t = line.trim_end();
        let start = t.trim_start();
        if t.starts_with("> [!") {
            return None;
        }
        // A footer-like line inside a quoted code block is code.
        let quoted = t.trim_start_matches('>').trim_start();
        if t.starts_with('>') && (quoted.starts_with("```") || quoted.starts_with("~~~")) {
            fenced = !fenced;
            continue;
        }
        if !fenced && is_footer(t) {
            return (!lines.is_empty()).then_some(lines);
        }
        if t.starts_with('>') {
            continue;
        }
        if start.is_empty()
            || start.starts_with('#')
            || start.starts_with("```")
            || start.starts_with("~~~")
        {
            return None;
        }
        lines.push(index);
    }
    None
}

/// Text in the Activity section outside a bubble. Detection and fix share
/// Note to Bubbles, so only what it would move counts.
/// The first line of `section` that may be loose text (1-based).
fn first_loose(section: &[(usize, &str)]) -> Option<usize> {
    section
        .iter()
        .find(|(_, l)| {
            let t = l.trim_start();
            !t.is_empty()
                && !t.starts_with('>')
                && !t.starts_with('|')
                && !t.starts_with("<!--")
                && !t.starts_with("![[")
                && !t.starts_with("%%")
                && !t.starts_with('#')
        })
        .map(|(n, _)| *n)
}

/// An event holds nothing but its title, buttons and Activity: loose text
/// above the Activity section (or in a note without one) counts too, and
/// the fix moves it into bubbles as Note to Bubbles on the whole note does.
fn event_loose(
    profile: &Profile,
    path: &str,
    text: &str,
    at: Option<DateTime>,
    out: &mut Vec<Finding>,
) {
    let heading = format!("## {}", profile.activity.heading);
    let lines = prose_lines(text);
    // Above the first `##` section, and inside the Activity section.
    let above = lines
        .iter()
        .position(|(_, l)| l.starts_with("## "))
        .unwrap_or(lines.len());
    let mut candidates = lines[..above].to_vec();
    if let Some(start) = lines.iter().position(|(_, l)| l.trim_end() == heading) {
        let rest = &lines[start + 1..];
        let end = rest
            .iter()
            .position(|(_, l)| is_section_heading(l))
            .unwrap_or(rest.len());
        candidates.extend_from_slice(&rest[..end]);
    }
    if let Some(first) = first_loose(&candidates) {
        loose(profile, path, text, first, None, at, out);
    }
}

fn loose(
    profile: &Profile,
    path: &str,
    text: &str,
    first: usize,
    lines: Option<(usize, usize)>,
    at: Option<DateTime>,
    out: &mut Vec<Finding>,
) {
    let request = |at| Request {
        at,
        author: &profile.author,
        source: "Note to Bubbles",
        lines,
        // A daily turns its sections into bubbles when asked in the note
        // (Fix, Note to Bubbles), never from a check of a folder or vault.
        daily: None,
    };
    // The clock only stamps the bubbles; without it the finding has no fix.
    let probe = DateTime {
        date: Date {
            year: 2000,
            month: 1,
            day: 1,
        },
        time: Time { hour: 0, minute: 0 },
    };
    let Ok(moved) = note_to_bubbles(profile, text, &request(at.unwrap_or(probe))) else {
        return;
    };
    // Text that follows a day keeps its place; elsewhere it moves to today.
    let after = quote_in_place(profile, text, lines.is_none(), at)
        .or_else(|| at.map(|_| moved.note.clone()));
    let fix = after.map(|after| {
        WriteSet::single(Change::Replace {
            path: path.to_string(),
            before: text.to_string(),
            after,
        })
    });
    let count = moved.count;
    out.extend(finding(
        profile,
        LOOSE,
        path,
        Some(first),
        format!(
            "{count} {} in {} outside a bubble.",
            if count == 1 {
                "paragraph"
            } else {
                "paragraphs"
            },
            profile.activity.heading
        ),
        fix,
    ));
}

/// The note with every run of loose text in the Activity section quoted in
/// place as a bubble of the profile's author, with the time of the
/// run (`—` without a clock): the text keeps the day it was typed under. `None` when loose text comes
/// before the first day header, an event (`whole`) has loose text above
/// Activity, a run holds quote lines or code, or the section holds anything
/// but bubbles and plain paragraphs outside them.
fn quote_in_place(
    profile: &Profile,
    text: &str,
    whole: bool,
    at: Option<DateTime>,
) -> Option<String> {
    use crate::activity::{Bubble, Provenance, Speaker, render_bubble_with};
    let heading = format!("## {}", profile.activity.heading);
    let lines = prose_lines(text);
    let start = lines.iter().position(|(_, l)| l.trim_end() == heading)?;
    let above = lines
        .iter()
        .position(|(_, l)| l.starts_with("## "))
        .unwrap_or(lines.len());
    if whole && first_loose(&lines[..above]).is_some() {
        return None;
    }
    let rest = &lines[start + 1..];
    let end = rest
        .iter()
        .position(|(_, l)| is_section_heading(l))
        .unwrap_or(rest.len());
    let section = &rest[..end];
    // The section's raw lines (zero-based), code included.
    let (from, to) = (section.first()?.0 - 1, section.last()?.0);
    let chunks: Vec<&str> = text.split_inclusive('\n').collect();
    let bare = |i: usize| chunks[i].trim_end_matches(['\n', '\r']);
    let day_prefix = format!("> [!{}|", profile.activity.day_callout);
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let probe = DateTime {
        date: Date {
            year: 2000,
            month: 1,
            day: 1,
        },
        time: Time { hour: 0, minute: 0 },
    };
    let provenance = Provenance {
        time_unknown: at.is_none(),
        invocation: None,
    };
    // Only plain paragraphs move into a bubble: a comment, heading, rule,
    // table, embed or HTML line anywhere outside the bubbles leaves it all
    // to the report.
    let plain = |line: &str| {
        let t = line.trim();
        t.is_empty()
            || t.starts_with('>')
            || !(t.starts_with('#')
                || t.starts_with('<')
                || t.starts_with('|')
                || t.starts_with("![[")
                || t.starts_with("```")
                || t.starts_with("~~~")
                || t.contains("%%")
                || t.contains("<!--")
                || t.contains("-->")
                || t.chars().all(|c| matches!(c, '-' | '=' | '*' | '_' | ' ')))
    };
    if !(from..to).all(|i| plain(bare(i))) {
        return None;
    }
    // Runs of raw lines to quote: (first, last) inclusive.
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut day = false;
    let mut i = from;
    while i < to {
        let line = bare(i);
        if line.starts_with(&day_prefix) {
            day = true;
        }
        if first_loose(&[(i + 1, line)]).is_none() {
            i += 1;
            continue;
        }
        if !day {
            return None;
        }
        let mut last = i;
        let mut j = i;
        while j < to && !bare(j).starts_with("> [!") {
            let t = bare(j).trim_start();
            if t.starts_with('>') || t.starts_with("```") || t.starts_with("~~~") {
                return None;
            }
            if !t.is_empty() {
                last = j;
            }
            j += 1;
        }
        runs.push((i, last));
        i = j;
    }
    if runs.is_empty() {
        return None;
    }
    let mut after = String::with_capacity(text.len() + runs.len() * 80);
    let mut index = 0;
    for (first, last) in runs {
        after.push_str(&chunks[index..first].concat());
        if first > 0 && !bare(first - 1).trim().is_empty() {
            after.push_str(newline);
        }
        let body: Vec<&str> = (first..=last).map(bare).collect();
        let body = body.join("\n");
        let bubble = Bubble {
            at: at.unwrap_or(probe),
            speaker: Speaker::Human,
            author: &profile.author,
            source: "Note to Bubbles",
            text: &body,
        };
        let rendered = render_bubble_with(profile, &bubble, &provenance).ok()?;
        after.push_str(&rendered.replace('\n', newline));
        if chunks[last].ends_with('\n') {
            after.push_str(newline);
        }
        if last + 1 < chunks.len() && bare(last + 1).starts_with('>') {
            after.push_str(newline);
        }
        index = last + 1;
    }
    after.push_str(&chunks[index..].concat());
    Some(after)
}

fn links(profile: &Profile, path: &str, text: &str, index: &LinkIndex<'_>, out: &mut Vec<Finding>) {
    // Navigation callouts keep their aliases: they are button labels. Links
    // in the locations block belong to `internal-link-in-locations`, so
    // they are checked here only while that rule is off.
    let locations_rule = profile.rule_mode(LOCATIONS) != RuleMode::Off;
    let kept: Vec<bool> = callout_lines(text)
        .into_iter()
        .map(|head| match head {
            Some((kind, meta)) if kind.starts_with("navigation") => {
                meta != "locations" || locations_rule
            }
            _ => false,
        })
        .collect();
    let keep_alias = profile.links.aliases == AliasMode::Keep;
    let mut first: Option<usize> = None;
    let mut count = 0;
    let after = rewrite_links(text, |link| {
        if link.embed || kept.get(link.line - 1) == Some(&true) {
            return None;
        }
        let mut target = link.target;
        // Drop the folder only when the path points at an existing file and
        // the name alone points at that same file.
        if let Some((_, name)) = target.rsplit_once('/')
            && let Some(file) = index.resolve(target)
            && index.resolve(name) == Some(file)
        {
            target = name;
        }
        let alias = if keep_alias { link.alias } else { None };
        if target == link.target && alias == link.alias {
            return None;
        }
        first.get_or_insert(link.line);
        count += 1;
        Some(link.render(target, alias))
    });
    if count > 0 {
        out.extend(finding(
            profile,
            LINKS,
            path,
            first,
            format!(
                "{count} {} with {}an unneeded folder path.",
                if count == 1 { "link" } else { "links" },
                if keep_alias { "" } else { "an alias or " }
            ),
            Some(WriteSet::single(Change::Replace {
                path: path.to_string(),
                before: text.to_string(),
                after,
            })),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Entry;
    use crate::rules::folders::test_day;

    fn snap(notes: &[(&str, &str)], files: &[&str]) -> Snapshot {
        Snapshot {
            entries: notes
                .iter()
                .map(|(p, _)| *p)
                .chain(files.iter().copied())
                .map(|p| Entry {
                    path: p.into(),
                    kind: EntryKind::File,
                })
                .collect(),
            notes: notes
                .iter()
                .map(|(p, t)| (p.to_string(), t.to_string()))
                .collect(),
            today: test_day(),
            time: Some(Time {
                hour: 9,
                minute: 30,
            }),
            base: None,
            snippets: Default::default(),
            bases: Default::default(),
            peers: Default::default(),
        }
    }

    fn apply(f: &Finding) -> String {
        match &f.fix.as_ref().unwrap().changes[0] {
            Change::Replace { after, .. } => after.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn run(notes: &[(&str, &str)], files: &[&str]) -> Vec<Finding> {
        check(&Profile::default(), &snap(notes, files))
    }

    const DAY: &str = "> [!activity-day|2026-12-02] Wednesday 2 December 2026";
    const BUBBLE_OK: &str =
        "> [!activity-message|human] Alex\n> Hi.\n>\n> *14:05 · Alex · Add Bubble*";

    #[test]
    fn clean_activity_has_no_findings() {
        let note = format!("# N\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n{BUBBLE_OK}\n");
        assert!(run(&[("n.md", &note)], &[]).is_empty());
    }

    #[test]
    fn heading_after_activity_is_reported() {
        let note = format!("# N\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n### Kept\n\n## Later\n");
        let found = run(&[("n.md", &note)], &[]);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].rule, found[0].line), (ACTIVITY, Some(14)));
        let after = apply(&found[0]);
        assert_eq!(
            after,
            format!("# N\n\n## Later\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n### Kept\n")
        );
        assert!(run(&[("n.md", &after)], &[]).is_empty(), "{after}");
        // A trailing part with an open fence or comment, or a second
        // Activity heading, stays a report.
        for tail in [
            "## Later\n\n```\ncode\n",
            "## Later\n\n%% note\n",
            "## Later\n\n<!-- note\n",
            "## Later\n\n## Activity\n",
        ] {
            let note = format!("# N\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n{tail}");
            let found = run(&[("n.md", &note)], &[]);
            let not_last = found.iter().find(|f| f.rule == ACTIVITY).unwrap();
            assert!(not_last.fix.is_none(), "{tail}");
        }
    }

    #[test]
    fn sections_below_the_bubbles_of_an_event_become_bubbles_in_place() {
        let path = "dossiers/house/20261202-call/20261202-call.md";
        let note = format!(
            "# Call\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n## Review\n\n1. One\n   1. Sub\n\n## Open\n\n- Alex\n\n## Empty\n"
        );
        let found = run(&[(path, &note)], &[]);
        let after = apply(found.iter().find(|f| f.rule == ACTIVITY).unwrap());
        // In the order typed, after the bubble that was there.
        assert_eq!(
            after,
            format!(
                "# Call\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n> [!activity-message|human] Me\n> **Review**\n>\n> 1. One\n>    1. Sub\n>\n> *09:30 · Me · Note to Bubbles*\n\n> [!activity-message|human] Me\n> **Open**\n>\n> - Alex\n>\n> *09:30 · Me · Note to Bubbles*\n\n> [!activity-message|human] Me\n> **Empty**\n>\n> *09:30 · Me · Note to Bubbles*\n"
            )
        );
        assert!(run(&[(path, &after)], &[]).is_empty(), "{after}");
        // Line endings stay.
        let crlf = note.replace('\n', "\r\n");
        let found = run(&[(path, &crlf)], &[]);
        let fixed = apply(found.iter().find(|f| f.rule == ACTIVITY).unwrap());
        assert_eq!(fixed, after.replace('\n', "\r\n"));
        // Outside an event the part still moves above Activity.
        let found = run(&[("n.md", &note)], &[]);
        let moved = apply(found.iter().find(|f| f.rule == ACTIVITY).unwrap());
        assert!(moved.starts_with("# Call\n\n## Review\n"), "{moved}");
    }

    #[test]
    fn a_top_heading_below_the_bubbles_of_an_event_labels_its_sections() {
        let path = "dossiers/house/20261202-call/20261202-call.md";
        let note = format!(
            "# Call\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n## Before\n\na\n\n# Review\n\n## Q1\n\nb\n\n## Context\n\n# Outlook\n\nc\n\n## Q2\n\nd\n\n# Last\n"
        );
        let found = run(&[(path, &note)], &[]);
        let after = apply(found.iter().find(|f| f.rule == ACTIVITY).unwrap());
        let bubble = |text: &str| {
            format!(
                "\n> [!activity-message|human] Me\n{text}\n>\n> *09:30 · Me · Note to Bubbles*\n"
            )
        };
        // `# Review` has no text: its title is in the labels below it.
        let bubbles = [
            "> **Before**\n>\n> a",
            "> **Review · Q1**\n>\n> b",
            "> **Review · Context**",
            "> **Outlook**\n>\n> c",
            "> **Outlook · Q2**\n>\n> d",
            "> **Last**",
        ]
        .map(bubble)
        .concat();
        assert_eq!(
            after,
            format!("# Call\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n{bubbles}")
        );
        assert!(run(&[(path, &after)], &[]).is_empty(), "{after}");
    }

    #[test]
    fn activity_not_last_in_an_event_moves_what_cannot_be_a_bubble() {
        let path = "dossiers/house/20261202-call/20261202-call.md";
        // No day to stand under, a section the profile keeps above Activity,
        // a heading another note links to: the part moves above Activity.
        let linked = ("o/Other.md", "[[20261202-call#Persons]]");
        for (note, others) in [
            (
                "# Call\n\n## Activity\n\n## Persons\n\n- Alex\n".to_string(),
                vec![],
            ),
            (
                format!(
                    "# Call\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n## Persons\n\n- Alex\n\n## Context\n\nWhy.\n"
                ),
                vec![],
            ),
            (
                format!("# Call\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n## Persons\n\n- Alex\n"),
                vec![linked],
            ),
        ] {
            let mut notes = vec![(path, note.as_str())];
            notes.extend(others);
            let found = run(&notes, &[]);
            let after = apply(found.iter().find(|f| f.rule == ACTIVITY).unwrap());
            assert!(
                after.starts_with("# Call\n\n## Persons\n\n- Alex\n\n## "),
                "{after}"
            );
        }
        // A block id would stop working in a label: the heading stays one.
        let note =
            format!("# Call\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n## Persons ^p\n\n- Alex\n");
        let found = run(&[(path, &note)], &[]);
        let after = apply(found.iter().find(|f| f.rule == ACTIVITY).unwrap());
        assert!(
            after.starts_with("# Call\n\n## Persons ^p\n\n- Alex\n\n## Activity"),
            "{after}"
        );
        // A `#` part that cannot be bubbles would count as loose text above
        // Activity: report only.
        let note =
            format!("# Call\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n# Other\n\n[!info] text\n");
        let found = run(&[(path, &note)], &[]);
        assert!(
            found
                .iter()
                .find(|f| f.rule == ACTIVITY)
                .unwrap()
                .fix
                .is_none()
        );
    }

    #[test]
    fn activity_not_last_fix_keeps_line_endings_and_frontmatter() {
        let crlf = format!(
            "---\ntitle: N\n---\n# N\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n## Later\n\nkept  \n"
        )
        .replace('\n', "\r\n");
        let found = run(&[("n.md", &crlf)], &[]);
        let after = apply(found.iter().find(|f| f.rule == ACTIVITY).unwrap());
        let want = format!(
            "---\ntitle: N\n---\n# N\n\n## Later\n\nkept  \n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n"
        )
        .replace('\n', "\r\n");
        assert_eq!(after, want);
        // No final newline; an Activity heading inside code above the real one.
        let note = format!(
            "# N\n\n```\n## Activity\n```\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n## Later\n\nend"
        );
        let found = run(&[("n.md", &note)], &[]);
        let after = apply(found.iter().find(|f| f.rule == ACTIVITY).unwrap());
        assert_eq!(
            after,
            format!(
                "# N\n\n```\n## Activity\n```\n\n## Later\n\nend\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n"
            )
        );
    }

    #[test]
    fn glued_callouts_get_blank_lines() {
        let note = format!("## Activity\n{DAY}\n{BUBBLE_OK}\n{BUBBLE_OK}\n");
        let found = run(&[("n.md", &note)], &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].rule, BUBBLE);
        assert!(!found[0].auto);
        let Change::Replace { after, .. } = &found[0].fix.as_ref().unwrap().changes[0] else {
            panic!()
        };
        assert_eq!(
            after,
            &format!("## Activity\n{DAY}\n\n{BUBBLE_OK}\n\n{BUBBLE_OK}\n")
        );
        assert!(run(&[("n.md", after)], &[]).is_empty());
    }

    #[test]
    fn footer_order_and_orphans_are_reported() {
        let note = format!(
            "## Activity\n\n> [!activity-message|human] A\n> no day yet\n>\n> *1:00 · A · B*\n\n{DAY}\n\n> [!activity-message|human] A\n> no footer\n\n{DAY}\n"
        );
        let found = run(&[("n.md", &note)], &[]);
        let lines: Vec<_> = found.iter().map(|f| (f.line, f.message.as_str())).collect();
        assert_eq!(found.len(), 3, "{lines:?}");
        assert_eq!(found[0].line, Some(3));
        assert!(found[0].message.contains("before the first day"));
        assert_eq!(found[1].line, Some(10));
        assert!(found[1].message.contains("footer"));
        assert_eq!(found[2].line, Some(13));
        assert!(found[2].message.contains("ascend"));
    }

    #[test]
    fn a_repeated_day_header_is_fixed_and_an_earlier_one_is_only_reported() {
        let note = format!("## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n\n{DAY}\n\n{BUBBLE_OK}\n");
        let found = run(&[("n.md", &note)], &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        let Change::Replace { after, .. } = &found[0].fix.as_ref().unwrap().changes[0] else {
            panic!()
        };
        assert_eq!(
            after,
            &format!("## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n{BUBBLE_OK}\n")
        );
        assert!(run(&[("n.md", after)], &[]).is_empty());
        // At the end of the note the header goes with the blank lines before it.
        let last = format!("## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n{DAY}\n");
        let found = run(&[("n.md", &last)], &[]);
        let Change::Replace { after, .. } = &found[0].fix.as_ref().unwrap().changes[0] else {
            panic!()
        };
        assert_eq!(after, &format!("## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n"));
        // A day before the one above is out of order: no fix.
        let earlier = "> [!activity-day|2026-12-01] Tuesday 1 December 2026";
        let note = format!("## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n{earlier}\n\n{BUBBLE_OK}\n");
        let found = run(&[("n.md", &note)], &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].fix.is_none());
    }

    #[test]
    fn footer_after_a_quoted_code_fence_is_seen() {
        let fenced = "> [!activity-message|codex] C\n> > [!info]- More\n> > ````markdown\n> > ## Heading in code\n> > [!not-a-callout]\n> > ````\n>\n";
        let ok = format!("## Activity\n\n{DAY}\n\n{fenced}> *— · C · S*\n");
        let found = run(&[("n.md", &ok)], &[]);
        assert!(found.is_empty(), "{found:?}");
        let top = "> [!activity-message|codex] C\n> ```\n> [!looks-like-a-callout]\n> ```\n>\n> *— · C · S*\n";
        let found = run(&[("n.md", &format!("## Activity\n\n{DAY}\n\n{top}"))], &[]);
        assert!(found.is_empty(), "{found:?}");
        let crlf = ok.replace('\n', "\r\n");
        let found = run(&[("n.md", &crlf)], &[]);
        assert!(found.is_empty(), "{found:?}");
        let in_code = "> [!activity-message|codex] C\n> ```\n> *a · b · c*\n";
        let found = run(
            &[("n.md", &format!("## Activity\n\n{DAY}\n\n{in_code}"))],
            &[],
        );
        assert!(
            found.iter().any(|f| f.message.contains("footer")),
            "{found:?}"
        );
        let glued = "> [!activity-message|codex] C\n>\n> *a · b · c*\n> ```\n> ```\n> [!activity-message|codex] D\n>\n> *a · b · c*\n";
        let found = run(
            &[("n.md", &format!("## Activity\n\n{DAY}\n\n{glued}"))],
            &[],
        );
        assert!(
            found
                .iter()
                .any(|f| f.message.contains("without a blank line")),
            "{found:?}"
        );
        let missing = format!("## Activity\n\n{DAY}\n\n{fenced}> no footer\n");
        let found = run(&[("n.md", &missing)], &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].message.contains("footer"));
    }

    fn fixed(note: &str) -> Option<String> {
        let found = run(&[("n.md", note)], &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].message.contains("footer"));
        let fix = found[0].fix.as_ref()?;
        let Change::Replace { after, .. } = &fix.changes[0] else {
            panic!()
        };
        Some(after.clone())
    }

    #[test]
    fn two_part_footer_gets_the_missing_part() {
        let note = |footer: &str| {
            format!(
                "## Activity\n\n{DAY}\n\n> [!activity-message|human] Alex\n> Hi.\n>\n> *{footer}*\n"
            )
        };
        assert_eq!(
            fixed(&note("07:27 · Obsidian")),
            Some(note("07:27 · Alex · Obsidian"))
        );
        assert_eq!(
            fixed(&note("Alex · Claude Code")),
            Some(note("— · Alex · Claude Code"))
        );
        assert!(run(&[("n.md", &note("— · Alex · Claude Code"))], &[]).is_empty());
        // Only the author: time and source stay unknown.
        assert_eq!(fixed(&note("Alex")), Some(note("— · Alex · —")));
        assert_eq!(
            fixed(&note("Alex").replace('\n', "\r\n")),
            Some(note("— · Alex · —").replace('\n', "\r\n"))
        );
        assert_eq!(fixed(&note("Codex")), None);
        assert_eq!(fixed(&note("07:27")), None);
        let crlf = note("07:27 · Obsidian").replace('\n', "\r\n");
        assert_eq!(
            fixed(&crlf),
            Some(note("07:27 · Alex · Obsidian").replace('\n', "\r\n"))
        );
        // Another author, an unknown first part, or a footer in code stays a report.
        for footer in [
            "Sam · Claude Code",
            "gisteren · Obsidian",
            "07:27 · <b>x</b>",
        ] {
            assert_eq!(fixed(&note(footer)), None, "{footer}");
        }
        // A label that would break the footer, or a bubble with only the footer.
        for (label, body) in [
            ("Alex · X", "> Hi.\n>\n"),
            ("A > b", "> Hi.\n"),
            ("Alex", ""),
        ] {
            let note = format!(
                "## Activity\n\n{DAY}\n\n> [!activity-message|human] {label}\n{body}> *07:27 · Obsidian*\n"
            );
            assert_eq!(fixed(&note), None, "{label}");
        }
        let code = format!(
            "## Activity\n\n{DAY}\n\n> [!activity-message|human] Alex\n> ```\n> *07:27 · Obsidian*\n"
        );
        assert_eq!(fixed(&code), None);
    }

    #[test]
    fn missing_footer_gets_only_what_is_known() {
        let note = |head: &str, body: &str, footer: &str| {
            format!(
                "## Activity\n\n{DAY}\n\n> [!activity-message|agent] {head}\n{body}{footer}\n\n> [!activity-message|human] Alex\n> Ok.\n>\n> *— · Alex · —*\n"
            )
        };
        let head = "Claude <span class=\"activity-meta\">2 december 2026</span>";
        assert_eq!(
            fixed(&note(head, "> Klaar.\n", "")),
            Some(note(head, "> Klaar.\n", ">\n> *— · Claude · —*\n"))
        );
        // A trailing empty quote line is reused, CRLF is kept.
        assert_eq!(
            fixed(&note("Claude", "> Klaar.\n>\n", "")),
            Some(note("Claude", "> Klaar.\n>\n", "> *— · Claude · —*\n"))
        );
        let crlf = note("Claude", "> Klaar.\n", "").replace('\n', "\r\n");
        assert_eq!(
            fixed(&crlf),
            Some(note("Claude", "> Klaar.\n", ">\n> *— · Claude · —*\n").replace('\n', "\r\n"))
        );
        // No text, an open fence or comment, or no usable author: a report.
        for (head, body) in [
            ("Claude", ">\n"),
            ("Claude", "> ```\n> code\n"),
            ("Claude", "> <!-- open\n> x\n"),
            ("[[Claude]]", "> Klaar.\n"),
            ("<b>x</b>", "> Klaar.\n"),
            ("a%%b", "> Klaar.\n"),
            // A known time, or loose text after the bubble.
            (
                "Claude <span class=\"activity-meta\">09:16</span>",
                "> Klaar.\n",
            ),
            ("Claude", "> Klaar.\nlazy\n"),
        ] {
            assert_eq!(fixed(&note(head, body, "")), None, "{head} {body}");
        }
        // Loose text after a blank line has its own finding; the footer waits.
        let found = run(&[("n.md", &note("Claude", "> Klaar.\n\nloose\n", ""))], &[]);
        assert!(
            found
                .iter()
                .any(|f| f.rule == "bubble-malformed" && f.fix.is_none()),
            "{found:?}"
        );
    }

    #[test]
    fn inline_code_with_four_backticks_is_no_fence() {
        let note = format!(
            "## Activity\n\n{DAY}\n\n> [!activity-message|human] Alex\n> ```` > <!-- x --> ````\n> Hi.\n>\n> *07:27 · Alex · Obsidian*\n"
        );
        assert!(run(&[("n.md", &note)], &[]).is_empty());
    }

    #[test]
    fn older_metadata_moves_into_the_footer() {
        let want = format!(
            "## Activity\n\n{DAY}\n\n> [!activity-message|agent] Mail Drop\n> Hi.\n>\n> *09:16 · Mail Drop · Obsidian*\n"
        );
        // The time and source in a span in the header; the label is the author.
        let span = format!(
            "## Activity\n\n{DAY}\n\n> [!activity-message|agent] Mail Drop <span class=\"activity-meta\">09:16 · Obsidian</span>\n> Hi.\n"
        );
        assert_eq!(fixed(&span).as_deref(), Some(want.as_str()));
        assert!(run(&[("n.md", &want)], &[]).is_empty());
        // A trailing bare quote line is reused; CRLF and a missing last newline stay.
        let crlf = span.replace("> Hi.\n", "> Hi.\n>").replace('\n', "\r\n");
        assert_eq!(fixed(&crlf), Some(want.trim_end().replace('\n', "\r\n")));
        // The time, author and source on a code line under the header.
        let tick = format!(
            "## Activity\n\n{DAY}\n\n> [!activity-message|human] Alex\n> `— · Alex · Codex`\n>\n> <!-- kept -->\n> Go.\n\n{BUBBLE_OK}\n"
        );
        assert_eq!(
            fixed(&tick),
            Some(format!(
                "## Activity\n\n{DAY}\n\n> [!activity-message|human] Alex\n> <!-- kept -->\n> Go.\n>\n> *— · Alex · Codex*\n\n{BUBBLE_OK}\n"
            ))
        );
        // Unknown parts or forms stay a report.
        for head in [
            "> [!activity-message|human] Alex\n> `{{time:HH:mm}} · Alex · Obsidian`\n> Hi.\n",
            "> [!activity-message|human] Alex\n> `— · Alex`\n> Hi.\n",
            "> [!activity-message|human] Alex\n> `— · Alex · Codex`\n>\n",
            // An author with the separator in it would make a footer of four parts.
            "> [!activity-message|agent] A · B <span class=\"activity-meta\">09:16 · Obsidian</span>\n> Hi.\n",
            // The footer would land inside a quoted fence that is still open.
            "> [!activity-message|human] Alex\n> `— · Alex · Codex`\n> ```\n> code\n",
            "> [!activity-message|human] Alex\n> `— · Alex · Codex`\n> ```\n> ~~~\n> x\n",
            "> [!activity-message|human] Alex\n> `— · Alex · Codex`\n> ````\n> ```\n> x\n",
            // HTML after the span is no metadata.
            "> [!activity-message|agent] Mail <span class=\"activity-meta\">09:16 · X</span> tail <span>y</span>\n> Hi.\n",
        ] {
            assert_eq!(
                fixed(&format!("## Activity\n\n{DAY}\n\n{head}")),
                None,
                "{head}"
            );
        }
    }

    #[test]
    fn a_line_that_lost_its_quote_mark_is_quoted_again() {
        let broken = "> [!activity-message|human] Alex\n> Commit:\n[feat: add columns](https://example.com/c \"t\")\n> More.\n>\n> *14:05 · Alex · Note to Bubbles*";
        for path in ["n.md", "dossiers/house/20261202-call/20261202-call.md"] {
            let note = format!("# N\n\n## Activity\n\n{DAY}\n\n{broken}\n\n{BUBBLE_OK}\n");
            let found: Vec<_> = run(&[(path, &note)], &[])
                .into_iter()
                .filter(|f| f.rule != crate::rules::events::SOURCE)
                .collect();
            let bubble: Vec<_> = found.iter().filter(|f| f.rule == BUBBLE).collect();
            assert_eq!(bubble.len(), 1, "{found:?}");
            // The line is no loose text: Fix must not wrap it into a bubble of its own.
            assert!(found.iter().all(|f| f.rule != LOOSE), "{found:?}");
            let Change::Replace { after, .. } = &bubble[0].fix.as_ref().unwrap().changes[0] else {
                panic!()
            };
            assert!(after.contains("\n> [feat: add columns]"), "{after}");
            let left: Vec<_> = run(&[(path, after)], &[])
                .into_iter()
                .filter(|f| [BUBBLE, LOOSE].contains(&f.rule))
                .collect();
            assert!(left.is_empty(), "{left:?}");
        }
        // A blank line before the footer: no guess.
        let gap = "> [!activity-message|human] Alex\n> Hi.\nloose\n\n> *14:05 · Alex · X*";
        let note = format!("## Activity\n\n{DAY}\n\n{gap}\n");
        let found = run(&[("n.md", &note)], &[]);
        assert!(
            found
                .iter()
                .filter(|f| f.rule == BUBBLE)
                .all(|f| f.fix.is_none()),
            "{found:?}"
        );
        // A footer-like line inside a quoted code block is no footer.
        let code =
            "> [!activity-message|human] Alex\n> Hi.\nloose\n> ```\n> *14:05 · Alex · X*\n> ```\n";
        let note = format!("## Activity\n\n{DAY}\n\n{code}");
        let found = run(&[("n.md", &note)], &[]);
        assert!(
            found
                .iter()
                .filter(|f| f.rule == BUBBLE)
                .all(|f| f.fix.is_none()),
            "{found:?}"
        );
    }

    #[test]
    fn provenance_bubbles_pass_the_checks() {
        use crate::activity::{Bubble, Provenance, Speaker, add_bubble_with};
        let bubble = Bubble {
            at: crate::date::DateTime::parse("2026-12-02T00:00").unwrap(),
            speaker: Speaker::Human,
            author: "A",
            source: "Mail",
            text: "From a mail without a date.",
        };
        let provenance = Provenance {
            time_unknown: true,
            invocation: Some("mail-42"),
        };
        let note = add_bubble_with(&Profile::default(), "# N\n", &bubble, &provenance).unwrap();
        assert!(note.contains("> *— · A · Mail*"));
        assert!(run(&[("n.md", &note)], &[]).is_empty());
    }

    #[test]
    fn one_finding_per_line() {
        let note = "## Activity\n\n> [!activity-message|human] A\n> no day, no footer\n";
        let found = run(&[("n.md", note)], &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].message.contains("before the first day"));
        assert!(found[0].message.contains("footer"));
    }

    #[test]
    fn fenced_activity_examples_are_ignored() {
        let note = "---\ntitle: x\n---\n```\n## Activity\n> [!activity-message|human] A\n```\n> ```\n> ## Activity\n> ```\n";
        assert!(run(&[("n.md", note)], &[]).is_empty());
    }

    #[test]
    fn link_style_keeps_navigation_buttons() {
        let note = "> [!navigation|shortcuts]\n> - [[a/garden|Back]]\n\n[[ok]]\n";
        assert!(run(&[("n.md", note)], &["a/garden.md", "ok.md"]).is_empty());
    }

    #[test]
    fn link_style_drops_aliases_and_unique_paths() {
        let note = "[[a/garden|Garden]] [[b/plan]] [[x/dup]] [[gone/plan2]] ![[img/p.png|200]] | [[a/garden\\|G]] |\n[[ok]]\n";
        let found = run(
            &[("n.md", note)],
            &[
                "a/garden.md",
                "b/plan.md",
                "c/plan2.md",
                "x/dup.md",
                "y/dup.md",
                "img/p.png",
            ],
        );
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].rule, found[0].line), (LINKS, Some(1)));
        assert!(found[0].message.starts_with("3 links"));
        let Change::Replace { after, .. } = &found[0].fix.as_ref().unwrap().changes[0] else {
            panic!()
        };
        assert_eq!(
            after,
            "[[garden]] [[plan]] [[x/dup]] [[gone/plan2]] ![[img/p.png|200]] | [[garden]] |\n[[ok]]\n"
        );
    }

    #[test]
    fn link_style_can_keep_aliases() {
        let mut profile = Profile::default();
        profile.links.aliases = AliasMode::Keep;
        let note =
            "[[a/garden|Garden]] [[b/plan#Part|Plan]] | [[a/garden\\|G]] |\n[[ok|Ok]] [[ok#x|y]]\n";
        let found = check(
            &profile,
            &snap(&[("n.md", note)], &["a/garden.md", "b/plan.md", "ok.md"]),
        );
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].message, "3 links with an unneeded folder path.");
        let Change::Replace { after, .. } = &found[0].fix.as_ref().unwrap().changes[0] else {
            panic!()
        };
        assert_eq!(
            after,
            "[[garden|Garden]] [[plan#Part|Plan]] | [[garden\\|G]] |\n[[ok|Ok]] [[ok#x|y]]\n"
        );
        let clean = "[[ok|Ok]] [[ok#x|y]]\n";
        assert!(check(&profile, &snap(&[("n.md", clean)], &["ok.md"])).is_empty());
    }

    #[test]
    fn broken_markdown_links_are_reported() {
        let note = "[ok](a/garden.md) [dir](a) ![i](<img/p q.png>) [web](https://e.org/x)\n[gone](a/nope.md) ![x](<gone pic.png>) [h](.hidden/x.png) `[c](code.md)`\n";
        let files = ["a/garden.md", "img/p q.png"];
        let mut s = snap(&[("n.md", note)], &files);
        s.entries.push(Entry {
            path: "a".into(),
            kind: EntryKind::Folder,
        });
        let found = check(&Profile::default(), &s);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].rule, found[0].line), (LINKS, None));
        assert_eq!(
            found[0].message,
            "2 Markdown links point to nothing: line 2: a/nope.md, line 2: gone pic.png."
        );
        assert!(found[0].fix.is_none());
        let mut off = Profile::default();
        off.rules.insert(LINKS.into(), RuleMode::Off);
        assert!(check(&off, &s).is_empty());
    }

    #[test]
    fn angle_bracket_link_before_activity_hides_nothing() {
        // `<a b.png>` inside a link is a destination, not an HTML tag: the
        // Activity section after it and the heading after that are still
        // read.
        let note = format!(
            "# N\n\nSee ![map](<a b.png>) and [x](<sub/a b.md>).\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n## Later\n"
        );
        let files = ["a b.png", "sub/a b.md"];
        let found = run(&[("n.md", &note)], &files);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].rule, found[0].line), (ACTIVITY, Some(14)));
        let links = markdown_links(&note);
        assert_eq!(links.len(), 2);
        assert!(links.iter().all(|l| l.angle && l.line == 3));
        // Moving the note keeps the brackets, so no bare `<a …>` appears.
        let n = BTreeMap::from([("n.md".to_string(), note.clone())]);
        let moves = BTreeMap::from([("n.md".to_string(), "d/n.md".to_string())]);
        let mut all: Vec<&str> = files.to_vec();
        all.push("n.md");
        let changes = crate::links::rename_updates(&all, &n, &moves);
        let Change::Replace { after, .. } = &changes[0] else {
            panic!()
        };
        assert!(
            after.contains("![map](<../a b.png>) and [x](<../sub/a b.md>)"),
            "{after}"
        );
        assert!(after.ends_with("\n\n## Later\n"), "{after}");
    }

    #[test]
    fn system_and_ignored_notes_are_skipped() {
        let note = "[[a|b]]";
        assert!(run(&[("system/t.md", note), ("archive/o.md", note)], &[]).is_empty());
    }

    #[test]
    fn loose_activity_text_becomes_a_bubble() {
        let note = format!("# N\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\nTyped here.\n");
        let found = run(&[("n.md", &note)], &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].rule, LOOSE);
        assert_eq!(found[0].line, Some(12));
        let Change::Replace { after, .. } = &found[0].fix.as_ref().unwrap().changes[0] else {
            panic!()
        };
        // After a day the text keeps its place, with the time of the run.
        assert_eq!(
            after,
            &format!(
                "# N\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n> [!activity-message|human] Me\n> Typed here.\n>\n> *09:30 · Me · Note to Bubbles*\n"
            )
        );
        assert!(run(&[("n.md", after)], &[]).is_empty());
        // Glued to the next bubble, a blank line separates them; CRLF stays.
        let glued = format!("# N\n\n## Activity\n\n{DAY}\n\nOne\n\nTwo\n{BUBBLE_OK}\n")
            .replace('\n', "\r\n");
        let found = run(&[("n.md", &glued)], &[]);
        let Change::Replace { after, .. } = &found[0].fix.as_ref().unwrap().changes[0] else {
            panic!()
        };
        assert!(
            after.contains("> One\r\n>\r\n> Two\r\n>\r\n> *09:30 · Me · Note to Bubbles*\r\n\r\n> [!activity-message|human] Alex"),
            "{after}"
        );
        assert!(run(&[("n.md", after)], &[]).is_empty());
        // Before the first day it moves to today, as Note to Bubbles does.
        let early = format!("# N\n\n## Activity\n\nTyped here.\n\n{DAY}\n\n{BUBBLE_OK}\n");
        let found = run(&[("n.md", &early)], &[]);
        let Change::Replace { after, .. } = &found[0].fix.as_ref().unwrap().changes[0] else {
            panic!()
        };
        assert!(
            after.contains("> Typed here.\n>\n> *09:30 · Me · Note to Bubbles*"),
            "{after}"
        );
        // A comment, heading, rule or setext heading in the section: never in place.
        for (extra, kept) in [
            (
                "<!--\nhidden note\n-->\n\nTyped.\n",
                "<!--\nhidden note\n-->",
            ),
            ("%%\nhidden note\n%%\n\nTyped.\n", "%%\nhidden note\n%%"),
            ("Typed.\n\n### Sub\n\nMore.\n", "### Sub"),
            ("Typed.\n\n---\n\nMore.\n", "---"),
            ("Notes\n-----\n\nOther text\n", "-----"),
        ] {
            let note = format!("# N\n\n## Activity\n\n{DAY}\n\n{BUBBLE_OK}\n\n{extra}");
            let in_place = super::quote_in_place(&Profile::default(), &note, false, None);
            assert_eq!(in_place, None, "{extra}");
            for f in run(&[("n.md", &note)], &[])
                .iter()
                .filter(|f| f.rule == LOOSE)
            {
                let Some(fix) = &f.fix else { continue };
                let Change::Replace { after, .. } = &fix.changes[0] else {
                    continue;
                };
                assert!(!after.contains(&format!("> {kept}")), "{extra}: {after}");
            }
        }
    }

    #[test]
    fn loose_text_above_an_events_activity_becomes_a_bubble() {
        let path = "dossiers/house/20261202-call/20261202-call.md";
        let note = "# Call\n\n> [!navigation|shortcuts]\n> - [[house]]\n\nTask from mail.\n\n- Deadline: 2026-12-08\n";
        let found = run(&[(path, note)], &[]);
        let loose: Vec<_> = found.iter().filter(|f| f.rule == LOOSE).collect();
        assert_eq!(loose.len(), 1, "{found:?}");
        assert_eq!(loose[0].line, Some(6));
        let Change::Replace { after, .. } = &loose[0].fix.as_ref().unwrap().changes[0] else {
            panic!()
        };
        assert!(
            after.starts_with("# Call\n\n> [!navigation|shortcuts]\n> - [[house]]\n\n## Activity"),
            "{after}"
        );
        assert!(after.contains("> Task from mail.\n"), "{after}");
        assert!(after.contains("> - Deadline: 2026-12-08\n"), "{after}");
        assert!(run(&[(path, after)], &[]).iter().all(|f| f.rule != LOOSE));
        // A wiki keeps its text above Activity.
        assert!(
            run(&[("dossiers/house/house.md", note)], &[])
                .iter()
                .all(|f| f.rule != LOOSE)
        );
    }

    #[test]
    fn a_check_leaves_the_sections_of_a_daily_alone() {
        let path = "daily/2026-12-01.md";
        let note = "## Today\n\n10:30 Call with Sam\n";
        assert!(run(&[(path, note)], &[]).is_empty());
        // Text typed in its Activity section is loose, as in any note.
        let note = format!("{note}\n## Activity\n\nTyped here.\n");
        let found = run(&[(path, &note)], &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        let Change::Replace { after, .. } = &found[0].fix.as_ref().unwrap().changes[0] else {
            panic!()
        };
        assert!(
            after.starts_with("## Today\n\n10:30 Call with Sam\n\n## Activity\n"),
            "{after}"
        );
    }

    #[test]
    fn loose_activity_text_without_clock_has_no_fix() {
        let note = "# N\n\n## Activity\n\nTyped here.\n";
        let mut s = snap(&[("n.md", note)], &[]);
        s.time = None;
        let found = check(&Profile::default(), &s);
        let loose: Vec<_> = found.iter().filter(|f| f.rule == LOOSE).collect();
        assert_eq!(loose.len(), 1);
        assert!(loose[0].fix.is_none());
    }

    #[test]
    fn navigation_callouts_keep_their_links_in_any_note() {
        let files = ["contacts/people/ann/ann.md", "contacts/people/people.md"];
        // A root note, a wiki folder note and a navigation callout with other
        // metadata: aliases and paths there are button labels.
        let home = "# Home\n\n> [!navigation]\n> - [[contacts/people/ann/ann|Ann]]\n";
        let wiki = "# People\n\n> [!navigation|other-meta]\n> [[contacts/people/ann/ann|Ann]]\n";
        assert!(
            run(
                &[("HOME.md", home), ("contacts/people/people.md", wiki)],
                &files
            )
            .iter()
            .all(|f| f.rule != LINKS)
        );
        // The locations block is left to its own rule, unless that is off.
        let loc = "# A\n\n> [!navigation|locations]\n> - [[contacts/people/ann/ann|Ann]]\n";
        assert!(
            run(&[("a.md", loc)], &files)
                .iter()
                .all(|f| f.rule != LINKS)
        );
        let mut p = Profile::default();
        p.rules.insert(LOCATIONS.into(), RuleMode::Off);
        assert!(
            check(&p, &snap(&[("a.md", loc)], &files))
                .iter()
                .any(|f| f.rule == LINKS)
        );
    }
}
