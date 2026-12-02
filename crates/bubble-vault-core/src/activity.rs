//! The Activity section: day headers and message bubbles.

use crate::date::{Date, DateTime};
use crate::profile::Profile;

/// Who wrote a bubble. The kind becomes the callout's metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speaker {
    Human,
    Assistant,
}

impl Speaker {
    fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Assistant => "assistant",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bubble<'a> {
    pub at: DateTime,
    pub speaker: Speaker,
    pub author: &'a str,
    /// Where the bubble came from, e.g. "Add Bubble" or "Quick Note".
    pub source: &'a str,
    pub text: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ActivityError {
    EmptyText,
    /// Another heading follows the Activity section; appending would put the
    /// bubble in the wrong section.
    NotLastSection {
        line: usize,
    },
    /// The newest day header is later than the bubble's date.
    DayOutOfOrder {
        newest: Date,
    },
    /// An author or source label holds a line break or other control
    /// character, which would break the callout.
    BadLabel(String),
}

impl std::fmt::Display for ActivityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyText => write!(f, "the bubble has no text"),
            Self::NotLastSection { line } => write!(
                f,
                "Activity is not the last section (another heading on line {line}); move that section above Activity first"
            ),
            Self::BadLabel(label) => write!(
                f,
                "author and source must be one line without control characters: {label:?}"
            ),
            Self::DayOutOfOrder { newest } => write!(
                f,
                "Activity already has a later day ({newest}); refusing to add an older bubble at the end"
            ),
        }
    }
}

impl std::error::Error for ActivityError {}

/// `> [!activity-day|2026-12-02] Wednesday 2 December 2026`
pub fn render_day_header(profile: &Profile, date: Date) -> String {
    format!(
        "> [!{}|{}] {}",
        profile.activity.day_callout,
        date,
        date.long(profile.locale)
    )
}

/// One bubble as a callout, with blank lines in the text kept inside it.
pub fn render_bubble(profile: &Profile, bubble: &Bubble<'_>) -> Result<String, ActivityError> {
    let text = bubble.text.trim();
    if text.is_empty() {
        return Err(ActivityError::EmptyText);
    }
    for label in [bubble.author, bubble.source] {
        if label.trim().is_empty() || label.chars().any(char::is_control) {
            return Err(ActivityError::BadLabel(label.to_string()));
        }
    }
    let mut out = format!(
        "> [!{}|{}] {}\n",
        profile.activity.message_callout,
        bubble.speaker.as_str(),
        bubble.author
    );
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            out.push_str(">\n");
        } else {
            out.push_str("> ");
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push_str(">\n");
    out.push_str(&format!(
        "> *{} · {} · {}*",
        bubble.at.time, bubble.author, bubble.source
    ));
    Ok(out)
}

/// Return the note text with one bubble appended to its Activity section.
/// Creates the section and the day header when they are missing.
pub fn add_bubble(
    profile: &Profile,
    note: &str,
    bubble: &Bubble<'_>,
) -> Result<String, ActivityError> {
    let crlf = note.contains("\r\n");
    let normalized;
    let note = if crlf {
        normalized = note.replace("\r\n", "\n");
        normalized.as_str()
    } else {
        note
    };
    let rendered = render_bubble(profile, bubble)?;
    let heading = format!("## {}", profile.activity.heading);
    let day_prefix = format!("> [!{}|", profile.activity.day_callout);

    // The open fence: its character and length. A fence closes only with
    // the same character repeated at least as often.
    let mut fence: Option<(u8, usize)> = None;
    let mut activity_line: Option<usize> = None;
    let mut newest_day: Option<Date> = None;
    for (index, line) in note.lines().enumerate() {
        let trimmed = line.trim_start();
        if let Some((ch, len)) = fence_marker(trimmed) {
            match fence {
                None => fence = Some((ch, len)),
                Some((open, open_len))
                    if open == ch
                        && len >= open_len
                        && trimmed.trim_end().bytes().all(|b| b == ch) =>
                {
                    fence = None
                }
                Some(_) => {}
            }
            continue;
        }
        if fence.is_some() {
            continue;
        }
        if activity_line.is_none() {
            if line.trim_end() == heading {
                activity_line = Some(index);
            }
            continue;
        }
        if is_section_heading(line) {
            return Err(ActivityError::NotLastSection { line: index + 1 });
        }
        if let Some(rest) = line.strip_prefix(&day_prefix)
            && let Some((date, _)) = rest.split_once(']')
            && let Ok(date) = Date::parse(date)
        {
            newest_day = Some(date);
        }
    }

    let mut out = note.trim_end().to_string();
    if activity_line.is_none() {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(&heading);
    }
    match newest_day {
        Some(newest) if newest > bubble.at.date => {
            return Err(ActivityError::DayOutOfOrder { newest });
        }
        Some(newest) if newest == bubble.at.date => {}
        _ => {
            out.push_str("\n\n");
            out.push_str(&render_day_header(profile, bubble.at.date));
        }
    }
    out.push_str("\n\n");
    out.push_str(&rendered);
    out.push('\n');
    Ok(if crlf { out.replace('\n', "\r\n") } else { out })
}

/// A code fence opener or closer: three or more backticks or tildes.
fn fence_marker(line: &str) -> Option<(u8, usize)> {
    let ch = *line.as_bytes().first()?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let len = line.bytes().take_while(|b| *b == ch).count();
    (len >= 3).then_some((ch, len))
}

/// `#` or `##` headings end the Activity section; deeper headings may live
/// inside bubbles' surrounding text and are left alone.
fn is_section_heading(line: &str) -> bool {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    (hashes == 1 || hashes == 2) && line.as_bytes().get(hashes) == Some(&b' ')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::Locale;

    fn at(text: &str) -> DateTime {
        DateTime::parse(text).unwrap()
    }

    fn bubble(at_text: &str, text: &'static str) -> Bubble<'static> {
        Bubble {
            at: at(at_text),
            speaker: Speaker::Human,
            author: "Alex",
            source: "Add Bubble",
            text,
        }
    }

    #[test]
    fn creates_activity_and_day_header() {
        let note = "# Call\n\nNotes.\n";
        let out = add_bubble(
            &Profile::default(),
            note,
            &bubble("2026-12-02T14:05", "Supplier moves to Friday."),
        )
        .unwrap();
        assert_eq!(
            out,
            "# Call\n\nNotes.\n\n## Activity\n\n> [!activity-day|2026-12-02] Wednesday 2 December 2026\n\n> [!activity-message|human] Alex\n> Supplier moves to Friday.\n>\n> *14:05 · Alex · Add Bubble*\n"
        );
    }

    #[test]
    fn same_day_reuses_header_and_is_stable() {
        let p = Profile::default();
        let first = add_bubble(&p, "# N\n", &bubble("2026-12-02T09:00", "one")).unwrap();
        let second = add_bubble(&p, &first, &bubble("2026-12-02T10:00", "two")).unwrap();
        assert_eq!(second.matches("[!activity-day|").count(), 1);
        assert!(second.ends_with("> two\n>\n> *10:00 · Alex · Add Bubble*\n"));
    }

    #[test]
    fn new_day_gets_new_header_in_locale() {
        let p = Profile {
            locale: Locale::Nl,
            ..Profile::default()
        };
        let first = add_bubble(&p, "# N\n", &bubble("2026-11-09T09:00", "one")).unwrap();
        let second = add_bubble(&p, &first, &bubble("2026-11-10T09:00", "two")).unwrap();
        assert!(second.contains("> [!activity-day|2026-11-10] Dinsdag 10 november 2026"));
        assert_eq!(second.matches("[!activity-day|").count(), 2);
    }

    #[test]
    fn multi_paragraph_text_stays_inside_the_callout() {
        let out = render_bubble(
            &Profile::default(),
            &bubble("2026-12-02T14:05", "First.\n\n- a\n- b\n"),
        )
        .unwrap();
        assert_eq!(
            out,
            "> [!activity-message|human] Alex\n> First.\n>\n> - a\n> - b\n>\n> *14:05 · Alex · Add Bubble*"
        );
    }

    #[test]
    fn refuses_when_activity_is_not_last() {
        let note = "# N\n\n## Activity\n\nx\n\n## Later\n";
        assert_eq!(
            add_bubble(&Profile::default(), note, &bubble("2026-12-02T09:00", "t")),
            Err(ActivityError::NotLastSection { line: 7 })
        );
    }

    #[test]
    fn headings_in_code_fences_are_ignored() {
        let note = "# N\n\n## Activity\n\n```md\n## not a heading\n```\n";
        assert!(add_bubble(&Profile::default(), note, &bubble("2026-12-02T09:00", "t")).is_ok());
    }

    #[test]
    fn mixed_fences_do_not_hide_the_heading() {
        let note = "# N\n\n~~~\n```\n~~~\n\n## Activity\n";
        let out = add_bubble(&Profile::default(), note, &bubble("2026-12-02T09:00", "t")).unwrap();
        assert_eq!(out.matches("## Activity").count(), 1);
    }

    #[test]
    fn keeps_crlf_line_endings() {
        let note = "# N\r\n\r\nBody.\r\n";
        let out = add_bubble(&Profile::default(), note, &bubble("2026-12-02T09:00", "t")).unwrap();
        assert!(out.contains("\r\n## Activity\r\n"));
        assert_eq!(out.matches('\n').count(), out.matches("\r\n").count());
    }

    #[test]
    fn refuses_older_day_and_empty_text() {
        let p = Profile::default();
        let note = add_bubble(&p, "# N\n", &bubble("2026-12-02T09:00", "one")).unwrap();
        assert!(matches!(
            add_bubble(&p, &note, &bubble("2026-12-01T09:00", "old")),
            Err(ActivityError::DayOutOfOrder { .. })
        ));
        assert_eq!(
            add_bubble(&p, &note, &bubble("2026-12-02T09:00", "  \n ")),
            Err(ActivityError::EmptyText)
        );
    }
}
