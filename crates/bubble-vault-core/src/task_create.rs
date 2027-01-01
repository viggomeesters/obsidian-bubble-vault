//! `bvault task create`: one complete task from a compact text. The note
//! itself comes from the same planner as a Quick Task ([`crate::capture`]);
//! this module reads the input, checks it against the profile, picks the
//! next id and looks for tasks that are much alike.

use std::collections::{BTreeMap, BTreeSet};

use crate::activity::{Bubble, Speaker, add_bubble};
use crate::capture::{self, Capture, Extra, Kind};
use crate::date::{Date, DateTime};
use crate::find::{is_common, words};
use crate::frontmatter;
use crate::links::{Fences, link_to};
use crate::profile::{Locale, Profile};
use crate::raw::{self, IdPattern};
use crate::route::owner_folders;
use crate::rules::schema::{self, scalar_text};
use crate::rules::{Entry, EntryKind, Snapshot};
use crate::slug::slugify;
use crate::task::{self, STATUS_SOURCE, Shift, shift_date};
use crate::template;
use crate::writeset::Change;

/// Source label on the bubble with the task's description, and the
/// frontmatter `source` of a task without one.
pub const CREATE_SOURCE: &str = "Task create";
/// Source label on the bubble with the user's own words.
pub const REQUEST_SOURCE: &str = "Request";

/// The fields of the input. The first name is the one in
/// `tasks.create.required`, messages and JSON; the others are accepted too.
const FIELDS: [(&str, &[&str]); 14] = [
    ("title", &["titel"]),
    ("dossier", &["into"]),
    ("kind", &["soort"]),
    ("priority", &["prioriteit"]),
    ("assignee", &["uitvoerder"]),
    ("search", &["zoek", "zoektermen"]),
    ("request", &["vraag"]),
    ("source", &["bron"]),
    ("done_when", &["klaar als"]),
    ("plan", &["plandatum"]),
    ("deadline", &["uiterlijk"]),
    ("deadline_reason", &["deadline reden", "reden deadline"]),
    ("depends_on", &["hangt af van"]),
    ("description", &["toelichting"]),
];

/// Fields that keep their line breaks; the others are folded to one line.
const MULTILINE: [&str; 2] = ["request", "done_when"];

/// True for a name `tasks.create.required` may hold.
pub fn is_field(name: &str) -> bool {
    FIELDS.iter().any(|(field, _)| *field == name)
}

/// The field a header key names: case does not matter, and a space, `_`
/// and `-` are the same.
fn field_of(key: &str) -> Option<&'static str> {
    let key = key.trim().to_lowercase().replace(['_', '-'], " ");
    FIELDS
        .iter()
        .find(|(name, others)| name.replace('_', " ") == key || others.contains(&key.as_str()))
        .map(|(name, _)| *name)
}

/// How a field is written in the input and in messages.
fn shown(field: &str) -> String {
    field.replace('_', " ")
}

/// The input, by field name; only fields with a value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Input(BTreeMap<&'static str, String>);

impl Input {
    pub fn get(&self, field: &str) -> Option<&str> {
        self.0.get(field).map(String::as_str)
    }
}

/// Read the input: `field: value` lines, a blank line, then free Markdown
/// (the description). An indented line goes on with the field above it. In
/// `request` and `done when` the line breaks stay and a blank line may sit
/// between indented lines. Returns every problem with what could be read.
pub fn parse(text: &str) -> (Input, Vec<String>) {
    let text = text
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let lines: Vec<&str> = text.lines().collect();
    let mut errors = Vec::new();
    let mut raw: Vec<(&'static str, Vec<&str>)> = Vec::new();
    // Whether an indented line goes on with the last field (not after a
    // line that was refused).
    let mut open = false;
    let mut at = lines
        .iter()
        .position(|l| !l.trim().is_empty())
        .unwrap_or(lines.len());
    while at < lines.len() {
        let line = lines[at];
        if line.trim().is_empty() {
            let next = lines[at..].iter().position(|l| !l.trim().is_empty());
            let goes_on = open
                && raw.last().is_some_and(|(f, _)| MULTILINE.contains(f))
                && next.is_some_and(|n| lines[at + n].starts_with([' ', '\t']));
            if !goes_on {
                break;
            }
            if let Some((_, values)) = raw.last_mut() {
                values.push("");
            }
        } else if line.starts_with([' ', '\t']) {
            if let Some((_, values)) = raw.last_mut().filter(|_| open) {
                values.push(line);
            } else if raw.is_empty() && errors.is_empty() {
                errors.push(format!("line {} is not `field: value`", at + 1));
            }
        } else {
            open = false;
            match line.split_once(':').map(|(k, v)| (field_of(k), k, v)) {
                Some((Some(field), _, value)) => {
                    open = true;
                    if raw.iter().any(|(f, _)| *f == field) {
                        errors.push(format!("{} is given twice", shown(field)));
                    }
                    // `|` is YAML's way to say "the text follows".
                    let value = value.trim();
                    raw.push((field, vec![if value == "|" { "" } else { value }]));
                }
                Some((None, key, _)) => errors.push(format!(
                    "unknown field {:?} on line {}; use {}",
                    key.trim(),
                    at + 1,
                    FIELDS.map(|(name, _)| shown(name)).join(", ")
                )),
                None => errors.push(format!(
                    "line {} is not `field: value` (indent a line that goes on, and put a blank line before the description)",
                    at + 1
                )),
            }
        }
        at += 1;
    }
    let mut input = Input::default();
    for (field, values) in raw {
        let value = if MULTILINE.contains(&field) {
            dedent(&values)
        } else {
            let parts: Vec<&str> = values.iter().map(|v| v.trim()).collect();
            parts.join(" ").trim().to_string()
        };
        if !value.is_empty() {
            input.0.entry(field).or_insert(value);
        }
    }
    let body = lines[at.min(lines.len())..].join("\n");
    let body = body.trim_matches('\n').trim_end();
    if !body.trim().is_empty() {
        if input.0.contains_key("description") {
            errors.push("description is given twice: as a field and below the blank line".into());
        }
        input
            .0
            .entry("description")
            .or_insert_with(|| body.to_string());
    }
    (input, errors)
}

/// The first value and its continuation lines, without the indent those
/// lines share.
fn dedent(values: &[&str]) -> String {
    let indent = |l: &str| l.len() - l.trim_start_matches([' ', '\t']).len();
    let shared = values[1..]
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| indent(l))
        .min()
        .unwrap_or(0);
    let mut out = vec![values[0]];
    out.extend(
        values[1..]
            .iter()
            .map(|l| l.get(shared..).unwrap_or("").trim_end()),
    );
    out.join("\n").trim_matches('\n').trim_end().to_string()
}

/// A task in the vault that looks like the new one.
#[derive(Debug, Clone, PartialEq)]
pub struct Match {
    pub path: String,
    pub id: Option<String>,
    pub title: String,
    pub status: Option<String>,
    pub closed: bool,
    /// The dossier or contact wiki it is in; `None` for the inbox.
    pub owner: Option<String>,
    /// How much of the titles' weight is shared, 0 to 1.
    pub score: f64,
}

/// The tasks that look like the new one, best first, a few of each.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Similar {
    /// Probably the same task.
    pub duplicates: Vec<Match>,
    /// About the same subject.
    pub related: Vec<Match>,
}

/// Shared title weight from which a task is probably the same.
const DUPLICATE: f64 = 0.6;
/// Shared title weight from which a task is related.
const RELATED: f64 = 0.4;
/// Matches shown per list.
const SHOWN: usize = 4;

/// Words that say nothing about what a task is about, besides the common
/// words of both languages.
const FILLER: [&str; 17] = [
    "maken",
    "nieuw",
    "nieuwe",
    "regelen",
    "controleren",
    "aanzetten",
    "uitzoeken",
    "taak",
    "ten",
    "ter",
    "met",
    "new",
    "make",
    "check",
    "task",
    "arrange",
    "after",
];

/// The words of a title that count for a comparison.
fn title_words(title: &str) -> BTreeSet<String> {
    words(title)
        .into_iter()
        .filter(|w| {
            w.chars().any(|c| c.is_ascii_digit())
                || (w.chars().count() >= 3 && !is_common(w) && !FILLER.contains(&w.as_str()))
        })
        .collect()
}

/// True when a word in `text` starts with `term` (both folded to words
/// joined by spaces), so `bike` finds `bikes`; a term under four letters
/// has to be the whole word.
fn holds(text: &str, term: &str) -> bool {
    let end = if term.chars().count() >= 4 { "" } else { " " };
    format!(" {text} ").contains(&format!(" {term}{end}"))
}

/// The task notes that count: every one the rules read, closed ones
/// included, except templates.
fn tasks<'a>(profile: &Profile, notes: &'a [(String, String)]) -> Vec<(&'a str, &'a str)> {
    notes
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .filter(|(p, t)| task::is_task(t) && !task::left_out(profile, p))
        .collect()
}

/// The task's own title: its first heading that is no status line of an
/// old capture (`# Status · 🔴 to-do`), else its file name.
fn title_of(path: &str, text: &str) -> String {
    let body = frontmatter::body(text).unwrap_or(text);
    body.lines()
        .filter_map(|l| l.strip_prefix("# ").map(str::trim))
        .find(|t| !t.is_empty() && !t.starts_with("Status ·"))
        .map(str::to_string)
        .unwrap_or_else(|| {
            let name = path.rsplit('/').next().unwrap_or(path);
            let name = name.strip_suffix(".md").unwrap_or(name);
            match name.split_once('-') {
                Some((date, rest)) if date.len() == 8 && date.parse::<u32>().is_ok() => rest,
                _ => name,
            }
            .replace('-', " ")
        })
}

/// Compare a new title and search terms with every task. A word few titles
/// have weighs more than a common one; the score is the weight both titles
/// share against the lighter of the two. A search term counts for open
/// tasks only: in the title it is a duplicate, in the text it is related.
pub fn similar(
    profile: &Profile,
    notes: &[(String, String)],
    title: &str,
    terms: &[String],
) -> Similar {
    let all: Vec<_> = tasks(profile, notes)
        .into_iter()
        .map(|(path, text)| {
            let title = title_of(path, text);
            let words = title_words(&title);
            (path, text, title, words)
        })
        .collect();
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, _, _, words) in &all {
        for w in words {
            *count.entry(w).or_default() += 1;
        }
    }
    let weight = |words: &mut dyn Iterator<Item = &String>| -> f64 {
        words
            .map(|w| {
                let seen = count.get(w.as_str()).copied().unwrap_or(0).max(1);
                ((all.len() + 1) as f64 / seen as f64).ln()
            })
            .sum()
    };
    let new = title_words(title);
    let same = title.trim().to_lowercase();
    let terms: Vec<String> = terms
        .iter()
        .map(|t| words(t).join(" "))
        .filter(|t| !t.is_empty())
        .collect();
    let mut out = Similar::default();
    for (path, text, title, own) in &all {
        let shared = new.intersection(own).count();
        let score = if title.to_lowercase() == same {
            1.0
        } else if shared >= 2 || (shared == 1 && new == *own) {
            weight(&mut new.intersection(own))
                / weight(&mut new.iter())
                    .min(weight(&mut own.iter()))
                    .max(1e-9)
        } else {
            0.0
        };
        let info = task::info(profile, text);
        let closed = task::is_closed(profile, info.state.as_deref());
        let found = |text: &str| {
            let text = words(text).join(" ");
            terms.iter().any(|t| holds(&text, t))
        };
        // Inside a word (`bike` in `motorbike`) is a hint, no more.
        let inside = |text: &str| {
            let text = words(text).join(" ");
            terms
                .iter()
                .any(|t| t.chars().count() >= 4 && text.contains(t.as_str()))
        };
        let list = if score >= DUPLICATE || (!closed && found(title)) {
            &mut out.duplicates
        } else if score >= RELATED
            || (!closed && !terms.is_empty() && (found(text) || inside(text)))
        {
            &mut out.related
        } else {
            continue;
        };
        list.push(Match {
            path: path.to_string(),
            id: frontmatter::get(text, "id"),
            title: title.clone(),
            status: info.status,
            closed,
            owner: capture::owner(profile, path),
            score: (score * 100.0).round() / 100.0,
        });
    }
    for list in [&mut out.duplicates, &mut out.related] {
        list.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then(a.closed.cmp(&b.closed))
                .then_with(|| a.path.cmp(&b.path))
        });
        list.truncate(SHOWN);
    }
    out
}

/// Longest package name after the date, unless the first word is longer.
const NAME_MAX: usize = 48;

/// The title as a package name: cut at a whole word, and then not ending
/// in an article, conjunction or other small word.
pub fn short_name(title: &str) -> Option<String> {
    let slug = slugify(title)?;
    if slug.len() <= NAME_MAX {
        return Some(slug);
    }
    let mut parts: Vec<&str> = slug.split('-').collect();
    while parts.len() > 1 && parts.join("-").len() > NAME_MAX {
        parts.pop();
    }
    while parts.len() > 1
        && parts
            .last()
            .is_some_and(|w| is_common(w) || ["met", "ten", "ter", "after"].contains(w))
    {
        parts.pop();
    }
    Some(parts.join("-"))
}

/// What a create works with.
pub struct Request<'a> {
    pub input: &'a Input,
    /// Problems found while reading the input; reported with the rest.
    pub errors: Vec<String>,
    /// Who writes the task. The profile's author is a person, anyone else
    /// an agent. The `request` is always the profile author's.
    pub author: &'a str,
    pub at: DateTime,
    pub today: Date,
    /// Every note in the vault, ignored folders included (for the ids).
    pub notes: &'a [(String, String)],
    pub entries: &'a [Entry],
    /// The vault's folder on disk, for the Finder button.
    pub base: Option<&'a str>,
}

/// A task ready to write.
#[derive(Debug, Clone, PartialEq)]
pub struct Planned {
    pub change: Change,
    pub path: String,
    pub id: Option<String>,
    pub title: String,
    pub owner: Option<String>,
    pub plan: Option<Date>,
    pub deadline: Option<Date>,
    pub similar: Similar,
}

/// Plan the task, or list everything that is wrong with the input.
pub fn plan(
    profile: &Profile,
    mut request: Request<'_>,
    taken: impl Fn(&str) -> bool,
) -> Result<Planned, Vec<String>> {
    let input = request.input;
    let create = &profile.tasks.create;
    let mut errors = std::mem::take(&mut request.errors);
    errors.extend(profile.tasks.validate_create().err());
    let title = input
        .get("title")
        .map(|t| t.trim_start_matches('#').trim())
        .unwrap_or("");

    // Which fields are needed. A reason belongs to a deadline, so it is
    // only missing when there is one.
    let has = |field: &str| input.get(field).is_some();
    let required = std::iter::once("title").chain(
        create
            .required
            .iter()
            .map(String::as_str)
            .filter(|r| *r != "title"),
    );
    for entry in required {
        let options: Vec<&str> = entry.split('|').map(str::trim).collect();
        let waived = entry == "deadline_reason" && !has("deadline");
        if !waived && !options.iter().any(|f| has(f)) {
            let names: Vec<String> = options.iter().map(|f| shown(f)).collect();
            errors.push(format!("{} is missing", names.join(" or ")));
        }
    }
    if has("title") && title.is_empty() {
        errors.push("title has no text".into());
    }
    if has("deadline_reason") && !has("deadline") {
        errors.push("deadline reason is given without a deadline".into());
    }
    for (field, value) in &input.0 {
        if value
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
        {
            errors.push(format!("{} holds a control character", shown(field)));
        }
        let mut fences = Fences::default();
        for line in value.lines() {
            fences.is_code(line);
        }
        if fences.is_open() {
            errors.push(format!(
                "{} has a code block that is not closed",
                shown(field)
            ));
        }
    }
    let mut date = |field: &str| -> Option<Date> {
        let text = input.get(field)?;
        let date = match Shift::parse(text) {
            Some(shift) => Some(shift_date(profile, shift, request.today)),
            None => Date::parse(text).ok(),
        };
        if date.is_none() {
            errors.push(format!(
                "{} {text:?} is not a date; use YYYY-MM-DD, today, tomorrow, +N or next-monday",
                shown(field)
            ));
        }
        date
    };
    let plan_date = date("plan");
    let deadline = date("deadline");

    let owner = match input
        .get("dossier")
        .map(|d| find_owner(profile, &request, d))
    {
        None => None,
        Some(Ok(owner)) => owner,
        Some(Err(e)) => {
            errors.push(e);
            None
        }
    };
    let wiki = owner.as_deref().and_then(|folder| {
        let name = folder.rsplit('/').next().unwrap_or(folder);
        let note = format!("{folder}/{name}.md");
        request
            .notes
            .iter()
            .find(|(p, _)| *p == note)
            .map(|(_, text)| text.as_str())
    });
    let files: Vec<&str> = request
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .map(|e| e.path.as_str())
        .collect();

    let mut depends = Vec::new();
    // An archived task in an ignored folder is still a task to refer to.
    let own: Vec<(&str, &str)> = request
        .notes
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .filter(|(_, t)| task::is_task(t))
        .collect();
    for id in input
        .get("depends_on")
        .unwrap_or("")
        .split([',', ' '])
        .filter(|id| !id.is_empty())
    {
        match raw::resolve(id, own.iter().copied()).first() {
            Some(path) => depends.push(format!("{id} [[{}]]", link_to(&files, path))),
            None => errors.push(format!("depends on {id}: no task has that id")),
        }
    }

    let id = match next_id(profile, request.notes, owner.as_deref(), wiki) {
        Ok(id) => id,
        Err(e) => {
            errors.push(e);
            None
        }
    };

    // The frontmatter, with the same lines whether or not it will be
    // written, so the schema reports its problems along with the others.
    let assignee = input.get("assignee").and_then(|given| {
        if create.assignee_values.is_empty() {
            return Some(given);
        }
        create
            .assignee_values
            .iter()
            .find(|(name, _)| name.to_lowercase() == given.to_lowercase())
            .map(|(_, value)| value.as_str())
    });
    let plan_text = plan_date.map(|d| d.to_string());
    let deadline_text = deadline.map(|d| d.to_string());
    let extra: Vec<String> = [
        ("id", id.as_deref()),
        (create.kind_field.as_str(), input.get("kind")),
        (create.priority_field.as_str(), input.get("priority")),
        (create.assignee_field.as_str(), assignee),
        (profile.tasks.plan_field.as_str(), plan_text.as_deref()),
        (
            profile.tasks.deadline_field.as_str(),
            deadline_text.as_deref(),
        ),
    ]
    .into_iter()
    .filter_map(|(key, value)| {
        let value = value?;
        let rendered = if Date::parse(value).is_ok() {
            value.to_string()
        } else {
            scalar_text(value)
        };
        Some(format!("{key}: {rendered}"))
    })
    .collect();

    let category = wiki.and_then(|text| frontmatter::get(text, "category"));
    let name = short_name(title);
    let capture = Capture {
        kind: Kind::Task,
        text: "",
        at: request.at,
        author: request.author,
        base: request.base,
        title: Some(title),
        owner: category.as_deref(),
    };
    let header = capture::plan_with(
        profile,
        &capture,
        owner.as_deref().unwrap_or(&profile.folders.inbox),
        input.get("source").unwrap_or(CREATE_SOURCE),
        &Extra {
            frontmatter: &extra,
            slug: name.as_deref(),
            heading: Some(title).filter(|t| !t.is_empty()),
            no_bubble: true,
            ..Extra::default()
        },
        taken,
    );
    let (path, mut content) = match header {
        Ok(Change::Create { path, content }) => (path, content),
        Ok(_) => unreachable!("a capture plans one Create"),
        Err(e) => {
            errors.push(e.to_string());
            return Err(errors);
        }
    };
    let (filled, schema) = apply_schema(profile, &path, content, request.today, |f| {
        // A field reported as missing above is not reported again.
        [
            (&create.kind_field, "kind"),
            (&create.priority_field, "priority"),
            (&create.assignee_field, "assignee"),
            (&profile.tasks.plan_field, "plan"),
            (&profile.tasks.deadline_field, "deadline"),
        ]
        .iter()
        .any(|(key, name)| *key == f && create.required.iter().any(|r| r == name) && !has(name))
    });
    content = filled;
    errors.extend(schema);

    if owner.is_some() {
        let package = path.rsplit_once('/').map_or("", |(d, _)| d);
        let link = template::owner_link(profile, package, Some(&files));
        content = crate::move_note::set_event_owner(&content, &link, None);
    }
    let description = describe(profile, input, id.as_deref(), deadline, &depends);
    let status = task::info(profile, &content).status.unwrap_or_default();
    let status = format!("Status: {status}");
    let speaker = Speaker::of(profile, request.author);
    let bubbles = [
        (
            Speaker::Human,
            profile.author.as_str(),
            REQUEST_SOURCE,
            input.get("request").unwrap_or(""),
        ),
        (speaker, request.author, CREATE_SOURCE, &description),
        (speaker, request.author, STATUS_SOURCE, &status),
    ];
    for (speaker, author, source, text) in bubbles {
        if text.is_empty() {
            continue;
        }
        let bubble = Bubble {
            at: request.at,
            speaker,
            author,
            source,
            text,
        };
        match add_bubble(profile, &content, &bubble) {
            Ok(next) => content = next,
            Err(e) if errors.contains(&e.to_string()) => {}
            Err(e) => errors.push(e.to_string()),
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let terms: Vec<String> = input
        .get("search")
        .unwrap_or("")
        .split(',')
        .map(str::to_string)
        .collect();
    Ok(Planned {
        change: Change::Create {
            path: path.clone(),
            content,
        },
        path,
        id,
        title: title.to_string(),
        owner,
        plan: plan_date,
        deadline,
        similar: similar(profile, request.notes, title, &terms),
    })
}

/// The owner folder `given` names: a folder name, a path, the wiki note or
/// a link to it; `Ok(None)` for the inbox.
fn find_owner(
    profile: &Profile,
    request: &Request<'_>,
    given: &str,
) -> Result<Option<String>, String> {
    let name = given
        .trim_start_matches("[[")
        .trim_end_matches("]]")
        // A link's label or heading.
        .split(['|', '#'])
        .next()
        .unwrap_or("")
        .trim()
        .trim_start_matches("./")
        .trim_matches('/');
    let name = match name.strip_suffix(".md") {
        Some(note) => note.rsplit_once('/').map_or(note, |(folder, _)| folder),
        None => name,
    };
    if name.eq_ignore_ascii_case("inbox") || name == profile.folders.inbox.trim_matches('/') {
        return Ok(None);
    }
    let last = |f: &str| f.rsplit('/').next().unwrap_or(f).to_string();
    let owners = owner_folders(profile, request.entries);
    // `dossiers/bikes/bikes` is how a link names the wiki note.
    let name = match name.rsplit_once('/') {
        Some((folder, note)) if last(folder) == note && !owners.iter().any(|f| f == name) => folder,
        _ => name,
    };
    let slug = slugify(name).unwrap_or_default();
    let found: Vec<&String> = owners
        .iter()
        .filter(|f| *f == name || (!name.contains('/') && (last(f) == name || last(f) == slug)))
        .collect();
    match found.as_slice() {
        [one] => Ok(Some((*one).clone())),
        [] => {
            let near: Vec<&str> = owners
                .iter()
                .filter(|f| !slug.is_empty() && last(f).contains(&slug))
                .map(String::as_str)
                .take(SHOWN)
                .collect();
            let hint = if near.is_empty() {
                String::new()
            } else {
                format!(" (did you mean {}?)", near.join(", "))
            };
            Err(format!(
                "dossier {given:?} is no dossier or contact wiki{hint}"
            ))
        }
        more => Err(format!(
            "dossier {given:?} is more than one folder: {}; give the path",
            more.iter()
                .map(|f| f.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// The next free id, or `None` when the profile gives new tasks no id.
fn next_id(
    profile: &Profile,
    notes: &[(String, String)],
    owner: Option<&str>,
    wiki: Option<&str>,
) -> Result<Option<String>, String> {
    let text = &profile.tasks.create.id_pattern;
    if text.is_empty() {
        return Ok(None);
    }
    let pattern = IdPattern::parse(text).map_err(|e| format!("tasks.create.id_pattern: {e}"))?;
    let field = &profile.tasks.code_field;
    let code = if pattern.uses_code() {
        wiki.and_then(|w| frontmatter::get(w, field))
            .filter(|c| c.chars().all(raw::id_char))
            .ok_or_else(|| {
                format!(
                    "the id needs a {{code}}: {} has no usable `{field}`",
                    owner.unwrap_or("the inbox")
                )
            })?
    } else {
        String::new()
    };
    let ids: Vec<String> = raw::ids(notes.iter().map(|(p, t)| (p.as_str(), t.as_str())))
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    pattern
        .next(&code, &ids)
        .map(Some)
        .map_err(|e| e.to_string())
}

/// The new note with the defaults `[schema]` in the profile gives, and what
/// the schema still says about its frontmatter. `reported` names the fields
/// that were already reported as missing.
fn apply_schema(
    profile: &Profile,
    path: &str,
    content: String,
    today: Date,
    reported: impl Fn(&str) -> bool + Copy,
) -> (String, Vec<String>) {
    let snapshot = Snapshot {
        entries: Vec::new(),
        notes: BTreeMap::from([(path.to_string(), content.clone())]),
        today,
        time: None,
        base: None,
        snippets: Default::default(),
        bases: Default::default(),
        peers: Default::default(),
    };
    let found = schema::check(profile, &snapshot);
    // A fix fills in one missing field; the next one starts from there.
    let filled = found
        .iter()
        .find_map(|f| match f.fix.as_ref()?.changes.first()? {
            Change::Replace { after, .. } if *after != content => Some(after.clone()),
            _ => None,
        });
    if let Some(after) = filled {
        return apply_schema(profile, path, after, today, reported);
    }
    let errors = found
        .into_iter()
        .map(|f| f.message)
        .filter(|m| {
            m.strip_prefix("Missing `")
                .and_then(|rest| rest.split_once('`'))
                .is_none_or(|(field, _)| !reported(field))
        })
        .collect();
    (content, errors)
}

/// The words of a description in the profile's language.
pub struct Labels {
    pub number: &'static str,
    pub task: &'static str,
    pub priority: &'static str,
    pub assignee: &'static str,
    pub date: &'static str,
    pub plan: &'static str,
    pub deadline: &'static str,
    pub depends_on: &'static str,
    pub source: &'static str,
    pub done_when: &'static str,
}

pub fn labels(locale: Locale) -> Labels {
    match locale {
        Locale::En => Labels {
            number: "Number",
            task: "Task",
            priority: "Priority",
            assignee: "Assignee",
            date: "Date",
            plan: "Plan",
            deadline: "Deadline",
            depends_on: "Depends on",
            source: "Source",
            done_when: "Done when",
        },
        Locale::Nl => Labels {
            number: "Nummer",
            task: "Taak",
            priority: "Prioriteit",
            assignee: "Uitvoerder",
            date: "Datum",
            plan: "Gepland",
            deadline: "Uiterlijk",
            depends_on: "Hangt af van",
            source: "Bron",
            done_when: "Klaar als",
        },
    }
}

/// The description bubble: one line with id, kind, priority and assignee,
/// the facts, the free text and "done when" last. Empty when there is
/// nothing to say.
fn describe(
    profile: &Profile,
    input: &Input,
    id: Option<&str>,
    deadline: Option<Date>,
    depends: &[String],
) -> String {
    let l = labels(profile.locale);
    let head: Vec<String> = [
        id.map(|id| format!("**{id}**")),
        input.get("kind").map(str::to_string),
        input
            .get("priority")
            .map(|p| format!("{} {p}", l.priority.to_lowercase())),
        input
            .get("assignee")
            .map(|a| format!("{} {a}", l.assignee.to_lowercase())),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut parts = Vec::new();
    if !head.is_empty() {
        parts.push(head.join(" · "));
    }
    if let Some(date) = deadline {
        let reason = input
            .get("deadline_reason")
            .map(|r| format!(", {r}"))
            .unwrap_or_default();
        parts.push(format!("**{}:** {date}{reason}", l.deadline));
    }
    if !depends.is_empty() {
        parts.push(format!("**{}:** {}", l.depends_on, depends.join(", ")));
    }
    if let Some(source) = input.get("source") {
        parts.push(format!("**{}:** {source}", l.source));
    }
    if let Some(text) = input.get("description") {
        parts.push(text.to_string());
    }
    if let Some(done) = input.get("done_when") {
        let gap = if done.contains('\n') { "\n" } else { " " };
        parts.push(format!("**{}:**{gap}{done}", l.done_when));
    }
    parts.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROFILE: &str = r#"
author = "Alex"
[tasks.create]
id_pattern = "T-{n}"
required = ["dossier", "kind", "priority", "assignee", "done_when", "request|source", "deadline_reason"]
kind_field = "sort"
assignee_field = "uitvoerder"
assignee_values = { ai = "ai", robot = "ai" }
[schema.formats]
due = "date"
[[schema.rules]]
match = { type = "task" }
required = ["status", "sort"]
values = { priority = ["low", "normal", "high"], sort = ["action", "decision"] }
"#;

    const FULL: &str = "title: Patch the bike tyre\ndossier: bikes\nkind: action\npriority: low\nassignee: robot\nrequest: patch that tyre\ndone when: the tyre holds air\n\n- [ ] patch\n- [ ] test\n";

    fn profile() -> Profile {
        Profile::from_toml(PROFILE).unwrap()
    }

    fn note(path: &str, text: &str) -> (String, String) {
        (path.to_string(), text.to_string())
    }

    fn vault() -> Vec<(String, String)> {
        vec![
            note(
                "dossiers/bikes/bikes.md",
                "---\ncategory: dossier\ncode: BIKE\n---\n\n# Bikes\n",
            ),
            note("contacts/people/sam/sam.md", "# Sam\n"),
            note("dossiers/sam/sam.md", "# Sam\n"),
        ]
    }

    fn run(
        profile: &Profile,
        notes: &[(String, String)],
        text: &str,
    ) -> Result<Planned, Vec<String>> {
        let (input, errors) = parse(text);
        let entries: Vec<Entry> = notes
            .iter()
            .map(|(p, _)| Entry {
                path: p.clone(),
                kind: EntryKind::File,
            })
            .collect();
        plan(
            profile,
            Request {
                input: &input,
                errors,
                author: "Robot",
                at: DateTime::parse("2030-01-02T14:05").unwrap(),
                today: Date::parse("2030-01-02").unwrap(),
                notes,
                entries: &entries,
                base: None,
            },
            |_| false,
        )
    }

    fn content(p: &Planned) -> &str {
        match &p.change {
            Change::Create { content, .. } => content,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_full_task_keeps_who_said_what_and_passes_the_checks() {
        let p = profile();
        let made = run(&p, &vault(), FULL).unwrap();
        assert_eq!(made.id.as_deref(), Some("T-1"));
        assert_eq!(
            made.path,
            "dossiers/bikes/20300102-patch-the-bike-tyre/20300102-patch-the-bike-tyre.md"
        );
        let text = content(&made);
        for part in [
            "\nid: T-1\nsort: action\npriority: low\nuitvoerder: ai\n",
            "category: \"dossier-task\"",
            "\n# Patch the bike tyre\n",
            "> **[[bikes]]**\n",
            "> [!activity-message|human] Alex\n> patch that tyre\n>\n> *14:05 · Alex · Request*\n",
            "> [!activity-message|assistant] Robot\n> **T-1** · action · priority low · assignee robot\n>\n> - [ ] patch\n> - [ ] test\n>\n> **Done when:** the tyre holds air\n>\n> *14:05 · Robot · Task create*\n",
            "> [!activity-message|assistant] Robot\n> Status: 🔴 to-do\n",
        ] {
            assert!(text.contains(part), "{part}\n---\n{text}");
        }
        assert_eq!(text.matches("|human]").count(), 1);
        let found = crate::rules::findings_for(&p, &[(&made.path, text)], None);
        assert!(found.is_empty(), "{found:#?}");
    }

    #[test]
    fn without_settings_only_a_title_is_needed_and_there_is_no_id() {
        let made = run(&Profile::default(), &vault(), "title: Call the plumber").unwrap();
        assert_eq!(made.id, None);
        assert!(made.path.starts_with("inbox/20300102-call-the-plumber/"));
        assert!(!content(&made).contains("\nid:"));
        assert!(run(&Profile::default(), &vault(), "").is_err());
    }

    #[test]
    fn every_problem_is_reported_at_once() {
        let errors = run(
            &profile(),
            &vault(),
            "dossier: nowhere\nsource: a\u{1b}b\nkind: chore\npriority: urgent\nplan: someday\ndeadline: 2030-02-30\ndepends on: T-9, T-8\ncolour: red\n\n```sh\nls\n",
        )
        .unwrap_err();
        let all = errors.join("\n");
        for part in [
            "unknown field \"colour\"",
            "title is missing",
            "assignee is missing",
            "done when is missing",
            "source holds a control character",
            "description has a code block that is not closed",
            "plan \"someday\" is not a date",
            "deadline \"2030-02-30\" is not a date",
            "deadline reason is missing",
            "\"nowhere\" is no dossier",
            "depends on T-9",
            "depends on T-8",
            "`sort: chore` is not allowed",
            "`priority: urgent` is not allowed",
        ] {
            assert!(all.contains(part), "{part}\n---\n{all}");
        }
        // A missing field is reported once, by its input name.
        let errors = run(&profile(), &vault(), "title: X").unwrap_err();
        let kind = errors
            .iter()
            .filter(|e| e.contains("kind") || e.contains("sort"));
        assert_eq!(kind.count(), 1, "{errors:?}");
    }

    #[test]
    fn a_schema_that_asks_for_more_is_reported_too() {
        let p = Profile::from_toml(
            "[[schema.rules]]\nmatch = { type = \"task\" }\nrequired = [\"area\"]\n",
        )
        .unwrap();
        let errors = run(&p, &vault(), "title: X").unwrap_err();
        assert!(errors[0].starts_with("Missing `area`"), "{errors:?}");
        // The schema's own defaults are filled in.
        let p = Profile::from_toml(
            "[[schema.rules]]\nmatch = { type = \"task\" }\nrequired = [\"area\", \"scope\"]\ndefaults = { area = \"home\", scope = \"all\" }\n",
        )
        .unwrap();
        let made = run(&p, &vault(), "title: X").unwrap();
        assert!(content(&made).contains("\narea: home\nscope: all\n"));
    }

    #[test]
    fn reads_multi_line_fields_and_both_languages() {
        let (input, errors) = parse(
            "\u{feff}Titel: Band plakken\r\nvraag: regel een\r\n  regel twee\r\n\r\n    ingesprongen\r\nklaar_als: |\r\n  - heel\r\n  - droog\r\nbron: een lange\r\n  bron\r\n\r\nToelichting.\r\n\r\n    code\r\n",
        );
        assert_eq!(errors, Vec::<String>::new());
        assert_eq!(input.get("title"), Some("Band plakken"));
        assert_eq!(
            input.get("request"),
            Some("regel een\nregel twee\n\n  ingesprongen")
        );
        assert_eq!(input.get("done_when"), Some("- heel\n- droog"));
        assert_eq!(input.get("source"), Some("een lange bron"));
        assert_eq!(input.get("description"), Some("Toelichting.\n\n    code"));
        let (_, errors) = parse("title: a\ntitle: b\nno field here\n");
        assert_eq!(errors.len(), 2, "{errors:?}");
    }

    #[test]
    fn the_number_counts_closed_system_and_ignored_notes() {
        let mut notes = vault();
        notes.push(note(
            "system/old/old.md",
            "---\ntype: task\nid: T-40\nstatus: \"⚫ cancelled\"\n---\n# Gone\n",
        ));
        notes.push(note("archive/a.md", "---\nid: T-41\n---\n# A\n"));
        notes.push(note("inbox/b.md", "---\nid: X-99\n---\n# B\n"));
        let made = run(&profile(), &notes, FULL).unwrap();
        assert_eq!(made.id.as_deref(), Some("T-42"));
        // A pattern with a code takes it from the dossier.
        let mut p = profile();
        p.tasks.create.id_pattern = "{code}-{nnn}".into();
        let made = run(&p, &notes, FULL).unwrap();
        assert_eq!(made.id.as_deref(), Some("BIKE-001"));
        let errors = run(&p, &notes, &FULL.replace("bikes", "inbox")).unwrap_err();
        assert!(errors[0].contains("{code}"), "{errors:?}");
    }

    #[test]
    fn finds_the_dossier_by_name_path_or_link() {
        let p = profile();
        for given in [
            "bikes",
            "Bikes",
            "dossiers/bikes/",
            "[[bikes]]",
            "dossiers/bikes/bikes.md",
            "[[dossiers/bikes/bikes|My bikes]]",
        ] {
            let text = FULL.replace("dossier: bikes", &format!("dossier: {given}"));
            let made = run(&p, &vault(), &text).unwrap();
            assert_eq!(made.owner.as_deref(), Some("dossiers/bikes"), "{given}");
        }
        let errors = run(&p, &vault(), &FULL.replace("bikes", "sam")).unwrap_err();
        assert!(errors[0].contains("contacts/people/sam"), "{errors:?}");
        let errors = run(&p, &vault(), &FULL.replace("bikes", "bike")).unwrap_err();
        assert!(
            errors[0].contains("did you mean dossiers/bikes"),
            "{errors:?}"
        );
    }

    #[test]
    fn depends_on_links_to_the_task() {
        let mut notes = vault();
        notes.push(note(
            "archive/20291201-glue/20291201-glue.md",
            "---\ntype: task\nid: T-3\n---\n# Glue\n",
        ));
        let text = FULL.replace(
            "\n\n- [ ] patch",
            "\ndepends on: T-3\ndeadline: +3\ndeadline reason: the ride\n\n- [ ] patch",
        );
        let made = run(&profile(), &notes, &text).unwrap();
        let text = content(&made);
        assert!(
            text.contains("> **Depends on:** T-3 [[20291201-glue]]\n"),
            "{text}"
        );
        assert!(
            text.contains("> **Deadline:** 2030-01-05, the ride\n"),
            "{text}"
        );
        assert!(text.contains("\ndue: 2030-01-05\n"), "{text}");
    }

    #[test]
    fn assignees_outside_the_list_are_only_in_the_text() {
        let made = run(
            &profile(),
            &vault(),
            &FULL.replace("assignee: robot", "assignee: Sam"),
        )
        .unwrap();
        assert!(!content(&made).contains("\nuitvoerder:"));
        assert!(content(&made).contains("assignee Sam"));
        let mut p = profile();
        p.tasks.create.assignee_values.clear();
        let made = run(&p, &vault(), FULL).unwrap();
        assert!(content(&made).contains("\nuitvoerder: robot\n"));
    }

    fn open(path: &str, title: &str, body: &str) -> (String, String) {
        note(
            path,
            &format!("---\ntype: task\nstatus: todo\n---\n\n# {title}\n\n{body}\n"),
        )
    }

    fn paths(list: &[Match]) -> Vec<&str> {
        list.iter().map(|m| m.path.as_str()).collect()
    }

    #[test]
    fn rare_words_weigh_more_than_common_ones() {
        let p = Profile::default();
        let mut notes: Vec<_> = (0..30)
            .map(|n| {
                open(
                    &format!("inbox/{n}.md"),
                    &format!("Pay invoice subject{n}"),
                    "",
                )
            })
            .collect();
        notes.push(note(
            "system/t.md",
            "---\ntype: task\nid: T-7\nstatus: \"⚫ cancelled\"\n---\n# Insulate the attic floor\n",
        ));
        let found = similar(&p, &notes, "Attic insulate before winter", &[]);
        assert_eq!(paths(&found.duplicates), ["system/t.md"], "{found:?}");
        assert!(found.duplicates[0].closed);
        // "pay" and "invoice" are in every title: not a duplicate.
        let found = similar(&p, &notes, "Pay invoice dentist", &[]);
        assert_eq!(found, Similar::default());
        // One word and nothing else is still the same title.
        let notes = [open("inbox/a.md", "Dentist", "")];
        assert_eq!(similar(&p, &notes, "dentist!", &[]).duplicates.len(), 1);
        assert_eq!(
            similar(&p, &notes, "Dentist visit", &[]).duplicates.len(),
            0
        );
    }

    #[test]
    fn search_terms_look_at_open_tasks() {
        let p = Profile::default();
        let notes = [
            open("inbox/a.md", "Order new bicycles", ""),
            open("inbox/b.md", "Clean the shed", "The bicycle is in the way."),
            note(
                "inbox/c.md",
                "---\ntype: task\nstatus: done\n---\n# Sell the bicycle\n",
            ),
            open("inbox/d.md", "Painting day", "A tv set."),
            note("templates/e.md", "---\ntype: task\n---\n# Bicycle\n"),
            note("system/templates/f.md", "---\ntype: task\n---\n# Bicycle\n"),
        ];
        let found = similar(&p, &notes, "Something else", &["Bicycle".into()]);
        assert_eq!(paths(&found.duplicates)[0], "inbox/a.md");
        assert!(!paths(&found.duplicates).contains(&"system/templates/f.md"));
        assert_eq!(paths(&found.related), ["inbox/b.md"]);
        // Inside a word it is only a hint.
        let found = similar(&p, &notes, "Something else", &["cycles".into()]);
        assert!(found.duplicates.is_empty(), "{found:?}");
        assert_eq!(paths(&found.related), ["inbox/a.md"]);
        // A title without a word that counts can still be the same.
        let short = [open("inbox/a.md", "Go to AI", "")];
        assert_eq!(similar(&p, &short, "go to ai", &[]).duplicates.len(), 1);
        // A short term only matches a whole word.
        let found = similar(&p, &notes, "Something else", &["ain".into(), "".into()]);
        assert_eq!(found, Similar::default());
        let found = similar(&p, &notes, "Something else", &["TV".into()]);
        assert_eq!(paths(&found.related), ["inbox/d.md"]);
    }

    #[test]
    fn a_status_heading_is_not_the_title() {
        let text = "---\ntype: task\n---\n# Status · 🔴 to-do · 1 Jan 2030\n\n# Real title\n";
        assert_eq!(title_of("inbox/a.md", text), "Real title");
        let text = "---\ntype: task\n---\n# Status · 🔴 to-do\n";
        assert_eq!(
            title_of("inbox/20300101-fix-roof.md", text),
            "fix roof",
            "falls back to the file name"
        );
    }

    #[test]
    fn the_folder_name_ends_on_a_whole_word_and_the_heading_is_complete() {
        let long = "Patch the tyre of the cargo bike on Friday and the rear light after that";
        assert_eq!(
            short_name(long).unwrap(),
            "patch-the-tyre-of-the-cargo-bike-on-friday"
        );
        assert_eq!(
            short_name("Turn the heating on").unwrap(),
            "turn-the-heating-on"
        );
        let title = format!("{long} {}", "and then some more words".repeat(6));
        let text = FULL.replace("Patch the bike tyre", &title);
        let made = run(&profile(), &vault(), &text).unwrap();
        assert!(content(&made).contains(&format!("\n# {title}\n")));
        assert!(
            made.path
                .contains("/20300102-patch-the-tyre-of-the-cargo-bike-on-friday/")
        );
    }
}
