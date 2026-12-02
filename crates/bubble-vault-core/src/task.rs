//! Task actions on one note: status, plan, today, deadline and Task from
//! Note. Every action edits only the lines it needs.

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
/// Source label on a task made from a selection, and on the bubble in the
/// note it came from.
pub const FROM_NOTE_SOURCE: &str = "Task from Note";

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
            Self::BadLines { from, to, lines } => write!(
                f,
                "lines {}-{} are outside the note, which has {lines} lines",
                from + 1,
                to + 1
            ),
            Self::Capture(e) => e.fmt(f),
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
        speaker: Speaker::Human,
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

/// Set a task date like [`set_date`], but when the date is the one the task
/// already has, reconfirm it: a bubble says the date stays (with the
/// reason), and only an `updated` field in the frontmatter changes.
pub fn set_or_confirm_date(
    profile: &Profile,
    note: &str,
    field: DateField,
    date: Option<Date>,
    reason: Option<&str>,
    at: DateTime,
    author: &str,
) -> Result<String, TaskError> {
    let Some(date) = date else {
        return set_date(profile, note, field, None);
    };
    if !is_task(note) {
        return Err(TaskError::NotATask);
    }
    let value = date.to_string();
    // `get` drops quotes, so `due: '2026-12-05'` counts as the same date.
    let current = frontmatter::get(note, field.key(profile));
    if current.as_deref().map(str::trim) != Some(value.as_str()) {
        return set_date(profile, note, field, Some(date));
    }
    let name = match field {
        DateField::Plan => "Plan",
        DateField::Deadline => "Deadline",
    };
    let after = touch_updated(note, at)?;
    log(
        profile,
        &after,
        format!("{name} stays {value}"),
        reason,
        at,
        author,
    )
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
}

/// Plan a new task package from selected lines, linked both ways: the task
/// says where it came from, the note gets a bubble with a link to the task.
pub fn from_note(
    profile: &Profile,
    input: &FromNote<'_>,
    taken: impl Fn(&str) -> bool,
) -> Result<WriteSet, TaskError> {
    let selection = selection_text(input.source, input.from, input.to)?;
    let back = link_to(input.files, input.source_path);
    let text = format!("{selection}\n\nFrom [[{back}]]");
    let capture = Capture {
        kind: Kind::Task,
        text: &text,
        at: input.at,
        author: input.author,
        base: input.base,
    };
    let parent = task_parent(input.source_path);
    let create = capture::plan_in(profile, &capture, &parent, FROM_NOTE_SOURCE, taken)
        .map_err(TaskError::Capture)?;
    let task_path = create.target().to_string();
    let mut files = input.files.to_vec();
    files.push(&task_path);
    let link = link_to(&files, &task_path);
    let bubble = Bubble {
        at: input.at,
        speaker: Speaker::Human,
        author: input.author,
        source: FROM_NOTE_SOURCE,
        text: &format!("Task created: [[{link}]]"),
    };
    let after = add_bubble(profile, input.source, &bubble).map_err(TaskError::Activity)?;
    Ok(WriteSet {
        changes: vec![
            create,
            Change::Replace {
                path: input.source_path.to_string(),
                before: input.source.to_string(),
                after,
            },
        ],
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
        // A different date or a clear behaves as before: no bubble.
        let other = Date::new(2026, 12, 6).unwrap();
        assert_eq!(
            set_or_confirm_date(&p, note, DateField::Plan, Some(other), None, at(), "Alex"),
            set_date(&p, note, DateField::Plan, Some(other))
        );
        assert_eq!(
            set_or_confirm_date(&p, note, DateField::Plan, None, None, at(), "Alex"),
            set_date(&p, note, DateField::Plan, None)
        );
        assert_eq!(
            set_or_confirm_date(&p, "# x\n", DateField::Plan, Some(d), None, at(), "Alex"),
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
    fn task_goes_next_to_the_package_or_folder() {
        assert_eq!(task_parent("inbox/20261202-call/20261202-call.md"), "inbox");
        assert_eq!(task_parent("dossiers/house/house.md"), "dossiers/house");
        assert_eq!(task_parent("dossiers/house/notes.md"), "dossiers/house");
        assert_eq!(task_parent("root.md"), "");
    }

    #[test]
    fn from_note_creates_a_linked_task() {
        let p = profile();
        let source = "# House\n\n- Fix the roof\n";
        let files = ["dossiers/house/house.md"];
        let set = from_note(
            &p,
            &FromNote {
                source_path: "dossiers/house/house.md",
                source,
                from: 2,
                to: 2,
                at: at(),
                author: "Alex",
                base: None,
                files: &files,
            },
            |_| false,
        )
        .unwrap();
        let Change::Create { path, content } = &set.changes[0] else {
            panic!("{set:?}")
        };
        assert_eq!(
            path,
            "dossiers/house/20261202-fix-the-roof/20261202-fix-the-roof.md"
        );
        assert!(content.contains("type: task\n"), "{content}");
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
        assert!(
            after.contains("> Task created: [[20261202-fix-the-roof]]\n"),
            "{after}"
        );
    }
}
