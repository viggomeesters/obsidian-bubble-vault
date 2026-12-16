//! The note templates: one source, read from the profile, for the shape of
//! every note Bubble Vault creates. The checks require the same shape.

use crate::date::DateTime;
use crate::frontmatter::{flow_list, yaml_string};
use crate::profile::{FinderMode, Locale, Profile, WikiTemplate};
use crate::rules::layout::after_buttons;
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
    /// The `category` of the wiki that owns the event, if any: a task then
    /// gets that template's `task_category`.
    pub owner: Option<&'a str>,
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
        task_category(profile, e.owner)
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
    out.push_str(&owner_block(
        profile,
        e.folder,
        event_status(profile, false).as_deref(),
    ));
    out
}

/// The Base whose status view the owner block embeds, when the vault has it.
pub(crate) const STATUS_BASE: &str = "vault-event-status.base";
pub(crate) const OWNER_HEAD: &str = "> [!event-owner]";

/// The embed under the owner of an event: `templates.event_status`, else the
/// status view of [`STATUS_BASE`] when the vault has it (`has_base`).
pub fn event_status(profile: &Profile, has_base: bool) -> Option<String> {
    let key = profile.templates.event_status.trim();
    if !key.is_empty() {
        Some(key.to_string())
    } else {
        has_base.then(|| format!("{STATUS_BASE}#Wiki status"))
    }
}

/// True when the vault has the status Base somewhere.
pub fn has_status_base<'a>(mut paths: impl Iterator<Item = &'a str>) -> bool {
    paths.any(|p| p.rsplit('/').next() == Some(STATUS_BASE))
}

/// The link to the wiki or inbox an event in `folder` is in (its Back
/// target), as short as `files` (every file in the vault) allow; without
/// them the bare name, as wiki names are unique.
pub fn owner_link(profile: &Profile, folder: &str, files: Option<&[&str]>) -> String {
    let target = back_target(profile, folder);
    match files {
        Some(files) => crate::links::link_to(files, &format!("{target}.md")),
        None => target.rsplit('/').next().unwrap_or(&target).to_string(),
    }
}

/// The `[!event-owner]` block of a new event in `folder`: the wiki or inbox
/// it is in, with the status embed under it.
pub fn owner_block(profile: &Profile, folder: &str, status: Option<&str>) -> String {
    let mut out = format!(
        "\n{OWNER_HEAD}\n> **[[{}]]**\n",
        owner_link(profile, folder, None)
    );
    if let Some(status) = status {
        out.push_str(&format!(">\n> ![[{status}]]\n"));
    }
    out
}

/// The note `folder-note-missing` writes into an event package without one:
/// the event frontmatter with the date from the package name, the package
/// folder as `source` (its files are what the note is about), the title and
/// the navigation buttons. Unlike [`event`] it has no `captured` time (none
/// is known) and `created` is the date in the package name, not today.
pub fn event_stub(
    profile: &Profile,
    folder: &str,
    title: &str,
    date: crate::date::Date,
    base: Option<&str>,
    status: Option<&str>,
) -> String {
    let t = &profile.templates;
    let mut out = format!(
        "---\ntype: note\ncategory: {}\ncreated: {date}\nevent_date: {date}\nsource: {}\ncssclasses: {}\nactivity_contract: {}\n---\n\n# {title}\n\n",
        yaml_string(&t.note_category),
        yaml_string(folder),
        flow_list(&t.event_cssclasses),
        yaml_string(&t.activity_contract),
    );
    out.push_str(&shortcuts(profile, folder, base));
    out.push_str(&owner_block(profile, folder, status));
    out
}

/// The `category` of a new task whose owning wiki has category `owner`.
pub fn task_category<'p>(profile: &'p Profile, owner: Option<&str>) -> &'p str {
    let t = &profile.templates;
    owner
        .and_then(|o| t.wiki.iter().find(|w| w.category == o))
        .map(|w| w.task_category.as_str())
        .filter(|c| !c.is_empty())
        .unwrap_or(&t.task_category)
}

/// The navigation buttons of a note in `folder`: Back, and Finder when the
/// vault's folder on disk is known.
pub fn shortcuts(profile: &Profile, folder: &str, base: Option<&str>) -> String {
    let mut out = format!(
        "{SHORTCUTS_HEAD}\n> - [[{}|{}]]\n",
        back_target(profile, folder),
        profile.layout.back
    );
    if let Some(base) = base.filter(|_| profile.layout.finder != FinderMode::Off) {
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

/// The key of a `key: value` frontmatter line, without quotes around it.
fn key(line: &str) -> &str {
    let k = line.split_once(':').map_or("", |(k, _)| k.trim());
    ['"', '\'']
        .iter()
        .find_map(|q| k.strip_prefix(*q)?.strip_suffix(*q))
        .unwrap_or(k)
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
        // Without an id (a stub made by a fix) a `{id}` line is left out.
        .filter(|l| !(w.id.is_empty() && l.contains("{id}")))
        .map(|l| {
            l.replace("{date}", &w.at.date.to_string())
                .replace(
                    "{month}",
                    &format!("{:04}-{:02}", w.at.date.year, w.at.date.month),
                )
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
    let blocks = template.map_or(&[][..], |t| t.blocks.as_slice());
    for button in base_buttons(profile, blocks, w.folder) {
        out.push_str(&button);
        out.push('\n');
    }
    for kind in blocks {
        if let Some(text) = block_text(profile, kind, w.folder, &out) {
            out.push('\n');
            out.push_str(&text);
            out.push('\n');
        }
    }
    for block in &profile.layout.wiki_blocks {
        out.push('\n');
        out.push_str(&crate::rules::layout::fill(block.text.trim_end(), w.folder));
        out.push('\n');
    }
    out
}

/// The words of the wiki blocks and Bases, per locale.
struct Words {
    event_notes: &'static str,
    tasks: &'static str,
    events_view: &'static str,
    all_tasks: &'static str,
    open_tasks: &'static str,
    task_summary: &'static str,
    processed: &'static str,
    done: &'static str,
    date: &'static str,
    event: &'static str,
    task: &'static str,
    status: &'static str,
    action_date: &'static str,
    yes: &'static str,
    no: &'static str,
    project: &'static str,
}

fn words(locale: Locale) -> Words {
    match locale {
        Locale::En => Words {
            event_notes: "Event notes",
            tasks: "Tasks",
            events_view: "Events",
            all_tasks: "All tasks",
            open_tasks: "Open tasks",
            task_summary: "Task summary",
            processed: "processed",
            done: "done",
            date: "Date",
            event: "Event",
            task: "Task",
            status: "Status",
            action_date: "Action date",
            yes: "🟢 Yes",
            no: "🔴 No",
            project: "Project",
        },
        Locale::Nl => Words {
            event_notes: "Eventnotes",
            tasks: "Taken",
            events_view: "Events",
            all_tasks: "Alle taken",
            open_tasks: "Open taken",
            task_summary: "Taaksamenvatting",
            processed: "verwerkt",
            done: "klaar",
            date: "Datum",
            event: "Eventnote",
            task: "Taak",
            status: "Status",
            action_date: "Actiedatum",
            yes: "🟢 Ja",
            no: "🔴 Nee",
            project: "Project",
        },
    }
}

/// The name of a wiki's events Base (next to the note).
pub fn events_base(folder: &str) -> String {
    format!("{}-events.base", crate::rules::split(folder).1)
}

/// The name of a wiki's tasks Base (next to the note).
pub fn tasks_base(folder: &str) -> String {
    format!("{}-taken.base", crate::rules::split(folder).1)
}

/// The label of a project-meta field from its name alone: `-` and `_` as
/// spaces and a capital first letter (`start_date` → `Start date`).
pub fn meta_label(field: &str) -> String {
    let words = field.replace(['-', '_'], " ");
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The built-in label of a known project-meta field in this locale.
fn known_label(locale: Locale, field: &str) -> Option<&'static str> {
    Some(match (locale, field) {
        (Locale::En, "status") => "Status",
        (Locale::En, "start") => "Start",
        (Locale::En, "end") => "End",
        (Locale::En, "project-code" | "project_code") => "Project code",
        (Locale::En, "client") => "Client",
        (Locale::En, "owner") => "Owner",
        (Locale::Nl, "status") => "Status",
        (Locale::Nl, "start") => "Start",
        (Locale::Nl, "end") => "Einde",
        (Locale::Nl, "project-code" | "project_code") => "Projectcode",
        (Locale::Nl, "client") => "Klant",
        (Locale::Nl, "owner") => "Eigenaar",
        _ => return None,
    })
}

/// The built-in labels of `field` in every locale.
pub(crate) fn known_labels(field: &str) -> impl Iterator<Item = &'static str> + '_ {
    [Locale::En, Locale::Nl]
        .into_iter()
        .filter_map(move |l| known_label(l, field))
}

/// The label the project-meta bar shows for `field`: the profile's
/// `templates.project_meta_labels`, else the built-in label of the locale,
/// else the field's name as a label (see [`meta_label`]).
pub fn project_meta_label(profile: &Profile, field: &str) -> String {
    if let Some(label) = profile.templates.project_meta_labels.get(field) {
        return label.trim().to_string();
    }
    known_label(profile.locale, field).map_or_else(|| meta_label(field), str::to_string)
}

/// The value the project-meta bar shows for a frontmatter value: its entry
/// in `templates.project_meta_values`, else the value itself.
pub fn project_meta_value(profile: &Profile, value: &str) -> String {
    let value = value.replace(['\n', '\r'], " ");
    let value = value.trim();
    profile
        .templates
        .project_meta_values
        .get(value)
        .map_or(value, |v| v.trim())
        .to_string()
}

/// The line of the `[!info|project-meta]` bar from the note's frontmatter:
/// `**Label** value` for each field of `templates.project_meta` the note
/// has, separated by ` · `, with the labels and values of the profile's
/// locale. `None` when it has none of them.
pub fn project_meta_line(profile: &Profile, note: &str) -> Option<String> {
    let parts: Vec<String> = profile
        .templates
        .project_meta
        .iter()
        .filter_map(|field| {
            let value = crate::frontmatter::get(note, field)?;
            Some(format!(
                "**{}** {}",
                project_meta_label(profile, field),
                project_meta_value(profile, &value)
            ))
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// The text of one wiki block, `None` for an unknown kind. `note` is the
/// wiki's text so far (at least its frontmatter), for the project-meta bar.
pub fn block_text(profile: &Profile, kind: &str, folder: &str, note: &str) -> Option<String> {
    let w = words(profile.locale);
    Some(match kind {
        "events" => format!(
            "> [!info|event-summary] {}\n>\n> ![[{}#{}]]",
            w.event_notes,
            events_base(folder),
            w.event_notes
        ),
        "tasks" => format!(
            "> [!info|event-summary] {}\n>\n> ![[{}#{}]]",
            w.tasks,
            tasks_base(folder),
            w.task_summary
        ),
        "locations" => "> [!navigation|locations]".to_string(),
        "toc" => "```wiki-toc\n```".to_string(),
        // One line of fields, separated by ` · ` (see `project-meta-format`).
        "project-meta" => match project_meta_line(profile, note) {
            Some(line) => format!("> [!info|project-meta] {}\n> {line}", w.project),
            None => format!("> [!info|project-meta] {}", w.project),
        },
        _ => return None,
    })
}

/// Where a block of this kind is in `lines`: (first line, one past the
/// last), `None` when the note lacks it.
pub fn block_span(lines: &[&str], kind: &str, folder: &str) -> Option<(usize, usize)> {
    let callout = |at: usize| {
        let mut start = at;
        while start > 0 && lines[start].starts_with('>') && !lines[start].starts_with("> [!") {
            start -= 1;
        }
        let mut end = at + 1;
        while end < lines.len() && lines[end].starts_with('>') && !lines[end].starts_with("> [!") {
            end += 1;
        }
        (start, end)
    };
    let embed = |base: String| {
        let find = format!("![[{base}");
        lines
            .iter()
            .position(|l| l.starts_with('>') && l.contains(&find))
            .map(callout)
    };
    match kind {
        "events" => embed(events_base(folder)),
        "tasks" => embed(tasks_base(folder)),
        "locations" => lines
            .iter()
            .position(|l| {
                l.trim_start()
                    .to_ascii_lowercase()
                    .starts_with("> [!navigation|locations]")
            })
            .map(callout),
        "project-meta" => lines
            .iter()
            .position(|l| {
                l.trim_start()
                    .to_ascii_lowercase()
                    .starts_with("> [!info|project-meta]")
            })
            .map(callout),
        "toc" => {
            let start = lines.iter().position(|l| l.trim() == "```wiki-toc")?;
            let end = lines[start + 1..]
                .iter()
                .position(|l| l.trim() == "```")
                .map_or(lines.len(), |i| start + i + 2);
            Some((start, end))
        }
        _ => None,
    }
}

/// The buttons to the wiki's own Bases lists, for the template's blocks.
pub fn base_buttons(profile: &Profile, blocks: &[String], folder: &str) -> Vec<String> {
    let w = words(profile.locale);
    let mut out = Vec::new();
    if blocks.iter().any(|b| b == "events") {
        out.push(format!(
            "> - [[{}#{}|{} →]]",
            events_base(folder),
            w.events_view,
            w.events_view
        ));
    }
    if blocks.iter().any(|b| b == "tasks") {
        out.push(format!(
            "> - [[{}#{}|{} →]]",
            tasks_base(folder),
            w.all_tasks,
            w.tasks
        ));
    }
    out
}

/// Insert the blocks `missing` (kinds of `blocks`) into a wiki: each after
/// the nearest block before it in the template's order that the note has,
/// else after the navigation buttons. Other text stays as it is.
pub fn insert_blocks(
    profile: &Profile,
    blocks: &[String],
    text: &str,
    folder: &str,
    missing: &[&str],
) -> String {
    let mut text = text.to_string();
    for kind in blocks.iter().filter(|b| missing.contains(&b.as_str())) {
        let Some(block) = block_text(profile, kind, folder, &text) else {
            continue;
        };
        let lines: Vec<&str> = text.split('\n').collect();
        let before = blocks.iter().take_while(|b| *b != kind);
        let at = before
            .filter_map(|b| block_span(&lines, b, folder))
            .map(|(_, end)| end)
            .last()
            .unwrap_or_else(|| after_buttons(&lines));
        let mut new: Vec<String> = lines[..at].iter().map(|l| l.to_string()).collect();
        new.push(String::new());
        new.extend(block.split('\n').map(String::from));
        let rest = &lines[at..];
        if rest.first().is_some_and(|l| !l.trim().is_empty()) || rest.is_empty() {
            new.push(String::new());
        }
        new.extend(rest.iter().map(|l| l.to_string()));
        text = new.join("\n");
    }
    text
}

/// The wiki's own Bases: (file name, content) of the events list and the
/// tasks list, for the template's blocks.
pub fn base_files(profile: &Profile, blocks: &[String], folder: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if blocks.iter().any(|b| b == "events") {
        out.push((events_base(folder), events_base_text(profile, folder)));
    }
    if blocks.iter().any(|b| b == "tasks") {
        out.push((tasks_base(folder), tasks_base_text(profile, folder)));
    }
    out
}

/// A string inside a Bases expression.
fn expr(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

fn events_base_text(profile: &Profile, folder: &str) -> String {
    let w = words(profile.locale);
    let note = expr(&format!("{folder}/{}.md", crate::rules::split(folder).1));
    let folder = expr(folder);
    format!(
        r#"summaries:
  Processed: values.sum() + " {processed}"
  OpenZero: if(values.sum() == 0, "0 open", "")
  OpenPositive: if(values.sum() > 0, values.sum() + " open", "")
filters:
  and:
    - file.ext == "md"
    - file.path == "{note}" || (file.folder == "{folder}/" + file.name && file.name.slice(8, 9) == "-")
    - '!file.name.contains(".sync-conflict-")'
formulas:
  total: if(file.path == "{note}", 0, 1)
  processedDay: if(note.wiki_processed_on, date(note.wiki_processed_on).date(), null)
  stale: formula.processedDay && note.updated && date(note.updated).date() > formula.processedDay
  processed: if(formula.total == 1 && ((note.wiki_status == "processed" && !formula.stale) || note.wiki_status == "skip"), 1, 0)
  unprocessed: formula.total - formula.processed
  open_zero: formula.unprocessed
  event_day: if(note.event_date, date(note.event_date).format("YYYY-MM-DD"), file.name.slice(0, 4) + "-" + file.name.slice(4, 6) + "-" + file.name.slice(6, 8))
  event_note: link(file.path, file.name)
  processed_label: if(formula.processed == 1, "{yes}", "{no}")
properties:
  formula.event_day:
    displayName: {date}
  formula.event_note:
    displayName: {event}
  formula.processed_label:
    displayName: {processed_title}
views:
  - type: table
    name: {events_view}
    filters:
      and:
        - formula.total == 1
    order:
      - formula.event_day
      - formula.event_note
      - formula.processed_label
    sort:
      - property: formula.event_day
        direction: DESC
      - property: file.name
        direction: DESC
  - type: table
    name: {event_notes}
    order:
      - formula.open_zero
      - formula.unprocessed
      - formula.processed
    summaries:
      formula.processed: Processed
      formula.open_zero: OpenZero
      formula.unprocessed: OpenPositive
"#,
        processed = w.processed,
        yes = w.yes,
        no = w.no,
        date = w.date,
        event = w.event,
        processed_title = capitalized(w.processed),
        events_view = w.events_view,
        event_notes = w.event_notes,
    )
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// A YAML/Bases list of quoted state labels.
fn labels<'a>(states: impl Iterator<Item = &'a str>) -> String {
    let all: Vec<String> = states.map(|l| format!("\"{}\"", expr(l))).collect();
    format!("[{}]", all.join(", "))
}

/// Task states that count as closed.
const CLOSED: [&str; 2] = ["done", "cancelled"];

fn tasks_base_text(profile: &Profile, folder: &str) -> String {
    let w = words(profile.locale);
    let states = &profile.tasks.states;
    let open = labels(
        states
            .iter()
            .filter(|s| !CLOSED.contains(&s.id.as_str()))
            .map(|s| s.label.as_str()),
    );
    let closed = labels(
        states
            .iter()
            .filter(|s| CLOSED.contains(&s.id.as_str()))
            .map(|s| s.label.as_str()),
    );
    let field = &profile.tasks.field;
    let plan = &profile.tasks.plan_field;
    let note = expr(&format!("{folder}/{}.md", crate::rules::split(folder).1));
    let folder = expr(folder);
    let table = |name: &str, filter: &str| {
        format!(
            r#"  - type: table
    name: {name}
    filters:
      and:
        - {filter}
    order:
      - file.name
      - {field}
      - {plan}
    sort:
      - property: {plan}
        direction: ASC
      - property: file.name
        direction: ASC
"#
        )
    };
    format!(
        r#"summaries:
  OpenZero: if(values.sum() == 0, "0 open", "")
  OpenPositive: if(values.sum() > 0, values.sum() + " open", "")
  Processed: values.sum() + " {done}"
filters:
  and:
    - file.ext == "md"
    - file.inFolder("{folder}")
    - '!file.name.contains(".sync-conflict-")'
    - file.path == "{note}" || formula.task
formulas:
  task: note.type == "task"
  open: if(formula.task && {open}.contains(note.{field}), 1, 0)
  processed: if(formula.task && {closed}.contains(note.{field}), 1, 0)
  open_zero: formula.open
properties:
  file.name:
    displayName: {task}
  note.{field}:
    displayName: {status}
  note.{plan}:
    displayName: {action_date}
views:
{all}{open_view}  - type: table
    name: {summary}
    order:
      - formula.open_zero
      - formula.open
      - formula.processed
    summaries:
      formula.open_zero: OpenZero
      formula.open: OpenPositive
      formula.processed: Processed
"#,
        done = w.done,
        task = w.task,
        status = w.status,
        action_date = w.action_date,
        all = table(w.all_tasks, "formula.task"),
        open_view = table(w.open_tasks, "formula.open == 1"),
        summary = w.task_summary,
    )
}

#[cfg(test)]
mod key_tests {
    #[test]
    fn quoted_template_keys_match_plain_ones() {
        assert_eq!(super::key("\"type\": wiki"), "type");
        assert_eq!(super::key("'category': x"), "category");
        assert_eq!(super::key("cssclasses: [a]"), "cssclasses");
        assert_eq!(super::key("\"odd': x"), "\"odd'");
    }
}
