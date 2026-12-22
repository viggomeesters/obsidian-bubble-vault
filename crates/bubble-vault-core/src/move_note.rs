//! Move a note to another folder. A package note or folder note takes its
//! whole folder along; any other note moves alone. Link updates are the
//! caller's job (`links::rename_updates`, or Obsidian's own setting).
//!
//! [`plan_folder_move`] and [`plan_package`] move a whole folder or turn a
//! loose note into a package, and plan the link updates themselves.

use crate::activity::{Bubble, Speaker, add_bubble};
use crate::date::DateTime;
use crate::event::is_package_note;
use crate::frontmatter::{self, yaml_string};
use crate::links::{LinkIndex, link_to, plan_link_updates, rewrite_links, stem};
use crate::profile::{Locale, NameCase, Profile};
use crate::rules::layout::{NoteKind, after_buttons, fixed_shortcuts, in_event_package, note_kind};
use crate::rules::{Entry, EntryKind, Snapshot, is_skipped};
use crate::slug::slugify;
use crate::task::is_task;
use crate::template::{OWNER_HEAD, event_status, has_status_base, task_category, within};
use crate::writeset::{Change, WriteSet};

#[derive(Debug, PartialEq, Eq)]
pub enum MoveError {
    /// The note is not in the vault.
    NoNote(String),
    /// The target folder name is empty, has `..` or a hidden or ignored part.
    BadTarget(String),
    /// The note or its folder already sits in the target folder.
    AlreadyThere(String),
    /// A folder cannot move into itself.
    IntoItself(String),
    /// Something with that name already exists in the target folder.
    Taken(String),
    /// The folder is a profile root or holds other packages or folder notes.
    Container(String),
    /// The path is not a folder in the vault.
    NoFolder(String),
    /// The note is already a folder note or package note.
    NotLoose(String),
    /// The note's name gives no usable slug.
    NoSlug(String),
    /// The links could not be updated (a hidden folder inside).
    Links(String),
    /// Only an event or task package moves to another wiki.
    NotAnEvent(String),
    /// The folder is not a dossier or contact wiki.
    NotAnOwner(String),
    /// The note's text could not be updated.
    Note(String),
}

impl std::fmt::Display for MoveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoNote(p) => write!(f, "{p} is not a note in this vault"),
            Self::BadTarget(t) => write!(
                f,
                "'{t}' is not a folder to move to (no '..', hidden or ignored folders)"
            ),
            Self::AlreadyThere(t) => write!(f, "it is already in '{t}'"),
            Self::IntoItself(t) => write!(f, "a folder cannot move into itself ('{t}')"),
            Self::Taken(p) => write!(f, "{p} already exists"),
            Self::Container(p) => write!(
                f,
                "'{p}' holds other notes' folders or is a profile folder; move those one by one"
            ),
            Self::NoFolder(p) => write!(f, "{p} is not a folder in this vault"),
            Self::NotLoose(p) => write!(f, "{p} already has its own folder"),
            Self::NoSlug(p) => write!(f, "no folder name can be made from {p}"),
            Self::Links(message) => f.write_str(message),
            Self::NotAnEvent(p) => write!(f, "{p} is not an event or task package"),
            Self::NotAnOwner(p) => write!(f, "'{p}' is not a dossier or contact wiki"),
            Self::Note(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for MoveError {}

/// What moves when `note` moves: its folder for a package or folder note,
/// else the note itself.
pub fn moving_part(note: &str) -> &str {
    match note.rsplit_once('/') {
        Some((folder, _))
            if is_package_note(note) || folder.rsplit('/').next() == Some(stem(note)) =>
        {
            folder
        }
        _ => note,
    }
}

/// Plan the move of `note` into `to` (vault-relative; empty or `/` for the
/// root). `entries` is the vault tree.
pub fn plan_move(
    profile: &Profile,
    note: &str,
    to: &str,
    entries: &[Entry],
) -> Result<Change, MoveError> {
    if !entries.iter().any(|e| e.path == note) || !note.ends_with(".md") {
        return Err(MoveError::NoNote(note.to_string()));
    }
    let to = to
        .split('/')
        .map(str::trim)
        .filter(|p| !p.is_empty() && *p != ".")
        .collect::<Vec<_>>()
        .join("/");
    if to.split('/').any(|p| p == "..")
        || (!to.is_empty() && is_skipped(&to, &profile.folders.ignore))
    {
        return Err(MoveError::BadTarget(to));
    }
    let from = moving_part(note);
    if from != note {
        let f = &profile.folders;
        let roots = [&f.inbox, &f.dossiers, &f.daily, &f.contacts, &f.system];
        let inside = format!("{from}/");
        let holds_others = entries.iter().any(|e| {
            e.path.ends_with(".md")
                && e.path.starts_with(&inside)
                && moving_part(&e.path) != from
                && moving_part(&e.path) != e.path
        });
        if holds_others || roots.iter().any(|r| r.trim_matches('/') == from) {
            return Err(MoveError::Container(from.to_string()));
        }
    }
    let (parent, name) = from.rsplit_once('/').unwrap_or(("", from));
    // Case-insensitive, as on the usual macOS and Windows disks.
    let (low_to, low_from) = (to.to_lowercase(), from.to_lowercase());
    if parent.to_lowercase() == low_to {
        return Err(MoveError::AlreadyThere(to));
    }
    if low_to == low_from || low_to.starts_with(&format!("{low_from}/")) {
        return Err(MoveError::IntoItself(to));
    }
    if let Some(file) = entries.iter().find(|e| e.path.to_lowercase() == low_to)
        && (file.path.ends_with(".md")
            || (file.kind == crate::rules::EntryKind::File && file.path.contains('.')))
    {
        return Err(MoveError::BadTarget(to));
    }
    let dest = if to.is_empty() {
        name.to_string()
    } else {
        format!("{to}/{name}")
    };
    let lower = dest.to_lowercase();
    if entries.iter().any(|e| e.path.to_lowercase() == lower) {
        return Err(MoveError::Taken(dest));
    }
    Ok(Change::Rename {
        from: from.to_string(),
        to: dest,
    })
}

/// A vault-relative path without empty, `.` or padded parts.
fn clean_path(path: &str) -> String {
    path.split('/')
        .map(str::trim)
        .filter(|p| !p.is_empty() && *p != ".")
        .collect::<Vec<_>>()
        .join("/")
}

/// The profile's own folders (`inbox`, `dossiers`, …), without slashes.
pub fn profile_roots(profile: &Profile) -> Vec<&str> {
    let f = &profile.folders;
    let mut roots: Vec<&str> = [&f.inbox, &f.dossiers, &f.daily, &f.contacts, &f.system]
        .iter()
        .map(|r| r.trim_matches('/'))
        .filter(|r| !r.is_empty())
        .collect();
    roots.dedup();
    roots
}

pub(crate) fn exists_ci<'a>(entries: &'a [Entry], path: &str) -> Option<&'a Entry> {
    let lower = path.to_lowercase();
    entries.iter().find(|e| e.path.to_lowercase() == lower)
}

/// Plan moving the folder `from` to `to`, like `mv`: into `to` when that is
/// a folder already, else to the path `to` (which renames it). When the
/// folder's name changes, its folder note `<name>/<name>.md` is renamed
/// along. Every link to a moved file is updated; notes keep their text and
/// frontmatter (`id` included) apart from those links.
pub fn plan_folder_move(
    profile: &Profile,
    snapshot: &Snapshot,
    from: &str,
    to: &str,
) -> Result<WriteSet, MoveError> {
    let entries = &snapshot.entries;
    let from = clean_path(from);
    let to = clean_path(to);
    let ignore = &profile.folders.ignore;
    if from.is_empty()
        || is_skipped(&from, ignore)
        || !entries
            .iter()
            .any(|e| e.path == from && e.kind == EntryKind::Folder)
    {
        return Err(MoveError::NoFolder(from));
    }
    if to.split('/').any(|p| p == "..") || (!to.is_empty() && is_skipped(&to, ignore)) {
        return Err(MoveError::BadTarget(to));
    }
    let inside_from = format!("{}/", from.to_lowercase());
    if profile_roots(profile).iter().any(|r| {
        r.to_lowercase() == from.to_lowercase() || r.to_lowercase().starts_with(&inside_from)
    }) {
        return Err(MoveError::Container(from));
    }
    let name = from.rsplit('/').next().unwrap_or(&from);
    let dest = match exists_ci(entries, &to) {
        _ if to.is_empty() => name.to_string(),
        Some(e) if e.kind == EntryKind::Folder && e.path != from => format!("{}/{name}", e.path),
        Some(e) if e.kind == EntryKind::File => return Err(MoveError::BadTarget(to)),
        _ => to.clone(),
    };
    let (low_dest, low_from) = (dest.to_lowercase(), from.to_lowercase());
    if dest == from {
        return Err(MoveError::AlreadyThere(to));
    }
    if low_dest.starts_with(&inside_from) {
        return Err(MoveError::IntoItself(to));
    }
    if low_dest != low_from && exists_ci(entries, &dest).is_some() {
        return Err(MoveError::Taken(dest));
    }
    let mut changes = vec![Change::Rename {
        from: from.clone(),
        to: dest.clone(),
    }];
    let new_name = dest.rsplit('/').next().unwrap_or(&dest);
    // The folder note, in whatever letter case it is written.
    let note = exists_ci(entries, &format!("{from}/{name}.md"))
        .filter(|e| e.kind == EntryKind::File)
        .and_then(|e| e.path.rsplit('/').next());
    let wanted = format!("{new_name}.md");
    if let Some(file) = note.filter(|f| new_name != name && *f != wanted) {
        let taken = format!("{from}/{wanted}");
        if new_name.to_lowercase() != name.to_lowercase() && exists_ci(entries, &taken).is_some() {
            return Err(MoveError::Taken(taken));
        }
        changes.push(Change::Rename {
            from: format!("{dest}/{file}"),
            to: format!("{dest}/{wanted}"),
        });
    }
    with_links(snapshot, changes)
}

/// Plan turning the loose note `note` into a package: `<slug>/<slug>.md`
/// in the same folder, with every link to it updated. With `naming.case =
/// "kebab"` the name is slugified; otherwise it keeps its name.
pub fn plan_package(
    profile: &Profile,
    snapshot: &Snapshot,
    note: &str,
) -> Result<WriteSet, MoveError> {
    let entries = &snapshot.entries;
    let note = clean_path(note);
    if !note.ends_with(".md")
        || is_skipped(&note, &profile.folders.ignore)
        || !entries
            .iter()
            .any(|e| e.path == note && e.kind == EntryKind::File)
    {
        return Err(MoveError::NoNote(note));
    }
    if moving_part(&note) != note {
        return Err(MoveError::NotLoose(note));
    }
    let (parent, _) = note.rsplit_once('/').unwrap_or(("", &note));
    let name = match profile.naming.case {
        NameCase::Kebab => slugify(stem(&note)).ok_or_else(|| MoveError::NoSlug(note.clone()))?,
        NameCase::Any => stem(&note).to_string(),
    };
    let folder = if parent.is_empty() {
        name.clone()
    } else {
        format!("{parent}/{name}")
    };
    if exists_ci(entries, &folder).is_some() {
        return Err(MoveError::Taken(folder));
    }
    let changes = vec![Change::Rename {
        from: note.clone(),
        to: format!("{folder}/{name}.md"),
    }];
    with_links(snapshot, changes)
}

fn with_links(snapshot: &Snapshot, changes: Vec<Change>) -> Result<WriteSet, MoveError> {
    let mut plan = WriteSet { changes };
    let updates = plan_link_updates(snapshot, &plan).map_err(MoveError::Links)?;
    plan.changes.extend(updates);
    Ok(plan)
}

/// Why an event goes to another owner: Move note, or Assign to dossier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnerAction {
    Move,
    Assign,
}

/// Source label of the bubble Move note writes.
pub const MOVE_SOURCE: &str = "Move note";
/// Source label of the bubble Assign to dossier writes.
pub const ASSIGN_SOURCE: &str = "Assign to dossier";

/// An event or task package that goes to another wiki (its owner).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnerMove<'a> {
    /// The event note, `<pkg>/<pkg>.md`.
    pub note: &'a str,
    /// Its text now.
    pub text: &'a str,
    /// The wiki folder it goes in.
    pub owner: &'a str,
    pub action: OwnerAction,
    pub at: DateTime,
    /// The vault's folder on disk, for the Finder button.
    pub base: Option<&'a str>,
    /// The `category` of the current owner wiki and of the new one.
    pub old_category: Option<&'a str>,
    pub new_category: Option<&'a str>,
}

/// True when `path` (a folder note) is a wiki that can own events: a wiki
/// in the dossiers or contacts folder, outside any event package.
pub fn owner_wiki(profile: &Profile, path: &str) -> bool {
    let f = &profile.folders;
    let folder = path.rsplit_once('/').map_or("", |(d, _)| d);
    note_kind(profile, path) == Some(NoteKind::Wiki)
        && (within(folder, &f.dossiers) || within(folder, &f.contacts))
        && !in_event_package(path)
}

/// The wiki folder that owns `note` now, if any (an inbox event has none).
pub fn current_owner(profile: &Profile, note: &str) -> Option<String> {
    crate::capture::owner(profile, note)
}

/// The wikis `note` can move to: every dossier and contact wiki folder,
/// without its current owner, sorted.
pub fn owners(profile: &Profile, entries: &[Entry], note: &str) -> Vec<String> {
    let current = current_owner(profile, note);
    crate::route::owner_folders(profile, entries)
        .into_iter()
        .filter(|folder| Some(folder) != current.as_ref())
        .collect()
}

/// The note of the wiki in `folder`.
fn wiki_note(folder: &str) -> String {
    let name = folder.rsplit('/').next().unwrap_or(folder);
    format!("{folder}/{name}.md")
}

/// The line of the `[!event-owner]` block at the top of the note (above the
/// first section or code fence after the buttons, where the block is added),
/// if it has one.
fn owner_head<S: AsRef<str>>(lines: &[S]) -> Option<usize> {
    let refs: Vec<&str> = lines.iter().map(AsRef::as_ref).collect();
    let at = after_buttons(&refs);
    let top = refs[at.min(refs.len())..]
        .iter()
        .position(|l| {
            let t = l.trim_start();
            l.starts_with("## ") || t.starts_with("```") || t.starts_with("~~~")
        })
        .map_or(refs.len(), |i| at + i);
    lines[..top].iter().position(|l| {
        let tag = l
            .as_ref()
            .trim()
            .trim_start_matches('>')
            .trim_start()
            .to_ascii_lowercase();
        tag.starts_with("[!event-owner]") || tag.starts_with("[!event-owner|")
    })
}

/// True when the note shows an `[!event-owner]` block at the top.
pub(crate) fn has_event_owner(text: &str) -> bool {
    owner_head(&text.split('\n').collect::<Vec<_>>()).is_some()
}

/// The inside of the first wikilink in `line` that is no embed (`![[`).
fn plain_link(line: &str) -> Option<&str> {
    let mut from = 0;
    while let Some(at) = line[from..].find("[[").map(|i| from + i) {
        let end = line[at + 2..].find("]]").map(|i| at + 2 + i)?;
        if !line[..at].ends_with('!') {
            return Some(&line[at + 2..end]);
        }
        from = end + 2;
    }
    None
}

/// The link target the `[!event-owner]` block names (in its header line or
/// on its owner line: the first line with a wikilink that is no embed), the
/// part before `|` and `#`; `None` without a block or an owner link.
pub(crate) fn event_owner_link(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let head = owner_head(&lines)?;
    let mut end = head + 1;
    while end < lines.len() && lines[end].starts_with('>') {
        end += 1;
    }
    let header = lines[head].split_once(']').map_or("", |(_, rest)| rest);
    let inner =
        plain_link(header).or_else(|| lines[head + 1..end].iter().find_map(|l| plain_link(l)))?;
    let target = inner
        .split(['|', '#'])
        .next()?
        .trim_end_matches('\\')
        .trim();
    (!target.is_empty()).then(|| target.to_string())
}

/// Point the `[!event-owner]` block at `link`: update the owner line of an
/// existing block, or add the block right below the buttons (with the
/// `status` embed under the owner).
pub(crate) fn set_event_owner(text: &str, link: &str, status: Option<&str>) -> String {
    let owner = format!("> **[[{link}]]**");
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    if let Some(head) = owner_head(&lines) {
        // A link in the header line itself would stay stale.
        if lines[head].contains("[[") {
            let cr = if lines[head].ends_with('\r') {
                "\r"
            } else {
                ""
            };
            lines[head] = format!("{OWNER_HEAD}{cr}");
        }
        let mut end = head + 1;
        while end < lines.len() && lines[end].starts_with('>') {
            end += 1;
        }
        let line = (head + 1..end).find(|&i| plain_link(&lines[i]).is_some());
        match line {
            Some(i) => {
                let cr = if lines[i].ends_with('\r') { "\r" } else { "" };
                lines[i] = format!("{owner}{cr}");
            }
            None => {
                let cr = if lines[head].ends_with('\r') {
                    "\r"
                } else {
                    ""
                };
                lines.insert(head + 1, format!("{owner}{cr}"));
            }
        }
        return lines.join("\n");
    }
    let refs: Vec<&str> = text.split('\n').collect();
    let at = after_buttons(&refs);
    let mut block = vec![OWNER_HEAD.to_string(), owner];
    if let Some(status) = status {
        block.push(">".to_string());
        block.push(format!("> ![[{status}]]"));
    }
    if at > 0 && !lines[at - 1].trim().is_empty() {
        block.insert(0, String::new());
    }
    if lines.get(at).is_some_and(|l| !l.trim().is_empty()) {
        block.push(String::new());
    }
    // Keep the note's line endings.
    if text.contains("\r\n") {
        for line in &mut block {
            line.push('\r');
        }
    }
    lines.splice(at..at, block);
    lines.join("\n")
}

/// Plan the move of an event or task package into the wiki `m.owner`:
/// first the note's own edits at its current path (Back and Finder for the
/// new folder, frontmatter links to the old owner pointed at the new one, a
/// task's `category` for the new owner, a bubble that tells what happened),
/// then the renames (`<pkg>-2`, `-3` … when the name is taken). Link
/// updates elsewhere are the caller's job (see [`plan_owner_move_links`]).
pub fn plan_owner_move(
    profile: &Profile,
    entries: &[Entry],
    m: &OwnerMove<'_>,
) -> Result<Vec<Change>, MoveError> {
    let note = clean_path(m.note);
    if !entries
        .iter()
        .any(|e| e.path == note && e.kind == EntryKind::File)
    {
        return Err(MoveError::NoNote(note));
    }
    if note_kind(profile, &note) != Some(NoteKind::Event) {
        return Err(MoveError::NotAnEvent(note));
    }
    let asked = clean_path(m.owner);
    // The wiki as the vault spells it.
    let owner_note = match exists_ci(entries, &wiki_note(&asked)) {
        Some(e) if owner_wiki(profile, &e.path) => e.path.clone(),
        _ => return Err(MoveError::NotAnOwner(asked)),
    };
    let owner = owner_note
        .rsplit_once('/')
        .map_or(String::new(), |(d, _)| d.to_string());
    let package = note.rsplit_once('/').map_or("", |(d, _)| d).to_string();
    let old_owner = current_owner(profile, &note);
    // Only the folder the package is in counts: an event nested inside
    // another event package may still move up to the wiki that owns both.
    if package.rsplit_once('/').map(|(p, _)| p.to_lowercase()) == Some(owner.to_lowercase()) {
        return Err(MoveError::AlreadyThere(owner));
    }
    let low_package = package.to_lowercase();
    if owner.to_lowercase().starts_with(&format!("{low_package}/")) {
        return Err(MoveError::IntoItself(owner));
    }
    let name = package.rsplit('/').next().unwrap_or(&package).to_string();
    let new_name = std::iter::once(name.clone())
        .chain((2..=999).map(|n| format!("{name}-{n}")))
        .find(|n| exists_ci(entries, &format!("{owner}/{n}")).is_none())
        .ok_or_else(|| MoveError::Taken(format!("{owner}/{name}")))?;
    let dest = format!("{owner}/{new_name}");

    // Every file after the move, for the shortest links.
    let inside = format!("{package}/");
    let moved = |path: &str| -> String {
        match path.strip_prefix(&inside) {
            Some(rest) if rest == format!("{name}.md") => format!("{dest}/{new_name}.md"),
            Some(rest) => format!("{dest}/{rest}"),
            None => path.to_string(),
        }
    };
    let files_before: Vec<&str> = entries
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .map(|e| e.path.as_str())
        .collect();
    let files_after: Vec<String> = files_before.iter().map(|f| moved(f)).collect();
    let files_after: Vec<&str> = files_after.iter().map(String::as_str).collect();
    let new_link = link_to(&files_after, &owner_note);
    let old_link = match &old_owner {
        Some(folder) => link_to(&files_after, &wiki_note(folder)),
        None => {
            let inbox = clean_path(&profile.folders.inbox);
            let page = wiki_note(&inbox);
            if inbox.is_empty() || !files_before.contains(&page.as_str()) {
                inbox
            } else {
                link_to(&files_after, &page)
            }
        }
    };

    let mut text = m.text.to_string();
    // Frontmatter links to the old owner wiki now name the new one.
    if let Some(folder) = &old_owner {
        let old_note = exists_ci(entries, &wiki_note(folder))
            .map(|e| e.path.clone())
            .unwrap_or_else(|| wiki_note(folder));
        let index = LinkIndex::new(files_before.iter().copied());
        let end = frontmatter_end(&text);
        let head = rewrite_links(&text[..end], |link| {
            // Bare: the alias of the old wiki would name the wrong one.
            (index.resolve(link.target) == Some(old_note.as_str()))
                .then(|| link.render(&new_link, None))
        });
        text = format!("{head}{}", &text[end..]);
    }
    // A task gets the task category of its new owner, unless set by hand.
    if is_task(&text) {
        let wanted = task_category(profile, m.new_category);
        let current = frontmatter::get(&text, "category");
        let default = &profile.templates.task_category;
        let automatic = current
            .as_deref()
            .is_none_or(|c| c == task_category(profile, m.old_category) || c == default.as_str());
        if automatic && current.as_deref() != Some(wanted) {
            text = frontmatter::set(&text, "category", Some(&yaml_string(wanted)))
                .map_err(|e| MoveError::Note(e.to_string()))?;
        }
    }
    // An event package is never an area root, so the home note does not matter.
    if let Some((_, _, fixed)) =
        fixed_shortcuts(profile, m.base, true, &dest, &text, Some(&package))
    {
        text = fixed;
    }
    let status = event_status(profile, has_status_base(files_before.iter().copied()));
    text = set_event_owner(&text, &new_link, status.as_deref());
    let nl = profile.locale == Locale::Nl;
    let (message, source) = match m.action {
        OwnerAction::Move if nl => (
            format!("Verplaatst van [[{old_link}]] naar [[{new_link}]]"),
            MOVE_SOURCE,
        ),
        OwnerAction::Move => (
            format!("Moved from [[{old_link}]] to [[{new_link}]]"),
            MOVE_SOURCE,
        ),
        OwnerAction::Assign if nl => (format!("Toegewezen aan [[{new_link}]]"), ASSIGN_SOURCE),
        OwnerAction::Assign => (format!("Assigned to [[{new_link}]]"), ASSIGN_SOURCE),
    };
    let bubble = Bubble {
        at: m.at,
        speaker: Speaker::Human,
        author: &profile.author,
        source,
        text: &message,
    };
    text = add_bubble(profile, &text, &bubble).map_err(|e| MoveError::Note(e.to_string()))?;

    let mut changes = vec![
        Change::Replace {
            path: note.clone(),
            before: m.text.to_string(),
            after: text,
        },
        Change::Rename {
            from: package.clone(),
            to: dest.clone(),
        },
    ];
    if new_name != name {
        changes.push(Change::Rename {
            from: format!("{dest}/{name}.md"),
            to: format!("{dest}/{new_name}.md"),
        });
    }
    Ok(changes)
}

/// [`plan_owner_move`] with every link to the moved files updated; the
/// wikis' categories come from the snapshot when `m` leaves them out. A link
/// update of the event itself goes into its one edit.
pub fn plan_owner_move_links(
    profile: &Profile,
    snapshot: &Snapshot,
    m: &OwnerMove<'_>,
) -> Result<WriteSet, MoveError> {
    let read = |p: &str| snapshot.notes.get(p).map(String::as_str);
    let old_category = crate::capture::owner_category(profile, m.note, read);
    let new_note = wiki_note(&clean_path(m.owner));
    let new_note = exists_ci(&snapshot.entries, &new_note).map_or(new_note, |e| e.path.clone());
    let new_category = read(&new_note).and_then(|text| frontmatter::get(text, "category"));
    let m = OwnerMove {
        old_category: m.old_category.or(old_category.as_deref()),
        new_category: m.new_category.or(new_category.as_deref()),
        ..*m
    };
    let changes = plan_owner_move(profile, &snapshot.entries, &m)?;
    let Some(Change::Replace { path, after, .. }) = changes.first() else {
        return Ok(WriteSet { changes });
    };
    // The links are planned on the vault with the event already edited.
    let mut edited = snapshot.clone();
    edited.notes.insert(path.clone(), after.clone());
    let renames = WriteSet {
        changes: changes[1..].to_vec(),
    };
    let updates = plan_link_updates(&edited, &renames).map_err(MoveError::Links)?;
    let new_path = renames.changes.iter().fold(path.clone(), |p, c| match c {
        Change::Rename { from, to } if p == *from => to.clone(),
        Change::Rename { from, to } => match p.strip_prefix(&format!("{from}/")) {
            Some(rest) => format!("{to}/{rest}"),
            None => p,
        },
        _ => p,
    });
    let mut changes = changes;
    for update in updates {
        match update {
            Change::Replace {
                path: ref p,
                after: ref linked,
                ..
            } if *p == new_path => {
                if let Some(Change::Replace { after, .. }) = changes.first_mut() {
                    *after = linked.clone();
                }
            }
            other => changes.push(other),
        }
    }
    Ok(WriteSet { changes })
}

/// Where the frontmatter ends: just past its closing `---` line, or 0.
fn frontmatter_end(text: &str) -> usize {
    let mut lines = text.split_inclusive('\n');
    let mut end = match lines.next() {
        Some(first) if first.trim_end() == "---" => first.len(),
        _ => return 0,
    };
    for line in lines {
        end += line.len();
        if line.trim_end() == "---" {
            return end;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::EntryKind;

    fn entries(paths: &[&str]) -> Vec<Entry> {
        paths
            .iter()
            .map(|p| Entry {
                path: p.trim_end_matches('/').to_string(),
                kind: if p.ends_with('/') {
                    EntryKind::Folder
                } else {
                    EntryKind::File
                },
            })
            .collect()
    }

    fn tree() -> Vec<Entry> {
        entries(&[
            "inbox/",
            "inbox/20261202-call/",
            "inbox/20261202-call/20261202-call.md",
            "inbox/loose.md",
            "dossiers/",
            "dossiers/house/",
            "dossiers/house/house.md",
            "dossiers/house/Loose.md",
        ])
    }

    fn rename(change: Change) -> (String, String) {
        match change {
            Change::Rename { from, to } => (from, to),
            other => panic!("{other:?}"),
        }
    }

    const STATUS: Option<&str> = Some("vault-event-status.base#Wiki status");
    const HEAD: &str = "---\ntype: event\n---\n\n# Call\n\n> [!navigation|shortcuts]\n> - [[inbox|Back]]\n\n## Activity\n";

    #[test]
    fn owner_block_is_added_below_the_buttons() {
        let out = set_event_owner(HEAD, "house", STATUS);
        assert!(
            out.contains("> - [[inbox|Back]]\n\n> [!event-owner]\n> **[[house]]**\n>\n> ![[vault-event-status.base#Wiki status]]\n\n## Activity\n"),
            "{out}"
        );
        let plain = set_event_owner(HEAD, "house", None);
        assert!(
            plain.contains("> [!event-owner]\n> **[[house]]**\n\n## Activity"),
            "{plain}"
        );
    }

    #[test]
    fn owner_block_owner_line_is_updated_in_place() {
        let text = HEAD.replace(
            "\n## Activity",
            "\n> [!event-owner]\n> **[[old#Part|Old]]** · Acme\n>\n> ![[vault-event-status.base#Wiki status]]\n\n## Activity",
        );
        let out = set_event_owner(&text, "house", STATUS);
        assert_eq!(out.matches("[!event-owner]").count(), 1, "{out}");
        assert!(
            out.contains(
                "> [!event-owner]\n> **[[house]]**\n>\n> ![[vault-event-status.base#Wiki status]]\n"
            ),
            "{out}"
        );
        assert!(!out.contains("old"), "{out}");
        let variant = HEAD.replace(
            "\n## Activity",
            "\n>[!event-owner|meta]\n> **[[old]]**\n\n## Activity",
        );
        let out = set_event_owner(&variant, "house", None);
        assert_eq!(out.matches("event-owner").count(), 1, "{out}");
        assert!(
            out.contains(">[!event-owner|meta]\n> **[[house]]**\n"),
            "{out}"
        );
        let fenced = HEAD.replace(
            "## Activity\n",
            "## Activity\n\n```\n> [!event-owner]\n> **[[x]]**\n```\n",
        );
        let out = set_event_owner(&fenced, "house", None);
        assert!(
            out.contains("```\n> [!event-owner]\n> **[[x]]**\n```"),
            "{out}"
        );
        assert!(
            out.contains("> - [[inbox|Back]]\n\n> [!event-owner]\n> **[[house]]**\n\n## Activity"),
            "{out}"
        );
        let bare = HEAD.replace("\n## Activity", "\n> [!event-owner]\n\n## Activity");
        let out = set_event_owner(&bare, "house", None);
        assert!(
            out.contains("> [!event-owner]\n> **[[house]]**\n\n## Activity"),
            "{out}"
        );
    }

    #[test]
    fn packages_and_folder_notes_take_their_folder() {
        let p = Profile::default();
        let t = tree();
        assert_eq!(
            rename(
                plan_move(
                    &p,
                    "inbox/20261202-call/20261202-call.md",
                    "dossiers/house",
                    &t
                )
                .unwrap()
            ),
            (
                "inbox/20261202-call".into(),
                "dossiers/house/20261202-call".into()
            )
        );
        assert_eq!(
            rename(plan_move(&p, "dossiers/house/house.md", "/", &t).unwrap()),
            ("dossiers/house".into(), "house".into())
        );
        assert_eq!(
            rename(plan_move(&p, "inbox/loose.md", "dossiers/new", &t).unwrap()),
            ("inbox/loose.md".into(), "dossiers/new/loose.md".into())
        );
    }

    #[test]
    fn refuses_unsafe_moves() {
        let p = Profile::default();
        let t = tree();
        assert_eq!(
            plan_move(&p, "inbox/loose.md", "dossiers/house", &t),
            Err(MoveError::Taken("dossiers/house/loose.md".into()))
        );
        assert_eq!(
            plan_move(&p, "inbox/loose.md", "inbox", &t),
            Err(MoveError::AlreadyThere("inbox".into()))
        );
        assert_eq!(
            plan_move(&p, "dossiers/house/house.md", "dossiers/house/sub", &t),
            Err(MoveError::IntoItself("dossiers/house/sub".into()))
        );
        for bad in ["../x", "archive", ".obsidian/x"] {
            assert!(
                matches!(
                    plan_move(&p, "inbox/loose.md", bad, &t),
                    Err(MoveError::BadTarget(_))
                ),
                "{bad}"
            );
        }
        assert!(matches!(
            plan_move(&p, "nope.md", "inbox", &t),
            Err(MoveError::NoNote(_))
        ));
        assert_eq!(
            plan_move(&p, "dossiers/house/house.md", "Dossiers/House/sub", &t),
            Err(MoveError::IntoItself("Dossiers/House/sub".into()))
        );
        assert_eq!(
            plan_move(&p, "inbox/loose.md", "Inbox", &t),
            Err(MoveError::AlreadyThere("Inbox".into()))
        );
        assert!(matches!(
            plan_move(&p, "inbox/loose.md", "dossiers/house/house.md", &t),
            Err(MoveError::BadTarget(_))
        ));
        let mut t = t;
        t.extend(entries(&["inbox/inbox.md", "dossiers/dossiers.md"]));
        for root in ["inbox/inbox.md", "dossiers/dossiers.md"] {
            assert!(
                matches!(plan_move(&p, root, "x", &t), Err(MoveError::Container(_))),
                "{root}"
            );
        }
        let mut t2 = tree();
        t2.extend(entries(&[
            "areas/",
            "areas/areas.md",
            "areas/sub/",
            "areas/sub/sub.md",
        ]));
        assert!(matches!(
            plan_move(&p, "areas/areas.md", "x", &t2),
            Err(MoveError::Container(_))
        ));
        assert_eq!(
            rename(plan_move(&p, "inbox/loose.md", " dossiers / new ", &t).unwrap()),
            ("inbox/loose.md".into(), "dossiers/new/loose.md".into())
        );
    }

    fn snap(paths: &[&str], notes: &[(&str, &str)]) -> Snapshot {
        Snapshot {
            entries: entries(paths),
            notes: notes
                .iter()
                .map(|(p, t)| (p.to_string(), t.to_string()))
                .collect(),
            today: crate::date::Date::new(2026, 12, 2).unwrap(),
            base: None,
            time: None,
            snippets: Default::default(),
            bases: Default::default(),
            peers: Default::default(),
        }
    }

    fn house() -> Snapshot {
        snap(
            &[
                "dossiers/",
                "dossiers/house/",
                "dossiers/house/house.md",
                "dossiers/house/roof.png",
                "dossiers/house/20261202-call/",
                "dossiers/house/20261202-call/20261202-call.md",
                "dossiers/garden/",
                "dossiers/garden/garden.md",
                "inbox/",
                "inbox/Loose Idea.md",
                "inbox/other.md",
            ],
            &[
                (
                    "dossiers/house/house.md",
                    "---\nid: 01H\n---\n# House\n![[dossiers/house/roof.png]] [[20261202-call]]\n",
                ),
                (
                    "dossiers/house/20261202-call/20261202-call.md",
                    "[[house]]\n",
                ),
                (
                    "dossiers/garden/garden.md",
                    "[[house]] [[dossiers/house/house]]\n",
                ),
                ("inbox/Loose Idea.md", "---\nid: 02X\n---\nidea\n"),
                (
                    "inbox/other.md",
                    "[[Loose Idea]] [[inbox/Loose Idea|idea]]\n",
                ),
            ],
        )
    }

    fn summary(plan: &WriteSet) -> Vec<String> {
        plan.changes
            .iter()
            .map(|c| match c {
                Change::Rename { from, to } => format!("{from} -> {to}"),
                Change::Replace { path, after, .. } => format!("{path}: {after}"),
                other => format!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn folder_rename_takes_its_folder_note_and_links() {
        let p = Profile::default();
        let plan = plan_folder_move(&p, &house(), "dossiers/house", "dossiers/home").unwrap();
        assert_eq!(
            summary(&plan),
            [
                "dossiers/house -> dossiers/home",
                "dossiers/home/house.md -> dossiers/home/home.md",
                "dossiers/garden/garden.md: [[home]] [[dossiers/home/home]]\n",
                "dossiers/home/20261202-call/20261202-call.md: [[home]]\n",
                "dossiers/home/home.md: ---\nid: 01H\n---\n# House\n![[dossiers/home/roof.png]] [[20261202-call]]\n",
            ]
        );
    }

    #[test]
    fn folder_moves_into_an_existing_folder_like_mv() {
        let p = Profile::default();
        let plan = plan_folder_move(&p, &house(), "dossiers/house/", "dossiers/garden").unwrap();
        let s = summary(&plan);
        assert_eq!(s[0], "dossiers/house -> dossiers/garden/house");
        // The name stays, so the folder note keeps its name and bare links.
        assert!(!s.iter().any(|c| c.contains("home.md")));
        assert!(
            s.contains(
                &"dossiers/garden/garden.md: [[house]] [[garden/house/house]]\n".to_string()
            ),
            "{s:?}"
        );
        let plan = plan_folder_move(&p, &house(), "dossiers/house", "/").unwrap();
        assert_eq!(summary(&plan)[0], "dossiers/house -> house");
    }

    #[test]
    fn folder_move_refusals() {
        let p = Profile::default();
        let h = house();
        let err = |from, to| plan_folder_move(&p, &h, from, to).unwrap_err();
        assert_eq!(
            err("dossiers/nope", "x"),
            MoveError::NoFolder("dossiers/nope".into())
        );
        assert_eq!(
            err("inbox/other.md", "x"),
            MoveError::NoFolder("inbox/other.md".into())
        );
        assert_eq!(err("inbox", "x"), MoveError::Container("inbox".into()));
        assert_eq!(
            err("dossiers/house", "dossiers"),
            MoveError::AlreadyThere("dossiers".into())
        );
        assert_eq!(
            err("dossiers/house", "dossiers/house/sub"),
            MoveError::IntoItself("dossiers/house/sub".into())
        );
        assert_eq!(
            err("dossiers/house", "dossiers/Garden/garden.md"),
            MoveError::BadTarget("dossiers/Garden/garden.md".into())
        );
        assert!(matches!(
            err("dossiers/house", "../x"),
            MoveError::BadTarget(_)
        ));
        assert!(matches!(
            err("dossiers/house", ".obsidian"),
            MoveError::BadTarget(_)
        ));
        let mut hidden = house();
        hidden.entries.extend(entries(&["dossiers/house/.git/"]));
        assert!(matches!(
            plan_folder_move(&p, &hidden, "dossiers/house", "dossiers/home"),
            Err(MoveError::Links(_))
        ));
        let mut taken = house();
        taken.entries.extend(entries(&["dossiers/Home/"]));
        assert_eq!(
            plan_folder_move(&p, &taken, "dossiers/house", "dossiers/garden/house")
                .map(|w| summary(&w)[0].clone()),
            Ok("dossiers/house -> dossiers/garden/house".into())
        );
        assert_eq!(
            plan_folder_move(&p, &taken, "dossiers/garden", "dossiers/home/x/..").unwrap_err(),
            MoveError::BadTarget("dossiers/home/x/..".into())
        );
    }

    #[test]
    fn case_only_folder_rename() {
        let p = Profile::default();
        let plan = plan_folder_move(&p, &house(), "dossiers/house", "dossiers/House").unwrap();
        assert_eq!(
            summary(&plan)[..2],
            [
                "dossiers/house -> dossiers/House",
                "dossiers/House/house.md -> dossiers/House/House.md"
            ]
        );
        // A folder note in another letter case goes along too.
        let s = snap(&["Garden/", "Garden/garden.md"], &[]);
        let plan = plan_folder_move(&p, &s, "Garden", "yard").unwrap();
        assert_eq!(
            summary(&plan),
            ["Garden -> yard", "yard/garden.md -> yard/yard.md"]
        );
    }

    #[test]
    fn package_makes_a_slug_folder_and_keeps_the_id() {
        let p = Profile::default();
        let plan = plan_package(&p, &house(), "inbox/Loose Idea.md").unwrap();
        assert_eq!(
            summary(&plan),
            [
                "inbox/Loose Idea.md -> inbox/loose-idea/loose-idea.md",
                "inbox/other.md: [[loose-idea]] [[loose-idea/loose-idea|idea]]\n",
            ]
        );
        let any = Profile {
            naming: crate::profile::Naming {
                case: NameCase::Any,
                ..Profile::default().naming
            },
            ..Profile::default()
        };
        let plan = plan_package(&any, &house(), "inbox/Loose Idea.md").unwrap();
        assert_eq!(
            summary(&plan)[0],
            "inbox/Loose Idea.md -> inbox/Loose Idea/Loose Idea.md"
        );
    }

    #[test]
    fn package_refusals() {
        let p = Profile::default();
        let h = house();
        assert_eq!(
            plan_package(&p, &h, "dossiers/house/house.md"),
            Err(MoveError::NotLoose("dossiers/house/house.md".into()))
        );
        assert_eq!(
            plan_package(&p, &h, "dossiers/house/20261202-call/20261202-call.md"),
            Err(MoveError::NotLoose(
                "dossiers/house/20261202-call/20261202-call.md".into()
            ))
        );
        assert!(matches!(
            plan_package(&p, &h, "nope.md"),
            Err(MoveError::NoNote(_))
        ));
        assert!(matches!(
            plan_package(&p, &h, "dossiers/house/roof.png"),
            Err(MoveError::NoNote(_))
        ));
        let mut taken = house();
        taken.entries.extend(entries(&["inbox/Other/"]));
        assert_eq!(
            plan_package(&p, &taken, "inbox/other.md"),
            Err(MoveError::Taken("inbox/other".into()))
        );
    }

    // ---- Moving an event to another owner (#42) ----------------------------

    mod owner {
        use super::super::*;
        use crate::add;
        use crate::capture::{self, Capture, Kind};
        use crate::rules::{Finding, check_all};
        use crate::writeset::apply_to_snapshot;

        const BASE: &str = "/vault";

        fn at() -> DateTime {
            DateTime::parse("2026-12-02T14:05").unwrap()
        }

        fn later() -> DateTime {
            DateTime::parse("2026-12-03T09:30").unwrap()
        }

        fn created(change: Change) -> (String, String) {
            match change {
                Change::Create { path, content } => (path, content),
                other => panic!("{other:?}"),
            }
        }

        /// A vault with two dossier wikis, made like New wiki makes them, an
        /// event in `house` and a task in the inbox.
        fn vault(p: &Profile) -> Snapshot {
            let mut files: Vec<(String, String)> = vec![
                ("HOME.md".into(), "# Home\n".into()),
                ("inbox/inbox.md".into(), "# Inbox\n".into()),
                ("dossiers/dossiers.md".into(), "# Dossiers\n".into()),
            ];
            for name in ["House", "Garden"] {
                let add::Plan::Create { changes, .. } = add::plan(
                    p,
                    "dossiers/dossiers.md",
                    name,
                    at(),
                    "id",
                    Some(BASE),
                    |_| false,
                )
                .unwrap() else {
                    panic!("expected a wiki")
                };
                files.extend(changes.into_iter().map(created));
            }
            let capture = |kind, text| Capture {
                kind,
                text,
                at: at(),
                author: &p.author,
                base: Some(BASE),
                title: None,
                owner: None,
            };
            files.push(created(
                capture::plan_in(
                    p,
                    &capture(Kind::Note, "Call roofer"),
                    "dossiers/house",
                    &p.capture.note_source,
                    |_| false,
                )
                .unwrap(),
            ));
            files.push(created(
                capture::plan(p, &capture(Kind::Task, "Buy seeds"), |_| false).unwrap(),
            ));
            let mut entries: Vec<Entry> = Vec::new();
            for (path, _) in &files {
                let parts: Vec<&str> = path.split('/').collect();
                for i in 1..parts.len() {
                    let folder = parts[..i].join("/");
                    if !entries.iter().any(|e| e.path == folder) {
                        entries.push(Entry {
                            path: folder,
                            kind: EntryKind::Folder,
                        });
                    }
                }
                entries.push(Entry {
                    path: path.clone(),
                    kind: EntryKind::File,
                });
            }
            Snapshot {
                entries,
                notes: files
                    .into_iter()
                    .filter(|(p, _)| p.ends_with(".md"))
                    .collect(),
                today: at().date,
                time: Some(later().time),
                base: Some(BASE.into()),
                snippets: Default::default(),
                bases: Default::default(),
                peers: Default::default(),
            }
        }

        fn note_in<'a>(snap: &'a Snapshot, folder: &str) -> &'a str {
            snap.notes
                .keys()
                .find(|p| {
                    p.starts_with(&format!("{folder}/"))
                        && p.matches('/').count() == folder.matches('/').count() + 2
                })
                .map(String::as_str)
                .unwrap()
        }

        fn findings(p: &Profile, snap: &Snapshot, paths: &[&str]) -> Vec<Finding> {
            check_all(p, snap)
                .into_iter()
                .filter(|f| paths.contains(&f.path.as_str()))
                .collect()
        }

        fn owner_move<'a>(
            note: &'a str,
            text: &'a str,
            owner: &'a str,
            action: OwnerAction,
        ) -> OwnerMove<'a> {
            OwnerMove {
                note,
                text,
                owner,
                action,
                at: later(),
                base: Some(BASE),
                old_category: None,
                new_category: None,
            }
        }

        #[test]
        fn owners_are_wikis_without_the_current_one() {
            let p = Profile::default();
            let snap = vault(&p);
            let event = note_in(&snap, "dossiers/house").to_string();
            assert_eq!(owners(&p, &snap.entries, &event), vec!["dossiers/garden"]);
            let task = note_in(&snap, "inbox").to_string();
            assert_eq!(
                owners(&p, &snap.entries, &task),
                vec!["dossiers/garden", "dossiers/house"]
            );
        }

        #[test]
        fn event_moves_to_an_existing_dossier_and_stays_clean() {
            let p = Profile::default();
            let mut snap = vault(&p);
            let event = note_in(&snap, "dossiers/house").to_string();
            // An owner field and a link from the old wiki.
            let text = snap.notes[&event].replacen(
                "type: note\n",
                "type: note\nwiki_target: \"[[house]]\"\n",
                1,
            );
            snap.notes.insert(event.clone(), text.clone());
            let wiki = "dossiers/house/house.md".to_string();
            let name = crate::links::stem(&event).to_string();
            let linked = format!("{}\nSee [[{name}]].\n", snap.notes[&wiki]);
            snap.notes.insert(wiki.clone(), linked);
            let wikis = ["dossiers/house/house.md", "dossiers/garden/garden.md"];
            let mut watched: Vec<&str> = wikis.to_vec();
            watched.push(&event);
            let before = findings(&p, &snap, &watched);
            assert!(before.iter().all(|f| f.path != event), "{before:#?}");

            let plan = plan_owner_move_links(
                &p,
                &snap,
                &owner_move(&event, &text, "dossiers/garden", OwnerAction::Move),
            )
            .unwrap();
            let after = apply_to_snapshot(&p, &snap, &plan).unwrap();
            let moved = format!("dossiers/garden/{name}/{name}.md");
            let note = &after.notes[&moved];
            assert!(note.contains("wiki_target: \"[[garden]]\"\n"), "{note}");
            assert!(note.contains("> - [[dossiers/garden/garden|"), "{note}");
            assert!(
                note.contains(&format!(
                    "> - [Finder](file:///vault/dossiers/garden/{name})"
                )),
                "{note}"
            );
            assert!(
                note.contains("> Moved from [[house]] to [[garden]]\n"),
                "{note}"
            );
            assert!(note.contains("· Move note*"), "{note}");
            assert!(note.contains("2026-12-03"), "{note}");
            // The old wiki's link still finds the event.
            assert!(after.notes[&wiki].contains(&format!("[[{name}]]")));

            let mut watched: Vec<&str> = wikis.to_vec();
            watched.push(&moved);
            let now = findings(&p, &after, &watched);
            let old: Vec<(String, String)> = before
                .iter()
                .map(|f| (f.path.clone(), f.message.clone()))
                .collect();
            let new: Vec<(String, String)> = now
                .iter()
                .map(|f| (f.path.clone(), f.message.clone()))
                .collect();
            assert_eq!(new, old, "{now:#?}");
        }

        #[test]
        fn event_moves_to_a_new_dossier() {
            let p = Profile::default();
            let snap = vault(&p);
            let event = note_in(&snap, "dossiers/house").to_string();
            let add::Plan::Create {
                path: wiki,
                changes,
                ..
            } = add::plan(
                &p,
                "dossiers/dossiers.md",
                "Roof",
                later(),
                "id2",
                Some(BASE),
                |f| snap.entries.iter().any(|e| e.path == f),
            )
            .unwrap()
            else {
                panic!("expected a wiki")
            };
            let with_wiki = apply_to_snapshot(&p, &snap, &WriteSet { changes }).unwrap();
            let text = snap.notes[&event].clone();
            let plan = plan_owner_move_links(
                &p,
                &with_wiki,
                &owner_move(&event, &text, "dossiers/roof", OwnerAction::Move),
            )
            .unwrap();
            let after = apply_to_snapshot(&p, &with_wiki, &plan).unwrap();
            let name = crate::links::stem(&event);
            let moved = format!("dossiers/roof/{name}/{name}.md");
            assert!(after.notes[&moved].contains("Moved from [[house]] to [[roof]]"));
            let found = findings(&p, &after, &[moved.as_str(), wiki.as_str()]);
            let before = findings(&p, &with_wiki, &[wiki.as_str()]);
            assert_eq!(found.len(), before.len(), "{found:#?}");
        }

        #[test]
        fn inbox_task_is_assigned_with_its_category() {
            let mut p = Profile {
                locale: Locale::Nl,
                ..Profile::default()
            };
            p.templates.task_category = "inbox-task".into();
            let snap = vault(&p);
            let task = note_in(&snap, "inbox").to_string();
            let text = snap.notes[&task].clone();
            assert_eq!(
                frontmatter::get(&text, "category").as_deref(),
                Some("inbox-task")
            );
            let mut m = owner_move(&task, &text, "dossiers/house", OwnerAction::Assign);
            let category = p
                .templates
                .wiki
                .iter()
                .find(|w| !w.task_category.is_empty())
                .map(|w| (w.category.clone(), w.task_category.clone()));
            if let Some((cat, _)) = &category {
                m.new_category = Some(cat);
            }
            let plan = plan_owner_move_links(&p, &snap, &m).unwrap();
            let after = apply_to_snapshot(&p, &snap, &plan).unwrap();
            let name = crate::links::stem(&task);
            let note = &after.notes[&format!("dossiers/house/{name}/{name}.md")];
            assert!(note.contains("> Toegewezen aan [[house]]\n"), "{note}");
            assert!(note.contains("· Assign to dossier*"), "{note}");
            let wanted = category.map_or("inbox-task".to_string(), |(_, t)| t);
            assert_eq!(frontmatter::get(note, "category"), Some(wanted), "{note}");
            assert!(note.contains("> - [[dossiers/house/house|"), "{note}");
            assert!(note.contains("> [!event-owner]\n> **[[house]]**"), "{note}");
        }

        #[test]
        fn event_moves_between_dossiers_and_a_taken_name_gets_a_suffix() {
            let p = Profile::default();
            let mut snap = vault(&p);
            let event = note_in(&snap, "dossiers/house").to_string();
            let name = crate::links::stem(&event).to_string();
            // The garden already has an event of that name.
            for (path, kind) in [
                (format!("dossiers/garden/{name}"), EntryKind::Folder),
                (format!("dossiers/garden/{name}/{name}.md"), EntryKind::File),
            ] {
                snap.entries.push(Entry { path, kind });
            }
            let text = snap.notes[&event].clone();
            let plan = plan_owner_move_links(
                &p,
                &snap,
                &owner_move(&event, &text, "dossiers/garden", OwnerAction::Assign),
            )
            .unwrap();
            let dest = format!("dossiers/garden/{name}-2");
            assert_eq!(
                plan.changes[1..3].to_vec(),
                vec![
                    Change::Rename {
                        from: format!("dossiers/house/{name}"),
                        to: dest.clone(),
                    },
                    Change::Rename {
                        from: format!("{dest}/{name}.md"),
                        to: format!("{dest}/{name}-2.md"),
                    },
                ]
            );
            let after = apply_to_snapshot(&p, &snap, &plan).unwrap();
            let note = &after.notes[&format!("{dest}/{name}-2.md")];
            assert!(note.contains("Assigned to [[garden]]"), "{note}");
            assert!(note.contains(&format!("(file:///vault/{dest})")), "{note}");
        }

        #[test]
        fn only_events_move_to_owners_and_not_to_their_own() {
            let p = Profile::default();
            let snap = vault(&p);
            let event = note_in(&snap, "dossiers/house").to_string();
            let text = snap.notes[&event].clone();
            let plan = |note: &str, owner: &str| {
                plan_owner_move(
                    &p,
                    &snap.entries,
                    &owner_move(note, &text, owner, OwnerAction::Move),
                )
            };
            assert_eq!(
                plan(&event, "dossiers/house"),
                Err(MoveError::AlreadyThere("dossiers/house".into()))
            );
            assert_eq!(
                plan(&event, "inbox"),
                Err(MoveError::NotAnOwner("inbox".into()))
            );
            assert_eq!(
                plan(&event, "dossiers/nowhere"),
                Err(MoveError::NotAnOwner("dossiers/nowhere".into()))
            );
            assert_eq!(
                plan("dossiers/house/house.md", "dossiers/garden"),
                Err(MoveError::NotAnEvent("dossiers/house/house.md".into()))
            );
        }

        #[test]
        fn an_event_nested_in_a_package_moves_up_to_its_wiki() {
            let p = Profile::default();
            let mut snap = vault(&p);
            let event = note_in(&snap, "dossiers/house").to_string();
            let package = event.rsplit_once('/').unwrap().0.to_string();
            let nested = format!("{package}/kitchen/20261203-tiles/20261203-tiles.md");
            for (path, kind) in [
                (format!("{package}/kitchen"), EntryKind::Folder),
                (format!("{package}/kitchen/kitchen.md"), EntryKind::File),
                (
                    format!("{package}/kitchen/20261203-tiles"),
                    EntryKind::Folder,
                ),
                (nested.clone(), EntryKind::File),
            ] {
                snap.entries.push(Entry { path, kind });
            }
            let text = snap.notes[&event].clone();
            snap.notes.insert(nested.clone(), text.clone());
            // The kitchen folder note belongs to the package, not a wiki.
            assert_eq!(
                current_owner(&p, &nested).as_deref(),
                Some("dossiers/house")
            );
            let plan = plan_owner_move(
                &p,
                &snap.entries,
                &owner_move(&nested, &text, "dossiers/house", OwnerAction::Move),
            )
            .unwrap();
            assert!(
                plan.iter().any(|c| matches!(c,
                    Change::Rename { to, .. } if to == "dossiers/house/20261203-tiles")),
                "{plan:?}"
            );
        }

        #[test]
        fn finder_follows_the_move_under_relative_check() {
            let mut p = Profile::default();
            p.layout.finder = crate::profile::FinderMode::RelativeCheck;
            let snap = vault(&p);
            let event = note_in(&snap, "dossiers/house").to_string();
            // The note was written on another host, with another vault root.
            let text = snap.notes[&event].replace("file:///vault/", "file:///mnt/other/vault/");
            let m = owner_move(&event, &text, "dossiers/garden", OwnerAction::Move);
            let changes = plan_owner_move(&p, &snap.entries, &m).unwrap();
            let Change::Replace { after, .. } = &changes[0] else {
                panic!("{changes:?}")
            };
            let name = crate::links::stem(&event);
            assert!(
                after.contains(&format!(
                    "> - [Finder](file:///vault/dossiers/garden/{name})"
                )),
                "{after}"
            );
        }

        #[test]
        fn finder_follows_the_move_without_a_base() {
            let p = Profile::default();
            let snap = vault(&p);
            let event = note_in(&snap, "dossiers/house").to_string();
            let text = snap.notes[&event].clone();
            let mut m = owner_move(&event, &text, "dossiers/garden", OwnerAction::Move);
            m.base = None;
            let changes = plan_owner_move(&p, &snap.entries, &m).unwrap();
            let Change::Replace { after, .. } = &changes[0] else {
                panic!("{changes:?}")
            };
            let name = crate::links::stem(&event);
            assert!(
                after.contains(&format!("(file:///vault/dossiers/garden/{name})")),
                "{after}"
            );
        }
    }
}
