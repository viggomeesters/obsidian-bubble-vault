//! The note templates: one source, read from the profile, for the shape of
//! every note Bubble Vault creates. The checks require the same shape.

use crate::date::DateTime;
use crate::frontmatter::{flow_list, yaml_string};
use crate::profile::{Profile, WikiTemplate};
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

/// True when `folder` is `parent` or lies under it (both vault-relative).
pub(crate) fn within(folder: &str, parent: &str) -> bool {
    let parent = parent.trim_matches('/');
    !parent.is_empty() && (folder == parent || folder.starts_with(&format!("{parent}/")))
}

/// The wiki template for a wiki in `folder` (the wiki's own folder or the
/// folder it goes in) with this `category` and `type`: the template of its
/// category, else the one whose category is its type, else the one with the
/// longest folder around it, else the first.
pub fn wiki_template<'p>(
    profile: &'p Profile,
    folder: &str,
    category: Option<&str>,
    kind: Option<&str>,
) -> Option<&'p WikiTemplate> {
    let all = &profile.templates.wiki;
    let by = |name: Option<&str>| name.and_then(|n| all.iter().find(|t| t.category == n));
    by(category)
        .or_else(|| by(kind))
        .or_else(|| {
            all.iter()
                .filter(|t| within(folder, &t.folder))
                .max_by_key(|t| t.folder.trim_matches('/').len())
        })
        .or_else(|| all.first())
}

/// A new wiki note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wiki<'a> {
    pub title: &'a str,
    /// The wiki's folder, vault-relative.
    pub folder: &'a str,
    pub at: DateTime,
    /// Fills `{id}`.
    pub id: &'a str,
    /// The vault's folder on disk, for the Finder button.
    pub base: Option<&'a str>,
}

/// The key of a `key: value` frontmatter line.
fn key(line: &str) -> &str {
    line.split_once(':').map_or("", |(k, _)| k.trim())
}

/// A new wiki: frontmatter from its template (`layout.add` lines replace the
/// template's own when they match the folder), the title, the navigation
/// buttons and the wiki blocks.
pub fn wiki(profile: &Profile, w: &Wiki<'_>) -> String {
    let parent = crate::rules::split(w.folder).0;
    let template = wiki_template(profile, parent, None, None);
    let add = profile
        .layout
        .add
        .iter()
        .filter(|t| within(parent, &t.folder))
        .max_by_key(|t| t.folder.trim_matches('/').len());
    let extra = add
        .map(|t| t.frontmatter.as_str())
        .or(template.map(|t| t.frontmatter.as_str()))
        .unwrap_or("");
    let extra: Vec<String> = extra
        .trim()
        .lines()
        .map(|l| {
            l.replace("{date}", &w.at.date.to_string())
                .replace("{id}", w.id)
                // Last, so a title that contains a placeholder stays as typed.
                .replace("{title}", &yaml_string(w.title))
        })
        .filter(|l| !l.trim().is_empty())
        .collect();
    let given = |k: &str| extra.iter().any(|l| key(l) == k);
    let mut lines = Vec::new();
    if let Some(t) = template {
        if !given("type") {
            lines.push(format!("type: {}", t.kind));
        }
        if !given("category") {
            lines.push(format!("category: {}", yaml_string(&t.category)));
        }
    }
    lines.extend(extra.iter().cloned());
    if !given("cssclasses") {
        lines.push(format!(
            "cssclasses: {}",
            flow_list(&profile.templates.wiki_cssclasses)
        ));
    }
    let mut out = format!("---\n{}\n---\n\n# {}\n\n", lines.join("\n"), w.title);
    out.push_str(&shortcuts(profile, w.folder, w.base));
    for block in &profile.layout.wiki_blocks {
        out.push('\n');
        out.push_str(&crate::rules::layout::fill(block.text.trim_end(), w.folder));
        out.push('\n');
    }
    out
}
