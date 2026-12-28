//! WebAssembly bindings for the Obsidian plugin.
//!
//! Every function takes the profile as TOML text (empty means defaults) and
//! returns plain strings or JSON, so the plugin needs no generated types.

use std::collections::BTreeMap;

use bubble_vault_core::activity::{self, Bubble, Speaker};
use bubble_vault_core::bookmark::{self, Bookmark, Planned};
use bubble_vault_core::capture::{self, Capture, Kind};
use bubble_vault_core::date::{Date, DateTime};
use bubble_vault_core::move_note;
use bubble_vault_core::profile::Locale;
use bubble_vault_core::rules::layout::daily_date;
use bubble_vault_core::task::{self, DateField, FromNote};
use bubble_vault_core::to_bubbles::{self, Request};
use bubble_vault_core::zone::{self, SourceTime};
use bubble_vault_core::{Change, Profile};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

fn profile(toml: &str) -> Result<Profile, JsError> {
    Profile::from_toml(toml).map_err(|e| JsError::new(&format!("profile.toml: {e}")))
}

/// `at` as a wall clock in the profile's zone. The plugin passes its local
/// time with its UTC offset (`2026-12-02T14:05+01:00`); the core converts it
/// when the profile sets `activity.timezone` and keeps it as written for the
/// local default.
fn at(p: &Profile, text: &str) -> Result<DateTime, JsError> {
    let source = SourceTime::parse(text).map_err(|e| JsError::new(&e.to_string()))?;
    if matches!(source, SourceTime::Unknown(_)) {
        return Err(JsError::new("a time of day is needed here"));
    }
    zone::resolve(source, &p.zone(), None, None)
        .map(|stamp| stamp.at)
        .map_err(|e| JsError::new(&e.to_string()))
}

/// The profile as JSON, after validation.
#[wasm_bindgen(js_name = loadProfile)]
pub fn load_profile(toml: &str) -> Result<String, JsError> {
    let p = profile(toml)?;
    let states: Vec<_> = p
        .tasks
        .states
        .iter()
        .map(|s| serde_json::json!({ "id": s.id, "label": s.label, "closed": s.closed }))
        .collect();
    Ok(serde_json::json!({
        "author": p.author,
        "heading": p.activity.heading,
        "dayCallout": p.activity.day_callout,
        "messageCallout": p.activity.message_callout,
        "statusSource": task::STATUS_SOURCE,
        "locale": match p.locale {
            Locale::En => "en",
            Locale::Nl => "nl",
        },
        "inbox": p.folders.inbox,
        "system": p.folders.system,
        "templates": p.folders.templates,
        "taskField": p.tasks.field,
        "taskStates": states,
        "noteSource": p.capture.note_source,
        "taskSource": p.capture.task_source,
        "bookmarkSource": p.capture.bookmark_source,
        "planField": p.tasks.plan_field,
        "deadlineField": p.tasks.deadline_field,
        "waitingState": p.tasks.waiting_state,
        "waitingDays": p.tasks.waiting_days,
        "workdays": p.tasks.workdays,
        "navigationTileIcon": p.layout.navigation_tile_icon,
        "referenceFiles": reference_files(&p),
    })
    .to_string())
}

/// The notes and Bases of the reference wikis of the wiki templates
/// (`bases_from`): the files a snapshot and `planAdd` need for copies.
fn reference_files(p: &bubble_vault_core::profile::Profile) -> Vec<String> {
    use bubble_vault_core::bases::{reference_bases, reference_note};
    let mut out: Vec<String> = p
        .templates
        .wiki
        .iter()
        .flat_map(|t| reference_note(t).into_iter().chain(reference_bases(t)))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The note with one bubble appended. `at` is `YYYY-MM-DDTHH:MM`.
#[wasm_bindgen(js_name = addBubble)]
pub fn add_bubble(
    toml: &str,
    note: &str,
    at_text: &str,
    text: &str,
    source: &str,
    assistant: bool,
) -> Result<String, JsError> {
    let p = profile(toml)?;
    let bubble = Bubble {
        at: at(&p, at_text)?,
        speaker: if assistant {
            Speaker::Assistant
        } else {
            Speaker::Human
        },
        author: &p.author,
        source,
        text,
    };
    activity::add_bubble(&p, note, &bubble).map_err(|e| JsError::new(&e.to_string()))
}

/// How many loose paragraphs Note to Bubbles would move below the title:
/// 0 when there are none. Other errors (such as an Activity section it
/// cannot write to) are errors, not 0. `path` is the note's path: a daily
/// note counts the bubbles its sections would become.
#[wasm_bindgen(js_name = looseCount)]
pub fn loose_count(
    toml: &str,
    path: &str,
    note: &str,
    at_text: &str,
    source: &str,
) -> Result<u32, JsError> {
    let p = profile(toml)?;
    let request = Request {
        at: at(&p, at_text)?,
        author: &p.author,
        source,
        lines: None,
        daily: daily_date(&p, path),
    };
    match to_bubbles::note_to_bubbles(&p, note, &request) {
        Ok(moved) => Ok(u32::try_from(moved.count).unwrap_or(u32::MAX)),
        Err(to_bubbles::ToBubblesError::NothingToMove) => Ok(0),
        Err(e) => Err(JsError::new(&e.to_string())),
    }
}

/// `{ "note": …, "count": n }`. `from`/`to` are zero-based lines of a
/// selection; pass -1 for both to move the loose text below the title, or,
/// when `path` is a daily note, to turn its sections into bubbles.
#[wasm_bindgen(js_name = noteToBubbles)]
pub fn note_to_bubbles(
    toml: &str,
    path: &str,
    note: &str,
    at_text: &str,
    source: &str,
    from: i32,
    to: i32,
) -> Result<String, JsError> {
    let p = profile(toml)?;
    let lines = match (usize::try_from(from), usize::try_from(to)) {
        (Ok(a), Ok(b)) => Some((a.min(b), a.max(b))),
        _ => None,
    };
    let moved = to_bubbles::note_to_bubbles(
        &p,
        note,
        &Request {
            at: at(&p, at_text)?,
            author: &p.author,
            source,
            lines,
            daily: daily_date(&p, path),
        },
    )
    .map_err(|e| JsError::new(&e.to_string()))?;
    Ok(serde_json::json!({ "note": moved.note, "count": moved.count }).to_string())
}

/// `{ "path": …, "content": … }` for a Quick Note or Quick Task. `taken`
/// lists the vault-relative folders that already exist; `from` is the open
/// note (a capture from a wiki goes in that wiki) and `owner` the category
/// of that wiki.
#[wasm_bindgen(js_name = planCapture)]
#[allow(clippy::too_many_arguments)]
pub fn plan_capture(
    toml: &str,
    task: bool,
    text: &str,
    at_text: &str,
    taken: Vec<String>,
    base: Option<String>,
    from: Option<String>,
    owner: Option<String>,
) -> Result<String, JsError> {
    let p = profile(toml)?;
    let change = capture::plan_from(
        &p,
        &Capture {
            kind: if task { Kind::Task } else { Kind::Note },
            text,
            at: at(&p, at_text)?,
            author: &p.author,
            base: base.as_deref(),
            title: None,
            owner: owner.as_deref(),
        },
        from.as_deref(),
        |path| taken.iter().any(|t| t == path),
    )
    .map_err(|e| JsError::new(&e.to_string()))?;
    match change {
        Change::Create { path, content } => {
            Ok(serde_json::json!({ "path": path, "content": content }).to_string())
        }
        _ => Err(JsError::new("capture planned an unexpected change")),
    }
}

/// `{ "path": …, "content": …, "existing": false }` for a new Quick
/// Bookmark in the inbox, or `{ "path": …, "existing": true }` when one of
/// `paths` (with their `texts`, anywhere in the vault) has the same URL.
/// Ignored folders and templates do not count. An empty `title` names the
/// note after the URL's host and path.
#[wasm_bindgen(js_name = planBookmark)]
#[allow(clippy::too_many_arguments)]
pub fn plan_bookmark(
    toml: &str,
    url: &str,
    title: &str,
    at_text: &str,
    taken: Vec<String>,
    base: Option<String>,
    paths: Vec<String>,
    texts: Vec<String>,
) -> Result<String, JsError> {
    let p = profile(toml)?;
    let clean = bookmark::normalize(url).map_err(js)?;
    let notes = paths
        .iter()
        .zip(&texts)
        .map(|(a, b)| (a.as_str(), b.as_str()));
    if let Some(path) = bookmark::find_anywhere(&p, &clean, notes).first() {
        return Ok(json!({ "path": path, "existing": true }).to_string());
    }
    let planned = bookmark::plan(
        &p,
        &Bookmark {
            url,
            title: Some(title),
            at: at(&p, at_text)?,
            author: &p.author,
            base: base.as_deref(),
        },
        &p.folders.inbox,
        &[],
        |path| taken.iter().any(|t| t == path),
    )
    .map_err(js)?;
    match planned {
        Planned::Existing(path) => Ok(json!({ "path": path, "existing": true }).to_string()),
        Planned::New(Change::Create { path, content }) => {
            Ok(json!({ "path": path, "content": content, "existing": false }).to_string())
        }
        Planned::New(_) => Err(JsError::new("bookmark planned an unexpected change")),
    }
}

fn js(e: impl std::fmt::Display) -> JsError {
    JsError::new(&e.to_string())
}

/// `{ isTask, state, status, plan, deadline }` for one note; missing
/// values are null.
#[wasm_bindgen(js_name = taskInfo)]
pub fn task_info(toml: &str, note: &str) -> Result<String, JsError> {
    let p = profile(toml)?;
    let i = task::info(&p, note);
    Ok(serde_json::json!({
        "isTask": i.is_task,
        "state": i.state,
        "status": i.status,
        "plan": i.plan,
        "deadline": i.deadline,
    })
    .to_string())
}

/// The note with its status set to `state` and a bubble logging the change.
#[wasm_bindgen(js_name = taskStatus)]
pub fn task_status(
    toml: &str,
    note: &str,
    state: &str,
    reason: &str,
    at_text: &str,
) -> Result<String, JsError> {
    let p = profile(toml)?;
    let reason = Some(reason).filter(|r| !r.trim().is_empty());
    task::set_status(&p, note, state, reason, at(&p, at_text)?, &p.author).map_err(js)
}

/// The note converted to a task (`to` = "task") or back to a note (`to` =
/// "note"), with a bubble that logs it. `owner` is the `category` of the
/// wiki the note is in, for the task category; "" for none.
#[wasm_bindgen(js_name = taskConvert)]
pub fn task_convert(
    toml: &str,
    path: &str,
    note: &str,
    to: &str,
    owner: &str,
    at_text: &str,
) -> Result<String, JsError> {
    let p = profile(toml)?;
    let at = at(&p, at_text)?;
    match to {
        "task" => {
            let owner = Some(owner).filter(|o| !o.trim().is_empty());
            task::to_task(&p, path, note, owner, at, &p.author).map_err(js)
        }
        "note" => task::to_note(&p, path, note, at, &p.author).map_err(js),
        other => Err(JsError::new(&format!("unknown convert target '{other}'"))),
    }
}

/// The note with its plan (`which` = "plan") or deadline date set; an empty
/// `date` clears it. A change or clear is logged as a bubble; setting the
/// date the task already has reconfirms it with a bubble. `reason` goes
/// below the bubble text when one is given.
#[wasm_bindgen(js_name = taskDate)]
pub fn task_date(
    toml: &str,
    note: &str,
    which: &str,
    date: &str,
    reason: &str,
    at_text: &str,
) -> Result<String, JsError> {
    let p = profile(toml)?;
    let field = match which {
        "plan" => DateField::Plan,
        "deadline" => DateField::Deadline,
        other => return Err(JsError::new(&format!("unknown date field '{other}'"))),
    };
    let date = match date.trim() {
        "" => None,
        d => Some(Date::parse(d).map_err(js)?),
    };
    let reason = Some(reason).filter(|r| !r.trim().is_empty());
    task::set_or_confirm_date(&p, note, field, date, reason, at(&p, at_text)?, &p.author)
        .map_err(js)
}

/// The note set to waiting with a plan date `tasks.waiting_days`
/// days after `today` (`YYYY-MM-DD`), each change logged as a bubble.
#[wasm_bindgen(js_name = taskWait)]
pub fn task_wait(
    toml: &str,
    note: &str,
    today: &str,
    reason: &str,
    at_text: &str,
) -> Result<String, JsError> {
    let p = profile(toml)?;
    let today = Date::parse(today.trim()).map_err(js)?;
    let reason = Some(reason).filter(|r| !r.trim().is_empty());
    task::wait(&p, note, today, reason, at(&p, at_text)?, &p.author).map_err(js)
}

/// The plan date (`YYYY-MM-DD`) of a shift from `today`: "today",
/// "next-workday", "next-monday", "tomorrow", "+N", "weekend",
/// "next-week" or "wait".
#[wasm_bindgen(js_name = taskShift)]
pub fn task_shift(toml: &str, shift: &str, today: &str) -> Result<String, JsError> {
    let p = profile(toml)?;
    let today = Date::parse(today.trim()).map_err(js)?;
    let shift = task::Shift::parse(shift)
        .ok_or_else(|| JsError::new(&format!("unknown shift '{shift}'")))?;
    Ok(task::shift_date(&p, shift, today).to_string())
}

/// The Review group of an open task: "incomplete", "overdue", "today", or
/// "" when it is planned later. `plan` is the raw plan value ("" for none;
/// a value that is no date counts as none).
#[wasm_bindgen(js_name = taskReview)]
pub fn task_review(plan: &str, assigned: bool, today: &str) -> Result<String, JsError> {
    let today = Date::parse(today.trim()).map_err(js)?;
    let plan = Date::parse(plan.trim().trim_matches(['"', '\''])).ok();
    Ok(task::review(plan, assigned, today)
        .map(|r| r.id())
        .unwrap_or("")
        .to_string())
}

/// For each `[path, frontmatter]` pair in `notes_json`, whether task lists
/// leave the task out (`task::hidden`): one profile parse for the batch.
#[wasm_bindgen(js_name = taskHidden)]
pub fn task_hidden(toml: &str, notes_json: &str) -> Result<Vec<u8>, JsError> {
    let p = profile(toml)?;
    let notes: Vec<(String, serde_json::Map<String, serde_json::Value>)> =
        serde_json::from_str(notes_json).map_err(js)?;
    let plain = |v: &serde_json::Value| match v {
        serde_json::Value::Null => None,
        serde_json::Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    };
    Ok(notes
        .iter()
        .map(|(path, fm)| {
            u8::from(task::hidden(&p, path, |key| {
                fm.get(key).map(|v| match v {
                    serde_json::Value::Array(items) => items.iter().filter_map(plain).collect(),
                    other => plain(other).into_iter().collect(),
                })
            }))
        })
        .collect())
}

/// For each `[path, frontmatter]` pair in `notes_json`, whether it is an
/// event that still waits to be processed (`processed::pending`).
#[wasm_bindgen(js_name = pendingEvents)]
pub fn pending_events(toml: &str, notes_json: &str) -> Result<Vec<u8>, JsError> {
    let p = profile(toml)?;
    let notes: Vec<(String, serde_json::Map<String, serde_json::Value>)> =
        serde_json::from_str(notes_json).map_err(js)?;
    Ok(notes
        .iter()
        .map(|(path, fm)| {
            u8::from(bubble_vault_core::processed::pending(&p, path, |key| {
                fm.get(key).and_then(|v| match v {
                    serde_json::Value::Null => None,
                    serde_json::Value::String(s) => Some(s.clone()),
                    other => Some(other.to_string()),
                })
            }))
        })
        .collect())
}

/// `captureOwner` for each path in `paths_json`: one profile parse for the
/// batch. Each entry is the owning wiki note, or null for the inbox.
#[wasm_bindgen(js_name = captureOwners)]
pub fn capture_owners(toml: &str, paths_json: &str) -> Result<String, JsError> {
    let p = profile(toml)?;
    let paths: Vec<String> = serde_json::from_str(paths_json).map_err(js)?;
    let owners: Vec<Option<String>> = paths
        .iter()
        .map(|from| {
            capture::owner(&p, from).map(|folder| {
                let name = folder.rsplit('/').next().unwrap_or(&folder);
                format!("{folder}/{name}.md")
            })
        })
        .collect();
    serde_json::to_string(&owners).map_err(js)
}

/// The wiki note a capture made while `from` is open goes in, or null for
/// the inbox.
#[wasm_bindgen(js_name = captureOwner)]
pub fn capture_owner(toml: &str, from: &str) -> Result<Option<String>, JsError> {
    let p = profile(toml)?;
    Ok(capture::owner(&p, from).map(|folder| {
        let name = folder.rsplit('/').next().unwrap_or(&folder);
        format!("{folder}/{name}.md")
    }))
}

/// The title Task from Note proposes for the selected lines (zero-based).
#[wasm_bindgen(js_name = taskTitle)]
pub fn task_title(note: &str, from: u32, to: u32) -> Result<String, JsError> {
    let (from, to) = (from.min(to) as usize, from.max(to) as usize);
    task::suggested_title(note, from, to).map_err(js)
}

/// `{ path, content, before, after }`: a new task from typed `text`, next
/// to the package or folder of `source_path`, and the source with a bubble
/// that links to it. See `task::new_task`.
#[wasm_bindgen(js_name = newTask)]
#[allow(clippy::too_many_arguments)]
pub fn new_task(
    toml: &str,
    source_path: &str,
    source: &str,
    text: &str,
    at_text: &str,
    files: Vec<String>,
    taken: Vec<String>,
    base: Option<String>,
    owner: Option<String>,
) -> Result<String, JsError> {
    let p = profile(toml)?;
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let set = task::new_task(
        &p,
        &FromNote {
            source_path,
            source,
            from: 0,
            to: 0,
            at: at(&p, at_text)?,
            author: &p.author,
            files: &files,
            base: base.as_deref(),
            title: None,
            owner: owner.as_deref(),
        },
        text,
        |path| taken.iter().any(|t| t.eq_ignore_ascii_case(path)),
    )
    .map_err(js)?;
    match set.changes.as_slice() {
        [
            Change::Create { path, content },
            Change::Replace { before, after, .. },
        ] => Ok(serde_json::json!({
            "path": path,
            "content": content,
            "before": before,
            "after": after,
        })
        .to_string()),
        _ => Err(JsError::new("New task planned an unexpected change")),
    }
}

/// `{ path, content, before, after }`: the new task and the source note's
/// text before and after the selection became a link to it. `from`/`to`
/// are zero-based lines; an empty `title` takes the proposed one, `owner`
/// is the category of the wiki the task goes in.
#[wasm_bindgen(js_name = taskFromNote)]
#[allow(clippy::too_many_arguments)]
pub fn task_from_note(
    toml: &str,
    source_path: &str,
    source: &str,
    from: u32,
    to: u32,
    at_text: &str,
    files: Vec<String>,
    taken: Vec<String>,
    base: Option<String>,
    title: Option<String>,
    owner: Option<String>,
) -> Result<String, JsError> {
    let p = profile(toml)?;
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let (from, to) = (from.min(to) as usize, from.max(to) as usize);
    let set = task::from_note(
        &p,
        &FromNote {
            source_path,
            source,
            from,
            to,
            at: at(&p, at_text)?,
            author: &p.author,
            files: &files,
            base: base.as_deref(),
            title: title.as_deref(),
            owner: owner.as_deref(),
        },
        |path| taken.iter().any(|t| t.eq_ignore_ascii_case(path)),
    )
    .map_err(js)?;
    match set.changes.as_slice() {
        [
            Change::Create { path, content },
            Change::Replace { before, after, .. },
        ] => Ok(serde_json::json!({
            "path": path,
            "content": content,
            "before": before,
            "after": after,
        })
        .to_string()),
        _ => Err(JsError::new("Task from Note planned an unexpected change")),
    }
}

/// `{ from, to }`: what moves where when `note` moves into folder `to`.
/// `paths` lists every file and folder in the vault.
#[wasm_bindgen(js_name = planMove)]
pub fn plan_move(toml: &str, note: &str, to: &str, paths: Vec<String>) -> Result<String, JsError> {
    use bubble_vault_core::rules::{Entry, EntryKind};
    let p = profile(toml)?;
    let entries: Vec<Entry> = paths
        .into_iter()
        .map(|path| Entry {
            path,
            kind: EntryKind::File,
        })
        .collect();
    match move_note::plan_move(&p, note, to, &entries).map_err(js)? {
        Change::Rename { from, to } => {
            Ok(serde_json::json!({ "from": from, "to": to }).to_string())
        }
        _ => Err(JsError::new("move planned an unexpected change")),
    }
}

/// Entries for every file and folder path: a path that holds another one is
/// a folder (an empty folder counts as a file, which no link resolves to).
fn file_entries(paths: Vec<String>) -> Vec<bubble_vault_core::rules::Entry> {
    use bubble_vault_core::rules::{Entry, EntryKind};
    let parents: std::collections::HashSet<String> = paths
        .iter()
        .flat_map(|p| {
            p.match_indices('/')
                .map(|(i, _)| p[..i].to_string())
                .collect::<Vec<_>>()
        })
        .collect();
    paths
        .into_iter()
        .map(|path| Entry {
            kind: if parents.contains(&path) {
                EntryKind::Folder
            } else {
                EntryKind::File
            },
            path,
        })
        .collect()
}

/// `{ owner, owners, dossiers }` for an event or task: the wiki folder that
/// owns it now (null for the inbox), the dossier and contact wikis it can
/// move to without that one, and the dossiers navigation page (where New
/// wiki makes a new dossier). `paths` lists every file and folder in the vault.
#[wasm_bindgen(js_name = noteOwners)]
pub fn note_owners(toml: &str, note: &str, paths: Vec<String>) -> Result<String, JsError> {
    let p = profile(toml)?;
    let entries = file_entries(paths);
    let dossiers = p.folders.dossiers.trim_matches('/');
    let name = dossiers.rsplit('/').next().unwrap_or(dossiers);
    Ok(json!({
        "owner": move_note::current_owner(&p, note),
        "owners": move_note::owners(&p, &entries, note),
        "dossiers": format!("{dossiers}/{name}.md"),
    })
    .to_string())
}

/// The changes, as JSON, that move the event or task `note` (with `text`)
/// into the wiki folder `owner`: its own edit first, then the renames.
/// `assign` writes the Assign to dossier bubble instead of the Move note one;
/// `old_wiki` and `new_wiki` are the texts of the current and the new wiki
/// note, for their `category`.
#[wasm_bindgen(js_name = planOwnerMove)]
#[allow(clippy::too_many_arguments)]
pub fn plan_owner_move(
    toml: &str,
    note: &str,
    text: &str,
    owner: &str,
    assign: bool,
    at_text: &str,
    paths: Vec<String>,
    base: Option<String>,
    old_wiki: Option<String>,
    new_wiki: Option<String>,
) -> Result<String, JsError> {
    let p = profile(toml)?;
    let category = |text: &Option<String>| {
        text.as_deref()
            .and_then(|t| bubble_vault_core::frontmatter::get(t, "category"))
    };
    let (old_category, new_category) = (category(&old_wiki), category(&new_wiki));
    let entries = file_entries(paths);
    let m = move_note::OwnerMove {
        note,
        text,
        owner,
        action: if assign {
            move_note::OwnerAction::Assign
        } else {
            move_note::OwnerAction::Move
        },
        at: at(&p, at_text)?,
        base: base.as_deref(),
        old_category: old_category.as_deref(),
        new_category: new_category.as_deref(),
    };
    let changes = move_note::plan_owner_move(&p, &entries, &m).map_err(js)?;
    Ok(Value::Array(changes.iter().map(change).collect()).to_string())
}

/// The kind of the note at `path`: "navigation", "wiki", "event" or "".
#[wasm_bindgen(js_name = noteKind)]
pub fn note_kind(toml: &str, path: &str) -> Result<String, JsError> {
    Ok(kind_of(&profile(toml)?, path).to_string())
}

/// Whether each path in `paths_json` is a wiki, as `noteKind` says it: 1 or
/// 0 per path, with one profile parse for the batch.
#[wasm_bindgen(js_name = areWikis)]
pub fn are_wikis(toml: &str, paths_json: &str) -> Result<Vec<u8>, JsError> {
    let p = profile(toml)?;
    let paths: Vec<String> = serde_json::from_str(paths_json).map_err(js)?;
    Ok(paths
        .iter()
        .map(|path| u8::from(kind_of(&p, path) == "wiki"))
        .collect())
}

fn kind_of(p: &Profile, path: &str) -> &'static str {
    use bubble_vault_core::rules::layout::{NoteKind, is_wiki, note_kind};
    // A folder note inside an event package belongs to that event: no wiki.
    match note_kind(p, path) {
        Some(NoteKind::Wiki) if !is_wiki(p, path) => "",
        kind => kind.map_or("", |k| k.as_str()),
    }
}

/// What Add makes for the note at `path`: "wiki", "event", "bubble" or "".
#[wasm_bindgen(js_name = addTarget)]
pub fn add_target(toml: &str, path: &str) -> Result<String, JsError> {
    let p = profile(toml)?;
    Ok(bubble_vault_core::add::target(&p, path)
        .unwrap_or("")
        .to_string())
}

/// `{ "bubble": true }` or `{ "path": …, "changes": [change…], "tile":
/// { "page", "title" } | null }` for Add on the note at `path` (`path` is
/// the new note to open; `tile` is the navigation page that should list a
/// new wiki, see `addTile`). `taken` lists the vault-relative folders that already exist.
/// `files` is a JSON object of vault path → text with the reference wikis'
/// notes and Bases (`referenceFiles` of `loadProfile`), for copies.
#[allow(clippy::too_many_arguments)]
#[wasm_bindgen(js_name = planAdd)]
pub fn plan_add(
    toml: &str,
    path: &str,
    text: &str,
    at_text: &str,
    id: &str,
    taken: Vec<String>,
    base: Option<String>,
    files: Option<String>,
) -> Result<String, JsError> {
    use bubble_vault_core::add::{self, Plan};
    let p = profile(toml)?;
    let files = match files.as_deref() {
        Some(json) => texts(&serde_json::from_str(json).map_err(js)?),
        None => BTreeMap::new(),
    };
    let plan = add::plan_with(
        &p,
        path,
        text,
        at(&p, at_text)?,
        id,
        base.as_deref(),
        &files,
        |f| taken.iter().any(|t| t == f),
    )
    .map_err(js)?;
    Ok(match plan {
        Plan::Bubble => serde_json::json!({ "bubble": true }),
        Plan::Create {
            path,
            changes,
            tile,
        } => serde_json::json!({
            "path": path,
            "changes": changes.iter().map(change).collect::<Vec<_>>(),
            "tile": tile.map(|t| json!({"page": t.page, "title": t.title})),
        }),
    }
    .to_string())
}

/// The replace change that adds a tile for the new note `note` (titled
/// `title`) to the navigation page `page` with `text`, as JSON, or `null`
/// when the page already links to it.
#[wasm_bindgen(js_name = addTile)]
pub fn add_tile(page: &str, text: &str, note: &str, title: &str) -> String {
    bubble_vault_core::rules::navigation::add_tile(page, text, note, title)
        .map_or(Value::Null, |c| change(&c))
        .to_string()
}

/// One planned change as JSON: `{ op: "create" | "replace" | "rename" |
/// "delete-empty-folder" | "copy", … }`.
fn change(c: &Change) -> Value {
    match c {
        Change::Create { path, content } => {
            json!({"op": "create", "path": path, "content": content})
        }
        Change::Replace {
            path,
            before,
            after,
        } => json!({"op": "replace", "path": path, "before": before, "after": after}),
        Change::Rename { from, to } => json!({"op": "rename", "from": from, "to": to}),
        Change::DeleteEmptyFolder { path } => json!({"op": "delete-empty-folder", "path": path}),
        Change::Copy {
            from,
            to,
            size,
            sha256,
        } => json!({"op": "copy", "from": from, "to": to, "size": size, "sha256": sha256}),
    }
}

/// Read a snapshot as `check` takes it.
fn parse_snapshot(snapshot_json: &str) -> Result<bubble_vault_core::rules::Snapshot, JsError> {
    use bubble_vault_core::rules::{Entry, EntryKind, Snapshot};

    let bad = |what: &str| JsError::new(&format!("snapshot: {what}"));
    let input: Value = serde_json::from_str(snapshot_json).map_err(|e| bad(&e.to_string()))?;
    let mut entries = Vec::new();
    for entry in input["entries"]
        .as_array()
        .ok_or_else(|| bad("no entries"))?
    {
        let path = entry["path"]
            .as_str()
            .ok_or_else(|| bad("entry without path"))?;
        let kind = match entry["kind"].as_str() {
            Some("file") => EntryKind::File,
            Some("folder") => EntryKind::Folder,
            _ => return Err(bad("entry kind must be file or folder")),
        };
        entries.push(Entry {
            path: path.to_string(),
            kind,
        });
    }
    let notes = input["notes"]
        .as_object()
        .ok_or_else(|| bad("no notes"))?
        .iter()
        .map(|(path, text)| {
            Ok((
                path.clone(),
                text.as_str().ok_or_else(|| bad("note text"))?.to_string(),
            ))
        })
        .collect::<Result<_, JsError>>()?;
    let today = Date::parse(input["today"].as_str().ok_or_else(|| bad("no today"))?)
        .map_err(|e| bad(&e.to_string()))?;

    Ok(Snapshot {
        entries,
        notes,
        today,
        time: input["now"]
            .as_str()
            .and_then(|t| DateTime::parse(t).ok())
            .map(|at| at.time),
        base: input["base"].as_str().map(str::to_string),
        snippets: texts(&input["snippets"]),
        bases: texts(&input["bases"]),
        peers: texts(&input["peers"]),
    })
}

/// A `{ path: text }` object of the snapshot; missing or odd values are left out.
fn texts(value: &Value) -> BTreeMap<String, String> {
    value
        .as_object()
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

/// The AI prompt for a wiki or an event as `{ text, wiki, events }`; the
/// snapshot (as for `check`) needs the text of the events concerned.
/// Fails with a message when there is nothing to process.
#[wasm_bindgen]
pub fn prompt(toml: &str, snapshot_json: &str, path: &str) -> Result<String, JsError> {
    let p = profile(toml)?;
    let snapshot = parse_snapshot(snapshot_json)?;
    let built = bubble_vault_core::prompt::build(&p, &snapshot, path)
        .map_err(|e| JsError::new(&e.to_string()))?;
    Ok(
        serde_json::json!({"text": built.text, "wiki": built.wiki, "events": built.events})
            .to_string(),
    )
}

/// The AI prompt for every wiki with unprocessed events (`ai.wikis_prompt`)
/// as `{ text, wikis, events }`, the last two as counts; `text` is empty when
/// nothing waits. The snapshot needs the text of every event.
#[wasm_bindgen(js_name = wikisPrompt)]
pub fn wikis_prompt(toml: &str, snapshot_json: &str) -> Result<String, JsError> {
    let p = profile(toml)?;
    let snapshot = parse_snapshot(snapshot_json)?;
    let (text, rows) = bubble_vault_core::prompt::wikis(&p, &snapshot).unwrap_or_default();
    let events: usize = rows.iter().map(|b| b.events.len()).sum();
    Ok(serde_json::json!({"text": text, "wikis": rows.len(), "events": events}).to_string())
}

/// The AI prompt for one task (`ai.task_prompt`): `wiki` is its owner, or
/// empty for the inbox; `base` makes the paths absolute.
#[wasm_bindgen(js_name = taskPrompt)]
pub fn task_prompt(
    toml: &str,
    base: &str,
    path: &str,
    wiki: &str,
    today: &str,
) -> Result<String, JsError> {
    let p = profile(toml)?;
    let wiki = (!wiki.is_empty()).then_some(wiki);
    Ok(bubble_vault_core::prompt::task(
        &p,
        Some(base),
        path,
        wiki,
        today,
    ))
}

/// The AI prompt for a group of tasks (`ai.tasks_prompt`): `tasks` is a JSON
/// array of `[path, wiki]` pairs, the wiki empty for the inbox.
#[wasm_bindgen(js_name = tasksPrompt)]
pub fn tasks_prompt(toml: &str, base: &str, tasks: &str, today: &str) -> Result<String, JsError> {
    let p = profile(toml)?;
    let pairs: Vec<(String, String)> =
        serde_json::from_str(tasks).map_err(|e| JsError::new(&e.to_string()))?;
    let list: Vec<(String, Option<String>)> = pairs
        .into_iter()
        .map(|(path, wiki)| (path, (!wiki.is_empty()).then_some(wiki)))
        .collect();
    Ok(bubble_vault_core::prompt::tasks(
        &p,
        Some(base),
        &list,
        today,
    ))
}

/// A wiki reduced to what the rules comparing wikis read (`category` and
/// project-meta bars), for the snapshot's `peers`.
#[wasm_bindgen(js_name = peerText)]
pub fn peer_text(text: &str) -> String {
    bubble_vault_core::rules::wikis::peer_text(text)
}

/// Run every rule over a snapshot and return the findings as JSON.
///
/// The snapshot is `{ "entries": [{ "path", "kind": "file" | "folder" }],
/// "notes": { path: text }, "today": "YYYY-MM-DD", "base"?: "/vault/dir",
/// "snippets"?: { path: css }, "bases"?: { path: text }, "peers"?: { path:
/// peerText(text) } }`. Each finding is
/// `{ id, rule, path, line, message, auto, fix }`, where `fix` is null or a
/// list of `{ op: "create" | "replace" | "rename" | "delete-empty-folder", … }`.
#[wasm_bindgen]
pub fn check(toml: &str, snapshot_json: &str) -> Result<String, JsError> {
    use bubble_vault_core::rules::check_all;

    let p = profile(toml)?;
    let snapshot = parse_snapshot(snapshot_json)?;
    let findings: Vec<Value> = check_all(&p, &snapshot)
        .iter()
        .map(|f| {
            json!({
                "id": f.id(),
                "rule": f.rule,
                "path": f.path,
                "line": f.line,
                "message": f.message,
                "auto": f.auto,
                "fix": f.fix.as_ref().map(|w| w.changes.iter().map(change).collect::<Vec<_>>()),
            })
        })
        .collect();
    Ok(Value::Array(findings).to_string())
}

/// Refuse a fix whose result would hold a finding no fix resolves: the
/// message to show, or null when the fix may go ahead. `changes_json` is the
/// finding's `fix` list as `check` returns it; the snapshot (as for `check`)
/// needs the notes the fix writes.
#[wasm_bindgen(js_name = fixGuard)]
pub fn fix_guard(
    toml: &str,
    snapshot_json: &str,
    changes_json: &str,
) -> Result<Option<String>, JsError> {
    let p = profile(toml)?;
    let snapshot = parse_snapshot(snapshot_json)?;
    let changes: Vec<Change> =
        serde_json::from_str(changes_json).map_err(|e| JsError::new(&format!("changes: {e}")))?;
    let mut plan = bubble_vault_core::writeset::WriteSet { changes };
    // Obsidian updates the links to a renamed file itself; the guard looks at
    // those edits too, like the CLI's `with_link_updates`.
    match bubble_vault_core::links::plan_link_updates(&snapshot, &plan) {
        Ok(updates) => plan.changes.extend(updates),
        Err(e) => return Ok(Some(e)),
    }
    Ok(bubble_vault_core::guard::fix_guard(&p, &snapshot, &plan).err())
}

fn setting_json(value: &bubble_vault_core::settings::Setting) -> serde_json::Value {
    use bubble_vault_core::settings::Setting;
    match value {
        Setting::Text(t) => serde_json::json!(t),
        Setting::Flag(b) => serde_json::json!(b),
        Setting::List(l) => serde_json::json!(l),
    }
}

/// `{ values: {key: value}, defaults: {key: value}, rules: [id] }` for the
/// settings tab.
#[wasm_bindgen(js_name = profileSettings)]
pub fn profile_settings(toml: &str) -> Result<String, JsError> {
    use bubble_vault_core::settings::{RULE_IDS, values};
    let p = profile(toml)?;
    let map = |list: Vec<(String, bubble_vault_core::settings::Setting)>| {
        list.iter()
            .map(|(k, v)| (k.clone(), setting_json(v)))
            .collect::<serde_json::Map<_, _>>()
    };
    let states: Vec<_> = p.tasks.states.iter().map(|s| s.id.clone()).collect();
    Ok(serde_json::json!({
        "values": map(values(&p)),
        "defaults": map(values(&Profile::default())),
        "rules": RULE_IDS.as_slice(),
        "states": states,
    })
    .to_string())
}

/// Change one setting; `value_json` is a JSON string, boolean, array of
/// strings, or `null` to reset. Returns the new profile text.
#[wasm_bindgen(js_name = profileSet)]
pub fn profile_set(toml: &str, key: &str, value_json: &str) -> Result<String, JsError> {
    use bubble_vault_core::settings::{Setting, set};
    let value: serde_json::Value = serde_json::from_str(value_json).map_err(js)?;
    let setting = match value {
        serde_json::Value::Null => None,
        serde_json::Value::String(s) => Some(Setting::Text(s)),
        serde_json::Value::Bool(b) => Some(Setting::Flag(b)),
        serde_json::Value::Array(items) => Some(Setting::List(
            items
                .into_iter()
                .map(|i| match i {
                    serde_json::Value::String(s) => Ok(s),
                    _ => Err(JsError::new("a list setting takes strings")),
                })
                .collect::<Result<_, _>>()?,
        )),
        _ => return Err(JsError::new("unsupported setting value")),
    };
    set(toml, key, setting).map_err(js)
}

/// The commented example profile, for "Create profile file".
#[wasm_bindgen(js_name = exampleProfile)]
pub fn example_profile() -> String {
    include_str!("../../../examples/profile.toml").to_string()
}

/// A frontmatter value of the plugin API: text, number, boolean or a list
/// of those. `null` is refused, as are objects.
fn api_value(key: &str, v: &Value) -> Result<bubble_vault_core::api::Value, JsError> {
    use bubble_vault_core::api::Value as V;
    Ok(match v {
        Value::String(s) => V::Text(s.clone()),
        Value::Bool(b) => V::Bool(*b),
        Value::Number(n) => V::Number(
            n.as_f64()
                .ok_or_else(|| JsError::new(&format!("frontmatter {key}: not a number")))?,
        ),
        Value::Array(items) => V::List(
            items
                .iter()
                .map(|i| match i {
                    Value::Array(_) => Err(JsError::new(&format!(
                        "frontmatter {key}: a list holds no lists"
                    ))),
                    i => api_value(key, i),
                })
                .collect::<Result<_, _>>()?,
        ),
        _ => {
            return Err(JsError::new(&format!(
                "frontmatter {key}: text, number, boolean or a list of those"
            )));
        }
    })
}

/// The plugin API's new event (`docs/plugin-api.md`): `request` is JSON
/// `{ title, parent, name?, at, source, author?, base?, frontmatter? (pairs),
/// bubble?, wiki }`, `taken` the vault's folders, `files` its files. Returns
/// `{ "path": …, "content": … }`.
#[wasm_bindgen(js_name = planEvent)]
pub fn plan_event(
    toml: &str,
    request: &str,
    taken: Vec<String>,
    files: Vec<String>,
) -> Result<String, JsError> {
    let p = profile(toml)?;
    let r: Value = serde_json::from_str(request).map_err(|e| JsError::new(&e.to_string()))?;
    let text = |key: &str| r.get(key).and_then(Value::as_str);
    let need = |key: &str| text(key).ok_or_else(|| JsError::new(&format!("{key} is required")));
    let mut frontmatter = Vec::new();
    // `[[key, value], …]`, in the caller's order.
    if let Some(pairs) = r.get("frontmatter").and_then(Value::as_array) {
        for pair in pairs {
            let (Some(key), Some(value)) = (pair.get(0).and_then(Value::as_str), pair.get(1))
            else {
                return Err(JsError::new("frontmatter: pairs of key and value"));
            };
            frontmatter.push((key.to_string(), api_value(key, value)?));
        }
    }
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let event = bubble_vault_core::api::NewEvent {
        title: need("title")?,
        parent: text("parent").unwrap_or(""),
        name: text("name"),
        at: at(&p, need("at")?)?,
        author: text("author")
            .filter(|a| !a.trim().is_empty())
            .unwrap_or(&p.author),
        source: need("source")?,
        base: text("base"),
        frontmatter: &frontmatter,
        bubble: text("bubble"),
        wiki: r.get("wiki").and_then(Value::as_bool).unwrap_or(true),
        files: &files,
    };
    let change = bubble_vault_core::api::plan_event(&p, &event, |f| taken.iter().any(|t| t == f))
        .map_err(|e| JsError::new(&e.to_string()))?;
    match change {
        Change::Create { path, content } => {
            Ok(json!({ "path": path, "content": content }).to_string())
        }
        _ => Err(JsError::new("the event planned an unexpected change")),
    }
}

/// A human bubble by `author` (the profile's author when empty): the
/// plugin API's `addBubble`.
#[wasm_bindgen(js_name = addBubbleBy)]
pub fn add_bubble_by(
    toml: &str,
    note: &str,
    at_text: &str,
    text: &str,
    source: &str,
    author: &str,
) -> Result<String, JsError> {
    let p = profile(toml)?;
    let bubble = Bubble {
        at: at(&p, at_text)?,
        speaker: Speaker::Human,
        author: if author.trim().is_empty() {
            &p.author
        } else {
            author
        },
        source,
        text,
    };
    activity::add_bubble(&p, note, &bubble).map_err(|e| JsError::new(&e.to_string()))
}
