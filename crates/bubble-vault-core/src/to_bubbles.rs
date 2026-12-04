//! Note to Bubbles: loose paragraphs move into the Activity section, one
//! bubble per paragraph. A list stays one bubble. All bubbles get the same
//! time stamp, because the text has no time of its own.

use crate::activity::{ActivityError, Bubble, Speaker, add_bubble};
use crate::date::DateTime;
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

    let mut taken: Vec<Block> = Vec::new();
    // Whole note: past the first `##` section, until the Activity heading.
    let mut skipping = false;
    for block in blocks {
        // A setext `##` heading ends the Activity section, like `## X` does.
        if block.activity && block.subsection {
            break;
        }
        let wanted = match request.lines {
            Some((from, to)) => block.inner.start <= to && block.inner.end > from,
            None if block.activity => true,
            None => {
                skipping |= block.subsection;
                !skipping
            }
        };
        if !wanted || !block.inner.movable {
            continue;
        }
        // Lists separated only by blank lines stay one bubble.
        match taken.last_mut() {
            Some(last)
                if last.list
                    && block.inner.list
                    && lines[last.end..block.inner.start]
                        .iter()
                        .all(|l| l.trim().is_empty()) =>
            {
                last.end = block.inner.end
            }
            _ => taken.push(block.inner),
        }
    }
    if taken.is_empty() {
        return Err(ToBubblesError::NothingToMove);
    }

    let mut kept: Vec<&str> = Vec::with_capacity(lines.len());
    let mut next = taken.iter().peekable();
    let mut index = 0;
    while index < lines.len() {
        if let Some(block) = next.peek()
            && block.start == index
        {
            index = block.end;
            next.next();
            continue;
        }
        let line = lines[index];
        // Collapse the blank lines a removed block leaves behind.
        let blank = line.trim().is_empty();
        if !(blank && kept.last().is_some_and(|l: &&str| l.trim().is_empty())) {
            kept.push(line);
        }
        index += 1;
    }
    let mut out = kept.join("\n");

    for block in &taken {
        let text = lines[block.start..block.end].join("\n");
        let bubble = Bubble {
            at: request.at,
            speaker: Speaker::Human,
            author: request.author,
            source: request.source,
            text: &text,
        };
        out = add_bubble(profile, &out, &bubble)?;
    }
    let out = format!("{bom}{out}");
    Ok(Moved {
        note: if crlf { out.replace('\n', "\r\n") } else { out },
        count: taken.len(),
    })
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

struct Scanned {
    inner: Block,
    /// At or below the Activity heading: loose text there becomes bubbles.
    activity: bool,
    /// A `##` heading: the end of the loose text below the title.
    subsection: bool,
}

/// Split the body into blocks separated by blank lines. A fenced code block
/// is one block, blank lines included. Scanning ends at a `#` or `##`
/// heading after the Activity section.
fn blocks(lines: &[&str], start: usize, activity: &str) -> Vec<Scanned> {
    let mut out: Vec<Scanned> = Vec::new();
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
