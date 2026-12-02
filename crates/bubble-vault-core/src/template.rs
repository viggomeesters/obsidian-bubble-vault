//! The note templates: one source, read from the profile, for the shape of
//! every note Bubble Vault creates. The checks require the same shape.

use crate::date::DateTime;
use crate::frontmatter::{flow_list, yaml_string};
use crate::profile::Profile;
use crate::rules::layout::{SHORTCUTS_HEAD, back_target, finder_url};

/// A new event note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event<'a> {
    /// `note` or `task`.
    pub kind: &'a str,
    pub title: &'a str,
    /// The package folder, vault-relative.
    pub folder: &'a str,
    pub at: DateTime,
    pub source: &'a str,
    /// The task status field and label.
    pub status: Option<(&'a str, &'a str)>,
    /// More frontmatter lines, already rendered (`key: value`).
    pub extra: &'a [String],
    /// The vault's folder on disk, for the Finder button.
    pub base: Option<&'a str>,
}

/// The event's frontmatter, title and navigation buttons. The caller adds
/// the Activity section.
pub fn event(profile: &Profile, e: &Event<'_>) -> String {
    let t = &profile.templates;
    let category = if e.kind == "task" {
        &t.task_category
    } else {
        &t.note_category
    };
    let mut out = format!(
        "---\ntype: {}\ncategory: {}\ncreated: {}\nevent_date: {}\ncaptured: \"{}T{}\"\nsource: {}\n",
        e.kind,
        yaml_string(category),
        e.at.date,
        e.at.date,
        e.at.date,
        e.at.time,
        yaml_string(e.source),
    );
    if let Some((field, label)) = e.status {
        out.push_str(&format!("{field}: {}\n", yaml_string(label)));
    }
    for line in e.extra {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str(&format!(
        "cssclasses: {}\nactivity_contract: {}\n---\n\n# {}\n\n",
        flow_list(&t.event_cssclasses),
        yaml_string(&t.activity_contract),
        e.title,
    ));
    out.push_str(&shortcuts(profile, e.folder, e.base));
    out
}

/// The navigation buttons of a note in `folder`: Back, and Finder when the
/// vault's folder on disk is known.
pub fn shortcuts(profile: &Profile, folder: &str, base: Option<&str>) -> String {
    let mut out = format!(
        "{SHORTCUTS_HEAD}\n> - [[{}|{}]]\n",
        back_target(profile, folder),
        profile.layout.back
    );
    if let Some(base) = base {
        out.push_str(&format!("> - [Finder]({})\n", finder_url(base, folder)));
    }
    out
}
