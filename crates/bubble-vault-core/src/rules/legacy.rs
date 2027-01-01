//! `event-legacy`: an event still carries parts of the old capture format.
//! The fix removes or rewrites each part and leaves the rest of the note
//! as it is:
//!
//! - an empty `vault-event-detail` block, when the `[!event-owner]` block
//!   already embeds the status view (else it is the only status the note
//!   shows, and it stays);
//! - an `[!event-context]` callout that only repeats the title
//!   (`Oorspronkelijke opdracht: <title>`); any other context stays;
//! - a day header that shows the bare date (`2026-11-18`) instead of the
//!   long date in the profile's language (`Wednesday 18 November 2026`);
//! - a `text` code block in a bubble that repeats the bubble's first line;
//! - the frontmatter keys `task-id`, `capture-id` and `capture`, which
//!   nothing reads any more, and `name` when it repeats the title and the
//!   note has no `task-code`;
//! - the traces of the viggobsidian migration (see [`super::legacy_migration`]).

use super::layout::{NoteKind, note_kind};
use super::legacy_migration;
use super::{Finding, Snapshot, finding};
use crate::activity::render_day_header;
use crate::date::Date;
use crate::frontmatter;
use crate::profile::Profile;
use crate::writeset::{Change, WriteSet};

pub const RULE: &str = "event-legacy";

const OLD_KEYS: [&str; 3] = ["task-id", "capture-id", "capture"];
const CONTEXT_PREFIX: &str = "> Oorspronkelijke opdracht: ";

pub fn check(profile: &Profile, snapshot: &Snapshot) -> Vec<Finding> {
    let mut out = Vec::new();
    // Asked only for a note with an old `source_path`, so a plain scan.
    let exists = |p: &str| snapshot.entries.iter().any(|e| e.path == p);
    for (path, text) in &snapshot.notes {
        let found =
            if note_kind(profile, path) == Some(NoteKind::Event) || system_event(profile, path) {
                clean(profile, text, &exists)
            } else if super::layout::in_event_package(path)
                && !super::is_skipped(path, &profile.folders.ignore)
                // A raw package keeps its source as it was.
                && super::layers::package_of(profile, path).is_none()
            {
                // Another note in an event package: only the migration traces.
                clean_package_note(profile, text)
            } else {
                None
            };
        let Some((after, parts)) = found else {
            continue;
        };
        let fix = WriteSet::single(Change::Replace {
            path: path.clone(),
            before: text.clone(),
            after,
        });
        out.extend(finding(
            profile,
            RULE,
            path,
            None,
            format!("Old event format: {}.", parts.join(", ")),
            Some(fix),
        ));
    }
    out
}

/// A dated package note in the system folder (`system/x/20261024-y/20261024-y.md`).
/// The layout rules leave that folder alone, but its events carry the same
/// old-format parts.
fn system_event(profile: &Profile, path: &str) -> bool {
    let system = profile.folders.system.trim_matches('/');
    if system.is_empty()
        || !path.starts_with(&format!("{system}/"))
        || super::is_skipped(path, &profile.folders.ignore)
    {
        return false;
    }
    let Some(stem) = path.strip_suffix(".md") else {
        return false;
    };
    let (folder, name) = super::split(stem);
    super::split(folder).1 == name && super::folders::dated(name).is_some()
}

/// The note without its old-format parts, and what was found; `None` when
/// the note has none.
pub(crate) fn clean(
    profile: &Profile,
    text: &str,
    exists: &dyn Fn(&str) -> bool,
) -> Option<(String, Vec<&'static str>)> {
    let title = title(text);
    let mut parts = Vec::new();
    let (mut note, migration_keys) = legacy_migration::clean_keys(profile, text, Some(exists));
    if migration_keys {
        parts.push("migration keys");
    }
    let mut keys = false;
    for key in OLD_KEYS {
        if frontmatter::has(&note, key)
            && let Ok(next) = frontmatter::set(&note, key, None)
        {
            note = next;
            keys = true;
        }
    }
    if let Some(title) = title.as_deref()
        && frontmatter::get(&note, "name").as_deref().map(str::trim) == Some(title)
        && !frontmatter::has(&note, "task-code")
        && let Ok(next) = frontmatter::set(&note, "name", None)
    {
        note = next;
        keys = true;
    }
    if keys {
        parts.push("old frontmatter keys");
    }
    let body_start = match frontmatter::body(&note) {
        Some(body) if note.ends_with(body) => note.len() - body.len(),
        _ => 0,
    };
    let (head, body) = note.split_at(body_start);
    let (body, found) = clean_body(profile, body, title.as_deref());
    parts.extend(found);
    let (body, found) = legacy_migration::clean_lines(&body);
    parts.extend(found);
    let fallback = ["created", "event_date"]
        .iter()
        .find_map(|k| frontmatter::get(head, k).and_then(|v| Date::parse(v.get(..10)?).ok()));
    let body = match legacy_migration::move_contributions(profile, &body, fallback) {
        Some(moved) => {
            parts.push("contributions outside Activity");
            moved
        }
        None => body,
    };
    if parts.is_empty() {
        return None;
    }
    Some((format!("{head}{body}"), parts))
}

/// A note inside an event package that is not its event note: its dead
/// migration keys, comments and previous-version links go. Its
/// `source_path` stays (such notes often keep a source from an outside
/// archive), and the rest of `clean` is about the event note itself.
fn clean_package_note(profile: &Profile, text: &str) -> Option<(String, Vec<&'static str>)> {
    let mut parts = Vec::new();
    let (note, keys) = legacy_migration::clean_keys(profile, text, None);
    if keys {
        parts.push("migration keys");
    }
    let body_start = match frontmatter::body(&note) {
        Some(body) if note.ends_with(body) => note.len() - body.len(),
        _ => 0,
    };
    let (head, body) = note.split_at(body_start);
    let (body, found) = legacy_migration::clean_lines(body);
    parts.extend(found);
    (!parts.is_empty()).then(|| (format!("{head}{body}"), parts))
}

/// The text of the first `# ` heading.
fn title(text: &str) -> Option<String> {
    let body = frontmatter::body(text).unwrap_or(text);
    let mut fences = crate::links::Fences::default();
    body.lines()
        .filter(|l| !fences.is_code(l))
        .find_map(|l| l.strip_prefix("# "))
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

fn clean_body(profile: &Profile, body: &str, title: Option<&str>) -> (String, Vec<&'static str>) {
    let lines: Vec<&str> = body.split_inclusive('\n').collect();
    let bare = |i: usize| lines.get(i).map(|l| l.trim_end_matches(['\n', '\r']));
    let mut drop = vec![false; lines.len()];
    let mut replace: Vec<Option<String>> = vec![None; lines.len()];
    let mut found: Vec<&'static str> = Vec::new();
    let note = |part: &'static str, found: &mut Vec<&'static str>| {
        if !found.contains(&part) {
            found.push(part);
        }
    };
    let status_embed = body.contains("![[vault-event-status.base");
    let day_prefix = format!("> [!{}|", profile.activity.day_callout);
    let message_prefix = format!("> [!{}", profile.activity.message_callout);
    let mut fences = crate::links::Fences::default();
    // The first text line of the bubble the scan is in.
    let mut bubble_first: Option<String> = None;
    let mut i = 0;
    while i < lines.len() {
        let line = bare(i).unwrap_or("");
        if line == "> ```text"
            && !fences.is_open()
            && bare(i + 2) == Some("> ```")
            && let Some(first) = bubble_first.as_deref()
            && bare(i + 1)
                .and_then(|l| l.strip_prefix("> "))
                .map(str::trim)
                == Some(first)
        {
            for j in i..=i + 2 {
                fences.is_code(lines[j]);
                drop[j] = true;
            }
            if i > 0 && bare(i - 1).map(str::trim) == Some(">") && !drop[i - 1] {
                drop[i - 1] = true;
            }
            note("text block that repeats the bubble", &mut found);
            i += 3;
            continue;
        }
        let was_open = fences.is_open();
        if fences.is_code(lines[i]) {
            // Only a fence that opens a block can be the detail block.
            if !was_open
                && status_embed
                && line == "```vault-event-detail"
                && bare(i + 1) == Some("```")
            {
                fences.is_code(lines[i + 1]);
                remove_block(&mut drop, &lines, i, i + 1);
                note("empty detail block", &mut found);
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if !line.starts_with('>') {
            bubble_first = None;
        }
        if line.starts_with(message_prefix.as_str()) {
            bubble_first = bare(i + 1)
                .and_then(|l| l.strip_prefix("> "))
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty());
        }
        if line
            .strip_prefix("> [!event-context]")
            .map(|h| h.trim_start_matches(['-', '+']).trim())
            .is_some_and(|h| h.is_empty() || h == "Context")
            && let Some(title) = title
            && bare(i + 1) == Some(format!("{CONTEXT_PREFIX}{title}").as_str())
            && !bare(i + 2).is_some_and(|l| l.starts_with('>'))
        {
            remove_block(&mut drop, &lines, i, i + 1);
            note("context that repeats the title", &mut found);
            i += 2;
            continue;
        }
        if let Some(rest) = line.strip_prefix(day_prefix.as_str())
            && let Some((key, shown)) = rest.split_once(']')
            && shown.trim() == key
            && let Ok(date) = Date::parse(key)
        {
            let eol = &lines[i][line.len()..];
            replace[i] = Some(format!("{}{eol}", render_day_header(profile, date)));
            note("day header without the long date", &mut found);
        }
        i += 1;
    }
    let mut out = String::with_capacity(body.len());
    for (i, line) in lines.iter().enumerate() {
        if drop[i] {
            continue;
        }
        match &replace[i] {
            Some(r) => out.push_str(r),
            None => out.push_str(line),
        }
    }
    (out, found)
}

/// Drop lines `from..=to` and one blank line after them when a blank line
/// (or the start) already precedes them, so no double gap is left.
fn remove_block(drop: &mut [bool], lines: &[&str], from: usize, to: usize) {
    for d in drop.iter_mut().take(to + 1).skip(from) {
        *d = true;
    }
    let blank = |i: usize| lines.get(i).is_some_and(|l| l.trim().is_empty());
    // The nearest line before the block that stays.
    let before = (0..from).rev().find(|&i| !drop[i]);
    let before_blank = before.is_none_or(blank);
    if before_blank && blank(to + 1) {
        drop[to + 1] = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &str = "---\ntype: task\nstatus: \"🔵 waiting\"\ntask-id: \"task:1001\"\nname: \"Check in\"\ncaptured: \"2026-11-18T09:30\"\ncapture: launcher-work\ncapture-id: \"1001\"\nwiki_target: \"[[acme#X]]\"\nsource: \"Launcher\"\n---\n\n# Check in\n\n> [!event-owner]\n> **[[acme]]**\n>\n> ![[vault-event-status.base#Wiki status]]\n\n```vault-event-detail\n```\n\n> [!event-context] Context\n> Oorspronkelijke opdracht: Check in\n\n## Activity\n\n> [!activity-day|2026-11-18] 2026-11-18\n\n> [!activity-message|human] Alex\n> Check in\n> \n> Bron: [[call]]\n> \n> ```text\n> Check in\n> ```\n>\n> *09:30 · Alex · Launcher*\n\n> [!activity-day|2026-12-05] Saturday 5 December 2026\n";

    const NEW: &str = "---\ntype: task\nstatus: \"🔵 waiting\"\ncaptured: \"2026-11-18T09:30\"\nwiki_target: \"[[acme#X]]\"\nsource: \"Launcher\"\n---\n\n# Check in\n\n> [!event-owner]\n> **[[acme]]**\n>\n> ![[vault-event-status.base#Wiki status]]\n\n## Activity\n\n> [!activity-day|2026-11-18] Wednesday 18 November 2026\n\n> [!activity-message|human] Alex\n> Check in\n> \n> Bron: [[call]]\n>\n> *09:30 · Alex · Launcher*\n\n> [!activity-day|2026-12-05] Saturday 5 December 2026\n";

    #[test]
    fn the_old_capture_format_is_cleaned() {
        let (after, parts) = clean(&Profile::default(), OLD, &|_| false).unwrap();
        assert_eq!(after, NEW);
        assert_eq!(parts.len(), 5, "{parts:?}");
        // A clean note has nothing left.
        assert!(clean(&Profile::default(), &after, &|_| false).is_none());
    }

    #[test]
    fn the_long_date_follows_the_locale() {
        let mut profile = Profile::default();
        profile.locale = crate::profile::Locale::Nl;
        let note = "# X\n\n## Activity\n\n> [!activity-day|2026-12-05] 2026-12-05\n";
        let (after, _) = clean(&profile, note, &|_| false).unwrap();
        assert!(after.contains("> [!activity-day|2026-12-05] Zaterdag 5 december 2026\n"));
    }

    #[test]
    fn real_content_stays() {
        let p = Profile::default();
        // Context that says something else, a detail block without the
        // status embed elsewhere, a text block with other text, a name
        // that differs, a name next to a task code, a weekday header.
        for note in [
            "# X\n\n> [!event-context] Context\n> Voorbereiding op het overleg\n",
            "# X\n\n> [!event-context] Context\n> Oorspronkelijke opdracht: X\n> En meer.\n",
            "# X\n\n```vault-event-detail\n```\n",
            "# X\n\n> [!activity-message|human] A\n> Hi\n>\n> ```text\n> Something else\n> ```\n",
            "---\nname: Other\n---\n\n# X\n",
            "---\nname: X\ntask-code: T-1\n---\n\n# X\n",
            "# X\n\n> [!activity-day|2026-12-05] Saturday\n",
            // Review #194: a heading with its own text, blocks inside a
            // fence, a title inside a fence.
            "# X\n\n> [!event-context] Klant belde boos\n> Oorspronkelijke opdracht: X\n",
            "# X\n\n![[vault-event-status.base]]\n\n```\n```vault-event-detail\n```\n",
            "# X\n\n![[vault-event-status.base]]\n\n````md\n```vault-event-detail\n```\n````\n",
            "# X\n\n> [!activity-message|human] A\n> Hi\n> ````md\n> ```text\n> Hi\n> ```\n> ````\n",
            "---\nname: foo\n---\n```\n# foo\n```\n# Real\n",
            "# X\n\n```\n> [!activity-day|2026-12-05] 2026-12-05\n```\n",
        ] {
            assert!(clean(&p, note, &|_| false).is_none(), "{note}");
        }
    }

    #[test]
    fn raw_packages_are_left_alone() {
        use super::super::{Entry, EntryKind};
        let mut profile = Profile::default();
        profile.layers.raw = "raw".into();
        let note = "---\nrequest_sha256: ab\n---\n# S\n";
        let paths = [
            "dossiers/x/raw/20261118-src/20261118-src.md",
            "dossiers/x/raw/20261118-src/other.md",
        ];
        let snap = Snapshot {
            entries: paths
                .iter()
                .map(|p| Entry {
                    path: (*p).into(),
                    kind: EntryKind::File,
                })
                .collect(),
            notes: paths
                .iter()
                .map(|p| (p.to_string(), note.to_string()))
                .collect(),
            today: Date::new(2026, 12, 2).unwrap(),
            time: None,
            snippets: Default::default(),
            bases: Default::default(),
            peers: Default::default(),
            base: None,
        };
        assert!(check(&profile, &snap).is_empty());
    }

    #[test]
    fn only_events_are_reported() {
        use super::super::{Entry, EntryKind};
        use std::collections::BTreeMap;
        let notes = [
            ("dossiers/x/20261118-call/20261118-call.md", OLD),
            ("dossiers/x/x.md", OLD),
            ("system/tools/20261118-run/20261118-run.md", OLD),
            ("system/tools/tools.md", OLD),
            (
                "dossiers/x/20261118-call/notes.md",
                "---\nrequest_sha256: ab\nsource_path: Documentatie/x.md\n---\n# Notes\n\n### Bijdrage\n`07:39 · Codex · x`\n\nTekst.\n\n> [!quote]- Uitwerking\n> Meer.\n\n## Activity\n\n> [!activity-message|codex] Codex\n> <!-- viggobsidian:activity:v1 kind=result -->\n>\n> Klaar.\n>\n> *— · Codex · x*\n",
            ),
        ];
        let snap = Snapshot {
            entries: notes
                .iter()
                .map(|(p, _)| Entry {
                    path: (*p).into(),
                    kind: EntryKind::File,
                })
                .collect(),
            notes: notes
                .iter()
                .map(|(p, t)| (p.to_string(), t.to_string()))
                .collect(),
            today: Date::new(2026, 12, 2).unwrap(),
            time: None,
            snippets: BTreeMap::new(),
            bases: Default::default(),
            peers: Default::default(),
            base: None,
        };
        let found = check(&Profile::default(), &snap);
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].path, notes[0].0);
        assert_eq!(found[1].path, notes[4].0);
        assert_eq!(found[2].path, notes[2].0);
        // Another note in the package: keys and comments go, the Bijdrage
        // block stays where it is.
        let Some(Change::Replace { after, .. }) = found[1].fix.as_ref().map(|f| &f.changes[0])
        else {
            panic!("no replace");
        };
        assert_eq!(
            after,
            "---\nsource_path: Documentatie/x.md\n---\n# Notes\n\n### Bijdrage\n`07:39 · Codex · x`\n\nTekst.\n\n> [!quote]- Uitwerking\n> Meer.\n\n## Activity\n\n> [!activity-message|codex] Codex\n> Klaar.\n>\n> *— · Codex · x*\n"
        );
        assert!(found[0].fix.is_some());
    }
}
