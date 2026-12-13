//! Vault rules. Each rule reads a snapshot and returns findings; a finding
//! may carry a planned fix.

pub mod empty_folder;
pub mod event_sections;
pub mod events;
pub mod folders;
pub mod layers;
pub mod layout;
pub mod legacy;
mod legacy_migration;
pub mod navigation;
pub mod navigation_content;
pub mod notes;
pub mod schema;
pub mod tiles;
pub mod wikis;

mod css;

use std::collections::BTreeMap;

use crate::date::{Date, Time};
use crate::profile::{Profile, RuleMode};
use crate::writeset::WriteSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Folder,
}

/// One entry of the vault tree, with a vault-relative `/`-separated path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub kind: EntryKind,
}

/// What the rules look at: the tree, the text of the notes to check and
/// today's date (for planned names). Notes left out of `notes` are not read
/// by the note rules, so a caller can check one note or one folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub entries: Vec<Entry>,
    pub notes: BTreeMap<String, String>,
    pub today: Date,
    /// The local time, to stamp bubbles a fix writes; `None` when unknown.
    pub time: Option<Time>,
    /// The vault's folder on disk, for Finder links; `None` when unknown.
    pub base: Option<String>,
    /// The active CSS snippets by vault path (`.obsidian/snippets/x.css`).
    pub snippets: BTreeMap<String, String>,
    /// The text of `.base` files by vault path: at least those next to the
    /// wikis to check and those of the reference wikis (`bases_from`).
    /// Bases left out are not checked; a rule never guesses their views.
    pub bases: BTreeMap<String, String>,
    /// Other wikis, outside `notes`, as [`wikis::peer_text`] reduces them
    /// (`category` and project-meta bars). Only the rules that compare a
    /// wiki with the other wikis read them; nothing is reported on them and
    /// a note in `notes` wins. A caller checking one note fills it so those
    /// rules find the same as on the whole vault.
    pub peers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub rule: &'static str,
    pub path: String,
    /// One-based line number, for findings inside a note.
    pub line: Option<usize>,
    pub message: String,
    /// The planned fix; `None` when the rule cannot fix this finding.
    pub fix: Option<WriteSet>,
    /// The rule is in `fix` mode: `fix --all` applies this fix. In `report`
    /// mode the fix is still offered, one finding at a time.
    pub auto: bool,
}

impl Finding {
    /// A stable id for `bvault fix <id>`: `rule:path` or `rule:path:line`.
    pub fn id(&self) -> String {
        match self.line {
            Some(line) => format!("{}:{}:{line}", self.rule, self.path),
            None => format!("{}:{}", self.rule, self.path),
        }
    }
}

/// Run every rule, sorted by path, line and rule.
pub fn check_all(profile: &Profile, snapshot: &Snapshot) -> Vec<Finding> {
    let mut out = empty_folder::check(profile, &snapshot.entries);
    out.extend(folders::check(profile, snapshot));
    out.extend(notes::check(profile, snapshot));
    out.extend(layout::check(profile, snapshot));
    out.extend(events::check(profile, snapshot));
    out.extend(legacy::check(profile, snapshot));
    out.extend(wikis::check(profile, snapshot));
    out.extend(navigation::check(profile, snapshot));
    out.extend(navigation_content::check(profile, snapshot));
    out.extend(tiles::check(profile, snapshot));
    out.extend(layers::check(profile, snapshot));
    out.extend(schema::check(profile, snapshot));
    // The templates folder is left out of every rule.
    out.retain(|f| !profile.is_template(&f.path));
    out.sort_by(|a, b| (&a.path, a.line, a.rule).cmp(&(&b.path, b.line, b.rule)));
    out
}

/// Build a finding under the rule's mode; `None` when the rule is off.
pub(crate) fn finding(
    profile: &Profile,
    rule: &'static str,
    path: impl Into<String>,
    line: Option<usize>,
    message: impl Into<String>,
    fix: Option<WriteSet>,
) -> Option<Finding> {
    let mode = profile.rule_mode(rule);
    (mode != RuleMode::Off).then(|| Finding {
        rule,
        path: path.into(),
        line,
        message: message.into(),
        auto: mode == RuleMode::Fix && fix.is_some(),
        fix,
    })
}

/// True when a path is hidden (any component starts with `.`) or sits in a
/// folder the profile tells us to ignore.
pub fn is_skipped(path: &str, ignore: &[String]) -> bool {
    path.split('/')
        .any(|part| part.starts_with('.') || ignore.iter().any(|i| i == part))
}

/// Parent folder and name of a vault path; the root is `""`.
pub(crate) fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// Join a folder and a name; the root folder is `""`.
pub(crate) fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_string()
    } else {
        format!("{folder}/{name}")
    }
}

/// The type and metadata of a callout header line (`> [!type|meta]`, also
/// folded or titled), both lowercase; the metadata is `""` when absent.
pub(crate) fn callout_head(line: &str) -> Option<(String, String)> {
    let inner = line.strip_prefix('>')?.trim_start().strip_prefix("[!")?;
    let (head, _) = inner.split_once(']')?;
    let head = head.trim().to_ascii_lowercase();
    Some(match head.split_once('|') {
        Some((kind, meta)) => (kind.trim().to_string(), meta.trim().to_string()),
        None => (head, String::new()),
    })
}

/// For every line of `text` (split on `\n`), the head of the callout it
/// belongs to: the header line and the `>` lines after it.
pub(crate) fn callout_lines(text: &str) -> Vec<Option<(String, String)>> {
    let mut current: Option<(String, String)> = None;
    text.split('\n')
        .map(|line| {
            if let Some(head) = callout_head(line) {
                current = Some(head);
            } else if !line.starts_with('>') {
                current = None;
            }
            current.clone()
        })
        .collect()
}

/// The findings `check_all` reports for freshly written files: the files
/// (path and text) plus every folder above them, at 2026-12-02 14:05.
#[cfg(test)]
pub(crate) fn findings_for(
    profile: &Profile,
    files: &[(&str, &str)],
    base: Option<&str>,
) -> Vec<Finding> {
    let mut entries: Vec<Entry> = Vec::new();
    for (path, _) in files {
        let mut folder = split(path).0;
        while !folder.is_empty() {
            if !entries.iter().any(|e| e.path == folder) {
                entries.push(Entry {
                    path: folder.to_string(),
                    kind: EntryKind::Folder,
                });
            }
            folder = split(folder).0;
        }
        entries.push(Entry {
            path: path.to_string(),
            kind: EntryKind::File,
        });
    }
    let snapshot = Snapshot {
        entries,
        notes: files
            .iter()
            .filter(|(p, _)| p.ends_with(".md"))
            .map(|(p, t)| (p.to_string(), t.to_string()))
            .collect(),
        today: Date::new(2026, 12, 2).unwrap(),
        time: Some(Time::new(14, 5).unwrap()),
        base: base.map(String::from),
        snippets: BTreeMap::new(),
        bases: Default::default(),
        peers: Default::default(),
    };
    check_all(profile, &snapshot)
        .into_iter()
        .filter(|f| files.iter().any(|(p, _)| *p == f.path))
        .collect()
}
