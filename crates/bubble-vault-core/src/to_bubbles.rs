//! Note to Bubbles: loose paragraphs move into the Activity section, one
//! bubble per paragraph. A list stays one bubble. All bubbles get the same
//! time stamp, because the text has no time of its own.
//!
//! A daily note (`Request::daily`) is converted by its headings: the text
//! of each section becomes one bubble that starts with the heading path in
//! bold (`**Today · Meetings**`), on the day of the note. A section that
//! starts with a time (`14:00 Call`) gets that time. A heading whose text
//! all moved goes too; an empty heading that nothing moved from stays.

use crate::activity::{ActivityError, Bubble, Provenance, Speaker, add_bubble_with};
use crate::date::{Date, DateTime, Time};
use crate::profile::Profile;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request<'a> {
    pub at: DateTime,
    pub author: &'a str,
    /// Source label on each bubble, e.g. "Note to Bubbles".
    pub source: &'a str,
    /// Zero-based, inclusive line range (for a selection). Without it, the
    /// loose paragraphs between the title and the first `##` section move,
    /// and those typed inside the Activity section.
    pub lines: Option<(usize, usize)>,
    /// The day of a daily note (`rules::layout::daily_date`). Without a
    /// selection the note is then converted by its headings, and the
    /// bubbles land on this day.
    pub daily: Option<Date>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    pub note: String,
    pub count: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ToBubblesError {
    /// No paragraph or list qualifies.
    NothingToMove,
    Activity(ActivityError),
}

impl std::fmt::Display for ToBubblesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NothingToMove => write!(
                f,
                "no loose paragraph to move (headings, callouts, code, tables, comments and embeds other than images stay)"
            ),
            Self::Activity(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ToBubblesError {}

impl From<ActivityError> for ToBubblesError {
    fn from(e: ActivityError) -> Self {
        Self::Activity(e)
    }
}

/// A run of non-blank lines, `start..end` (exclusive).
#[derive(Debug, Clone, Copy)]
struct Block {
    start: usize,
    end: usize,
    movable: bool,
    list: bool,
}

pub fn note_to_bubbles(
    profile: &Profile,
    note: &str,
    request: &Request<'_>,
) -> Result<Moved, ToBubblesError> {
    let crlf = note.contains("\r\n");
    let normalized = note.replace("\r\n", "\n");
    let (bom, body) = match normalized.strip_prefix('\u{feff}') {
        Some(rest) => ("\u{feff}", rest),
        None => ("", normalized.as_str()),
    };
    let lines: Vec<&str> = body.split('\n').collect();
    let heading = format!("## {}", profile.activity.heading);

    let start = frontmatter_end(&lines);
    let blocks = blocks(&lines, start, &heading);

    let by_heading = request.lines.is_none() && request.daily.is_some();
    // One entry per bubble: its label and its blocks, in note order.
    let mut groups: Vec<Group> = Vec::new();
    // The `##` and deeper headings above the current block, with the index
    // of the innermost one in `blocks`.
    let mut path: Vec<(usize, &str)> = Vec::new();
    let mut section: Option<usize> = None;
    // Whole note: past the first `##` section, until the Activity heading.
    let mut skipping = false;
    for (at, block) in blocks.iter().enumerate() {
        // A setext `##` heading ends the Activity section, like `## X` does.
        if block.activity && block.subsection {
            break;
        }
        if let Some((level, title)) = block.heading
            && !block.activity
        {
            path.retain(|(l, _)| *l < level);
            if level > 1 {
                path.push((level, title));
                section = Some(at);
            } else {
                section = None;
            }
        }
        let wanted = match request.lines {
            Some((from, to)) => block.inner.start <= to && block.inner.end > from,
            None if block.activity || by_heading => true,
            None => {
                skipping |= block.subsection;
                !skipping
            }
        };
        if !wanted || !block.inner.movable {
            continue;
        }
        let section = section.filter(|_| by_heading && !block.activity);
        match groups.last_mut() {
            // The text of one section is one bubble.
            Some(last) if section.is_some() && last.section == section => {
                last.parts.push(block.inner)
            }
            // Lists separated only by blank lines stay one bubble.
            Some(last)
                if section.is_none()
                    && last.section.is_none()
                    && last.parts.last().is_some_and(|p| {
                        p.list
                            && block.inner.list
                            && lines[p.end..block.inner.start]
                                .iter()
                                .all(|l| l.trim().is_empty())
                    }) =>
            {
                if let Some(p) = last.parts.last_mut() {
                    p.end = block.inner.end
                }
            }
            _ => groups.push(Group {
                section,
                label: section.map(|_| {
                    let titles: Vec<&str> = path.iter().map(|(_, t)| *t).collect();
                    titles.join(" · ")
                }),
                parts: vec![block.inner],
            }),
        }
    }
    if groups.is_empty() {
        return Err(ToBubblesError::NothingToMove);
    }

    // Lines that leave the note: the moved blocks and, in a daily, the
    // headings they leave empty.
    let mut gone: Vec<(usize, usize)> = groups
        .iter()
        .flat_map(|g| g.parts.iter().map(|p| (p.start, p.end)))
        .collect();
    if by_heading {
        gone.extend(emptied_headings(&blocks, &gone));
    }
    gone.sort_unstable();

    let mut kept: Vec<&str> = Vec::with_capacity(lines.len());
    let mut next = gone.iter().peekable();
    let mut index = 0;
    while index < lines.len() {
        if let Some((start, end)) = next.peek()
            && *start == index
        {
            index = *end;
            next.next();
            continue;
        }
        let line = lines[index];
        // Collapse the blank lines a removed block leaves behind.
        let blank = line.trim().is_empty();
        // Nor does a note start with the blank line below a removed block.
        let leading = kept.is_empty() && index > 0;
        if !(blank && (leading || kept.last().is_some_and(|l: &&str| l.trim().is_empty()))) {
            kept.push(line);
        }
        index += 1;
    }
    let mut out = kept.join("\n");

    // A daily of a day still to come is written today.
    let mut day = request
        .daily
        .filter(|_| by_heading)
        .map(|d| d.min(request.at.date));
    for group in &groups {
        let body = group
            .parts
            .iter()
            .map(|p| lines[p.start..p.end].join("\n"))
            .collect::<Vec<_>>()
            .join("\n\n");
        let text = match &group.label {
            Some(label) if !label.is_empty() => format!("**{label}**\n\n{body}"),
            _ => body,
        };
        let mut own_time = day
            .and(group.label.as_ref())
            .and(leading_time(&text_start(&group.parts, &lines)));
        loop {
            let date = day.unwrap_or(request.at.date);
            let bubble = Bubble {
                at: DateTime {
                    date,
                    time: own_time.unwrap_or(request.at.time),
                },
                speaker: Speaker::Human,
                author: request.author,
                source: request.source,
                text: &text,
            };
            // Converted on another day: the hour it was written is not known.
            let provenance = Provenance {
                time_unknown: own_time.is_none() && date != request.at.date,
                ..Provenance::default()
            };
            match add_bubble_with(profile, &out, &bubble, &provenance) {
                Ok(added) => {
                    out = added;
                    break;
                }
                // The timeline already runs past the day of the note: the
                // bubble joins its newest day.
                Err(ActivityError::DayOutOfOrder { newest }) if day.is_some_and(|d| d < newest) => {
                    // A time in the text belongs to the day of the note.
                    day = Some(newest);
                    own_time = None;
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
    let out = format!("{bom}{out}");
    Ok(Moved {
        note: if crlf { out.replace('\n', "\r\n") } else { out },
        count: groups.len(),
    })
}

/// The blocks of one bubble.
struct Group {
    /// The index in the scanned blocks of the heading the text sits under;
    /// `None` for text that is its own bubble.
    section: Option<usize>,
    /// The heading path, in a daily.
    label: Option<String>,
    parts: Vec<Block>,
}

/// The first line of a group's text.
fn text_start(parts: &[Block], lines: &[&str]) -> String {
    parts
        .first()
        .map(|p| lines[p.start].trim().to_string())
        .unwrap_or_default()
}

/// `14:05` at the start of a line, followed by a space or the end.
fn leading_time(line: &str) -> Option<Time> {
    let (clock, _) = line.split_once(' ').unwrap_or((line, ""));
    let (hour, minute) = clock.split_once(':')?;
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if !(1..=2).contains(&hour.len()) || minute.len() != 2 || !digits(hour) || !digits(minute) {
        return None;
    }
    let (hour, minute) = (hour.parse().ok()?, minute.parse().ok()?);
    (hour < 24 && minute < 60).then_some(Time { hour, minute })
}

/// The line ranges of the `##` and deeper headings above the Activity
/// section that `gone` leaves without text: something below the heading
/// moved, and nothing is left until the next heading of its level or
/// higher. A deeper heading that stays keeps the headings above it.
fn emptied_headings(blocks: &[Scanned], gone: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let moved = |b: &Scanned| gone.contains(&(b.inner.start, b.inner.end));
    let mut out: Vec<(usize, usize)> = Vec::new();
    // Innermost first: a heading below is decided before the one above it.
    for (at, block) in blocks.iter().enumerate().rev() {
        let Some((level, _)) = block.heading else {
            continue;
        };
        if block.activity || level < 2 {
            continue;
        }
        let below: Vec<&Scanned> = blocks[at + 1..]
            .iter()
            .take_while(|b| !b.activity && b.heading.is_none_or(|(l, _)| l > level))
            .collect();
        let left = |b: &Scanned| match b.heading {
            Some(_) => out.contains(&(b.inner.start, b.inner.end)),
            None => moved(b),
        };
        let empty = below.iter().any(|b| moved(b)) && below.iter().all(|b| left(b));
        if empty {
            out.push((block.inner.start, block.inner.end));
        }
    }
    out
}

/// First line after the frontmatter, or 0 when there is none.
fn frontmatter_end(lines: &[&str]) -> usize {
    if lines.first().map(|l| l.trim_end()) != Some("---") {
        return 0;
    }
    lines
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, l)| matches!(l.trim_end(), "---" | "..."))
        .map_or(0, |(i, _)| i + 1)
}

struct Scanned<'a> {
    inner: Block,
    /// At or below the Activity heading: loose text there becomes bubbles.
    activity: bool,
    /// A `##` heading: the end of the loose text below the title.
    subsection: bool,
    /// A heading: its level and title.
    heading: Option<(usize, &'a str)>,
}

/// Split the body into blocks separated by blank lines. A fenced code block
/// is one block, blank lines included. Scanning ends at a `#` or `##`
/// heading after the Activity section.
fn blocks<'a>(lines: &[&'a str], start: usize, activity: &str) -> Vec<Scanned<'a>> {
    let mut out: Vec<Scanned<'a>> = Vec::new();
    let mut index = start;
    let mut in_activity = false;
    while index < lines.len() {
        let line = lines[index];
        if line.trim().is_empty() {
            index += 1;
            continue;
        }
        let trimmed = line.trim_start();
        if line.trim_end() == activity {
            in_activity = true;
            out.push(Scanned {
                inner: block(index, index + 1, false, false),
                activity: true,
                subsection: false,
                heading: None,
            });
            index += 1;
            continue;
        }
        let hashes = trimmed.bytes().take_while(|b| *b == b'#').count();
        if hashes > 0 && trimmed.as_bytes().get(hashes).is_none_or(|b| *b == b' ') {
            if in_activity && hashes <= 2 {
                break;
            }
            out.push(Scanned {
                inner: block(index, index + 1, false, false),
                activity: in_activity,
                subsection: hashes == 2,
                heading: Some((
                    hashes,
                    trimmed[hashes..].trim().trim_end_matches('#').trim_end(),
                )),
            });
            index += 1;
            continue;
        }
        if let Some(closer) = unclosed(trimmed) {
            // A comment or math block runs to its closer, blank lines included.
            let mut end = index + 1;
            while end < lines.len() {
                end += 1;
                if lines[end - 1].contains(closer) {
                    break;
                }
            }
            out.push(Scanned {
                inner: block(index, end, closer == "$$", false),
                activity: in_activity,
                subsection: false,
                heading: None,
            });
            index = end;
            continue;
        }
        if let Some((ch, len)) = fence(trimmed) {
            let mut end = index + 1;
            while end < lines.len() {
                let t = lines[end].trim();
                end += 1;
                if fence(t).is_some_and(|(c, l)| c == ch && l >= len) && t.bytes().all(|b| b == ch)
                {
                    break;
                }
            }
            out.push(Scanned {
                inner: block(index, end, false, false),
                activity: in_activity,
                subsection: false,
                heading: None,
            });
            index = end;
            continue;
        }
        let fixed = stays(trimmed) || is_rule(trimmed);
        let mut end = index + 1;
        let mut setext = None;
        while end < lines.len() {
            let next = lines[end];
            let t = next.trim_start();
            if next.trim().is_empty()
                || next.trim_end() == activity
                || fence(t).is_some()
                || (t.starts_with('#') && t.trim_start_matches('#').starts_with(' '))
                // Something that stays starts a block of its own.
                || (!fixed && (stays(t) || t.starts_with("$$")))
            {
                break;
            }
            let u = t.trim_end();
            if !fixed
                && !u.is_empty()
                && (u.bytes().all(|b| b == b'=') || u.bytes().all(|b| b == b'-'))
            {
                // A setext heading: the paragraph is its title.
                setext = Some(u.starts_with('-'));
                end += 1;
                break;
            }
            end += 1;
        }
        out.push(Scanned {
            inner: block(
                index,
                end,
                !fixed && setext.is_none(),
                is_list_item(trimmed),
            ),
            activity: in_activity,
            subsection: setext == Some(true),
            heading: setext.map(|dashes| (if dashes { 2 } else { 1 }, lines[index].trim())),
        });
        index = end;
    }
    out
}

/// Lines that never move, and that also end a paragraph above them:
/// callouts, quotes, tables, comments and embeds other than images.
fn stays(line: &str) -> bool {
    line.starts_with('>')
        || line.starts_with('|')
        || line.starts_with("<!--")
        || (line.starts_with("![[") && !image_embed(line))
        || line.starts_with("%%")
}

const IMAGE_EXTENSIONS: [&str; 11] = [
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif", "heic", "tif", "tiff",
];

/// Whether a line starting with `![[` embeds an image: those are loose
/// content and move into a bubble with their paragraph.
fn image_embed(line: &str) -> bool {
    let target = line
        .strip_prefix("![[")
        .and_then(|rest| rest.split("]]").next())
        .unwrap_or("");
    let path = target.split(['|', '#']).next().unwrap_or("").trim();
    path.rsplit_once('.').is_some_and(|(_, ext)| {
        IMAGE_EXTENSIONS
            .iter()
            .any(|known| known.eq_ignore_ascii_case(ext))
    })
}

/// The closer of a comment or math block opened but not closed on this line.
fn unclosed(line: &str) -> Option<&'static str> {
    if let Some(rest) = line.strip_prefix("<!--") {
        return (!rest.contains("-->")).then_some("-->");
    }
    ["%%", "$$"]
        .into_iter()
        .find(|mark| line.starts_with(mark) && line.matches(mark).count() % 2 == 1)
}

fn block(start: usize, end: usize, movable: bool, list: bool) -> Block {
    Block {
        start,
        end,
        movable,
        list,
    }
}

fn fence(line: &str) -> Option<(u8, usize)> {
    let ch = *line.as_bytes().first()?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let len = line.bytes().take_while(|b| *b == ch).count();
    (len >= 3).then_some((ch, len))
}

fn is_rule(line: &str) -> bool {
    let t: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    t.len() >= 3
        && ["-", "*", "_"]
            .iter()
            .any(|c| t.chars().all(|x| x.to_string() == *c))
}

fn is_list_item(line: &str) -> bool {
    if let Some(rest) = line.strip_prefix(['-', '*', '+']) {
        return rest.starts_with(' ');
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    digits > 0
        && matches!(line.as_bytes().get(digits), Some(b'.' | b')'))
        && line.as_bytes().get(digits + 1) == Some(&b' ')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(lines: Option<(usize, usize)>) -> Request<'static> {
        Request {
            at: DateTime::parse("2026-12-02T14:05").unwrap(),
            author: "Alex",
            source: "Note to Bubbles",
            lines,
            daily: None,
        }
    }

    fn run(note: &str, lines: Option<(usize, usize)>) -> Result<Moved, ToBubblesError> {
        note_to_bubbles(&Profile::default(), note, &request(lines))
    }

    #[test]
    fn moves_loose_paragraphs_and_keeps_the_rest() {
        let note = "---\ntype: note\n---\n# Call\n\nFirst point.\nSame paragraph.\n\n> [!info] stays\n\n- one\n- two\n\n- three\n\n```\ncode\n\nstays\n```\n\nLast point.\n\n## Details\n\nNot loose.\n";
        let moved = run(note, None).unwrap();
        assert_eq!(moved.count, 3);
        assert_eq!(
            moved.note,
            "---\ntype: note\n---\n# Call\n\n> [!info] stays\n\n```\ncode\n\nstays\n```\n\n## Details\n\nNot loose.\n\n## Activity\n\n> [!activity-day|2026-12-02] Wednesday 2 December 2026\n\n> [!activity-message|human] Alex\n> First point.\n> Same paragraph.\n>\n> *14:05 · Alex · Note to Bubbles*\n\n> [!activity-message|human] Alex\n> - one\n> - two\n>\n> - three\n>\n> *14:05 · Alex · Note to Bubbles*\n\n> [!activity-message|human] Alex\n> Last point.\n>\n> *14:05 · Alex · Note to Bubbles*\n"
        );
    }

    #[test]
    fn selection_moves_only_overlapping_blocks() {
        let note = "# N\n\nOne.\n\nTwo.\n\n## Later\n\nThree.\n\n## Activity\n\nold\n";
        // Line 8 is "Three." under a later section.
        let moved = run(note, Some((8, 8))).unwrap();
        assert_eq!(moved.count, 1);
        assert!(
            moved
                .note
                .starts_with("# N\n\nOne.\n\nTwo.\n\n## Later\n\n## Activity\n")
        );
        assert!(moved.note.contains("> Three.\n"));
        // Loose text inside Activity becomes a bubble too.
        let moved = run(note, Some((12, 12))).unwrap();
        assert_eq!(moved.count, 1);
        assert!(moved.note.ends_with("## Activity\n\n> [!activity-day|2026-12-02] Wednesday 2 December 2026\n\n> [!activity-message|human] Alex\n> old\n>\n> *14:05 · Alex · Note to Bubbles*\n"));
    }

    #[test]
    fn loose_text_inside_activity_becomes_bubbles() {
        let note = "# N\n\nIntro.\n\n## Overzicht\n\nStays.\n\n## Activity\n\n> [!activity-day|2026-12-02] Wednesday 2 December 2026\n\n> [!activity-message|human] Alex\n> test\n>\n> *14:00 · Alex · Add Bubble*\n\ntest\n123\n- paard";
        let moved = run(note, None).unwrap();
        assert_eq!(moved.count, 2);
        assert_eq!(
            moved.note,
            "# N\n\n## Overzicht\n\nStays.\n\n## Activity\n\n> [!activity-day|2026-12-02] Wednesday 2 December 2026\n\n> [!activity-message|human] Alex\n> test\n>\n> *14:00 · Alex · Add Bubble*\n\n> [!activity-message|human] Alex\n> Intro.\n>\n> *14:05 · Alex · Note to Bubbles*\n\n> [!activity-message|human] Alex\n> test\n> 123\n> - paard\n>\n> *14:05 · Alex · Note to Bubbles*\n"
        );
        // Only bubbles in Activity: nothing to move.
        assert_eq!(
            run(&moved.note.replace("Stays.\n\n", ""), None),
            Err(ToBubblesError::NothingToMove)
        );
    }

    #[test]
    fn nothing_loose_is_an_error() {
        assert_eq!(
            run(
                "# N\n\n> [!info] x\n\n![[x.base]]\n\n![[other note]]\n\n---\n",
                None
            ),
            Err(ToBubblesError::NothingToMove)
        );
    }

    #[test]
    fn image_paragraphs_move_in_order() {
        let note = "# N\n\nBefore.\n\n![[shot.PNG|300]]\nCaption.\n\n![[x.base]]\n\nAfter.\n";
        let moved = run(note, None).unwrap();
        assert_eq!(moved.count, 3);
        assert_eq!(
            moved.note,
            "# N\n\n![[x.base]]\n\n## Activity\n\n> [!activity-day|2026-12-02] Wednesday 2 December 2026\n\n> [!activity-message|human] Alex\n> Before.\n>\n> *14:05 · Alex · Note to Bubbles*\n\n> [!activity-message|human] Alex\n> ![[shot.PNG|300]]\n> Caption.\n>\n> *14:05 · Alex · Note to Bubbles*\n\n> [!activity-message|human] Alex\n> After.\n>\n> *14:05 · Alex · Note to Bubbles*\n"
        );
        // Text directly followed by an image: one bubble with both lines.
        let moved = run("# N\n\nText.\n![[x.png]]\n", None).unwrap();
        assert_eq!(moved.count, 1);
        assert!(moved.note.contains("> Text.\n> ![[x.png]]\n>\n"));
        // Text followed by a note embed: the embed still stays.
        let moved = run("# N\n\nText.\n![[note#Part]]\n", None).unwrap();
        assert_eq!(moved.count, 1);
        assert!(moved.note.starts_with("# N\n\n![[note#Part]]\n"));
    }

    #[test]
    fn comments_math_and_callouts_stay_whole() {
        let note = "# N\n\n<!--\n\nhidden\n\n-->\n\n%%\nprivate\n\nsecret\n%%\n\nText.\n> [!info] stays\n\n$$\na\n\nb\n$$\n";
        let moved = run(note, None).unwrap();
        assert_eq!(moved.count, 2);
        assert!(moved.note.starts_with(
            "# N\n\n<!--\n\nhidden\n\n-->\n\n%%\nprivate\n\nsecret\n%%\n\n> [!info] stays\n\n## Activity\n"
        ));
        assert!(moved.note.contains("> Text.\n>\n> *14:05"));
        assert!(moved.note.contains("> $$\n> a\n>\n> b\n> $$\n"));
    }

    #[test]
    fn setext_heading_stays_and_ends_the_loose_text() {
        let note = "# N\n\nOne.\n\nDetails\n---\n\nNot loose.\n";
        let moved = run(note, None).unwrap();
        assert_eq!(moved.count, 1);
        assert!(
            moved
                .note
                .starts_with("# N\n\nDetails\n---\n\nNot loose.\n\n## Activity\n")
        );
    }

    #[test]
    fn keeps_crlf_and_bom() {
        let moved = run("\u{feff}# N\r\n\r\nText.\r\n", None).unwrap();
        assert!(moved.note.starts_with("\u{feff}# N\r\n\r\n## Activity\r\n"));
        assert!(!moved.note.replace("\r\n", "").contains('\n'));
    }

    fn daily(note: &str, at: &str) -> Result<Moved, ToBubblesError> {
        let request = Request {
            at: DateTime::parse(at).unwrap(),
            daily: Some(Date::parse("2026-12-02").unwrap()),
            ..request(None)
        };
        note_to_bubbles(&Profile::default(), note, &request)
    }

    const DAILY: &str = "---\ntype: note\n---\n\nLoose line.\n\n## Yesterday\n\n- [x] Sam\n\n- Kim\n\n## Today\n\n### Meetings\n\n14:00 Call with Robin\n- [ ] Prepare\n\n### Notes\n\n> [!info] stays\n\nA thought.\n\n## Tomorrow\n";

    #[test]
    fn daily_sections_become_labelled_bubbles() {
        let moved = daily(DAILY, "2026-12-02T16:30").unwrap();
        assert_eq!(moved.count, 4);
        assert_eq!(
            moved.note,
            "---\ntype: note\n---\n\n## Today\n\n### Notes\n\n> [!info] stays\n\n## Tomorrow\n\n## Activity\n\n> [!activity-day|2026-12-02] Wednesday 2 December 2026\n\n> [!activity-message|human] Alex\n> Loose line.\n>\n> *16:30 · Alex · Note to Bubbles*\n\n> [!activity-message|human] Alex\n> **Yesterday**\n>\n> - [x] Sam\n>\n> - Kim\n>\n> *16:30 · Alex · Note to Bubbles*\n\n> [!activity-message|human] Alex\n> **Today · Meetings**\n>\n> 14:00 Call with Robin\n> - [ ] Prepare\n>\n> *14:00 · Alex · Note to Bubbles*\n\n> [!activity-message|human] Alex\n> **Today · Notes**\n>\n> A thought.\n>\n> *16:30 · Alex · Note to Bubbles*\n"
        );
        // An empty subheading keeps the heading above it.
        let nested = daily(
            "## A\n\nKeep\n\n## B\n\n### C\n\nText\n\n### D\n\n## E\n",
            "2026-12-02T16:30",
        )
        .unwrap();
        assert!(
            nested
                .note
                .starts_with("## B\n\n### D\n\n## E\n\n## Activity\n"),
            "{}",
            nested.note
        );
        // A second run finds nothing: the headings that are left are empty.
        assert_eq!(
            daily(&moved.note, "2026-12-02T17:00"),
            Err(ToBubblesError::NothingToMove)
        );
    }

    #[test]
    fn daily_converted_later_keeps_its_day_without_a_time() {
        let moved = daily(
            "## Today\n\nDone.\n\n## Plan\n\n9:15 Stand-up\n",
            "2026-12-05T10:00",
        )
        .unwrap();
        assert_eq!(
            moved.note,
            "## Activity\n\n> [!activity-day|2026-12-02] Wednesday 2 December 2026\n\n> [!activity-message|human] Alex\n> **Today**\n>\n> Done.\n>\n> *— · Alex · Note to Bubbles*\n\n> [!activity-message|human] Alex\n> **Plan**\n>\n> 9:15 Stand-up\n>\n> *09:15 · Alex · Note to Bubbles*\n"
        );
        // A timeline that already runs past the day of the note: the bubble
        // joins its newest day.
        let later = "## Today\n\nMore.\n\n## Activity\n\n> [!activity-day|2026-12-04] Friday 4 December 2026\n";
        let moved = daily(later, "2026-12-05T10:00").unwrap();
        assert!(moved.note.ends_with(
            "> [!activity-day|2026-12-04] Friday 4 December 2026\n\n> [!activity-message|human] Alex\n> **Today**\n>\n> More.\n>\n> *— · Alex · Note to Bubbles*\n"
        ));
        // There a time in the text is not the time of the bubble.
        let moved = daily(&later.replace("More.", "8:00 More."), "2026-12-05T10:00").unwrap();
        assert!(
            moved
                .note
                .ends_with("> 8:00 More.\n>\n> *— · Alex · Note to Bubbles*\n")
        );
        // A daily of a later day is written today, so New bubble keeps working.
        let moved = daily("## Plan\n\n+1:30 no time\n", "2026-11-30T09:00").unwrap();
        assert!(
            moved.note.contains("> [!activity-day|2026-11-30]"),
            "{}",
            moved.note
        );
        assert!(moved.note.contains("*09:00 · Alex"), "{}", moved.note);
    }

    #[test]
    fn daily_selection_and_other_notes_ignore_headings() {
        // A selection moves those lines only, as in any note.
        let request = Request {
            daily: Some(Date::parse("2026-12-02").unwrap()),
            ..request(Some((2, 2)))
        };
        let moved =
            note_to_bubbles(&Profile::default(), "## Today\n\nOne.\n\nTwo.\n", &request).unwrap();
        assert_eq!(moved.count, 1);
        assert!(moved.note.starts_with("## Today\n\nTwo.\n\n## Activity\n"));
        assert!(moved.note.contains("> One.\n>\n> *14:05"));
        // Without a day, text under a heading stays.
        assert_eq!(
            run("## Today\n\nOne.\n", None),
            Err(ToBubblesError::NothingToMove)
        );
    }

    #[test]
    fn activity_not_last_is_reported() {
        let note = "# N\n\nText.\n\n## Activity\n\n## After\n";
        assert!(matches!(
            run(note, None),
            Err(ToBubblesError::Activity(
                ActivityError::NotLastSection { .. }
            ))
        ));
    }
}
