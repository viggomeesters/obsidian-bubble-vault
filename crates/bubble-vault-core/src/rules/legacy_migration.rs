//! The migration part of `event-legacy`: traces an older vault tool
//! (viggobsidian, with Codex agents) left in events when they were moved
//! into Bubble Vault. Nothing reads them any more:
//!
//! - the frontmatter keys `legacy_source_anchors`, `request_sha256`,
//!   `uitvoerder` and the `history` map (its summaries are excerpts of the
//!   note itself);
//! - `source_path` with `source_observed_sha256`, when the path points into
//!   the vault, no longer exists and the note names no `source_vault` or
//!   `source_archive` (then the path is provenance of an archive and stays);
//! - `<!-- viggobsidian:… -->` comment lines in bubbles;
//! - a `[Vorige versie](_source-assets/….md.txt)` line (the file stays);
//! - `### Bijdrage` blocks above Activity, and every other `###` block
//!   there whose first line is a byline (`### Status · 🟠 in progress ·
//!   26 Oct 2026` with `` `12:26 · Codex · vault-task` ``): each becomes a
//!   bubble in Activity, with the time, author and source of its byline,
//!   dated from that line, else from the heading's own date, else from the
//!   nearest dated heading above it, else from `created` or `event_date`.
//!   Another heading opens the bubble in bold, without its date.

use crate::date::{Date, Time};
use crate::frontmatter;
use crate::profile::Profile;

const DEAD_KEYS: [&str; 4] = [
    "legacy_source_anchors",
    "request_sha256",
    "uitvoerder",
    "history",
];
const CONTRIBUTION: &str = "### Bijdrage";

/// Drop the dead migration keys. `exists` says whether a vault path exists;
/// `None` leaves `source_path` alone (in a note that keeps a source, the path
/// often names an outside archive).
///
/// A key the profile names as a field of its tasks (`tasks.create`) is alive
/// in a task.
pub(super) fn clean_keys(
    profile: &Profile,
    note: &str,
    exists: Option<&dyn Fn(&str) -> bool>,
) -> (String, bool) {
    let create = &profile.tasks.create;
    let fields = [
        &create.kind_field,
        &create.priority_field,
        &create.assignee_field,
    ];
    let task = crate::task::is_task(note);
    let mut note = note.to_string();
    let mut changed = false;
    for key in DEAD_KEYS {
        if !(task && fields.iter().any(|f| *f == key))
            && frontmatter::has(&note, key)
            && let Ok(next) = frontmatter::set(&note, key, None)
        {
            note = next;
            changed = true;
        }
    }
    let archived = ["source_vault", "source_archive"]
        .iter()
        .any(|k| frontmatter::has(&note, k));
    if !archived
        && let Some(exists) = exists
        && let Some(path) = frontmatter::get(&note, "source_path")
        && is_vault_path(&path)
        && !exists(path.trim_end_matches('/'))
    {
        for key in ["source_path", "source_observed_sha256"] {
            if let Ok(next) = frontmatter::set(&note, key, None) {
                note = next;
            }
        }
        changed = true;
    }
    (note, changed)
}

/// A relative path inside the vault: no root, drive, backslash or `..`.
fn is_vault_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with(['/', '[', '~'])
        && !path.contains(['\\', ':'])
        && !path.split('/').any(|s| s == ".." || s == ".")
}

/// A `> <!-- viggobsidian:… -->` line directly inside a callout; deeper
/// quotes (a cited copy of an old note) keep theirs.
fn is_comment(line: &str) -> bool {
    line.strip_prefix("> ").is_some_and(|rest| {
        let rest = rest.trim_start_matches(' ');
        rest.starts_with("<!-- viggobsidian:")
            && rest.trim_end().ends_with("-->")
            && rest.matches("-->").count() == 1
    })
}

/// The first line of the callout that line `i` belongs to.
fn callout_start<'a>(lines: &[&'a str], i: usize) -> &'a str {
    let mut k = i;
    while k > 0 && bare(lines[k - 1]).starts_with('>') {
        k -= 1;
    }
    bare(lines[k])
}

fn is_previous_version(line: &str) -> bool {
    let Some(rest) = line
        .trim_end()
        .strip_prefix("[Vorige versie](_source-assets/")
    else {
        return false;
    };
    let rest = rest.strip_suffix('.').unwrap_or(rest);
    rest.strip_suffix(".md.txt)")
        .is_some_and(|name| !name.is_empty() && !name.contains([')', '(', ' ']))
}

fn bare(line: &str) -> &str {
    line.trim_end_matches(['\n', '\r'])
}

fn blank(line: &str) -> bool {
    line.trim().is_empty()
}

/// Drop the comment lines and the previous-version links.
pub(super) fn clean_lines(body: &str) -> (String, Vec<&'static str>) {
    let lines: Vec<&str> = body.split_inclusive('\n').collect();
    let mut drop = vec![false; lines.len()];
    let mut found = Vec::new();
    let mut fences = crate::links::Fences::default();
    for i in 0..lines.len() {
        if fences.is_code(lines[i]) {
            continue;
        }
        let line = bare(lines[i]);
        // Only in a bubble: a comment in another callout, such as a quote
        // of an old note, stays.
        if is_comment(line) && callout_start(&lines, i).starts_with("> [!activity-message") {
            drop[i] = true;
            // The empty quote line under it goes too, when the comment
            // opened the bubble or sat between two empty lines.
            let prev = (0..i).rev().find(|&j| !drop[j]).map(|j| bare(lines[j]));
            let prev_open = prev.is_some_and(|p| p.starts_with("> [!") || p.trim() == ">");
            if prev_open && lines.get(i + 1).is_some_and(|l| bare(l).trim() == ">") {
                drop[i + 1] = true;
            }
            if !found.contains(&"migration comments") {
                found.push("migration comments");
            }
        } else if is_previous_version(line) {
            drop[i] = true;
            collapse_after(&mut drop, &lines, i);
            if !found.contains(&"previous-version link") {
                found.push("previous-version link");
            }
        }
    }
    (keep(&lines, &drop), found)
}

/// After dropping lines up to `last`: drop the blank lines that follow when
/// the nearest kept line before them is blank too (or the start).
fn collapse_after(drop: &mut [bool], lines: &[&str], last: usize) {
    let before = (0..last).rev().find(|&j| !drop[j]);
    if before.is_none_or(|j| blank(lines[j])) {
        let mut k = last + 1;
        while k < lines.len() && blank(lines[k]) {
            drop[k] = true;
            k += 1;
        }
    }
}

fn keep(lines: &[&str], drop: &[bool]) -> String {
    lines
        .iter()
        .zip(drop)
        .filter(|(_, d)| !**d)
        .map(|(l, _)| *l)
        .collect()
}

const MONTHS: [(&str, u32); 24] = [
    ("januari", 1),
    ("january", 1),
    ("februari", 2),
    ("february", 2),
    ("maart", 3),
    ("march", 3),
    ("april", 4),
    ("mei", 5),
    ("may", 5),
    ("juni", 6),
    ("june", 6),
    ("juli", 7),
    ("july", 7),
    ("augustus", 8),
    ("august", 8),
    ("september", 9),
    ("oktober", 10),
    ("october", 10),
    ("november", 11),
    ("december", 12),
    ("mrt", 3),
    ("okt", 10),
    ("sept", 9),
    ("mar", 3),
];

fn month(name: &str) -> Option<u32> {
    let name = name.trim_end_matches('.').to_lowercase();
    if name.len() < 3 {
        return None;
    }
    MONTHS
        .iter()
        .find(|(m, _)| *m == name)
        .or_else(|| {
            MONTHS
                .iter()
                .find(|(m, _)| m.len() > 4 && m.starts_with(&name))
        })
        .map(|(_, n)| *n)
}

/// A `7 november 2026` / `26 Oct 2026` date at the end of `text`.
fn trailing_date(text: &str) -> Option<Date> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let [.., d, m, y] = words.as_slice() else {
        return None;
    };
    date_of(d, m, y)
}

fn date_of(d: &str, m: &str, y: &str) -> Option<Date> {
    if y.len() != 4 || d.is_empty() || d.len() > 2 {
        return None;
    }
    Date::new(y.parse().ok()?, month(m)?, d.parse().ok()?).ok()
}

fn time_of(text: &str) -> Option<Time> {
    let (h, m) = text.trim().split_once(':')?;
    if h.len() != 2 || m.len() != 2 {
        return None;
    }
    Time::new(h.parse().ok()?, m.parse().ok()?).ok()
}

/// The first line of a contribution.
#[derive(Debug, PartialEq, Eq)]
struct Byline {
    time: Option<Time>,
    author: String,
    source: String,
    date: Option<Date>,
    /// A fourth part that is no date, such as `🔴 to-do → 🟢 done`.
    note: Option<String>,
}

/// `` `07:39 · Codex · vault-task` ``, optionally `· 27 oktober 2026` at
/// the end, or `📎 Toegevoegd op 25 okt 2026 om 01:17 · Codex`.
fn byline(line: &str) -> Option<Byline> {
    let line = line.trim();
    let label = |s: &str| !s.is_empty() && !s.chars().any(|c| c.is_control() || c == '*');
    if let Some(inner) = line.strip_prefix('`').and_then(|l| l.strip_suffix('`')) {
        let parts: Vec<&str> = inner.split(" · ").map(str::trim).collect();
        let (time, author, source, date, note) = match parts.as_slice() {
            [t, a, s] => (*t, *a, *s, None, None),
            [t, a, s, d] => match trailing_date(d) {
                Some(date) => (*t, *a, *s, Some(date), None),
                None if label(d) => (*t, *a, *s, None, Some(d.to_string())),
                None => return None,
            },
            _ => return None,
        };
        let time = time_of(time)?;
        return (label(author) && label(source)).then(|| Byline {
            time: Some(time),
            author: author.to_string(),
            source: source.to_string(),
            date,
            note,
        });
    }
    let rest = line.strip_prefix("📎 Toegevoegd op ")?;
    let (when, author) = rest.split_once(" · ")?;
    let words: Vec<&str> = when.split_whitespace().collect();
    let [d, m, y, "om", t] = words.as_slice() else {
        return None;
    };
    let author = author.trim();
    let (time, date) = (time_of(t)?, date_of(d, m, y)?);
    label(author).then(|| Byline {
        time: Some(time),
        author: author.to_string(),
        source: "Bijdrage".to_string(),
        date: Some(date),
        note: None,
    })
}

/// `### Bijdrage`, or `# Bijdrage` as some migrated events have it.
fn is_contribution(line: &str) -> bool {
    let line = line.trim_end();
    line == CONTRIBUTION || line == "# Bijdrage"
}

/// A `###` (or `#`) heading at `i`, other than a Bijdrage heading, whose
/// first non-blank line before `end` is a byline.
fn headed_block(lines: &[&str], code: &[bool], i: usize, end: usize) -> bool {
    let line = bare(lines[i]);
    (line.starts_with("### ") || line.starts_with("# "))
        && (i + 1..end)
            .find(|&k| !blank(lines[k]))
            .is_some_and(|k| !code[k] && byline(bare(lines[k])).is_some())
}

/// The text of a `###` heading without its trailing date (and the ` · `
/// before it).
fn headed_title(line: &str) -> String {
    let text = line.trim_start_matches('#').trim();
    if trailing_date(text).is_none() {
        return text.to_string();
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let head = words[..words.len() - 3].join(" ");
    let head = head.trim_end_matches('·').trim_end();
    if head.is_empty() {
        text.to_string()
    } else {
        head.to_string()
    }
}

/// A line that ends a block: any heading, or for a block with its own
/// heading only a heading of level 1 to 3.
fn ends_block(line: &str, own: bool) -> bool {
    is_heading(line) && (!own || line.bytes().take_while(|b| *b == b'#').count() <= 3)
}

fn is_heading(line: &str) -> bool {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    (1..=6).contains(&hashes) && line[hashes..].starts_with(' ')
}

/// A new bubble taken from a contribution.
struct Moved {
    date: Date,
    time: Option<Time>,
    order: usize,
    text: String,
}

fn later(a: Option<Time>, b: Option<Time>) -> bool {
    // An unknown time sorts after every known one.
    match (a, b) {
        (Some(a), Some(b)) => (a.hour, a.minute) > (b.hour, b.minute),
        (None, Some(_)) => true,
        _ => false,
    }
}

/// Move the `### Bijdrage` blocks of `body` into its Activity section.
/// `None` when there is none, or when they cannot be moved safely (no
/// Activity as the last section, an unreadable first line, no date).
pub(super) fn move_contributions(
    profile: &Profile,
    body: &str,
    fallback: Option<Date>,
) -> Option<String> {
    let lines: Vec<&str> = body.split_inclusive('\n').collect();
    let heading = format!("## {}", profile.activity.heading);
    let mut fences = crate::links::Fences::default();
    let code: Vec<bool> = lines.iter().map(|l| fences.is_code(l)).collect();
    let activity = (0..lines.len()).rfind(|&i| !code[i] && bare(lines[i]).trim_end() == heading)?;
    if (activity + 1..lines.len()).any(|i| !code[i] && is_heading(bare(lines[i]))) {
        return None;
    }
    let mut drop = vec![false; lines.len()];
    let mut moved: Vec<Moved> = Vec::new();
    let mut dated: Option<Date> = None;
    let mut i = 0;
    while i < activity {
        let line = bare(lines[i]);
        let own = !code[i] && !is_contribution(line);
        if code[i] || (own && !headed_block(&lines, &code, i, activity)) {
            if !code[i]
                && is_heading(line)
                && let Some(d) = trailing_date(line.trim_start_matches('#'))
            {
                dated = Some(d);
            }
            i += 1;
            continue;
        }
        // A Bijdrage block: up to the next heading, or the first plain line
        // after its quote. A block with its own heading: up to the next
        // heading of level 1 to 3, so its `####` parts and the text after
        // its quote go along. Code inside the block belongs to it.
        let mut end = i + 1;
        let mut quoted = false;
        while end < activity && (code[end] || !ends_block(bare(lines[end]), own)) {
            let l = bare(lines[end]);
            if l.starts_with('>') {
                quoted = true;
            } else if !own && quoted && !blank(l) {
                break;
            }
            end += 1;
        }
        // A fence that runs on past the block: leave the note alone.
        if end < lines.len() && code[end] && end > 0 && code[end - 1] {
            return None;
        }
        while end > i + 1 && blank(lines[end - 1]) {
            end -= 1;
        }
        let content: Vec<&str> = (i + 1..end).map(|k| bare(lines[k])).collect();
        let first = content.iter().position(|l| !blank(l))?;
        let by = byline(content[first])?;
        let title = own.then(|| headed_title(line.trim_end()));
        let own_date = own
            .then(|| trailing_date(line.trim_start_matches('#')))
            .flatten();
        let date = by.date.or(own_date).or(dated).or(fallback)?;
        if own_date.is_some() {
            dated = own_date;
        }
        let rest: Vec<&str> = content[first + 1..]
            .iter()
            .copied()
            .skip_while(|l| blank(l))
            .collect();
        // Without its quote the end of a Bijdrage block is a guess: leave
        // it. A block with its own heading ends at the next heading.
        if !own && (rest.is_empty() || !rest.iter().any(|l| l.starts_with('>'))) {
            return None;
        }
        let kind = if by.author.chars().all(|c| c.is_ascii_alphanumeric()) {
            by.author.to_ascii_lowercase()
        } else {
            "assistant".to_string()
        };
        let mut text = format!(
            "> [!{}|{kind}] {}\n",
            profile.activity.message_callout, by.author
        );
        let first_line = match (&title, &by.note) {
            (Some(title), Some(note)) => Some(format!("**{title}** · {note}")),
            (Some(title), None) => Some(format!("**{title}**")),
            (None, Some(note)) => Some(note.clone()),
            (None, None) => None,
        };
        if let Some(first_line) = first_line {
            text.push_str(&format!("> {first_line}\n"));
            if !rest.is_empty() {
                text.push_str(">\n");
            }
        }
        for l in &rest {
            if l.trim().is_empty() {
                text.push_str(">\n");
            } else {
                text.push_str("> ");
                text.push_str(l.trim_end());
                text.push('\n');
            }
        }
        let time = by
            .time
            .map_or_else(|| crate::zone::UNKNOWN_TIME.to_string(), |t| t.to_string());
        text.push_str(&format!(">\n> *{time} · {} · {}*\n", by.author, by.source));
        for d in drop.iter_mut().take(end).skip(i) {
            *d = true;
        }
        collapse_after(&mut drop, &lines, end - 1);
        moved.push(Moved {
            date,
            time: by.time,
            order: moved.len(),
            text,
        });
        i = end;
    }
    if moved.is_empty() {
        return None;
    }
    moved.sort_by(|a, b| {
        a.date
            .cmp(&b.date)
            .then_with(|| match (later(a.time, b.time), later(b.time, a.time)) {
                (true, _) => std::cmp::Ordering::Greater,
                (_, true) => std::cmp::Ordering::Less,
                _ => std::cmp::Ordering::Equal,
            })
            .then(a.order.cmp(&b.order))
    });
    let inserts = plan_inserts(profile, &lines, &code, activity, &moved);
    let mut out = String::with_capacity(body.len() + 256);
    for (k, line) in lines.iter().enumerate() {
        if let Some(text) = inserts.get(&k) {
            out.push_str(text);
        }
        if !drop[k] {
            out.push_str(line);
        }
    }
    if let Some(text) = inserts.get(&lines.len()) {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        if !out.ends_with("\n\n") {
            out.push('\n');
        }
        out.push_str(text.trim_end_matches('\n'));
        out.push('\n');
    }
    Some(out)
}

/// A day of Activity: its date, its header line and its bubbles (first
/// line, footer time).
type Day = (Option<Date>, usize, Vec<(usize, Option<Time>)>);

/// Where each moved bubble goes in Activity: text to insert before a line
/// (`lines.len()` = at the end).
fn plan_inserts(
    profile: &Profile,
    lines: &[&str],
    code: &[bool],
    activity: usize,
    moved: &[Moved],
) -> std::collections::BTreeMap<usize, String> {
    let day_prefix = format!("> [!{}|", profile.activity.day_callout);
    let message_prefix = format!("> [!{}", profile.activity.message_callout);
    // Days: (date, header line, [(bubble start, time)]).
    let mut days: Vec<Day> = Vec::new();
    for k in activity + 1..lines.len() {
        if code[k] {
            continue;
        }
        let line = bare(lines[k]);
        if let Some(rest) = line.strip_prefix(day_prefix.as_str()) {
            let date = rest.split_once(']').and_then(|(d, _)| Date::parse(d).ok());
            days.push((date, k, Vec::new()));
        } else if line.starts_with(message_prefix.as_str())
            && let Some(day) = days.last_mut()
        {
            let time = (k + 1..lines.len())
                .map(|j| bare(lines[j]))
                .take_while(|l| l.starts_with('>'))
                .filter_map(|l| l.strip_prefix("> *"))
                .last()
                .and_then(|f| f.split(" · ").next())
                .and_then(time_of);
            day.2.push((k, time));
        }
    }
    let mut inserts: std::collections::BTreeMap<usize, String> = Default::default();
    let mut new_days: Vec<(usize, Date)> = Vec::new();
    for m in moved {
        let at = match days.iter().position(|d| d.0 == Some(m.date)) {
            Some(n) => {
                let next = days.get(n + 1).map_or(lines.len(), |d| d.1);
                days[n]
                    .2
                    .iter()
                    .find(|(_, t)| later(*t, m.time))
                    .map_or(next, |(start, _)| *start)
            }
            None => {
                let at = days
                    .iter()
                    .find(|d| d.0.is_some_and(|d| d > m.date))
                    .map_or(lines.len(), |d| d.1);
                if !new_days.contains(&(at, m.date)) {
                    new_days.push((at, m.date));
                    let entry = inserts.entry(at).or_default();
                    entry.push_str(&crate::activity::render_day_header(profile, m.date));
                    entry.push_str("\n\n");
                }
                at
            }
        };
        let entry = inserts.entry(at).or_default();
        entry.push_str(&m.text);
        entry.push('\n');
    }
    inserts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_keeps_a_key_the_profile_uses() {
        let mut p = Profile::default();
        p.tasks.create.assignee_field = "uitvoerder".into();
        let task = "---\ntype: task\nuitvoerder: ai\n---\n# X\n";
        assert!(!clean_keys(&p, task, None).1);
        assert!(clean_keys(&Profile::default(), task, None).1);
        let (note, changed) = clean_keys(&p, &task.replace("task", "note"), None);
        assert!(changed && !note.contains("uitvoerder"), "{note}");
    }

    #[test]
    fn dead_keys_go_and_archive_provenance_stays() {
        let none = |_: &str| false;
        let note = "---\ntype: task\nrequest_sha256: ab\nuitvoerder: ai\nsource_path: 15-projects/x/x.md\nsource_observed_sha256: cd\nsource_note: '[[x]]'\nhistory:\n  native-change:a:\n    summary: hi\n    kind: update\nlegacy_source_anchors:\n- Broncontext\nsource: \"vault-process\"\n---\n# X\n";
        let (after, changed) = clean_keys(&Profile::default(), note, Some(&none));
        assert!(changed);
        assert_eq!(
            after,
            "---\ntype: task\nsource_note: '[[x]]'\nsource: \"vault-process\"\n---\n# X\n"
        );
        // An archive path, an existing path and an absolute path stay.
        for note in [
            "---\nsource_path: Back-ups/x.md\nsource_vault: old\n---\n",
            "---\nsource_path: 15-projects/x.md\nsource_archive: T9\n---\n",
            "---\nsource_path: dossiers/x/x.md\n---\n",
            "---\nsource_path: /Users/me/x.md\n---\n",
            "---\nsource_path: C:\\x.md\n---\n",
        ] {
            let (after, changed) = clean_keys(
                &Profile::default(),
                note,
                Some(&|p: &str| p == "dossiers/x/x.md"),
            );
            assert!(!changed, "{note}");
            assert_eq!(after, note);
        }
    }

    #[test]
    fn comments_and_previous_versions_go() {
        let body = "\n## Broncontext\n\n[Vorige versie](_source-assets/x-voor-dossieroverzet.md.txt).\n\n\n\nhaal die taak weg\n\n## Activity\n\n> [!activity-day|2026-11-30] 30 november 2026\n\n> [!activity-message|codex] Codex\n> <!-- viggobsidian:activity:v1 kind=result goal=x -->\n>\n> **Verwerking**\n>\n> *— · Codex · vault-process*\n";
        let (after, found) = clean_lines(body);
        assert_eq!(
            after,
            "\n## Broncontext\n\nhaal die taak weg\n\n## Activity\n\n> [!activity-day|2026-11-30] 30 november 2026\n\n> [!activity-message|codex] Codex\n> **Verwerking**\n>\n> *— · Codex · vault-process*\n"
        );
        assert_eq!(found, ["previous-version link", "migration comments"]);
        // Other links, comments with more text and code blocks stay.
        for body in [
            "[Vorige versie](https://example.com/x.md.txt).\n",
            "Zie [Vorige versie](_source-assets/x.md.txt) hier.\n",
            "> <!-- viggobsidian:activity:v1 --> en tekst\n",
            "```\n> <!-- viggobsidian:activity:v1 -->\n```\n",
            "<!-- viggobsidian:activity:v1 -->\n",
            "> [!quote]- Oude kopie\n> <!-- viggobsidian:activity:v1 kind=result -->\n> Tekst.\n",
            "> [!activity-message|codex] Codex\n> > [!quote]- Kopie\n> > <!-- viggobsidian:activity:v1 -->\n",
        ] {
            let (after, found) = clean_lines(body);
            assert!(found.is_empty(), "{body}");
            assert_eq!(after, body);
        }
    }

    #[test]
    fn bylines_are_read() {
        let t = |h, m| Some(Time::new(h, m).unwrap());
        assert_eq!(
            byline("`07:39 · Codex · vault-task`"),
            Some(Byline {
                time: t(7, 39),
                author: "Codex".into(),
                source: "vault-task".into(),
                date: None,
                note: None,
            })
        );
        assert_eq!(
            byline("`09:24 · Viggo · Raycast · 🔴 to-do → 🟢 done`").and_then(|b| b.note),
            Some("🔴 to-do → 🟢 done".to_string())
        );
        assert_eq!(
            byline("`10:16 · Codex · vault-inbox · 27 oktober 2026`")
                .unwrap()
                .date,
            Date::new(2026, 10, 27).ok()
        );
        let b = byline("📎 Toegevoegd op 25 okt 2026 om 01:17 · Codex").unwrap();
        assert_eq!((b.date, b.time), (Date::new(2026, 10, 25).ok(), t(1, 17)));
        assert_eq!(
            trailing_date("Status · 🟠 in progress · 26 Oct 2026"),
            Date::new(2026, 10, 26).ok()
        );
        assert_eq!(
            trailing_date("Begrensde uitvoering in PR #67 · 7 november 2026"),
            Date::new(2026, 11, 7).ok()
        );
        for bad in [
            "07:39 · Codex",
            "`7:39 · Codex · x`",
            "`07:39 · Codex`",
            "📎 Toegevoegd op gisteren · Codex",
        ] {
            assert_eq!(byline(bad), None, "{bad}");
        }
    }

    const NOTE: &str = "\n## Broncontext\n\nopdracht\n\n### Status · 🟠 in progress · 26 Oct 2026\n\nbezig\n\n### Bijdrage\n`07:39 · Codex · vault-task`\n\nSamenvatting.\n\n> [!quote]- Uitwerking · Codex\n> Lang verhaal.\n>\n> Tweede alinea.\n\n\n### Bijdrage\n\n📎 Toegevoegd op 30 nov 2026 om 09:00 · Codex\n\n> [!quote]- Uitwerking · Codex\n> Titel vastgelegd.\n\n[Los](x.md).\n\n## Activity\n\n> [!activity-day|2026-11-30] 30 november 2026\n\n> [!activity-message|codex] Codex\n> Verwerkt.\n>\n> *10:00 · Codex · vault-process*\n";

    #[test]
    fn contributions_move_into_activity() {
        let after = move_contributions(&Profile::default(), NOTE, None).unwrap();
        assert_eq!(
            after,
            "\n## Broncontext\n\nopdracht\n\n### Status · 🟠 in progress · 26 Oct 2026\n\nbezig\n\n[Los](x.md).\n\n## Activity\n\n> [!activity-day|2026-10-26] Monday 26 October 2026\n\n> [!activity-message|codex] Codex\n> Samenvatting.\n>\n> > [!quote]- Uitwerking · Codex\n> > Lang verhaal.\n> >\n> > Tweede alinea.\n>\n> *07:39 · Codex · vault-task*\n\n> [!activity-day|2026-11-30] 30 november 2026\n\n> [!activity-message|codex] Codex\n> > [!quote]- Uitwerking · Codex\n> > Titel vastgelegd.\n>\n> *09:00 · Codex · Bijdrage*\n\n> [!activity-message|codex] Codex\n> Verwerkt.\n>\n> *10:00 · Codex · vault-process*\n"
        );
        assert!(move_contributions(&Profile::default(), &after, None).is_none());
    }

    #[test]
    fn headed_blocks_with_a_byline_move_with_their_heading() {
        let body = "\n## Broncontext\n\nopdracht\n\n### Status · 🟠 in progress · 26 Oct 2026\n`12:26 · Codex · vault-task`\n\nGestart.\n\n> [!quote]- Uitwerking · Codex\n> Plan.\n\n#### Deel\n\n[[bijlage]]\n\n### Update 27 Oct 2026\n`08:00 · Codex · vault-task`\n\nKlaar zonder quote.\n\n### Status · 🟢 done · 28 Oct 2026\n`09:24 · Viggo · Raycast · 🔴 to-do → 🟢 done`\n\n### Bijlagen\n\n- [[a]]\n\n## Activity\n";
        let after = move_contributions(&Profile::default(), body, None).unwrap();
        assert_eq!(
            after,
            "\n## Broncontext\n\nopdracht\n\n### Bijlagen\n\n- [[a]]\n\n## Activity\n\n> [!activity-day|2026-10-26] Monday 26 October 2026\n\n> [!activity-message|codex] Codex\n> **Status · 🟠 in progress**\n>\n> Gestart.\n>\n> > [!quote]- Uitwerking · Codex\n> > Plan.\n>\n> #### Deel\n>\n> [[bijlage]]\n>\n> *12:26 · Codex · vault-task*\n\n> [!activity-day|2026-10-27] Tuesday 27 October 2026\n\n> [!activity-message|codex] Codex\n> **Update**\n>\n> Klaar zonder quote.\n>\n> *08:00 · Codex · vault-task*\n\n> [!activity-day|2026-10-28] Wednesday 28 October 2026\n\n> [!activity-message|viggo] Viggo\n> **Status · 🟢 done** · 🔴 to-do → 🟢 done\n>\n> *09:24 · Viggo · Raycast*\n"
        );
        assert!(move_contributions(&Profile::default(), &after, None).is_none());
    }

    #[test]
    fn contributions_without_a_date_use_the_fallback_and_go_last() {
        let body = "\n## Broncontext\n\n### Bijdrage\n`23:10 · Codex · vault-task`\n\nKlaar.\n\n> [!quote]- Uitwerking · Codex\n> Meer.\n\n## Activity\n\n> [!activity-day|2026-10-01] Thursday 1 October 2026\n\n> [!activity-message|human] Viggo\n> Start.\n>\n> *08:00 · Viggo · Quick Note*\n";
        let after =
            move_contributions(&Profile::default(), body, Date::new(2026, 10, 1).ok()).unwrap();
        assert_eq!(
            after,
            "\n## Broncontext\n\n## Activity\n\n> [!activity-day|2026-10-01] Thursday 1 October 2026\n\n> [!activity-message|human] Viggo\n> Start.\n>\n> *08:00 · Viggo · Quick Note*\n\n> [!activity-message|codex] Codex\n> Klaar.\n>\n> > [!quote]- Uitwerking · Codex\n> > Meer.\n>\n> *23:10 · Codex · vault-task*\n"
        );
        // A fence inside the quote moves along with it.
        let fenced = "\n## Broncontext\n\n### Bijdrage\n`23:10 · Codex · vault-task`\n\nKlaar.\n\n> [!quote]- Uitwerking · Codex\n> Zie:\n> ```sh\n> ls\n> ```\n> Na de code.\n\n## Activity\n";
        let after =
            move_contributions(&Profile::default(), fenced, Date::new(2026, 10, 1).ok()).unwrap();
        assert!(
            after.starts_with("\n## Broncontext\n\n## Activity\n"),
            "{after}"
        );
        assert!(
            after.contains("> > ```sh\n> > ls\n> > ```\n> > Na de code.\n"),
            "{after}"
        );
        // A plain fence after the text, or no quote at all: the end of the
        // block is unclear, so the note is left alone.
        for body in [
            "\n### Bijdrage\n`23:10 · Codex · vault-task`\n\nZie:\n\n```sh\nls\n```\n\nNa.\n\n## Activity\n",
            "\n### Bijdrage\n`23:10 · Codex · vault-task`\n\nKlaar.\n\nEen eigen alinea.\n\n## Activity\n",
        ] {
            assert!(
                move_contributions(&Profile::default(), body, Date::new(2026, 10, 1).ok())
                    .is_none(),
                "{body}"
            );
        }
        // Without any date, or without Activity as the last section, the
        // note is left alone.
        assert!(move_contributions(&Profile::default(), body, None).is_none());
        let tail = format!("{body}\n## Later\n");
        assert!(
            move_contributions(&Profile::default(), &tail, Date::new(2026, 10, 1).ok()).is_none()
        );
    }
}
