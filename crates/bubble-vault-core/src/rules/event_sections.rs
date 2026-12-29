//! `event-sections`: above its Activity section an event holds only the
//! `##` sections the profile lists (`activity.event_sections`). The fix
//! turns every other section into a bubble on the note's date, so nothing
//! of it is lost and it takes its place in the timeline.

use std::collections::{BTreeMap, BTreeSet};

use super::folders::dated;
use super::notes::{is_section_heading, prose_lines};
use super::{Finding, Snapshot, finding};
use crate::activity::{Bubble, Provenance, Speaker, render_bubble_with, render_day_header};
use crate::date::{Date, DateTime, Time};
use crate::frontmatter;
use crate::links::{LinkIndex, rewrite_links};
use crate::markdown_links::{self, PathIndex, rewrite_destinations};
use crate::profile::Profile;
use crate::writeset::{Change, WriteSet};

pub const RULE: &str = "event-sections";

/// The `[[note#Heading]]` links of the snapshot: (note name, anchor), both
/// lowercase, to the notes that hold such a link. A fix that removes a
/// linked heading must change those links or it breaks them.
pub(super) type HeadingLinks = BTreeMap<(String, String), BTreeSet<String>>;

pub(super) fn heading_links(snapshot: &Snapshot) -> HeadingLinks {
    let mut out = HeadingLinks::new();
    for (path, text) in &snapshot.notes {
        for key in links_in(path, text) {
            out.entry(key).or_default().insert(path.clone());
        }
    }
    out
}

/// What the notes link to, for a fix that moves sections.
pub(super) struct LinkContext<'a> {
    /// The time of the run, for the bubbles a fix writes.
    pub time: Option<Time>,
    pub linked: &'a HeadingLinks,
    pub notes: &'a BTreeMap<String, String>,
    pub index: &'a LinkIndex<'a>,
    pub paths: &'a PathIndex<'a>,
}

/// The (note name, anchor) pairs one note links to.
fn links_in(path: &str, text: &str) -> BTreeSet<(String, String)> {
    let own = stem(path);
    let mut out = BTreeSet::new();
    let mut add = |target: &str, fragment: &str| {
        let Some(headings) = fragment.strip_prefix('#') else {
            return;
        };
        let note = if target.trim().is_empty() {
            own.clone()
        } else {
            stem(target.trim())
        };
        for heading in headings.split('#') {
            out.insert((note.clone(), anchor(heading)));
        }
    };
    // Links outside code only: Obsidian does not follow the rest.
    for link in crate::links::wikilinks(text) {
        add(link.target, link.fragment);
    }
    for link in markdown_links::markdown_links(text) {
        if link.dest.starts_with('#') {
            add("", &percent_decode(link.dest));
        } else if let Some((target, fragment)) = link.target() {
            add(&target, &percent_decode(fragment));
        }
    }
    // A raw scan of the text outside code finds the forms the parsers skip
    // (`[a [b]](x.md#H)`, `[[x#H|[b]]]`, `[a]: x.md#H`): the post-check
    // then keeps the note rather than break such a link.
    let text = without_code(text);
    let mut rest = text.as_str();
    while let Some(at) = rest.find("[[") {
        rest = &rest[at + 2..];
        let Some(end) = rest.find("]]") else { break };
        let inner = rest[..end].split('|').next().unwrap_or("");
        let inner = inner.strip_suffix('\\').unwrap_or(inner);
        rest = &rest[end + 2..];
        if let Some(at) = inner.find('#') {
            add(&inner[..at], &inner[at..]);
        }
    }
    let mut dests: Vec<&str> = Vec::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find("](") {
        rest = &rest[at + 2..];
        let Some(end) = rest.find(')') else { break };
        dests.push(&rest[..end]);
        rest = &rest[end + 1..];
    }
    for line in text.lines() {
        let line = line.trim_start_matches(|c: char| c == '>' || c.is_whitespace());
        if line.starts_with('[')
            && let Some(at) = line.find("]:")
        {
            dests.push(line[at + 2..].split_whitespace().next().unwrap_or(""));
        }
    }
    for dest in dests {
        let dest = dest.trim().trim_start_matches('<').trim_end_matches('>');
        if dest.contains("://") {
            continue;
        }
        if let Some(at) = dest.find('#') {
            add(&percent_decode(&dest[..at]), &percent_decode(&dest[at..]));
        }
    }
    out
}

/// The text with fenced code and inline code blanked out, lines kept.
fn without_code(text: &str) -> String {
    let mut fences = crate::links::Fences::default();
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        if fences.is_code(line) {
            out.push('\n');
            continue;
        }
        let bytes = line.as_bytes();
        let (mut i, mut from) = (0, 0);
        while i < bytes.len() {
            if bytes[i] == b'`' {
                let end = crate::links::code_span_end(bytes, i);
                out.push_str(&line[from..i]);
                out.push(' ');
                i = end;
                from = end;
            } else {
                i += 1;
            }
        }
        out.push_str(&line[from..]);
    }
    out
}

/// A block id for a section that loses its heading: the name in lowercase
/// letters, digits and dashes, unlike every id in `taken`.
fn block_id(name: &str, taken: &BTreeSet<String>) -> String {
    let mut base = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            base.push(c);
        } else if !base.is_empty() && !base.ends_with('-') {
            base.push('-');
        }
    }
    let base = match base.trim_end_matches('-') {
        "" => "section".to_string(),
        b => b.to_string(),
    };
    let mut id = base.clone();
    let mut n = 2;
    while taken.contains(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

/// The block ids a note already holds, lowercase, without the `^`.
fn block_ids(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter_map(|l| l.split_whitespace().last())
        .filter_map(|w| w.strip_prefix('^'))
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// `text` (the note at `source`) with each link to a heading of the note at
/// `own` that `moved` holds (anchor → block id) pointed at the block id.
fn relink(
    ctx: &LinkContext,
    own: &str,
    source: &str,
    text: &str,
    moved: &BTreeMap<String, String>,
) -> String {
    let id_for = |fragment: &str| {
        let heading = fragment.strip_prefix('#')?;
        if heading.contains('#') {
            return None;
        }
        moved.get(&anchor(heading))
    };
    let text = rewrite_links(text, |link| {
        let target = link.target.trim();
        let file = if target.is_empty() {
            Some(source)
        } else {
            ctx.index.resolve(target)
        };
        if file != Some(own) {
            return None;
        }
        let id = id_for(link.fragment)?;
        let bang = if link.embed { "!" } else { "" };
        let alias = match link.alias {
            Some(a) => format!("{}{a}", if link.escaped_pipe { "\\|" } else { "|" }),
            None => String::new(),
        };
        Some(format!("{bang}[[{}#^{id}{alias}]]", link.target))
    });
    rewrite_destinations(&text, |link| {
        let (path, fragment) = match link.dest.find('#') {
            Some(at) => link.dest.split_at(at),
            None => return None,
        };
        let file = if path.is_empty() {
            Some(source)
        } else {
            let (decoded, _) = link.target()?;
            markdown_links::resolve(ctx.paths, ctx.index, source, &decoded).map(|(f, _)| f)
        };
        if file != Some(own) {
            return None;
        }
        let id = id_for(&percent_decode(fragment))?;
        Some(if link.angle {
            format!("<{path}#^{id}>")
        } else {
            format!("{path}#^{id}")
        })
    })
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

/// The name of a `###` to `######` heading, `None` for any other line.
fn sub_heading(line: &str) -> Option<&str> {
    let t = line.trim_start_matches(' ');
    let hashes = t.len() - t.trim_start_matches('#').len();
    let after = &t[hashes..];
    (line.len() - t.len() <= 3 && (3..=6).contains(&hashes) && after.starts_with([' ', '\t']))
        .then(|| section_name(after))
        .filter(|name| !name.is_empty())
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
    ctx: &LinkContext,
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
    // The note answers to its name and its aliases.
    let own = stem(path);
    let mut aliases = Vec::new();
    for key in ["aliases", "alias"] {
        aliases.extend(
            frontmatter::list(text, key)
                .unwrap_or_default()
                .iter()
                .map(|a| a.trim().to_lowercase()),
        );
    }
    let is_linked = |anchor_text: &str| {
        let a = anchor(anchor_text);
        std::iter::once(&own)
            .chain(&aliases)
            .any(|n| ctx.linked.contains_key(&(n.clone(), a.clone())))
    };
    let planned = fix_for(
        profile,
        path,
        text,
        ctx,
        &Layout {
            lines: &lines,
            act,
            sections: &sections,
            extra: &extra,
            ids: &[],
            subs: &BTreeMap::new(),
        },
        &aliases,
        &is_linked,
    );
    let message = match &planned {
        Ok(_) => message,
        Err(why) => format!("{message} No fix: {why}."),
    };
    let fix = planned.ok();
    out.extend(finding(
        profile,
        RULE,
        path,
        Some(lines[first].0),
        message,
        fix,
    ));
}

/// The fix: the note with its extra sections as bubbles and every link to
/// one of their headings pointed at the block id its bubble gets.
#[allow(clippy::too_many_arguments)]
fn fix_for(
    profile: &Profile,
    path: &str,
    text: &str,
    ctx: &LinkContext,
    layout: &Layout,
    aliases: &[String],
    is_linked: &dyn Fn(&str) -> bool,
) -> Result<WriteSet, String> {
    let own = stem(path);
    let mut taken = block_ids(text);
    // Anchor of a linked section → the block id of its bubble.
    let mut moved: BTreeMap<String, String> = BTreeMap::new();
    let mut ids = Vec::with_capacity(layout.extra.len());
    // A heading of the same name that stays would take the links over.
    let same = |a: &str| {
        layout
            .lines
            .iter()
            .filter(|(_, l)| {
                let t = l.trim_start_matches(' ');
                let hashes = t.len() - t.trim_start_matches('#').len();
                l.len() - t.len() <= 3
                    && (1..=6).contains(&hashes)
                    && t[hashes..].starts_with([' ', '\t'])
                    && anchor(section_name(&t[hashes..])) == a
            })
            .count()
    };
    for &(_, name) in layout.extra {
        let a = anchor(name);
        if aliases
            .iter()
            .any(|n| ctx.linked.contains_key(&(n.clone(), a.clone())))
        {
            return Err(format!("other notes link to \"{name}\" through an alias"));
        }
        if !ctx.linked.contains_key(&(own.clone(), a.clone())) {
            ids.push(None);
            continue;
        }
        if same(&a) > 1 {
            return Err(format!("two headings are named \"{name}\""));
        }
        let id = block_id(name, &taken);
        taken.insert(id.clone());
        moved.insert(a, id.clone());
        ids.push(Some(id));
    }
    // A linked sub-heading inside an extra section becomes a bold line with
    // a block id in the bubble, by its line number.
    let mut subs = BTreeMap::new();
    for &(i, _) in layout.extra {
        let end = layout
            .sections
            .iter()
            .find(|(j, _)| *j > i)
            .map_or(layout.act, |(j, _)| *j);
        for &(n, line) in &layout.lines[i + 1..end] {
            // An indented one may belong to a list item: a bold line there
            // would end the list, so it keeps the note (see `plan`).
            let Some(name) =
                sub_heading(line.trim_end_matches('\r')).filter(|_| !line.starts_with(' '))
            else {
                continue;
            };
            let a = anchor(name);
            if aliases
                .iter()
                .any(|n| ctx.linked.contains_key(&(n.clone(), a.clone())))
            {
                return Err(format!("other notes link to \"{name}\" through an alias"));
            }
            if !ctx.linked.contains_key(&(own.clone(), a.clone())) {
                continue;
            }
            if same(&a) > 1 {
                return Err(format!("two headings are named \"{name}\""));
            }
            let id = block_id(name, &taken);
            taken.insert(id.clone());
            moved.insert(a, id.clone());
            subs.insert(n, format!("**{name}** ^{id}"));
        }
    }
    let after = plan(
        profile,
        path,
        text,
        &Layout {
            ids: &ids,
            subs: &subs,
            ..*layout
        },
        ctx.time,
        is_linked,
    )?;
    let after = relink(ctx, path, path, &after, &moved);
    let mut changes = vec![(path.to_string(), text.to_string(), after)];
    let sources: BTreeSet<&String> = moved
        .keys()
        .filter_map(|a| ctx.linked.get(&(own.clone(), a.clone())))
        .flatten()
        .filter(|s| s.as_str() != path)
        .collect();
    for source in sources {
        let Some(before) = ctx.notes.get(source) else {
            continue;
        };
        let after = relink(ctx, path, source, before, &moved);
        changes.push((source.clone(), before.clone(), after));
    }
    // A link the rewrite could not resolve would break: leave the note.
    for (source, _, after) in &changes {
        let left = links_in(source, after);
        if let Some(a) = moved
            .keys()
            .find(|a| left.contains(&(own.clone(), (*a).clone())))
        {
            return Err(format!("a link to \"{a}\" in {source} cannot be updated"));
        }
    }
    Ok(WriteSet {
        changes: changes
            .into_iter()
            .filter(|(_, before, after)| before != after)
            .map(|(path, before, after)| Change::Replace {
                path,
                before,
                after,
            })
            .collect(),
    })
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
    /// Per extra section, the block id its bubble gets when it is linked.
    ids: &'a [Option<String>],
    /// Linked sub-headings by line number, with the bold line that
    /// replaces each.
    subs: &'a BTreeMap<usize, String>,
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
/// author, with the time of the run (`—` without a clock), under the day of
/// [`note_date`]. The
/// bubble opens with the section's heading in bold and holds its text as
/// written. `None` (report only) when the note has no date, Activity is not
/// the last section, a comment is open above Activity, a section holds a
/// callout start without its `>`, a `#` heading or a day or message callout
/// of its own, a day header has no readable date or a bubble cannot be
/// written. A section of nothing but days of bubbles, such as an earlier
/// timeline, joins Activity as written instead: its bubbles go to the top
/// of the same day there, or its day goes in by date.
fn plan(
    profile: &Profile,
    path: &str,
    text: &str,
    layout: &Layout,
    time: Option<Time>,
    is_linked: &dyn Fn(&str) -> bool,
) -> Result<String, String> {
    let Layout {
        lines,
        act,
        sections,
        extra,
        ids,
        subs,
    } = *layout;
    if lines[act + 1..].iter().any(|(_, l)| is_section_heading(l)) {
        return Err(format!("a section follows {}", profile.activity.heading));
    }
    let date = note_date(path, text).ok_or("the note has no date")?;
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
        return Err("a comment spans lines".into());
    }
    let at = DateTime {
        date,
        time: time.unwrap_or(Time { hour: 0, minute: 0 }),
    };
    let provenance = Provenance {
        time_unknown: time.is_none(),
        invocation: None,
    };
    let mut removed = vec![false; chunks.len()];
    let mut bubbles = Vec::new();
    let day_prefix = format!("> [!{}|", profile.activity.day_callout);
    let message_prefix = format!("> [!{}|", profile.activity.message_callout);
    // Days taken over whole from sections that hold only a timeline.
    let mut merged: Vec<(Date, String)> = Vec::new();
    for (k, &(i, name)) in extra.iter().enumerate() {
        let start = lines[i].0 - 1;
        // A section ends at the next `##` heading above Activity.
        let end = sections
            .iter()
            .find(|(j, _)| *j > i)
            .map_or(act_raw, |(j, _)| lines[*j].0 - 1);
        // A linked heading keeps its section: its id would have no text.
        if ids.get(k).and_then(Option::as_ref).is_none() {
            let raw: Vec<&str> = (start + 1..end).map(bare).collect();
            if let Some(days) = day_blocks(&raw, &day_prefix, &message_prefix) {
                merged.extend(days);
                removed[start..end].iter_mut().for_each(|r| *r = true);
                continue;
            }
        }
        // A replaced sub-heading stands apart, so its block id ends a
        // paragraph of its own.
        let mut body: Vec<&str> = Vec::new();
        for r in start + 1..end {
            match subs.get(&(r + 1)) {
                Some(line) => {
                    if body.last().is_some_and(|l| !l.trim().is_empty()) {
                        body.push("");
                    }
                    body.push(line);
                    if r + 1 < end && !bare(r + 1).trim().is_empty() {
                        body.push("");
                    }
                }
                None => body.push(bare(r)),
            }
        }
        // A bare `[!` line would open a callout inside the bubble; a `#`
        // or setext title would leave the note's structure; a linked
        // sub-heading would lose its link. A block id moves along: inside
        // the bubble it still names that text.
        let prose: Vec<(usize, &str)> = lines[i + 1..]
            .iter()
            .take_while(|(n, _)| *n - 1 < end)
            .map(|&(n, l)| (n, l.trim_end_matches('\r')))
            .collect();
        if body
            .iter()
            .any(|l| callout_head(l) || l.trim_start().starts_with("[!"))
        {
            return Err(format!("\"{name}\" holds a callout"));
        }
        let mut previous = "";
        for &(n, line) in &prose {
            let indent = line.len() - line.trim_start_matches(' ').len();
            let t = line.trim_start_matches(' ');
            if indent <= 3 {
                let hashes = t.len() - t.trim_start_matches('#').len();
                let after = &t[hashes..];
                if (1..=6).contains(&hashes)
                    && (after.is_empty() || after.starts_with([' ', '\t']))
                    && (hashes <= 2 || (is_linked(section_name(after)) && !subs.contains_key(&n)))
                {
                    return Err(if hashes <= 2 {
                        format!("\"{name}\" holds a top-level heading")
                    } else {
                        format!("other notes link to \"{}\"", section_name(after))
                    });
                }
                let underline = t.trim_end();
                if !previous.trim().is_empty()
                    && !underline.is_empty()
                    && (underline.chars().all(|c| c == '=') || underline.chars().all(|c| c == '-'))
                {
                    return Err(format!("\"{name}\" holds an underlined heading"));
                }
            }
            previous = line;
        }
        let title = match ids.get(k).and_then(Option::as_ref) {
            Some(id) => format!("**{name}** ^{id}"),
            None => format!("**{name}**"),
        };
        let from = body.iter().position(|l| !l.trim().is_empty());
        // A linked section keeps a bubble, even an empty one, for its id.
        if from.is_some() || title.contains(" ^") {
            let text = match from {
                Some(from) => {
                    let to = body
                        .iter()
                        .rposition(|l| !l.trim().is_empty())
                        .unwrap_or(from);
                    format!("{title}\n\n{}", body[from..=to].join("\n"))
                }
                None => title,
            };
            let bubble = Bubble {
                at,
                speaker: Speaker::Human,
                author: &profile.author,
                source: "Note to Bubbles",
                text: &text,
            };
            bubbles.push(
                render_bubble_with(profile, &bubble, &provenance)
                    .map_err(|_| format!("\"{name}\" cannot be written as a bubble"))?,
            );
        }
        removed[start..end].iter_mut().for_each(|r| *r = true);
    }
    // Day headers outside code fences, by zero-based raw line.
    let mut days = Vec::new();
    for &(n, line) in &lines[act + 1..] {
        if let Some(rest) = line.trim_end_matches('\r').strip_prefix(&day_prefix) {
            let bad = || format!("a day header on line {n} has no readable date");
            let (value, _) = rest.split_once(']').ok_or_else(bad)?;
            days.push((n - 1, Date::parse(value).map_err(|_| bad())?));
        }
    }
    // Per date, the blocks to add: whole days first, then the new bubbles.
    let mut adds: std::collections::BTreeMap<Date, Vec<String>> = Default::default();
    for (d, block) in merged {
        adds.entry(d).or_default().push(block);
    }
    if !bubbles.is_empty() {
        adds.entry(date).or_default().push(bubbles.join("\n\n"));
    }
    let placed: Vec<(Place, Date, String)> = adds
        .into_iter()
        .map(|(d, blocks)| {
            let place = if let Some(&(k, _)) = days.iter().find(|(_, x)| *x == d) {
                Place::After(k)
            } else if let Some(&(k, _)) = days.iter().find(|(_, x)| *x > d) {
                Place::Before(k)
            } else {
                Place::End
            };
            let block = blocks.join("\n\n").replace('\n', newline);
            (place, d, block)
        })
        .collect();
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
    let extra_len: usize = placed.iter().map(|(_, _, b)| b.len() + 64).sum();
    let mut out = String::with_capacity(text.len() + extra_len);
    for (k, chunk) in chunks.iter().enumerate() {
        for (_, d, block) in placed.iter().filter(|(p, ..)| *p == Place::Before(k)) {
            let header = render_day_header(profile, *d);
            gap(&mut out);
            out.push_str(&format!(
                "{header}{newline}{newline}{block}{newline}{newline}"
            ));
        }
        if !removed[k] {
            out.push_str(chunk);
        }
        if let Some((_, _, block)) = placed.iter().find(|(p, ..)| *p == Place::After(k)) {
            if !chunk.ends_with('\n') {
                out.push_str(newline);
            }
            out.push_str(newline);
            out.push_str(block);
            out.push_str(newline);
            if chunks.get(k + 1).is_some_and(|c| !c.trim().is_empty()) {
                out.push_str(newline);
            }
        }
    }
    let ends: Vec<_> = placed.iter().filter(|(p, ..)| *p == Place::End).collect();
    if !ends.is_empty() {
        let kept = out.trim_end_matches(['\n', '\r']).len();
        out.truncate(kept);
        for (_, d, block) in ends {
            let header = render_day_header(profile, *d);
            out.push_str(&format!(
                "{newline}{newline}{header}{newline}{newline}{block}"
            ));
        }
        out.push_str(newline);
    }
    Ok(out)
}

/// The event with the `#` and `##` sections that follow Activity (from the 1-based
/// line `tail` to the end of the note) turned into bubbles where they
/// stand: in the order they were typed, below the bubbles already there,
/// under the last day. Each bubble opens with its heading in bold, below a
/// `#` heading with both (`**Review · Q1**`), and has the time of the run,
/// as the bubbles of [`plan`] do. A heading without text keeps its title.
/// `None` leaves the part to the move above Activity: no day above it, a
/// `##` section the profile allows above Activity (not below a `#`), a
/// heading some note links to or with a block id, a callout start, an underlined heading, or an open comment or code
/// fence.
pub(super) fn trailing_as_bubbles(
    profile: &Profile,
    text: &str,
    tail: usize,
    linked: &HeadingLinks,
    time: Option<Time>,
) -> Option<String> {
    let heading = format!("## {}", profile.activity.heading);
    let lines = prose_lines(text);
    let act = lines.iter().position(|(_, l)| l.trim_end() == heading)?;
    let first = lines.iter().position(|(n, _)| *n == tail)?;
    let day_prefix = format!("> [!{}|", profile.activity.day_callout);
    let message_prefix = format!("> [!{}|", profile.activity.message_callout);
    if first <= act
        || !lines[act + 1..first]
            .iter()
            .any(|(_, l)| l.starts_with(&day_prefix))
        || text.lines().any(open_comment)
    {
        return None;
    }
    let chunks: Vec<&str> = text.split_inclusive('\n').collect();
    let bare = |i: usize| chunks[i].trim_end_matches(['\n', '\r']);
    let mut fences = crate::links::Fences::default();
    for i in tail - 1..chunks.len() {
        fences.is_code(bare(i));
    }
    if fences.is_code("") {
        return None;
    }
    let is_linked = |name: &str| {
        let a = anchor(name);
        linked.keys().any(|(_, x)| *x == a)
    };
    // Each section: its line, the `#` title it stands under, its name.
    let mut sections: Vec<(usize, Option<&str>, &str)> = Vec::new();
    let mut top: Option<&str> = None;
    for (i, (_, l)) in lines.iter().enumerate().skip(first) {
        let line = l.trim_end_matches('\r');
        if !is_section_heading(line) {
            continue;
        }
        let (parent, name) = match line.strip_prefix("## ") {
            Some(rest) => (top, section_name(rest)),
            None => {
                let name = section_name(&line[1..]);
                top = Some(name);
                (None, name)
            }
        };
        if name.is_empty()
            || line.trim_end() == heading
            // A block id works only at the end of its line, not in a label.
            || name.split_whitespace().last().is_some_and(|w| w.starts_with('^'))
            || (top.is_none() && profile.activity.event_sections.iter().any(|a| a == name))
            || is_linked(name)
        {
            return None;
        }
        sections.push((i, parent, name));
    }
    if sections.first().map(|(i, ..)| *i) != Some(first) {
        return None;
    }
    let at = DateTime {
        date: Date {
            year: 2000,
            month: 1,
            day: 1,
        },
        time: time.unwrap_or(Time { hour: 0, minute: 0 }),
    };
    let provenance = Provenance {
        time_unknown: time.is_none(),
        invocation: None,
    };
    let mut bubbles = Vec::new();
    for (k, &(i, parent, name)) in sections.iter().enumerate() {
        let next = sections.get(k + 1).map_or(lines.len(), |(j, ..)| *j);
        let start = lines[i].0;
        let end = sections
            .get(k + 1)
            .map_or(chunks.len(), |(j, ..)| lines[*j].0 - 1);
        let body: Vec<&str> = (start..end).map(bare).collect();
        if body.iter().any(|l| {
            let t = l.trim_start_matches(|c: char| c == '>' || c.is_whitespace());
            t.starts_with(day_prefix.trim_start_matches(['>', ' ']))
                || t.starts_with(message_prefix.trim_start_matches(['>', ' ']))
                || l.trim_start().starts_with("[!")
        }) {
            return None;
        }
        let mut previous = "";
        for &(_, line) in &lines[i + 1..next] {
            let line = line.trim_end_matches('\r');
            let t = line.trim_start_matches(' ');
            if line.len() - t.len() <= 3 {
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
            previous = line;
        }
        let label = match parent {
            Some(top) => format!("**{top} · {name}**"),
            None => format!("**{name}**"),
        };
        let text = match body.iter().position(|l| !l.trim().is_empty()) {
            Some(from) => {
                let to = body
                    .iter()
                    .rposition(|l| !l.trim().is_empty())
                    .unwrap_or(from);
                format!("{label}\n\n{}", body[from..=to].join("\n"))
            }
            // Its title is in the label of the section below it.
            None if sections.get(k + 1).is_some_and(|(_, p, _)| p.is_some())
                && parent.is_none() =>
            {
                continue;
            }
            None => label,
        };
        let bubble = Bubble {
            at,
            speaker: Speaker::Human,
            author: &profile.author,
            source: "Note to Bubbles",
            text: &text,
        };
        bubbles.push(render_bubble_with(profile, &bubble, &provenance).ok()?);
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = chunks[..tail - 1].concat();
    out.truncate(out.trim_end_matches(['\n', '\r']).len());
    for bubble in bubbles {
        out.push_str(newline);
        out.push_str(newline);
        out.push_str(&bubble.replace('\n', newline));
    }
    out.push_str(newline);
    Some(out)
}

/// The days of a section that holds nothing but day headers, each followed
/// by bubbles, as (date, bubbles as written). `None` when any other line or
/// block, a code fence, a day header with a block id or without its `> `,
/// an unreadable date or a day without a bubble shows up, or there is no
/// day at all: those keep the section as it is.
fn day_blocks(
    body: &[&str],
    day_prefix: &str,
    message_prefix: &str,
) -> Option<Vec<(Date, String)>> {
    let day_head = day_prefix.trim_start_matches(['>', ' ']);
    let mut days: Vec<(Date, Vec<&str>)> = Vec::new();
    let mut block_start = true;
    for &line in body {
        if line.trim().is_empty() {
            if let Some((_, b)) = days.last_mut() {
                b.push("");
            }
            block_start = true;
            continue;
        }
        let inner = line.trim_start_matches(|c: char| c == '>' || c.is_whitespace());
        if inner.starts_with("```") || inner.starts_with("~~~") {
            return None;
        }
        if let Some(rest) = line.strip_prefix(day_prefix) {
            let (value, label) = rest.split_once(']')?;
            if label.contains('^') {
                return None;
            }
            days.push((Date::parse(value).ok()?, Vec::new()));
            block_start = true;
            continue;
        }
        if inner.starts_with(day_head) {
            return None;
        }
        let (_, b) = days.last_mut()?;
        if !line.starts_with('>') || (block_start && !line.starts_with(message_prefix)) {
            return None;
        }
        b.push(line);
        block_start = false;
    }
    if days.is_empty() {
        return None;
    }
    days.into_iter()
        .map(|(d, b)| {
            let from = b.iter().position(|l| !l.trim().is_empty())?;
            let to = b.iter().rposition(|l| !l.trim().is_empty())?;
            Some((d, b[from..=to].join("\n")))
        })
        .collect()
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
            "> [!activity-message|human] {author}\n> **{heading}**\n>\n{}\n>\n> *09:30 · {author} · Note to Bubbles*",
            quoted.join("\n")
        )
    }

    const OLD_DAY: &str = "> [!activity-day|2026-11-12] Thursday 12 November 2026";
    const LATER_DAY: &str = "> [!activity-day|2026-12-03] 2026-12-03";
    const LATER_BUBBLE: &str = "> [!activity-message|agent] Bot\n> Task.\n>\n> *— · Bot · Mail*";

    #[test]
    fn an_earlier_timeline_joins_activity_by_date() {
        let mail = "> [!activity-message|mail] Mail\n> Hi.\n>\n> *10:00 · Mail*";
        let codex = "> [!activity-message|codex] Codex\n> Done.";
        let note = format!(
            "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Bron\n\nSrc.\n\n## Eerdere activiteit\n\n> [!activity-day|2026-11-12] 12 november\n\n{mail}\n\n> [!activity-day|2026-11-20] 20 november\n\n{codex}\n\n## Activity\n\n{OLD_DAY}\n\n{LATER_BUBBLE}\n\n{LATER_DAY}\n\n{LATER_BUBBLE}\n"
        );
        let found = run(&note);
        assert_eq!(found.len(), 1, "{found:?}");
        let after = apply(&found[0]);
        let bron = bubble("Bron", "Src.");
        let day20 = crate::activity::render_day_header(
            &Profile::default(),
            Date::parse("2026-11-20").unwrap(),
        );
        assert_eq!(
            after,
            format!(
                "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Activity\n\n{OLD_DAY}\n\n{mail}\n\n{bron}\n\n{LATER_BUBBLE}\n\n{day20}\n\n{codex}\n\n{LATER_DAY}\n\n{LATER_BUBBLE}\n"
            )
        );
        assert!(run(&after).is_empty(), "{after}");
    }

    #[test]
    fn a_timeline_after_the_last_day_goes_at_the_end() {
        let codex = "> [!activity-message|codex] Codex\n> Done.";
        let note = format!(
            "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Eerdere activiteit\n\n> [!activity-day|2026-12-09] 9 december\n\n{codex}\n\n## Activity\n\n{LATER_DAY}\n\n{LATER_BUBBLE}\n"
        );
        let after = apply(&run(&note)[0]);
        let day = crate::activity::render_day_header(
            &Profile::default(),
            Date::parse("2026-12-09").unwrap(),
        );
        assert_eq!(
            after,
            format!(
                "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Activity\n\n{LATER_DAY}\n\n{LATER_BUBBLE}\n\n{day}\n\n{codex}\n"
            )
        );
    }

    #[test]
    fn a_timeline_mixed_with_text_is_only_reported() {
        let note = format!(
            "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## To-do\n\n- [ ] Call.\n\n{OLD_DAY}\n\n{LATER_BUBBLE}\n\n## Activity\n"
        );
        let found = run(&note);
        assert!(found[0].fix.is_none());
        assert!(
            found[0].message.contains("holds a callout"),
            "{}",
            found[0].message
        );
    }

    #[test]
    fn a_timeline_with_more_than_bubbles_is_only_reported() {
        let bubble = "> [!activity-message|codex] Codex\n> Done.";
        for day in [
            format!("> [!activity-day|2026-11-20] trip ^d20\n\n{bubble}"),
            format!("> [!activity-day|2026-11-20] x\n\n{bubble}\n\n> just a quote"),
            format!("> [!activity-day|2026-11-20] x\n\n{bubble}\n\n> [!info] Note\n> hi"),
            format!(
                "> [!activity-day|2026-11-20] x\n\n{bubble}\n> ```\n> [!activity-day|2026-11-01] e\n> ```"
            ),
            format!(
                "> [!activity-day|2026-11-20] x\n\n{bubble}\n\n>[!activity-day|2026-11-01] y\n\n{bubble}"
            ),
        ] {
            let note = format!(
                "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Eerdere activiteit\n\n{day}\n\n## Activity\n"
            );
            let found = run(&note);
            assert!(found[0].fix.is_none(), "{day}");
        }
    }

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
        // A heading the note itself links to: the link follows a block id.
        let after = apply(&run(&base("Paid.", ""))[0]);
        assert!(after.contains("[[#^result]] x"), "{after}");
        assert!(after.contains("> **Result** ^result\n"), "{after}");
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
        assert!(links.contains_key(&("20261112-x".into(), "result".into())));
        assert!(links.contains_key(&("y".into(), "one".into())));
        assert!(links.contains_key(&("y".into(), "two".into())));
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

    fn changed(f: &Finding, path: &str) -> String {
        let fix = f.fix.as_ref().expect("a fix");
        for change in &fix.changes {
            if let Change::Replace { path: p, after, .. } = change
                && p == path
            {
                return after.clone();
            }
        }
        panic!("no change to {path}: {fix:?}")
    }

    #[test]
    fn links_to_a_removed_heading_follow_a_block_id() {
        let note = "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Q: result\n\nPaid. ^abc\n\n## Activity\n";
        let p = Profile::default();
        for (link, want) in [
            (
                "| [[20261112-x#Q result\\|r]] |",
                "| [[20261112-x#^q-result\\|r]] |",
            ),
            ("![[20261112-x#Q result]]", "![[20261112-x#^q-result]]"),
            (
                "[[e/20261112-x/20261112-x#Q result|r]]",
                "[[e/20261112-x/20261112-x#^q-result|r]]",
            ),
            (
                "[r](20261112-x.md#Q%20result)",
                "[r](20261112-x.md#^q-result)",
            ),
            (
                "[r](<../e/20261112-x/20261112-x.md#Q result>)",
                "[r](<../e/20261112-x/20261112-x.md#^q-result>)",
            ),
            ("[[20261112-x#^abc]]", "[[20261112-x#^abc]]"),
        ] {
            let found = run_notes(&p, note, &[("o/Other.md", link)]);
            let fix = found[0].fix.as_ref().expect(link);
            let own = changed(&found[0], PATH);
            assert!(own.contains("Paid. ^abc"), "{own}");
            if link == want {
                assert_eq!(fix.changes.len(), 1, "{link}");
            } else {
                assert!(own.contains("> **Q: result** ^q-result\n"), "{own}");
                assert_eq!(changed(&found[0], "o/Other.md"), want);
            }
        }
        // Links in code are no links: they stay as they are.
        let code = "`[[20261112-x#Q result]]`\n```\n[[20261112-x#Q result]]\n```\n";
        let found = run_notes(&p, note, &[("o/Other.md", code)]);
        assert_eq!(found[0].fix.as_ref().expect("a fix").changes.len(), 1);
    }

    #[test]
    fn block_ids_stay_unique() {
        let taken: BTreeSet<String> = ["result".to_string(), "result-2".to_string()].into();
        assert_eq!(block_id("Result", &taken), "result-3");
        assert_eq!(block_id("Één — ✓", &BTreeSet::new()), "n");
        assert_eq!(block_id("—", &BTreeSet::new()), "section");
        let note = "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Context\n\nSee x ^result\n\n## Result\n\n## Activity\n";
        let found = run_notes(
            &Profile::default(),
            note,
            &[("o/O.md", "[[20261112-x#Result]]")],
        );
        let own = changed(&found[0], PATH);
        assert!(own.contains("> **Result** ^result-2\n"), "{own}");
        assert_eq!(changed(&found[0], "o/O.md"), "[[20261112-x#^result-2]]");
    }

    #[test]
    fn unsafe_links_keep_the_note_with_a_reason() {
        let note = "---\naliases: [Payday]\nevent_date: 2026-11-12\n---\n\n# X\n\n## Result\n\n### Sub\n\nPaid.\n\n## Activity\n";
        let p = Profile::default();
        for (link, why) in [
            ("[[Payday#Result]]", "through an alias"),
            ("[[Payday#Sub]]", "through an alias"),
        ] {
            let found = run_notes(&p, note, &[("o/Other.md", link)]);
            assert!(found[0].fix.is_none(), "{link}");
            assert!(found[0].message.contains(why), "{}", found[0].message);
        }
        // Forms the link parsers skip are refused, not broken.
        let note =
            "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Q: result\n\nPaid.\n\n## Activity\n";
        for link in [
            "[see [x]](20261112-x.md#Q%20result)",
            "[[20261112-x#Q result|[r]]]",
            "[r][a]\n\n[a]: 20261112-x.md#Q%20result",
        ] {
            let found = run_notes(&p, note, &[("o/Other.md", link)]);
            assert!(found[0].fix.is_none(), "{link}");
            assert!(
                found[0].message.contains("cannot be updated"),
                "{}",
                found[0].message
            );
        }
        let twice = "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Result\n\nA\n\n## Result\n\nB\n\n## Activity\n";
        let found = run_notes(&p, twice, &[("o/Other.md", "[[20261112-x#Result]]")]);
        assert!(
            found[0].message.contains("two headings"),
            "{}",
            found[0].message
        );
        assert!(found[0].fix.is_none());
    }

    #[test]
    fn linked_sub_headings_follow_a_block_id() {
        let p = Profile::default();
        let note = "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Bron\n\nIntro.\n### Bericht\nHallo.\n\n### Rest\n\nNiets.\n\n## Activity\n";
        let found = run_notes(&p, note, &[("o/O.md", "Zie [[20261112-x#Bericht|mail]].")]);
        let own = changed(&found[0], PATH);
        assert!(
            own.contains("> Intro.\n>\n> **Bericht** ^bericht\n>\n> Hallo.\n>\n> ### Rest\n"),
            "{own}"
        );
        assert!(!own.contains("## Bron\n"), "{own}");
        assert_eq!(
            changed(&found[0], "o/O.md"),
            "Zie [[20261112-x#^bericht|mail]]."
        );
        // The section and a sub-heading both linked: each gets its own id.
        let found = run_notes(
            &p,
            note,
            &[("o/O.md", "[[20261112-x#Bron]] [[20261112-x#Rest]]")],
        );
        let own = changed(&found[0], PATH);
        assert!(own.contains("> **Bron** ^bron\n"), "{own}");
        assert!(own.contains("> **Rest** ^rest\n>\n> Niets."), "{own}");
        assert_eq!(
            changed(&found[0], "o/O.md"),
            "[[20261112-x#^bron]] [[20261112-x#^rest]]"
        );
        // A sub-heading named like a heading that stays keeps the note.
        let twice = "---\nevent_date: 2026-11-12\n---\n\n# X\n\n## Bron\n\n### Context\n\nA\n\n## Context\n\nB\n\n## Activity\n";
        let found = run_notes(&p, twice, &[("o/O.md", "[[20261112-x#Context]]")]);
        assert!(found[0].fix.is_none());
        assert!(
            found[0].message.contains("two headings"),
            "{}",
            found[0].message
        );
        // An indented sub-heading may sit in a list: the note stays.
        let listed = note.replace("### Bericht", "- Punt\n  ### Bericht");
        let found = run_notes(&p, &listed, &[("o/O.md", "[[20261112-x#Bericht]]")]);
        assert!(found[0].fix.is_none());
        // A nested link cannot be rewritten: the note stays.
        let found = run_notes(&p, note, &[("o/O.md", "[[20261112-x#Bron#Bericht]]")]);
        assert!(found[0].fix.is_none(), "{:?}", found[0].fix);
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
