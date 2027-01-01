//! Task actions on one note: status, plan, today, deadline, Task from
//! Note and Convert (note to task and back). Every action edits only the
//! lines it needs.

use crate::activity::{ActivityError, Bubble, Speaker, add_bubble};
use crate::capture::{self, Capture, CaptureError, Kind};
use crate::date::{Date, DateTime};
use crate::event::is_package_note;
use crate::frontmatter::{self, FrontmatterError, yaml_string};
use crate::links::link_to;
use crate::profile::Profile;
use crate::writeset::{Change, WriteSet};

/// Source label on bubbles written by a status change.
pub const STATUS_SOURCE: &str = "Task status";
/// Source label on a task made from a selection.
pub const FROM_NOTE_SOURCE: &str = "Task from Note";
/// Source label on a task typed from a note, and on the bubble linking it.
pub const NEW_TASK_SOURCE: &str = "New Task";
/// Source label on the bubble that logs a Convert.
pub const CONVERT_SOURCE: &str = "Convert";

#[derive(Debug, PartialEq, Eq)]
pub enum TaskError {
    /// The note's frontmatter does not say `type: task`.
    NotATask,
    /// The state id is not one of the profile's task states.
    UnknownState(String),
    /// A field name in `[tasks]` is not a plain frontmatter key.
    BadField(String),
    Frontmatter(FrontmatterError),
    Activity(ActivityError),
    /// The selected lines hold no text.
    EmptySelection,
    /// The line range is outside the note.
    BadLines {
        from: usize,
        to: usize,
        lines: usize,
    },
    Capture(CaptureError),
    /// The selection overlaps the frontmatter or a bubble footer, or runs
    /// into a second callout; replacing it would break the note.
    UnsafeSelection,
    /// Convert to task on a note that is a task already.
    AlreadyATask,
    /// Convert works on events and tasks, not on wiki or navigation notes.
    NotConvertible,
}

impl std::fmt::Display for TaskError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotATask => write!(
                f,
                "this note is not a task (no 'type: task' in its frontmatter)"
            ),
            Self::UnknownState(id) => write!(f, "'{id}' is not one of the profile's task states"),
            Self::BadField(field) => write!(
                f,
                "'{field}' in [tasks] is not a plain frontmatter key (letters, digits, - and _)"
            ),
            Self::Frontmatter(e) => e.fmt(f),
            Self::Activity(e) => e.fmt(f),
            Self::EmptySelection => write!(f, "the selection holds no text"),
            Self::UnsafeSelection => write!(
                f,
                "select text inside one block: the selection may not touch the frontmatter or a bubble footer, or run into a second callout"
            ),
            Self::BadLines { from, to, lines } => write!(
                f,
                "lines {}-{} are outside the note, which has {lines} lines",
                from + 1,
                to + 1
            ),
            Self::Capture(e) => e.fmt(f),
            Self::AlreadyATask => write!(f, "this note is a task already"),
            Self::NotConvertible => write!(
                f,
                "only an event or a task can be converted, not a wiki or folder note"
            ),
        }
    }
}

impl std::error::Error for TaskError {}

impl From<FrontmatterError> for TaskError {
    fn from(e: FrontmatterError) -> Self {
        match e {
            FrontmatterError::BadKey(key) => Self::BadField(key),
            other => Self::Frontmatter(other),
        }
    }
}

/// The task date a Plan, Today or Deadline action writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateField {
    Plan,
    Deadline,
}

impl DateField {
    pub fn key(self, profile: &Profile) -> &str {
        match self {
            Self::Plan => &profile.tasks.plan_field,
            Self::Deadline => &profile.tasks.deadline_field,
        }
    }
}

/// What the plugin shows for the open note.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TaskInfo {
    pub is_task: bool,
    /// The state id, when the status matches a state's label or id.
    pub state: Option<String>,
    /// The raw status value.
    pub status: Option<String>,
    pub plan: Option<String>,
    pub deadline: Option<String>,
}

pub fn is_task(note: &str) -> bool {
    frontmatter::get(note, "type").is_some_and(|t| t.eq_ignore_ascii_case("task"))
}

/// The state id whose label or id equals the status value.
pub fn current_state<'p>(profile: &'p Profile, note: &str) -> Option<&'p str> {
    let value = frontmatter::get(note, &profile.tasks.field)?;
    profile
        .tasks
        .states
        .iter()
        .find(|s| s.label == value || s.id == value)
        .map(|s| s.id.as_str())
}

pub fn info(profile: &Profile, note: &str) -> TaskInfo {
    TaskInfo {
        is_task: is_task(note),
        state: current_state(profile, note).map(str::to_string),
        status: frontmatter::get(note, &profile.tasks.field),
        plan: frontmatter::get(note, &profile.tasks.plan_field),
        deadline: frontmatter::get(note, &profile.tasks.deadline_field),
    }
}

/// Set the status to a state and log the change as a bubble, with the
/// reason below it when one is given. Setting the state the task already
/// has reconfirms it: the bubble says the status stays, and only an
/// `updated` field in the frontmatter changes.
pub fn set_status(
    profile: &Profile,
    note: &str,
    state: &str,
    reason: Option<&str>,
    at: DateTime,
    author: &str,
) -> Result<String, TaskError> {
    let label = profile
        .task_label(state)
        .ok_or_else(|| TaskError::UnknownState(state.to_string()))?;
    let old = frontmatter::get(note, &profile.tasks.field);
    if current_state(profile, note) == Some(state) {
        let after = touch_updated(note, at)?;
        return log(
            profile,
            &after,
            format!("Status stays {label}"),
            reason,
            at,
            author,
        );
    }
    let after = frontmatter::set(note, &profile.tasks.field, Some(&yaml_string(label)))?;
    let text = match &old {
        Some(old) => format!("Status: {old} → {label}"),
        None => format!("Status: {label}"),
    };
    log(profile, &after, text, reason, at, author)
}

/// Refuse wiki and navigation notes: only an event (or a task in a raw
/// package) changes between note and task.
fn convertible(profile: &Profile, path: &str) -> Result<(), TaskError> {
    use crate::rules::layout::{NoteKind, note_kind};
    match note_kind(profile, path) {
        Some(NoteKind::Wiki | NoteKind::Navigation) => Err(TaskError::NotConvertible),
        _ => Ok(()),
    }
}

/// Convert a note into a task: `type: task`, the task category (of the
/// wiki whose `category` is `owner`, see `template::task_category`) and the
/// status a new task gets (`capture.task_state`), unless it has one. A
/// bubble logs it, as a captured task shows its status.
pub fn to_task(
    profile: &Profile,
    path: &str,
    note: &str,
    owner: Option<&str>,
    at: DateTime,
    author: &str,
) -> Result<String, TaskError> {
    convertible(profile, path)?;
    if is_task(note) {
        return Err(TaskError::AlreadyATask);
    }
    let field = profile.tasks.field.as_str();
    if !plain_key(field) {
        return Err(TaskError::BadField(field.to_string()));
    }
    let state = &profile.capture.task_state;
    let label = profile
        .task_label(state)
        .ok_or_else(|| TaskError::UnknownState(state.clone()))?;
    let category = crate::template::task_category(profile, owner);
    let mut after = frontmatter::set(note, "type", Some("task"))?;
    after = frontmatter::set(&after, "category", Some(&yaml_string(category)))?;
    let status = match frontmatter::get(&after, field) {
        Some(old) => old,
        None => {
            after = frontmatter::set(&after, field, Some(&yaml_string(label)))?;
            label.to_string()
        }
    };
    convert_log(
        profile,
        &after,
        &format!("Converted to task\n\nStatus: {status}"),
        at,
        author,
    )
}

/// Convert a task back into a note: `type: note`, the note category, and
/// the status, plan and deadline removed. The bubble keeps what they were.
pub fn to_note(
    profile: &Profile,
    path: &str,
    note: &str,
    at: DateTime,
    author: &str,
) -> Result<String, TaskError> {
    convertible(profile, path)?;
    if !is_task(note) {
        return Err(TaskError::NotATask);
    }
    let t = &profile.tasks;
    let mut after = frontmatter::set(note, "type", Some("note"))?;
    after = frontmatter::set(
        &after,
        "category",
        Some(&yaml_string(&profile.templates.note_category)),
    )?;
    let mut was = Vec::new();
    for (name, key) in [
        ("Status", &t.field),
        ("Plan", &t.plan_field),
        ("Deadline", &t.deadline_field),
    ] {
        if !plain_key(key) {
            continue;
        }
        if let Some(value) = frontmatter::get(&after, key) {
            was.push(format!("{name} was: {value}"));
        }
        if frontmatter::has(&after, key) {
            after = frontmatter::set(&after, key, None)?;
        }
    }
    let mut text = "Converted to note".to_string();
    if !was.is_empty() {
        text.push_str("\n\n");
        text.push_str(&was.join("\n"));
    }
    convert_log(profile, &after, &text, at, author)
}

fn plain_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn convert_log(
    profile: &Profile,
    note: &str,
    text: &str,
    at: DateTime,
    author: &str,
) -> Result<String, TaskError> {
    let bubble = Bubble {
        at,
        speaker: Speaker::of(profile, author),
        author,
        source: CONVERT_SOURCE,
        text,
    };
    add_bubble(profile, note, &bubble).map_err(TaskError::Activity)
}

/// Add a task bubble with the reason below the text, when one is given.
fn log(
    profile: &Profile,
    note: &str,
    mut text: String,
    reason: Option<&str>,
    at: DateTime,
    author: &str,
) -> Result<String, TaskError> {
    if let Some(reason) = reason.map(str::trim).filter(|r| !r.is_empty()) {
        text.push_str("\n\n");
        text.push_str(reason);
    }
    let bubble = Bubble {
        at,
        speaker: Speaker::of(profile, author),
        author,
        source: STATUS_SOURCE,
        text: &text,
    };
    add_bubble(profile, note, &bubble).map_err(TaskError::Activity)
}

/// Set an existing `updated` field to `at`: a date when the old value (its
/// quotes removed) is a plain date, a date and time otherwise. A note
/// without `updated` stays as it is.
fn touch_updated(note: &str, at: DateTime) -> Result<String, TaskError> {
    let Some(old) = frontmatter::get(note, "updated") else {
        return Ok(note.to_string());
    };
    let value = if Date::parse(old.trim()).is_ok() {
        at.date.to_string()
    } else {
        format!("{}T{}", at.date, at.time)
    };
    Ok(frontmatter::set(note, "updated", Some(&value))?)
}

/// Set or clear a task date. Clearing a date that is not there changes
/// nothing.
pub fn set_date(
    profile: &Profile,
    note: &str,
    field: DateField,
    date: Option<Date>,
) -> Result<String, TaskError> {
    if !is_task(note) {
        return Err(TaskError::NotATask);
    }
    let value = date.map(|d| d.to_string());
    Ok(frontmatter::set(
        note,
        field.key(profile),
        value.as_deref(),
    )?)
}

/// Set or clear a task date like [`set_date`] and log it as a bubble, with
/// the reason below it when one is given: `Plan: old → new` for a change,
/// `Plan cleared (was old)` for a clear. When the date is the one the task
/// already has, reconfirm it: a bubble says the date stays, and only an
/// `updated` field in the frontmatter changes. Clearing a date that is not
/// there changes nothing.
pub fn set_or_confirm_date(
    profile: &Profile,
    note: &str,
    field: DateField,
    date: Option<Date>,
    reason: Option<&str>,
    at: DateTime,
    author: &str,
) -> Result<String, TaskError> {
    if !is_task(note) {
        return Err(TaskError::NotATask);
    }
    let name = match field {
        DateField::Plan => "Plan",
        DateField::Deadline => "Deadline",
    };
    // `get` drops quotes, so `due: '2026-12-05'` counts as the same date.
    let current = frontmatter::get(note, field.key(profile))
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty() && v != "null" && v != "~");
    let Some(date) = date else {
        let Some(old) = current else {
            return set_date(profile, note, field, None);
        };
        let after = set_date(profile, note, field, None)?;
        return log(
            profile,
            &after,
            format!("{name} cleared (was {old})"),
            reason,
            at,
            author,
        );
    };
    let value = date.to_string();
    if current.as_deref() == Some(value.as_str()) {
        let after = touch_updated(note, at)?;
        return log(
            profile,
            &after,
            format!("{name} stays {value}"),
            reason,
            at,
            author,
        );
    }
    let after = set_date(profile, note, field, Some(date))?;
    let text = match current {
        Some(old) => format!("{name}: {old} → {value}"),
        None => format!("{name}: {value}"),
    };
    log(profile, &after, text, reason, at, author)
}

/// A plan date picked relative to today, as the Review and Agenda views
/// and `bvault task wait` offer it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shift {
    Today,
    /// The next workday (Monday to Friday) after today.
    NextWorkday,
    /// The first Monday after today.
    NextMonday,
    /// `n` days after today; workdays with `tasks.workdays`.
    Days(u32),
    /// The first Saturday after today.
    Weekend,
    /// Seven calendar days after today.
    NextWeek,
    /// `tasks.waiting_days` days after today (workdays with `tasks.workdays`).
    Wait,
}

impl Shift {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "today" => Self::Today,
            "next-workday" => Self::NextWorkday,
            "next-monday" => Self::NextMonday,
            "wait" => Self::Wait,
            "weekend" => Self::Weekend,
            "next-week" => Self::NextWeek,
            "tomorrow" => Self::Days(1),
            _ => {
                // "+N": N days ahead, 1 to 366.
                let n: u32 = text.strip_prefix('+')?.parse().ok()?;
                if n == 0 || n > 366 || text.len() > 4 {
                    return None;
                }
                Self::Days(n)
            }
        })
    }
}

/// The plan date a [`Shift`] gives from `today`.
pub fn shift_date(profile: &Profile, shift: Shift, today: Date) -> Date {
    match shift {
        Shift::Today => today,
        Shift::NextWorkday => today.add_workdays(1),
        Shift::NextMonday => today.next_monday(),
        Shift::Weekend => today.add_days(i64::from(if today.weekday() < 5 {
            5 - today.weekday()
        } else {
            12 - today.weekday()
        })),
        Shift::NextWeek => today.add_days(7),
        Shift::Days(n) => ahead(profile, today, n),
        // Capped at 260, so a typo cannot make it count for ages.
        Shift::Wait => ahead(profile, today, profile.tasks.waiting_days.min(260)),
    }
}

/// `n` days after `today`, or `n` workdays with `tasks.workdays`.
fn ahead(profile: &Profile, today: Date, n: u32) -> Date {
    if profile.tasks.workdays {
        today.add_workdays(n)
    } else {
        today.add_days(i64::from(n))
    }
}

/// Wait on someone: the status becomes `tasks.waiting_state` and the plan
/// date `tasks.waiting_days` days after today, so the task comes
/// back for review then. Each change is logged as Status and Plan log
/// them; the reason goes with the status bubble.
pub fn wait(
    profile: &Profile,
    note: &str,
    today: Date,
    reason: Option<&str>,
    at: DateTime,
    author: &str,
) -> Result<String, TaskError> {
    if !is_task(note) {
        return Err(TaskError::NotATask);
    }
    let after = set_status(
        profile,
        note,
        &profile.tasks.waiting_state,
        reason,
        at,
        author,
    )?;
    let date = shift_date(profile, Shift::Wait, today);
    set_or_confirm_date(
        profile,
        &after,
        DateField::Plan,
        Some(date),
        None,
        at,
        author,
    )
}

/// Why an open task is on the Review list today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Review {
    /// No owning dossier, or no plan date: fill it in first.
    Incomplete,
    /// The plan date is before today.
    Overdue,
    /// The plan date is today.
    Today,
}

impl Review {
    pub fn id(self) -> &'static str {
        match self {
            Self::Incomplete => "incomplete",
            Self::Overdue => "overdue",
            Self::Today => "today",
        }
    }
}

/// The Review group of an open task, or `None` when its plan date is
/// later than today and it has an owner. A plan date that does not parse
/// counts as absent.
pub fn review(plan: Option<Date>, assigned: bool, today: Date) -> Option<Review> {
    match plan {
        _ if !assigned => Some(Review::Incomplete),
        None => Some(Review::Incomplete),
        Some(p) if p < today => Some(Review::Overdue),
        Some(p) if p == today => Some(Review::Today),
        Some(_) => None,
    }
}

/// The selected lines (zero-based, inclusive) as task text: quote marks of
/// a fully quoted selection and callout headers dropped, list and checkbox
/// marks taken off the first line.
pub fn selection_text(note: &str, from: usize, to: usize) -> Result<String, TaskError> {
    let lines: Vec<&str> = note.lines().collect();
    if from > to || to >= lines.len() {
        return Err(TaskError::BadLines {
            from,
            to,
            lines: lines.len(),
        });
    }
    if !safe_selection(&lines, from, to) {
        return Err(TaskError::UnsafeSelection);
    }
    let mut picked: Vec<&str> = lines[from..=to].to_vec();
    let quoted = picked
        .iter()
        .filter(|l| !l.trim().is_empty())
        .all(|l| l.trim_start().starts_with('>'));
    if quoted {
        picked = picked
            .into_iter()
            .map(|l| {
                let l = l.trim_start().strip_prefix('>').unwrap_or(l);
                l.strip_prefix(' ').unwrap_or(l)
            })
            .filter(|l| !l.trim_start().starts_with("[!"))
            .collect();
    }
    let mut out: Vec<String> = picked.iter().map(|l| l.trim_end().to_string()).collect();
    if let Some(first) = out.iter_mut().find(|l| !l.trim().is_empty()) {
        *first = clean_first_line(first);
    }
    let text = out.join("\n").trim().to_string();
    if text.is_empty() {
        return Err(TaskError::EmptySelection);
    }
    Ok(text)
}

/// Whether lines `from..=to` can be replaced by a link without breaking
/// the note: outside the frontmatter, no bubble footer, and no callout
/// header after the first line.
fn safe_selection(lines: &[&str], from: usize, to: usize) -> bool {
    let frontmatter_end = (lines.first().map(|l| l.trim_end()) == Some("---"))
        .then(|| lines.iter().skip(1).position(|l| l.trim_end() == "---"))
        .flatten()
        .map(|i| i + 1);
    if frontmatter_end.is_some_and(|end| from <= end) {
        return false;
    }
    lines[from..=to].iter().enumerate().all(|(i, line)| {
        let t = line.trim_start();
        let Some(content) = t.strip_prefix('>') else {
            return true;
        };
        let content = content.trim_start_matches(['>', ' ']).trim_end();
        let header = content.starts_with("[!");
        let footer = content.len() > 1
            && content.starts_with('*')
            && content.ends_with('*')
            && content.contains(" · ");
        !(footer || (header && i > 0))
    })
}

fn clean_first_line(line: &str) -> String {
    let mut rest = line.trim_start();
    let mut listed = false;
    for marker in ["- ", "* ", "+ "] {
        if let Some(r) = rest.strip_prefix(marker) {
            rest = r.trim_start();
            listed = true;
            break;
        }
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 && rest[digits..].starts_with(". ") {
        rest = rest[digits + 2..].trim_start();
        listed = true;
    }
    // A checkbox only counts after a list marker: `[A] option` stays.
    if listed && rest.len() >= 3 && rest.starts_with('[') && rest.as_bytes()[2] == b']' {
        rest = rest[3..].trim_start();
    }
    rest.to_string()
}

/// The folder a task made from `source` goes in: next to the package or
/// folder the note belongs to, otherwise next to the note.
pub fn task_parent(source: &str) -> String {
    let (folder, _) = source.rsplit_once('/').unwrap_or(("", source));
    if is_package_note(source) {
        return folder
            .rsplit_once('/')
            .map_or("", |(parent, _)| parent)
            .to_string();
    }
    // A folder note or a loose note: the task goes in the same folder.
    folder.to_string()
}

pub struct FromNote<'a> {
    pub source_path: &'a str,
    pub source: &'a str,
    /// Zero-based, inclusive.
    pub from: usize,
    pub to: usize,
    pub at: DateTime,
    pub author: &'a str,
    /// Every file path in the vault, for the shortest unique link.
    pub files: &'a [&'a str],
    /// The vault's folder on disk, for the Finder button.
    pub base: Option<&'a str>,
    /// The task's title; `None` takes [`suggested_title`].
    pub title: Option<&'a str>,
    /// The `category` of the wiki the task goes in, when the caller knows
    /// it; otherwise read from the source when that is the wiki itself.
    pub owner: Option<&'a str>,
}

/// The title Task from Note proposes for the selected lines: the first line
/// of the cleaned selection.
pub fn suggested_title(note: &str, from: usize, to: usize) -> Result<String, TaskError> {
    Ok(capture::title(&selection_text(note, from, to)?))
}

/// Plan a new task package from selected lines, linked both ways: the task
/// is an event note with the selection in its first bubble and the source
/// in `source_note`; in the source the selection becomes a link to the task.
pub fn from_note(
    profile: &Profile,
    input: &FromNote<'_>,
    taken: impl Fn(&str) -> bool,
) -> Result<WriteSet, TaskError> {
    let selection = selection_text(input.source, input.from, input.to)?;
    let (path, content, link) = linked_task(profile, input, &selection, FROM_NOTE_SOURCE, taken)?;
    let after = replace_selection(input.source, input.from, input.to, &link);
    Ok(WriteSet {
        changes: vec![
            Change::Create { path, content },
            Change::Replace {
                path: input.source_path.to_string(),
                before: input.source.to_string(),
                after,
            },
        ],
    })
}

/// The task package for `text`, typed or selected in `input.source`: its
/// path, its content (with `source_note` back to the source) and the
/// shortest link to it from the source.
fn linked_task(
    profile: &Profile,
    input: &FromNote<'_>,
    text: &str,
    source: &str,
    taken: impl Fn(&str) -> bool,
) -> Result<(String, String, String), TaskError> {
    let back = link_to(input.files, input.source_path);
    let text = format!("{text}\n\nFrom [[{back}]]");
    let parent = task_parent(input.source_path);
    // When the source is the wiki the task goes in, its category is the owner's.
    let (_, name) = crate::rules::split(&parent);
    let own = (input.source_path == format!("{parent}/{name}.md")
        && crate::rules::layout::is_wiki(profile, input.source_path))
    .then(|| frontmatter::get(input.source, "category"))
    .flatten();
    let capture = Capture {
        kind: Kind::Task,
        text: &text,
        at: input.at,
        author: input.author,
        base: input.base,
        title: input.title,
        owner: input.owner.or(own.as_deref()),
    };
    let create =
        capture::plan_in(profile, &capture, &parent, source, taken).map_err(TaskError::Capture)?;
    let Change::Create { path, content } = create else {
        unreachable!("a capture plans one Create");
    };
    let content = frontmatter::set(
        &content,
        "source_note",
        Some(&yaml_string(&format!("[[{back}]]"))),
    )
    .map_err(TaskError::Frontmatter)?;
    let mut files = input.files.to_vec();
    files.push(&path);
    let link = link_to(&files, &path);
    Ok((path, content, link))
}

/// Plan a new task from typed `text` while `input.source` is open: the task
/// package goes where Task from Selection puts one, and the source gets a
/// bubble that links to it. `input.from` and `input.to` are not used.
pub fn new_task(
    profile: &Profile,
    input: &FromNote<'_>,
    text: &str,
    taken: impl Fn(&str) -> bool,
) -> Result<WriteSet, TaskError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(TaskError::EmptySelection);
    }
    let (path, content, link) = linked_task(profile, input, text, NEW_TASK_SOURCE, taken)?;
    let bubble = Bubble {
        at: input.at,
        speaker: Speaker::Human,
        author: input.author,
        source: NEW_TASK_SOURCE,
        text: &format!("[[{link}]]"),
    };
    let after = add_bubble(profile, input.source, &bubble).map_err(TaskError::Activity)?;
    Ok(WriteSet {
        changes: vec![
            Change::Create { path, content },
            Change::Replace {
                path: input.source_path.to_string(),
                before: input.source.to_string(),
                after,
            },
        ],
    })
}

/// The quote marks, indent and list marker a line starts with; a checkbox
/// is dropped.
fn marks(line: &str) -> String {
    let mut rest = line;
    let mut out = String::new();
    loop {
        let t = rest.trim_start_matches([' ', '\t']);
        out.push_str(&rest[..rest.len() - t.len()]);
        rest = t;
        match rest.strip_prefix('>') {
            Some(r) => {
                out.push('>');
                rest = r;
            }
            None => break,
        }
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let marker = ["- ", "* ", "+ "]
        .into_iter()
        .find(|m| rest.starts_with(m))
        .map(str::len)
        .or_else(|| (digits > 0 && rest[digits..].starts_with(". ")).then_some(digits + 2));
    if let Some(n) = marker {
        out.push_str(&rest[..n]);
    }
    out
}

/// `source` with the selected lines (zero-based, inclusive) replaced by one
/// line holding `[[link]]`, with the marks of the first selected line;
/// callout headers and blank lines after the selected text stay.
fn replace_selection(source: &str, from: usize, to: usize, link: &str) -> String {
    let mut out = String::new();
    let mut linked = false;
    for (i, line) in source.split_inclusive('\n').enumerate() {
        if i < from || i > to {
            out.push_str(line);
            continue;
        }
        let body = line.trim_end_matches(['\n', '\r']);
        let ending = &line[body.len()..];
        let content = body.trim_start_matches(['>', ' ', '\t']);
        let blank = content.trim().is_empty();
        if body.trim_start().starts_with('>') && content.starts_with("[!") {
            out.push_str(line);
        } else if blank && linked {
            // A blank line after the selected text keeps separating what follows.
            out.push_str(line);
        } else if !linked && !blank {
            linked = true;
            out.push_str(&format!("{}[[{link}]]", marks(body)));
            out.push_str(if ending.is_empty() { "" } else { ending });
        }
    }
    out
}

/// When an open task is due, as `bvault task list` groups it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Bucket {
    /// The deadline is before today.
    Overdue,
    /// The plan date or the deadline is today or earlier.
    Today,
    /// The plan date is later; a later deadline alone also counts.
    Scheduled,
    /// No plan date and no deadline.
    Unplanned,
}

impl Bucket {
    pub fn id(self) -> &'static str {
        match self {
            Self::Overdue => "overdue",
            Self::Today => "today",
            Self::Scheduled => "scheduled",
            Self::Unplanned => "unplanned",
        }
    }
}

/// The bucket of an open task from its dates. A date that does not parse
/// counts as absent.
pub fn bucket(plan: Option<Date>, deadline: Option<Date>, today: Date) -> Bucket {
    match (plan, deadline) {
        (_, Some(d)) if d < today => Bucket::Overdue,
        (_, Some(d)) if d == today => Bucket::Today,
        (Some(p), _) if p <= today => Bucket::Today,
        (None, None) => Bucket::Unplanned,
        _ => Bucket::Scheduled,
    }
}

/// True when `state` (a state id) is marked `closed` in the profile.
pub(crate) fn is_closed(profile: &Profile, state: Option<&str>) -> bool {
    state.is_some_and(|id| profile.tasks.states.iter().any(|s| s.id == id && s.closed))
}

/// One task note in `bvault task list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub path: String,
    /// The first `# ` heading, else the file name.
    pub title: String,
    /// The state id, when the status matches a profile state.
    pub state: Option<String>,
    /// The raw status value.
    pub status: Option<String>,
    pub plan: Option<String>,
    pub deadline: Option<String>,
    /// The state is marked `closed` in the profile.
    pub closed: bool,
    /// `None` for a closed task.
    pub bucket: Option<Bucket>,
}

/// The task notes among `notes`, open ones first by bucket, then by date
/// and path; closed ones only with `all`, last. Reads only.
pub fn list<'a>(
    profile: &Profile,
    notes: impl IntoIterator<Item = (&'a str, &'a str)>,
    today: Date,
    all: bool,
) -> Vec<Listed> {
    let date = |v: &Option<String>| v.as_deref().and_then(|v| Date::parse(v.trim()).ok());
    let mut out: Vec<Listed> = notes
        .into_iter()
        .filter(|(path, text)| is_task(text) && !hidden_note(profile, path, text))
        .filter_map(|(path, text)| {
            let i = info(profile, text);
            let closed = is_closed(profile, i.state.as_deref());
            if closed && !all {
                return None;
            }
            let bucket = (!closed).then(|| bucket(date(&i.plan), date(&i.deadline), today));
            Some(Listed {
                path: path.to_string(),
                title: title(path, text),
                state: i.state,
                status: i.status,
                plan: i.plan,
                deadline: i.deadline,
                closed,
                bucket,
            })
        })
        .collect();
    out.sort_by(|a, b| {
        let key = |l: &Listed| {
            let first = match (l.bucket, date(&l.deadline), date(&l.plan)) {
                (Some(Bucket::Overdue), d, _) => d,
                (_, d, p) => p.into_iter().chain(d).min(),
            };
            (l.closed, l.bucket, first.is_none(), first)
        };
        key(a).cmp(&key(b)).then_with(|| a.path.cmp(&b.path))
    });
    out
}

/// True when `path` is `folder` or lies under it.
fn under(path: &str, folder: &str) -> bool {
    let folder = folder.trim_matches('/');
    !folder.is_empty() && (path == folder || path.starts_with(&format!("{folder}/")))
}

/// True when the note at `path` never counts as a task: it sits in a
/// hidden, ignored or templates folder.
pub(crate) fn left_out(profile: &Profile, path: &str) -> bool {
    // A template is not a task. Without `folders.templates` the templates
    // folder in the system folder counts (`system/templates` by default);
    // unlike `folders.templates`, the rules still check it.
    let system_templates = match profile.folders.system.trim_matches('/') {
        "" => String::new(),
        system => format!("{system}/templates"),
    };
    crate::rules::is_skipped(path, &profile.folders.ignore)
        || under(path, &profile.folders.templates)
        || under(path, &system_templates)
}

/// True when task lists leave the task at `path` out: it sits in a hidden,
/// ignored or templates folder (`folders.templates`, and always
/// `<folders.system>/templates`) or under `tasks.hide_paths`, or a frontmatter
/// value matches `tasks.hide_fields`. `values(key)` gives the key's values
/// (one for a plain value, the items of a list); `None` when it is missing.
pub fn hidden(profile: &Profile, path: &str, values: impl Fn(&str) -> Option<Vec<String>>) -> bool {
    if left_out(profile, path) || profile.tasks.hide_paths.iter().any(|f| under(path, f)) {
        return true;
    }
    profile.tasks.hide_fields.iter().any(|rule| {
        let (key, want) = match rule.split_once('=') {
            Some((k, v)) => (k.trim(), Some(v.trim())),
            None => (rule.trim(), None),
        };
        let items = values(key).unwrap_or_default();
        match want {
            Some(want) => items.iter().any(|v| v.trim() == want),
            None => items.iter().any(|v| !v.trim().is_empty()),
        }
    })
}

/// [`hidden`] for a note's text.
pub fn hidden_note(profile: &Profile, path: &str, text: &str) -> bool {
    hidden(profile, path, |key| frontmatter::list(text, key))
}

/// The first level-one heading of the body, else the file name without
/// `.md`.
pub(crate) fn title(path: &str, text: &str) -> String {
    let body = frontmatter::body(text).unwrap_or(text);
    body.lines()
        .find_map(|l| l.strip_prefix("# ").map(str::trim))
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            let name = path.rsplit('/').next().unwrap_or(path);
            name.strip_suffix(".md").unwrap_or(name).to_string()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at() -> DateTime {
        DateTime::parse("2026-12-02T14:05").unwrap()
    }

    const TASK: &str = "---\ntype: task\nstatus: \"🔴 to-do\"\n---\n\n# Fix it\n";

    fn profile() -> Profile {
        Profile::default()
    }

    fn first_state(p: &Profile, n: usize) -> (String, String) {
        let s = &p.tasks.states[n];
        (s.id.clone(), s.label.clone())
    }

    #[test]
    fn status_changes_frontmatter_and_logs_a_bubble() {
        let p = profile();
        let (id, label) = first_state(&p, 1);
        let note =
            frontmatter::set(TASK, "status", Some(&yaml_string(&p.tasks.states[0].label))).unwrap();
        let out = set_status(&p, &note, &id, Some("Started today"), at(), "Alex").unwrap();
        assert_eq!(
            frontmatter::get(&out, "status").as_deref(),
            Some(label.as_str())
        );
        assert!(
            out.contains(&format!(
                "> Status: {} → {label}\n>\n> Started today\n",
                p.tasks.states[0].label
            )),
            "{out}"
        );
        assert!(out.contains("Alex · Task status*"), "{out}");
        assert_eq!(current_state(&p, &out), Some(id.as_str()));
        assert!(matches!(
            set_status(&p, &out, "nope", None, at(), "Alex"),
            Err(TaskError::UnknownState(_))
        ));
    }

    #[test]
    fn same_status_is_reconfirmed_with_a_bubble() {
        let p = profile();
        let (id, label) = first_state(&p, 0);
        let note = format!(
            "---\ntype: task\nstatus: {}\nupdated: 2026-11-01\n---\n\n# Fix it\n",
            yaml_string(&label)
        );
        let out = set_status(&p, &note, &id, Some("Still waiting"), at(), "Alex").unwrap();
        assert_eq!(
            frontmatter::get(&out, "status").as_deref(),
            Some(label.as_str())
        );
        assert_eq!(
            frontmatter::get(&out, "updated").as_deref(),
            Some("2026-12-02")
        );
        assert!(
            out.contains(&format!("> Status stays {label}\n>\n> Still waiting\n")),
            "{out}"
        );
        // Without a reason, and without `updated`: a bubble all the same,
        // and the frontmatter untouched.
        let bare = frontmatter::set(TASK, "status", Some(&yaml_string(&label))).unwrap();
        let out = set_status(&p, &bare, &id, None, at(), "Alex").unwrap();
        assert!(
            out.starts_with(&bare[..bare.find("\n# Fix it").unwrap()]),
            "{out}"
        );
        assert!(!out.contains("updated"), "{out}");
        assert!(out.contains(&format!("> Status stays {label}\n")), "{out}");
    }

    #[test]
    fn same_dates_are_reconfirmed_with_a_bubble() {
        let p = profile();
        let d = Date::new(2026, 12, 5).unwrap();
        let note = "---\ntype: task\nwork_date: 2026-12-05\ndue: 2026-12-05\nupdated: 2026-11-01T09:00\n---\n\n# Fix it\n";
        let out = set_or_confirm_date(
            &p,
            note,
            DateField::Plan,
            Some(d),
            Some("Still on"),
            at(),
            "Alex",
        )
        .unwrap();
        assert!(out.contains("work_date: 2026-12-05\n"), "{out}");
        assert!(out.contains("updated: 2026-12-02T14:05\n"), "{out}");
        assert!(
            out.contains("> Plan stays 2026-12-05\n>\n> Still on\n"),
            "{out}"
        );
        let out = set_or_confirm_date(&p, note, DateField::Deadline, Some(d), None, at(), "Alex")
            .unwrap();
        assert!(out.contains("> Deadline stays 2026-12-05\n"), "{out}");
        // Quoted values: the date still counts as the same, and a quoted
        // plain `updated` date stays a plain date.
        let quoted =
            "---\ntype: task\ndue: '2026-12-05'\nupdated: \"2026-11-01\"\n---\n\n# Fix it\n";
        let out = set_or_confirm_date(&p, quoted, DateField::Deadline, Some(d), None, at(), "Alex")
            .unwrap();
        assert!(out.contains("> Deadline stays 2026-12-05\n"), "{out}");
        assert!(out.contains("updated: 2026-12-02\n"), "{out}");
        assert_eq!(
            set_or_confirm_date(&p, "# x\n", DateField::Plan, Some(d), None, at(), "Alex"),
            Err(TaskError::NotATask)
        );
    }

    #[test]
    fn changed_and_cleared_dates_are_logged_with_a_bubble() {
        let p = profile();
        let note = "---\ntype: task\nwork_date: 2026-12-05\n---\n\n# Fix it\n";
        let other = Date::new(2026, 12, 7).unwrap();
        let out = set_or_confirm_date(
            &p,
            note,
            DateField::Plan,
            Some(other),
            Some("Busy day"),
            at(),
            "Alex",
        )
        .unwrap();
        assert!(out.contains("work_date: 2026-12-07\n"), "{out}");
        assert!(
            out.contains("> Plan: 2026-12-05 → 2026-12-07\n>\n> Busy day\n"),
            "{out}"
        );
        // No date yet: no arrow.
        let out = set_or_confirm_date(
            &p,
            note,
            DateField::Deadline,
            Some(other),
            None,
            at(),
            "Alex",
        )
        .unwrap();
        assert!(out.contains("due: 2026-12-07\n"), "{out}");
        assert!(out.contains("> Deadline: 2026-12-07\n"), "{out}");
        // A clear says what the date was.
        let out = set_or_confirm_date(&p, note, DateField::Plan, None, None, at(), "Alex").unwrap();
        assert!(!out.contains("work_date"), "{out}");
        assert!(out.contains("> Plan cleared (was 2026-12-05)\n"), "{out}");
        // A `null` date counts as none: no "was null" in a bubble.
        let empty = "---\ntype: task\ndue: null\n---\n\n# Fix it\n";
        let out = set_or_confirm_date(
            &p,
            empty,
            DateField::Deadline,
            Some(other),
            None,
            at(),
            "Alex",
        )
        .unwrap();
        assert!(out.contains("> Deadline: 2026-12-07\n"), "{out}");
        // Clearing a date that is not there changes nothing.
        assert_eq!(
            set_or_confirm_date(&p, note, DateField::Deadline, None, None, at(), "Alex").unwrap(),
            note
        );
        assert_eq!(
            set_or_confirm_date(&p, "# x\n", DateField::Plan, None, None, at(), "Alex"),
            Err(TaskError::NotATask)
        );
    }

    #[test]
    fn status_on_a_note_without_status_has_no_arrow() {
        let p = profile();
        let (id, label) = first_state(&p, 0);
        let out = set_status(&p, "# Plain\n", &id, None, at(), "Alex").unwrap();
        assert!(
            out.starts_with(&format!(
                "---\nstatus: {}\n---\n# Plain\n",
                yaml_string(&label)
            )),
            "{out}"
        );
        assert!(out.contains(&format!("> Status: {label}\n")), "{out}");
    }

    #[test]
    fn dates_are_set_and_cleared_on_tasks_only() {
        let p = profile();
        let d = Date::new(2026, 12, 4).unwrap();
        let out = set_date(&p, TASK, DateField::Plan, Some(d)).unwrap();
        assert!(out.contains("work_date: 2026-12-04\n---"), "{out}");
        let out = set_date(&p, &out, DateField::Deadline, Some(d)).unwrap();
        assert_eq!(info(&p, &out).deadline.as_deref(), Some("2026-12-04"));
        let cleared = set_date(&p, &out, DateField::Plan, None).unwrap();
        assert!(!cleared.contains("work_date"));
        assert_eq!(set_date(&p, TASK, DateField::Plan, None).unwrap(), TASK);
        assert_eq!(
            set_date(&p, "# x\n", DateField::Plan, Some(d)),
            Err(TaskError::NotATask)
        );
    }

    #[test]
    fn selection_is_cleaned() {
        let note =
            "a\n- [ ] Call the plumber\n  about the leak\n> [!note] Hi\n> 1. Quoted task\n> more\n";
        assert_eq!(
            selection_text(note, 1, 2).unwrap(),
            "Call the plumber\n  about the leak"
        );
        assert_eq!(selection_text(note, 3, 5).unwrap(), "Quoted task\nmore");
        assert!(matches!(
            selection_text(note, 4, 9),
            Err(TaskError::BadLines { .. })
        ));
        assert_eq!(selection_text("\n\n", 0, 1), Err(TaskError::EmptySelection));
    }

    #[test]
    fn a_selection_that_would_break_the_note_is_refused() {
        let note = "---\ntype: note\n---\n# N\n\n> [!activity-message|human] A\n> One\n>\n> *14:05 · A · Add Bubble*\n\n> [!activity-message|human] A\n> Two\n>\n> *14:06 · A · Add Bubble*\n";
        let unsafe_at =
            |from, to| selection_text(note, from, to) == Err(TaskError::UnsafeSelection);
        // The frontmatter, a footer, and a run into the next bubble.
        assert!(unsafe_at(1, 1));
        assert!(unsafe_at(2, 3));
        assert!(unsafe_at(6, 8));
        assert!(unsafe_at(6, 11));
        // Inside one bubble, and from its header on, is fine.
        assert_eq!(selection_text(note, 6, 6).unwrap(), "One");
        assert_eq!(selection_text(note, 5, 7).unwrap(), "One");
        // The blank line before the footer stays.
        assert_eq!(
            replace_selection(note, 6, 7, "t"),
            note.replace("> One\n>\n> *14:05", "> [[t]]\n>\n> *14:05")
        );
    }

    #[test]
    fn task_goes_next_to_the_package_or_folder() {
        assert_eq!(task_parent("inbox/20261202-call/20261202-call.md"), "inbox");
        assert_eq!(task_parent("dossiers/house/house.md"), "dossiers/house");
        assert_eq!(task_parent("dossiers/house/notes.md"), "dossiers/house");
        assert_eq!(task_parent("root.md"), "");
    }

    fn from_house(source: &str, from: usize, title: Option<&str>) -> WriteSet {
        let files = ["dossiers/house/house.md"];
        from_note(
            &profile(),
            &FromNote {
                source_path: "dossiers/house/house.md",
                source,
                from,
                to: from,
                at: at(),
                author: "Alex",
                base: Some("/vault"),
                files: &files,
                title,
                owner: None,
            },
            |_| false,
        )
        .unwrap()
    }

    #[test]
    fn from_note_creates_a_linked_task() {
        let source = "# House\n\n- Fix the roof\n";
        let set = from_house(source, 2, None);
        let Change::Create { path, content } = &set.changes[0] else {
            panic!("{set:?}")
        };
        assert_eq!(
            path,
            "dossiers/house/20261202-fix-the-roof/20261202-fix-the-roof.md"
        );
        assert!(content.contains("type: task\n"), "{content}");
        assert!(content.contains("category: \"task\"\n"), "{content}");
        assert!(
            content.contains("source_note: \"[[house]]\"\n"),
            "{content}"
        );
        assert!(
            content.contains("source: \"Task from Note\"\n"),
            "{content}"
        );
        assert!(
            content.contains("> Fix the roof\n>\n> From [[house]]\n"),
            "{content}"
        );
        let Change::Replace { before, after, .. } = &set.changes[1] else {
            panic!("{set:?}")
        };
        assert_eq!(before, source);
        // The selection becomes a bare link, with its list mark.
        assert_eq!(after, "# House\n\n- [[20261202-fix-the-roof]]\n");
    }

    #[test]
    fn new_task_from_an_event_links_both_ways_and_passes_every_check() {
        let event = "dossiers/house/20261201-roof/20261201-roof.md";
        let source = "---\ntype: event\n---\n# Roof\n";
        let files = ["dossiers/house/house.md", event];
        let set = new_task(
            &profile(),
            &FromNote {
                source_path: event,
                source,
                from: 0,
                to: 0,
                at: at(),
                author: "Alex",
                base: Some("/vault"),
                files: &files,
                title: None,
                owner: None,
            },
            "  Call the roofer\nabout the leak  ",
            |_| false,
        )
        .unwrap();
        let Change::Create { path, content } = &set.changes[0] else {
            panic!("{set:?}")
        };
        // Next to the event's package, in the same dossier.
        assert_eq!(
            path,
            "dossiers/house/20261202-call-the-roofer/20261202-call-the-roofer.md"
        );
        assert!(content.contains("type: task\n"), "{content}");
        assert!(content.contains("source: \"New Task\"\n"), "{content}");
        assert!(
            content.contains("source_note: \"[[20261201-roof]]\"\n"),
            "{content}"
        );
        assert!(content.contains("> about the leak\n"), "{content}");
        let found = crate::rules::findings_for(&profile(), &[(path, content)], Some("/vault"));
        assert!(found.is_empty(), "{found:#?}\n{content}");
        let Change::Replace {
            path: at_path,
            before,
            after,
        } = &set.changes[1]
        else {
            panic!("{set:?}")
        };
        assert_eq!(at_path, event);
        assert_eq!(before, source);
        assert!(after.starts_with(source), "{after}");
        assert!(
            after.contains("> [[20261202-call-the-roofer]]\n"),
            "{after}"
        );
        assert!(after.contains(" · New Task*"), "{after}");
    }

    #[test]
    fn convert_turns_a_note_into_a_task_and_back_and_both_pass_every_check() {
        let p = profile();
        let capture = Capture {
            kind: Kind::Note,
            text: "Call the roofer",
            at: at(),
            author: "Alex",
            base: Some("/vault"),
            title: None,
            owner: Some("dossier"),
        };
        let Change::Create { path, content } =
            capture::plan_in(&p, &capture, "dossiers/house", "Quick Note", |_| false).unwrap()
        else {
            panic!()
        };
        let wiki = "---\ncategory: \"dossier\"\n---\n# House\n";
        let clean = |note: &str| {
            let files = [(path.as_str(), note), ("dossiers/house/house.md", wiki)];
            crate::rules::findings_for(&p, &files, Some("/vault"))
                .into_iter()
                .filter(|f| f.path == path)
                .collect::<Vec<_>>()
        };
        assert!(clean(&content).is_empty(), "{content}");

        let task = to_task(&p, &path, &content, Some("dossier"), at(), "Alex").unwrap();
        assert!(is_task(&task), "{task}");
        let label = p.task_label(&p.capture.task_state).unwrap();
        assert_eq!(
            frontmatter::get(&task, &p.tasks.field).as_deref(),
            Some(label)
        );
        assert!(
            task.contains("> Converted to task\n>\n> Status: "),
            "{task}"
        );
        assert!(task.contains(" · Convert*"), "{task}");
        assert!(clean(&task).is_empty(), "{task}\n{:#?}", clean(&task));
        assert_eq!(
            to_task(&p, &path, &task, None, at(), "Alex"),
            Err(TaskError::AlreadyATask)
        );

        let planned = set_date(&p, &task, DateField::Plan, Some(at().date)).unwrap();
        let note = to_note(&p, &path, &planned, at(), "Alex").unwrap();
        assert!(!is_task(&note), "{note}");
        assert_eq!(frontmatter::get(&note, &p.tasks.field), None);
        assert_eq!(frontmatter::get(&note, &p.tasks.plan_field), None);
        assert!(note.contains("> Status was: "), "{note}");
        assert!(note.contains("> Plan was: 2026-12-02"), "{note}");
        assert!(clean(&note).is_empty(), "{note}\n{:#?}", clean(&note));
        assert_eq!(
            to_note(&p, &path, &note, at(), "Alex"),
            Err(TaskError::NotATask)
        );
        assert_eq!(
            to_task(&p, "dossiers/house/house.md", wiki, None, at(), "Alex"),
            Err(TaskError::NotConvertible)
        );
    }

    #[test]
    fn new_task_needs_text() {
        let files = ["dossiers/house/house.md"];
        let input = FromNote {
            source_path: "dossiers/house/house.md",
            source: "# House\n",
            from: 0,
            to: 0,
            at: at(),
            author: "Alex",
            base: None,
            files: &files,
            title: None,
            owner: None,
        };
        assert_eq!(
            new_task(&profile(), &input, " \n ", |_| false),
            Err(TaskError::EmptySelection)
        );
    }

    #[test]
    fn task_from_a_wiki_follows_the_event_template_and_passes_every_check() {
        let source = "---\ntype: collection\ncategory: dossier\n---\n# House\n\nDeadline: 2026-12-08\nmore\n";
        let set = from_house(source, 6, Some("Book the window cleaner"));
        let Change::Create { path, content } = &set.changes[0] else {
            panic!("{set:?}")
        };
        assert_eq!(
            path,
            "dossiers/house/20261202-book-the-window-cleaner/20261202-book-the-window-cleaner.md"
        );
        assert!(
            content.contains("\n# Book the window cleaner\n"),
            "{content}"
        );
        assert!(
            content.contains("category: \"dossier-task\"\n"),
            "{content}"
        );
        assert!(
            content.contains("> - [[dossiers/house/house|Back]]\n"),
            "{content}"
        );
        // The selection stays in the first bubble, the status follows it.
        let first = content.find("> Deadline: 2026-12-08\n").expect(content);
        let status = content.find("> Status: 🔴 to-do\n").expect(content);
        assert!(first < status, "{content}");
        let found = crate::rules::findings_for(&profile(), &[(path, content)], Some("/vault"));
        assert!(found.is_empty(), "{found:#?}\n{content}");
        let Change::Replace { after, .. } = &set.changes[1] else {
            panic!("{set:?}")
        };
        assert!(
            after.ends_with("\n[[20261202-book-the-window-cleaner]]\nmore\n"),
            "{after}"
        );
        assert_eq!(
            suggested_title(source, 6, 7).as_deref(),
            Ok("Deadline: 2026-12-08")
        );
    }

    #[test]
    fn a_quoted_selection_keeps_its_callout() {
        let note = "a\n> [!note] Hi\n> - [ ] Call\n> more\nb\n";
        assert_eq!(
            replace_selection(note, 1, 3, "x"),
            "a\n> [!note] Hi\n> - [[x]]\nb\n"
        );
        assert_eq!(replace_selection("1. one", 0, 0, "x"), "1. [[x]]");
    }

    #[test]
    fn buckets_follow_the_dates() {
        let d = |s: &str| Some(Date::parse(s).unwrap());
        let today = Date::parse("2026-12-03").unwrap();
        assert_eq!(bucket(None, None, today), Bucket::Unplanned);
        assert_eq!(
            bucket(d("2026-12-10"), d("2026-12-02"), today),
            Bucket::Overdue
        );
        assert_eq!(bucket(None, d("2026-12-03"), today), Bucket::Today);
        assert_eq!(bucket(d("2026-11-30"), None, today), Bucket::Today);
        assert_eq!(
            bucket(d("2026-12-04"), d("2026-12-20"), today),
            Bucket::Scheduled
        );
        assert_eq!(bucket(None, d("2026-12-20"), today), Bucket::Scheduled);
        assert_eq!(
            bucket(d("2026-12-09"), d("2026-12-03"), today),
            Bucket::Today
        );
    }

    #[test]
    fn list_leaves_out_hidden_tasks() {
        let mut p = Profile::default();
        p.folders.templates = "system/templates".into();
        p.tasks.hide_paths = vec!["old/sources/".into()];
        p.tasks.hide_fields = vec!["owner=ai".into(), "external_items".into()];
        let today = Date::parse("2026-12-03").unwrap();
        let task =
            |extra: &str| format!("---\ntype: task\nstatus: \"🔴 to-do\"\n{extra}---\n\n# T\n");
        let notes = [
            ("a/keep.md", task("")),
            ("a/keep-other-owner.md", task("owner: me\n")),
            ("a/keep-empty-list.md", task("external_items: []\n")),
            ("a/ai.md", task("owner: ai\n")),
            ("a/linked.md", task("external_items:\n  - ADO-1\n")),
            ("a/.original/old.md", task("")),
            ("archive/x/old.md", task("")),
            ("system/templates/task.md", task("")),
            ("old/sources/x/x.md", task("")),
            ("old/sources-not/x.md", task("")),
        ];
        let listed = list(&p, notes.iter().map(|(a, b)| (*a, b.as_str())), today, true);
        let paths: Vec<&str> = listed.iter().map(|l| l.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "a/keep-empty-list.md",
                "a/keep-other-owner.md",
                "a/keep.md",
                "old/sources-not/x.md"
            ]
        );
    }

    #[test]
    fn a_template_in_the_system_folder_is_no_task() {
        // No `folders.templates`: `system/templates` still holds templates,
        // and the default and a profile's own system folder both count.
        let p = Profile::default();
        assert!(p.folders.templates.is_empty());
        let no = |_: &str| None;
        assert!(hidden(&p, "system/templates/work-task.md", no));
        assert!(hidden(&p, "system/templates/sub/t.md", no));
        assert!(!hidden(&p, "system/templates-old/t.md", no));
        assert!(!hidden(&p, "system/other/t.md", no));
        assert!(!hidden(&p, "inbox/templates/t.md", no));
        let mut own = Profile::default();
        own.folders.system = "/meta/".into();
        assert!(hidden(&own, "meta/templates/t.md", no));
        assert!(!hidden(&own, "system/templates/t.md", no));
    }

    #[test]
    fn list_leaves_out_closed_and_other_notes() {
        let p = Profile::default();
        let today = Date::parse("2026-12-03").unwrap();
        let notes = [
            (
                "a/later.md",
                "---\ntype: task\nstatus: \"🔴 to-do\"\nwork_date: 2026-12-09\n---\n\n# Later\n",
            ),
            (
                "a/none.md",
                "---\ntype: task\nstatus: \"🟣 backlog\"\n---\n\nNo heading\n",
            ),
            (
                "a/late.md",
                "---\ntype: task\nstatus: \"🔵 waiting\"\ndue: '2026-12-01'\n---\n\n# Late\n",
            ),
            (
                "a/now.md",
                "---\ntype: task\nstatus: \"🟠 in progress\"\nwork_date: 2026-12-03\n---\n\n# Now\n",
            ),
            (
                "a/done.md",
                "---\ntype: task\nstatus: \"🟢 done\"\n---\n\n# Done\n",
            ),
            (
                "a/wiki.md",
                "---\ntype: wiki\nstatus: \"🔴 to-do\"\n---\n\n# Wiki\n",
            ),
        ];
        let open = list(&p, notes, today, false);
        let paths: Vec<_> = open.iter().map(|l| l.path.as_str()).collect();
        assert_eq!(paths, ["a/late.md", "a/now.md", "a/later.md", "a/none.md"]);
        assert_eq!(open[0].bucket, Some(Bucket::Overdue));
        assert_eq!(open[0].deadline.as_deref(), Some("2026-12-01"));
        assert_eq!(open[1].state.as_deref(), Some("in-progress"));
        assert_eq!(open[3].title, "none");
        let all = list(&p, notes, today, true);
        let done = all.last().unwrap();
        assert_eq!(
            (done.path.as_str(), done.closed, done.bucket),
            ("a/done.md", true, None)
        );
    }

    #[test]
    fn closed_comes_from_the_profile() {
        let p = Profile::from_toml(
            "[tasks]\nstates = [{ id = \"open\", label = \"open\" }, { id = \"shut\", label = \"shut\", closed = true }]\n",
        )
        .unwrap();
        let today = Date::parse("2026-12-03").unwrap();
        let notes = [
            ("x.md", "---\ntype: task\nstatus: shut\n---\n"),
            ("y.md", "---\ntype: task\nstatus: done\n---\n"),
        ];
        let open = list(&p, notes, today, false);
        assert_eq!(open.len(), 1);
        assert_eq!(
            (open[0].path.as_str(), open[0].state.as_deref()),
            ("y.md", None)
        );
    }

    #[test]
    fn list_sorts_within_a_bucket_and_keeps_odd_dates() {
        let p = Profile::default();
        let today = Date::parse("2026-12-03").unwrap();
        let t = |dates: &str| format!("---\ntype: task\nstatus: \"🔴 to-do\"\n{dates}---\n");
        let (a, b, c, d, e) = (
            t("due: 2026-12-02\n"),
            t("due: 2026-11-01\nwork_date: 2026-12-20\n"),
            t("work_date: 2026-12-20\n"),
            t("work_date: 2026-12-05\n"),
            t("due: 2026-12-01T09:00\n"),
        );
        let notes = [
            ("a.md", a.as_str()),
            ("b.md", b.as_str()),
            ("c.md", c.as_str()),
            ("d.md", d.as_str()),
            ("e.md", e.as_str()),
        ];
        let out = list(&p, notes, today, false);
        let rows: Vec<_> = out
            .iter()
            .map(|l| (l.path.as_str(), l.bucket.unwrap()))
            .collect();
        assert_eq!(
            rows,
            [
                ("b.md", Bucket::Overdue),
                ("a.md", Bucket::Overdue),
                ("d.md", Bucket::Scheduled),
                ("c.md", Bucket::Scheduled),
                ("e.md", Bucket::Unplanned),
            ]
        );
        assert_eq!(out[4].deadline.as_deref(), Some("2026-12-01T09:00"));
    }

    #[test]
    fn wait_sets_waiting_and_plans_three_days_ahead() {
        let p = profile();
        let friday = Date::parse("2026-12-04").unwrap();
        let out = wait(&p, TASK, friday, Some("Mail sent"), at(), "Alex").unwrap();
        assert_eq!(
            frontmatter::get(&out, "status").as_deref(),
            Some("🔵 waiting")
        );
        assert_eq!(
            frontmatter::get(&out, "work_date").as_deref(),
            Some("2026-12-07")
        );
        assert!(
            out.contains("Status: 🔴 to-do → 🔵 waiting\n>\n> Mail sent\n"),
            "{out}"
        );
        assert!(out.contains("Plan: 2026-12-07"), "{out}");
        assert!(matches!(
            wait(&p, "---\ntype: note\n---\n", friday, None, at(), "Alex"),
            Err(TaskError::NotATask)
        ));
    }

    #[test]
    fn wait_uses_the_profile_days_and_refuses_an_unknown_state() {
        let mut p = profile();
        p.tasks.waiting_days = 2;
        let friday = Date::parse("2026-12-04").unwrap();
        let out = wait(&p, TASK, friday, None, at(), "Alex").unwrap();
        assert_eq!(
            frontmatter::get(&out, "work_date").as_deref(),
            Some("2026-12-06")
        );
        p.tasks.workdays = true;
        let out = wait(&p, TASK, friday, None, at(), "Alex").unwrap();
        assert_eq!(
            frontmatter::get(&out, "work_date").as_deref(),
            Some("2026-12-08")
        );
        let monday = Date::parse("2026-12-07").unwrap();
        p.tasks.waiting_state = "parked".into();
        assert!(matches!(
            wait(&p, TASK, monday, None, at(), "Alex"),
            Err(TaskError::UnknownState(_))
        ));
    }

    #[test]
    fn shifts_and_review_groups() {
        let p = profile();
        let d = |t: &str| Date::parse(t).unwrap();
        let friday = d("2026-12-04");
        assert_eq!(shift_date(&p, Shift::Today, friday), friday);
        assert_eq!(shift_date(&p, Shift::NextWorkday, friday), d("2026-12-07"));
        assert_eq!(shift_date(&p, Shift::NextMonday, friday), d("2026-12-07"));
        assert_eq!(shift_date(&p, Shift::Wait, friday), d("2026-12-07"));
        assert_eq!(shift_date(&p, Shift::Days(1), friday), d("2026-12-05"));
        assert_eq!(shift_date(&p, Shift::Days(3), friday), d("2026-12-07"));
        assert_eq!(shift_date(&p, Shift::Weekend, friday), d("2026-12-05"));
        assert_eq!(
            shift_date(&p, Shift::Weekend, d("2026-12-05")),
            d("2026-12-12")
        );
        assert_eq!(
            shift_date(&p, Shift::Weekend, d("2026-12-06")),
            d("2026-12-12")
        );
        assert_eq!(shift_date(&p, Shift::NextWeek, friday), d("2026-12-11"));
        let mut w = profile();
        w.tasks.workdays = true;
        assert_eq!(shift_date(&w, Shift::Days(1), friday), d("2026-12-07"));
        assert_eq!(shift_date(&w, Shift::Wait, friday), d("2026-12-09"));
        assert_eq!(Shift::parse("+3"), Some(Shift::Days(3)));
        assert_eq!(Shift::parse("tomorrow"), Some(Shift::Days(1)));
        assert_eq!(Shift::parse("+0"), None);
        assert_eq!(Shift::parse("+9999"), None);
        assert_eq!(Shift::parse("next-monday"), Some(Shift::NextMonday));
        assert_eq!(Shift::parse("monday"), None);
        let today = d("2026-12-07");
        assert_eq!(review(None, true, today), Some(Review::Incomplete));
        assert_eq!(
            review(Some(d("2026-12-09")), false, today),
            Some(Review::Incomplete)
        );
        assert_eq!(
            review(Some(d("2026-12-01")), true, today),
            Some(Review::Overdue)
        );
        assert_eq!(review(Some(today), true, today), Some(Review::Today));
        assert_eq!(review(Some(d("2026-12-08")), true, today), None);
    }

    #[test]
    fn a_folder_note_inside_an_event_package_gives_no_owner_category() {
        let source = "---\ncategory: \"dossier\"\n---\n# Kitchen\n\n- Order tiles\n";
        let category = |path: &str| {
            let files = [path];
            let set = from_note(
                &profile(),
                &FromNote {
                    source_path: path,
                    source,
                    from: 5,
                    to: 5,
                    at: at(),
                    author: "Alex",
                    base: Some("/vault"),
                    files: &files,
                    title: None,
                    owner: None,
                },
                |_| false,
            )
            .unwrap();
            let Change::Create { content, .. } = &set.changes[0] else {
                panic!("{set:?}")
            };
            frontmatter::get(content, "category").unwrap()
        };
        assert_eq!(category("dossiers/kitchen/kitchen.md"), "dossier-task");
        assert_eq!(
            category("dossiers/house/20261129-interior/16-kitchen/16-kitchen.md"),
            "task"
        );
    }
}
