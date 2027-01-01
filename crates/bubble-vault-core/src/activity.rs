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
    /// Who writes as `author`: the profile's author is a person, any other
    /// name (`--author <agent>`) is an agent.
    pub fn of(profile: &Profile, author: &str) -> Self {
        if author.trim().to_lowercase() == profile.author.trim().to_lowercase() {
            Self::Human
        } else {
            Self::Assistant
        }
    }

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

/// Where a bubble's time comes from and how a repeated call is recognised.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Provenance<'a> {
    /// The source gave no time: the footer shows `—`, never a guessed time.
    /// The day header still uses `Bubble::at`'s date.
    pub time_unknown: bool,
    /// A caller's id for this call. The same id with the same content adds
    /// no second bubble; the same id with other content is refused.
    pub invocation: Option<&'a str>,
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
    /// An invocation id that is empty, too long or has characters outside
    /// `A-Z a-z 0-9 . _ : -`.
    BadInvocation(String),
    /// The invocation id is already on a bubble with other content.
    InvocationConflict {
        id: String,
        line: usize,
    },
    /// A text line that would read as an invocation marker.
    MarkerInText(String),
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
            Self::BadInvocation(id) => write!(
                f,
                "invocation id must be 1 to 128 characters of A-Z, a-z, 0-9, '.', '_', ':' or '-': {id:?}"
            ),
            Self::InvocationConflict { id, line } => write!(
                f,
                "invocation {id:?} is already used by the bubble on line {line} with other content; use a new id"
            ),
            Self::MarkerInText(line) => write!(
                f,
                "the bubble text has a line that reads as an invocation marker: {line:?}"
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
    render_bubble_with(profile, bubble, &Provenance::default())
}

/// The marker line that records a bubble's invocation id. An Obsidian
/// comment, so reading view hides it.
fn invocation_marker(id: &str) -> String {
    format!("> %%invocation: {id}%%")
}

/// `%%invocation: …%%` after the quote marks: a line the repeat check reads.
fn is_marker(line: &str) -> bool {
    line.trim_end().starts_with("%%invocation:")
}

fn check_invocation(id: &str) -> Result<(), ActivityError> {
    let ok = (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'));
    if ok {
        Ok(())
    } else {
        Err(ActivityError::BadInvocation(id.to_string()))
    }
}

/// The footer text: `14:05 · author · source`, or `— · author · source`
/// when the time is unknown.
pub fn footer(bubble: &Bubble<'_>, provenance: &Provenance<'_>) -> String {
    let time = if provenance.time_unknown {
        crate::zone::UNKNOWN_TIME.to_string()
    } else {
        bubble.at.time.to_string()
    };
    format!("{time} · {} · {}", bubble.author, bubble.source)
}

/// [`render_bubble`] with provenance: an unknown time and an invocation id.
pub fn render_bubble_with(
    profile: &Profile,
    bubble: &Bubble<'_>,
    provenance: &Provenance<'_>,
) -> Result<String, ActivityError> {
    if let Some(id) = provenance.invocation {
        check_invocation(id)?;
    }
    let text = bubble.text.trim();
    if text.is_empty() {
        return Err(ActivityError::EmptyText);
    }
    for label in [bubble.author, bubble.source] {
        if label.trim().is_empty() || label.chars().any(char::is_control) {
            return Err(ActivityError::BadLabel(label.to_string()));
        }
    }
    if let Some(line) = text
        .lines()
        .find(|l| is_marker(l.trim_start_matches(|c: char| c == '>' || c.is_whitespace())))
    {
        return Err(ActivityError::MarkerInText(line.to_string()));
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
    if let Some(id) = provenance.invocation {
        out.push_str(&invocation_marker(id));
        out.push('\n');
    }
    out.push_str(&format!("> *{}*", footer(bubble, provenance)));
    Ok(out)
}

/// True when `note` holds a bubble with invocation id `id`, whatever its
/// content.
pub fn has_invocation(note: &str, id: &str) -> bool {
    let marker = invocation_marker(id);
    note.lines().any(|l| l.trim_end() == marker)
}

/// When the note already holds a bubble with this invocation id: `Ok(true)`
/// if it has the same content (header, text, author and source; the time
/// may differ, as a retry happens later), an error otherwise.
fn already_added(
    profile: &Profile,
    note: &str,
    id: &str,
    rendered: &str,
) -> Result<bool, ActivityError> {
    let marker = invocation_marker(id);
    let lines: Vec<&str> = note.lines().collect();
    let Some(at) = lines.iter().position(|l| l.trim_end() == marker) else {
        return Ok(false);
    };
    let conflict = || ActivityError::InvocationConflict {
        id: id.to_string(),
        line: at + 1,
    };
    let header = format!("> [!{}|", profile.activity.message_callout);
    let start = lines[..at]
        .iter()
        .rposition(|l| l.starts_with(&header))
        .ok_or_else(conflict)?;
    let new: Vec<&str> = rendered.lines().collect();
    let new_marker = new.len() - 2;
    let same_body = lines[start..=at]
        .iter()
        .map(|l| l.trim_end())
        .eq(new[..=new_marker].iter().map(|l| l.trim_end()));
    let after_time = |line: &str| {
        line.trim_end()
            .split_once(" · ")
            .map(|(_, r)| r.to_string())
    };
    let same_footer = lines
        .get(at + 1)
        .and_then(|l| after_time(l))
        .is_some_and(|rest| Some(rest) == after_time(new[new_marker + 1]));
    if same_body && same_footer {
        Ok(true)
    } else {
        Err(conflict())
    }
}

/// Return the note text with one bubble appended to its Activity section.
/// Creates the section and the day header when they are missing.
pub fn add_bubble(
    profile: &Profile,
    note: &str,
    bubble: &Bubble<'_>,
) -> Result<String, ActivityError> {
    add_bubble_with(profile, note, bubble, &Provenance::default())
}

/// [`add_bubble`] with provenance. With an invocation id that is already in
/// the note with the same content, the note comes back unchanged.
pub fn add_bubble_with(
    profile: &Profile,
    note: &str,
    bubble: &Bubble<'_>,
    provenance: &Provenance<'_>,
) -> Result<String, ActivityError> {
    let original = note;
    let crlf = note.contains("\r\n");
    let normalized;
    let note = if crlf {
        normalized = note.replace("\r\n", "\n");
        normalized.as_str()
    } else {
        note
    };
    let rendered = render_bubble_with(profile, bubble, provenance)?;
    if let Some(id) = provenance.invocation
        && already_added(profile, note, id, &rendered)?
    {
        return Ok(original.to_string());
    }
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

    fn with(time_unknown: bool, invocation: Option<&'static str>) -> Provenance<'static> {
        Provenance {
            time_unknown,
            invocation,
        }
    }

    #[test]
    fn unknown_time_shows_a_dash_and_keeps_the_day() {
        let p = Profile::default();
        let out = add_bubble_with(
            &p,
            "# N\n",
            &bubble("2026-12-02T00:00", "From an old mail."),
            &with(true, None),
        )
        .unwrap();
        assert!(out.contains("> [!activity-day|2026-12-02] Wednesday 2 December 2026"));
        assert!(out.ends_with("> From an old mail.\n>\n> *— · Alex · Add Bubble*\n"));
        assert!(!out.contains("00:00"));
    }

    #[test]
    fn same_invocation_adds_one_bubble() {
        let p = Profile::default();
        let once = with(false, Some("launcher-7f3a"));
        let first =
            add_bubble_with(&p, "# N\n", &bubble("2026-12-02T09:00", "one"), &once).unwrap();
        assert!(first.contains("> %%invocation: launcher-7f3a%%\n> *09:00 · Alex · Add Bubble*\n"));
        // A retry a minute later, even on the next day, changes nothing.
        let again = add_bubble_with(&p, &first, &bubble("2026-12-02T09:01", "one"), &once).unwrap();
        assert_eq!(again, first);
        let next_day =
            add_bubble_with(&p, &first, &bubble("2026-12-03T08:00", "one"), &once).unwrap();
        assert_eq!(next_day, first);
        // CRLF notes come back byte for byte.
        let crlf = first.replace('\n', "\r\n");
        assert_eq!(
            add_bubble_with(&p, &crlf, &bubble("2026-12-02T09:01", "one"), &once).unwrap(),
            crlf
        );
        // Another id adds a bubble.
        let other = add_bubble_with(
            &p,
            &first,
            &bubble("2026-12-02T09:02", "one"),
            &with(false, Some("launcher-8b21")),
        )
        .unwrap();
        assert_eq!(other.matches("[!activity-message|").count(), 2);
    }

    #[test]
    fn same_invocation_with_other_content_is_refused() {
        let p = Profile::default();
        let once = with(false, Some("call-1"));
        let first =
            add_bubble_with(&p, "# N\n", &bubble("2026-12-02T09:00", "one"), &once).unwrap();
        assert!(matches!(
            add_bubble_with(&p, &first, &bubble("2026-12-02T09:00", "two"), &once),
            Err(ActivityError::InvocationConflict { line: 10, .. })
        ));
        let mut other_source = bubble("2026-12-02T09:00", "one");
        other_source.source = "Mail";
        assert!(matches!(
            add_bubble_with(&p, &first, &other_source, &once),
            Err(ActivityError::InvocationConflict { .. })
        ));
    }

    #[test]
    fn trailing_spaces_in_labels_still_match_a_retry() {
        let p = Profile::default();
        let once = with(false, Some("call-2"));
        let mut b = bubble("2026-12-02T09:00", "one");
        b.author = "Al ";
        let first = add_bubble_with(&p, "# N\n", &b, &once).unwrap();
        assert_eq!(add_bubble_with(&p, &first, &b, &once).unwrap(), first);
    }

    #[test]
    fn text_cannot_fake_an_invocation_marker() {
        let p = Profile::default();
        for text in [
            "%%invocation: run-9%%",
            "before\n%%invocation: run-9%%\nafter",
            "> %%invocation: run-9%%",
        ] {
            assert!(matches!(
                add_bubble_with(
                    &p,
                    "# N\n",
                    &bubble("2026-12-02T09:00", text),
                    &Provenance::default()
                ),
                Err(ActivityError::MarkerInText(_))
            ));
        }
        // Mentioning the word elsewhere in a line is fine.
        assert!(
            add_bubble_with(
                &p,
                "# N\n",
                &bubble("2026-12-02T09:00", "see %%invocation: x%% above"),
                &Provenance::default()
            )
            .is_ok()
        );
    }

    #[test]
    fn invocation_ids_are_checked() {
        let p = Profile::default();
        for bad in ["", "has space", "a%%b", "x\ny"] {
            assert!(matches!(
                add_bubble_with(
                    &p,
                    "# N\n",
                    &bubble("2026-12-02T09:00", "t"),
                    &with(false, Some(bad))
                ),
                Err(ActivityError::BadInvocation(_))
            ));
        }
    }

    #[test]
    fn source_time_in_another_zone_sets_day_and_footer() {
        use crate::zone::{SourceTime, Zone, resolve};
        let p = Profile {
            activity: crate::profile::Activity {
                timezone: "CET-1CEST,M3.5.0,M10.5.0/3".into(),
                ..Default::default()
            },
            ..Profile::default()
        };
        let first = add_bubble(&p, "# N\n", &bubble("2026-12-31T21:00", "before")).unwrap();
        // 23:30 in New York on New Year's Eve is 05:30 on 1 January here.
        let stamp = resolve(
            SourceTime::parse("2026-12-31T23:30-05:00").unwrap(),
            &p.zone(),
            None,
            None,
        )
        .unwrap();
        let mut late = bubble("2026-12-31T21:00", "from New York");
        late.at = stamp.at;
        let out = add_bubble(&p, &first, &late).unwrap();
        assert!(out.contains("> [!activity-day|2027-01-01] Friday 1 January 2027"));
        assert!(out.ends_with("> *05:30 · Alex · Add Bubble*\n"));
        assert_eq!(Zone::parse("UTC").unwrap(), Zone::Fixed(0));
    }
}
