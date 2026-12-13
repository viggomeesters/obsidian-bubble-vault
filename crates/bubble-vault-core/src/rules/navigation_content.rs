//! `navigation-content`: a navigation page holds only navigation. The home
//! note (`layout.home`), the folder notes of the area roots and those of the
//! `layout.navigation` folders contain their title, `[!navigation]` callouts
//! and embedded Bases views, and nothing else.
//!
//! - An Activity section is moved out: every bubble goes verbatim, with its
//!   day header, into its own event package in the inbox, dated and timed
//!   from its day header and footer, with the footer's source. The section
//!   leaves the page. When a part of the section is no day header or bubble
//!   with a footer, nothing is moved and the finding is report only.
//! - Other content (text, headings, other callouts) is reported, one finding
//!   per page. A page whose frontmatter says `layer: wiki` is a wiki in an
//!   area root and keeps its text; only its Activity is moved.

use std::collections::BTreeSet;

use super::layout::{NoteKind, note_kind};
use super::notes::{is_footer, is_section_heading};
use super::{Entry, Finding, Snapshot, callout_head, callout_lines, finding, is_skipped};
use crate::capture::shorten;
use crate::date::{Date, DateTime, Time};
use crate::links::Fences;
use crate::profile::Profile;
use crate::slug::slugify;
use crate::template;
use crate::writeset::{Change, WriteSet};

pub const RULE: &str = "navigation-content";

/// Highest numeric suffix tried when a package name is taken.
const SUFFIX_MAX: u32 = 999;

pub fn check(profile: &Profile, snapshot: &Snapshot) -> Vec<Finding> {
    let home = format!("{}.md", profile.layout.home.trim_matches('/'));
    let mut out = Vec::new();
    for (path, text) in &snapshot.notes {
        let navigation = (path == &home && !is_skipped(path, &profile.folders.ignore))
            || note_kind(profile, path) == Some(NoteKind::Navigation);
        if navigation {
            check_page(profile, snapshot, path, text, &mut out);
        }
    }
    out
}

/// One bubble of the Activity section: its day header, lines and footer.
struct Moved<'a> {
    day_line: &'a str,
    date: Date,
    lines: Vec<&'a str>,
    time: Time,
    source: String,
}

fn check_page(
    profile: &Profile,
    snapshot: &Snapshot,
    path: &str,
    text: &str,
    out: &mut Vec<Finding>,
) {
    // Work on LF text and give a CRLF page its CRLF back.
    let normalized = text.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let body = body_start(&lines);
    let heading = format!("## {}", profile.activity.heading);
    let mut fences = Fences::default();
    let activity = (0..lines.len())
        .filter(|&i| !fences.is_code(lines[i]))
        .find(|&i| i >= body && lines[i].trim_end() == heading);
    let section = activity.map(|start| {
        let end = (start + 1..lines.len())
            .find(|&i| is_section_heading(lines[i]))
            .unwrap_or(lines.len());
        (start, end)
    });

    if let Some((start, end)) = section {
        let fix = match bubbles(profile, &lines[start + 1..end]) {
            Ok(moved) => plan(profile, snapshot, path, text, &lines, (start, end), &moved)
                .map(|ws| (ws, moved.len())),
            Err(_) => None,
        };
        let message = match &fix {
            Some((_, 0)) => "A navigation page holds only navigation: its empty Activity section is removed.".to_string(),
            Some((_, n)) => format!(
                "A navigation page holds only navigation: its Activity section ({n} {}) moves to the inbox, one event per bubble.",
                if *n == 1 { "bubble" } else { "bubbles" }
            ),
            None => "A navigation page holds only navigation, but its Activity section holds text outside dated bubbles with a footer: move it by hand.".to_string(),
        };
        out.extend(finding(
            profile,
            RULE,
            path,
            Some(start + 1),
            message,
            fix.map(|(ws, _)| ws),
        ));
    }

    if crate::frontmatter::get(text, "layer").as_deref() == Some("wiki") {
        return;
    }
    if let Some(line) = loose_line(&lines, body, section) {
        out.extend(finding(
            profile,
            RULE,
            path,
            Some(line + 1),
            "A navigation page holds only its title, [!navigation] callouts and Bases views: move this content to a wiki or the inbox.",
            None,
        ));
    }
}

/// The first line after the frontmatter.
fn body_start(lines: &[&str]) -> usize {
    let first = lines
        .first()
        .map(|l| l.trim_start_matches('\u{feff}').trim_end());
    if first != Some("---") {
        return 0;
    }
    (1..lines.len())
        .find(|&i| lines[i].trim_end() == "---")
        .map_or(0, |i| i + 1)
}

/// The first line outside the Activity section that is no title, no
/// `[!navigation]` callout and no Bases embed.
fn loose_line(lines: &[&str], body: usize, section: Option<(usize, usize)>) -> Option<usize> {
    let heads = callout_lines(&lines.join("\n"));
    let mut title = false;
    for (i, raw) in lines.iter().enumerate().skip(body) {
        if section.is_some_and(|(s, e)| i >= s && i < e) {
            continue;
        }
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if !title && line.starts_with("# ") {
            title = true;
            continue;
        }
        let navigation = heads
            .get(i)
            .and_then(|h| h.as_ref())
            .is_some_and(|(kind, _)| kind == "navigation");
        let base = line.starts_with("![[") && line.contains(".base");
        if navigation || base {
            continue;
        }
        return Some(i);
    }
    None
}

/// The bubbles of an Activity section, in order; `Err` with the line (in
/// `section`) that is no day header, bubble or blank line.
fn bubbles<'a>(profile: &Profile, section: &[&'a str]) -> Result<Vec<Moved<'a>>, usize> {
    let mut out = Vec::new();
    let mut day: Option<(&str, Date)> = None;
    let mut i = 0;
    while i < section.len() {
        let line = section[i];
        if line.trim().is_empty() {
            i += 1;
            continue;
        }
        let Some((kind, meta)) = callout_head(line) else {
            return Err(i);
        };
        if kind == profile.activity.day_callout {
            let date = Date::parse(&meta).map_err(|_| i)?;
            day = Some((line, date));
            i += 1;
            // A day header is one line.
            if section.get(i).is_some_and(|l| l.starts_with('>')) {
                return Err(i);
            }
            continue;
        }
        if kind != profile.activity.message_callout {
            return Err(i);
        }
        let (day_line, date) = day.ok_or(i)?;
        let start = i;
        i += 1;
        while i < section.len() && section[i].starts_with('>') && callout_head(section[i]).is_none()
        {
            i += 1;
        }
        let lines = section[start..i].to_vec();
        let last = *lines.last().unwrap_or(&"");
        if !is_footer(last) {
            return Err(i - 1);
        }
        let inner = last
            .trim_end()
            .trim_start_matches("> *")
            .trim_end_matches('*');
        let parts: Vec<&str> = inner.split(" · ").collect();
        // A bubble without a known time keeps its day; the event starts at 00:00.
        let time = if parts[0].trim() == crate::zone::UNKNOWN_TIME {
            Time::new(0, 0).ok()
        } else {
            parse_time(parts[0])
        }
        .ok_or(i - 1)?;
        out.push(Moved {
            day_line,
            date,
            lines,
            time,
            source: parts[2].trim().to_string(),
        });
    }
    Ok(out)
}

fn parse_time(text: &str) -> Option<Time> {
    let (h, m) = text.trim().split_once(':')?;
    Time::new(h.parse().ok()?, m.parse().ok()?).ok()
}

/// The title of a moved bubble: its first text line, without bold marks.
fn bubble_title(lines: &[&str]) -> String {
    let first = lines
        .iter()
        .skip(1)
        .map(|l| l.trim_start_matches('>').trim())
        .find(|l| !l.is_empty() && !l.starts_with('>') && !is_footer(&format!("> {l}")))
        .unwrap_or("");
    crate::capture::title(first.trim_matches('*').trim())
}

/// The events for the bubbles and the page without its Activity section.
fn plan(
    profile: &Profile,
    snapshot: &Snapshot,
    path: &str,
    text: &str,
    lines: &[&str],
    (start, end): (usize, usize),
    moved: &[Moved<'_>],
) -> Option<WriteSet> {
    let inbox = profile.folders.inbox.trim_matches('/');
    let mut planned: BTreeSet<String> = BTreeSet::new();
    let mut changes = Vec::new();
    for bubble in moved {
        let title = bubble_title(&bubble.lines);
        let slug = slugify(&title)
            .map(|s| shorten(&s))
            .unwrap_or_else(|| "activity".into());
        let base = format!("{}-{slug}", bubble.date.compact());
        let name = std::iter::once(base.clone())
            .chain((2..=SUFFIX_MAX).map(|n| format!("{base}-{n}")))
            .find(|name| {
                let folder = format!("{inbox}/{name}");
                !taken(&snapshot.entries, &folder) && !planned.contains(&folder.to_lowercase())
            })?;
        let folder = format!("{inbox}/{name}");
        planned.insert(folder.to_lowercase());
        let heading = if title.is_empty() { "Activity" } else { &title };
        let mut content = template::event(
            profile,
            &template::Event {
                kind: "note",
                title: heading,
                folder: &folder,
                at: DateTime {
                    date: bubble.date,
                    time: bubble.time,
                },
                source: &bubble.source,
                status: None,
                owner: None,
                extra: &[],
                base: snapshot.base.as_deref(),
            },
        );
        content.push_str(&format!(
            "\n## {}\n\n{}\n\n{}\n",
            profile.activity.heading,
            bubble.day_line,
            bubble.lines.join("\n")
        ));
        changes.push(Change::Create {
            path: format!("{folder}/{name}.md"),
            content,
        });
    }
    let before = text.to_string();
    let mut kept: Vec<&str> = lines[..start].to_vec();
    kept.extend_from_slice(&lines[end..]);
    let mut after = kept.join("\n").trim_end().to_string();
    after.push('\n');
    if text.contains("\r\n") {
        after = after.replace('\n', "\r\n");
    }
    changes.push(Change::Replace {
        path: path.to_string(),
        before,
        after,
    });
    Some(WriteSet { changes })
}

fn taken(entries: &[Entry], path: &str) -> bool {
    crate::move_note::exists_ci(entries, path).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::RuleMode;
    use crate::rules::EntryKind;
    use crate::rules::folders::test_day;
    use crate::writeset::apply_to_snapshot;

    fn profile() -> Profile {
        let mut p = Profile::default();
        p.rules.insert(RULE.into(), RuleMode::Fix);
        p
    }

    fn snap(notes: &[(&str, &str)], folders: &[&str]) -> Snapshot {
        Snapshot {
            entries: folders
                .iter()
                .map(|f| Entry {
                    path: f.to_string(),
                    kind: EntryKind::Folder,
                })
                .chain(notes.iter().map(|(p, _)| Entry {
                    path: p.to_string(),
                    kind: EntryKind::File,
                }))
                .collect(),
            notes: notes
                .iter()
                .map(|(p, t)| (p.to_string(), t.to_string()))
                .collect(),
            today: test_day(),
            time: None,
            snippets: Default::default(),
            bases: Default::default(),
            peers: Default::default(),
            base: None,
        }
    }

    const NAV: &str = "---\ncategory: index\n---\n\n# Dashboard\n\n> [!navigation|shortcuts]\n> - [[taken.base#Vandaag|Taken]]\n\n> [!navigation]\n> - [[inbox/inbox|Inbox]]\n";

    const ACTIVITY: &str = "\n## Activity\n\n> [!activity-day|2026-12-04] Friday 4 December 2026\n\n> [!activity-message|viggo] Viggo\n> **WiFi on the office network**\n>\n> > [!activity-more]- More\n> > <!-- outlook-drop-event:abc -->\n> > Reset your password.\n>\n> *10:38 · Viggo · Mail Drop*\n\n> [!activity-message|viggo] Viggo\n> **WiFi on the office network**\n>\n> *12:02 · Viggo · Mail Drop*\n";

    #[test]
    fn a_plain_navigation_page_is_in_order() {
        let p = profile();
        let s = snap(
            &[("HOME.md", NAV), ("dossiers/dossiers.md", NAV)],
            &["dossiers"],
        );
        assert!(check(&p, &s).is_empty());
    }

    #[test]
    fn activity_on_home_moves_each_bubble_to_its_own_inbox_event() {
        let p = profile();
        let home = format!("{NAV}{ACTIVITY}");
        let s = snap(
            &[("HOME.md", &home)],
            &["inbox", "inbox/20261204-wifi-on-the-office-network"],
        );
        let found = check(&p, &s);
        assert_eq!(found.len(), 1, "{found:#?}");
        let f = &found[0];
        assert_eq!(f.rule, RULE);
        assert!(f.auto);
        let ws = f.fix.as_ref().unwrap();
        let created: Vec<(&str, &str)> = ws
            .changes
            .iter()
            .filter_map(|c| match c {
                Change::Create { path, content } => Some((path.as_str(), content.as_str())),
                _ => None,
            })
            .collect();
        // The first name is taken, so both get a suffix.
        assert_eq!(
            created[0].0,
            "inbox/20261204-wifi-on-the-office-network-2/20261204-wifi-on-the-office-network-2.md"
        );
        assert_eq!(
            created[1].0,
            "inbox/20261204-wifi-on-the-office-network-3/20261204-wifi-on-the-office-network-3.md"
        );
        let first = created[0].1;
        assert!(first.contains("# WiFi on the office network\n"));
        assert!(first.contains("event_date: 2026-12-04\n"));
        assert!(first.contains("captured: \"2026-12-04T10:38\"\n"));
        assert!(first.contains("source: \"Mail Drop\"\n"));
        // Verbatim: the day header and the whole bubble, comment included.
        assert!(first.contains("## Activity\n\n> [!activity-day|2026-12-04] Friday 4 December 2026\n\n> [!activity-message|viggo] Viggo\n> **WiFi on the office network**\n>\n> > [!activity-more]- More\n> > <!-- outlook-drop-event:abc -->\n> > Reset your password.\n>\n> *10:38 · Viggo · Mail Drop*\n"));
        assert!(!first.contains("12:02"));
        assert!(created[1].1.contains("captured: \"2026-12-04T12:02\"\n"));
        let after = ws.changes.iter().find_map(|c| match c {
            Change::Replace { after, .. } => Some(after.as_str()),
            _ => None,
        });
        assert_eq!(after, Some(NAV));
    }

    #[test]
    fn the_moved_events_pass_the_checker_and_the_page_is_clean() {
        let p = profile();
        let home = format!("{NAV}{ACTIVITY}");
        let inbox = "---\ntype: collection\n---\n\n# Inbox\n\n> [!navigation|shortcuts]\n> - [[HOME|Back]]\n";
        let s = snap(&[("HOME.md", &home), ("inbox/inbox.md", inbox)], &["inbox"]);
        let ws = check(&p, &s).remove(0).fix.unwrap();
        // The new inbox events wait for Assign to dossier; the guard lets them.
        assert_eq!(crate::guard::fix_guard(&p, &s, &ws), Ok(()));
        let after = apply_to_snapshot(&p, &s, &ws).unwrap();
        assert!(check(&p, &after).is_empty());
        let rest: Vec<_> = crate::rules::check_all(&p, &after)
            .into_iter()
            .filter(|f| f.rule != crate::rules::events::UNASSIGNED && f.rule != "name-case")
            .collect();
        assert!(rest.is_empty(), "{rest:#?}");
    }

    #[test]
    fn area_root_folder_notes_and_layout_navigation_are_covered() {
        let mut p = profile();
        p.layout.navigation.push("dossiers/werk".into());
        let page = format!("{NAV}{ACTIVITY}");
        let s = snap(
            &[
                ("dossiers/dossiers.md", &page),
                ("dossiers/werk/werk.md", &page),
                ("dossiers/x/x.md", &page),
            ],
            &["dossiers", "dossiers/werk", "dossiers/x", "inbox"],
        );
        let paths: Vec<_> = check(&p, &s).into_iter().map(|f| f.path).collect();
        assert_eq!(paths, ["dossiers/dossiers.md", "dossiers/werk/werk.md"]);
    }

    #[test]
    fn a_crlf_page_keeps_crlf_and_the_text_after_the_section() {
        let p = profile();
        let page = format!("{NAV}{ACTIVITY}\n## Later\n\nKept text.\n").replace('\n', "\r\n");
        let found = check(&p, &snap(&[("HOME.md", &page)], &["inbox"]));
        let f = found.iter().find(|f| f.fix.is_some()).unwrap();
        let after = f
            .fix
            .as_ref()
            .unwrap()
            .changes
            .iter()
            .find_map(|c| match c {
                Change::Replace { before, after, .. } => {
                    assert_eq!(before, &page);
                    Some(after.clone())
                }
                _ => None,
            });
        let want = format!("{NAV}\n## Later\n\nKept text.\n").replace('\n', "\r\n");
        assert_eq!(after, Some(want));
    }

    #[test]
    fn a_bubble_without_a_known_time_moves_at_midnight() {
        let p = profile();
        let home = format!(
            "{NAV}\n## Activity\n\n> [!activity-day|2026-12-04] Friday 4 December 2026\n\n> [!activity-message|viggo] Viggo\n> Old note\n>\n> *— · Viggo · —*\n"
        );
        let found = check(&p, &snap(&[("HOME.md", &home)], &["inbox"]));
        let ws = found[0].fix.as_ref().unwrap();
        assert!(
            matches!(&ws.changes[0], Change::Create { content, .. } if content.contains("captured: \"2026-12-04T00:00\"") && content.contains("> *— · Viggo · —*"))
        );
    }

    #[test]
    fn an_activity_heading_in_a_code_fence_and_a_bom_are_no_findings() {
        let p = profile();
        let page = format!("\u{feff}{NAV}");
        assert!(check(&p, &snap(&[("HOME.md", &page)], &[])).is_empty());
        let fenced = format!("{NAV}\n```\n## Activity\n```\n");
        let found = check(&p, &snap(&[("HOME.md", &fenced)], &[]));
        assert_eq!(found.len(), 1);
        assert!(found[0].fix.is_none());
        assert_eq!(found[0].line, Some(13));
    }

    #[test]
    fn text_outside_bubbles_is_reported_without_a_fix() {
        let p = profile();
        let home = format!("{NAV}\n## Activity\n\nA loose line.\n");
        let s = snap(&[("HOME.md", &home)], &[]);
        let found = check(&p, &s);
        assert_eq!(found.len(), 1);
        assert!(found[0].fix.is_none());
        let home = format!(
            "{NAV}\n## Activity\n\n> [!activity-message|viggo] Viggo\n> No day header\n>\n> *10:00 · Viggo · Quick Note*\n"
        );
        let found = check(&p, &snap(&[("HOME.md", &home)], &[]));
        assert!(found[0].fix.is_none());
    }

    #[test]
    fn loose_content_is_reported_unless_the_page_is_a_wiki() {
        let p = profile();
        let page = format!("{NAV}\nSome text.\n\n![[taken.base#Vandaag]]\n");
        let found = check(&p, &snap(&[("contacts/contacts.md", &page)], &["contacts"]));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].line, Some(13));
        assert!(found[0].fix.is_none());
        let wiki = page.replacen("category: index", "category: index\nlayer: wiki", 1);
        assert!(check(&p, &snap(&[("contacts/contacts.md", &wiki)], &["contacts"])).is_empty());
        let only_base = format!("{NAV}\n![[taken.base#Vandaag]]\n");
        assert!(check(&p, &snap(&[("HOME.md", &only_base)], &[])).is_empty());
    }
}
