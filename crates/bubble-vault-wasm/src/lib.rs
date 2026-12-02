//! WebAssembly bindings for the Obsidian plugin.
//!
//! Every function takes the profile as TOML text (empty means defaults) and
//! returns plain strings or JSON, so the plugin needs no generated types.

use bubble_vault_core::activity::{self, Bubble, Speaker};
use bubble_vault_core::capture::{self, Capture, Kind};
use bubble_vault_core::date::DateTime;
use bubble_vault_core::to_bubbles::{self, Request};
use bubble_vault_core::{Change, Profile};
use wasm_bindgen::prelude::*;

fn profile(toml: &str) -> Result<Profile, JsError> {
    Profile::from_toml(toml).map_err(|e| JsError::new(&format!("profile.toml: {e}")))
}

fn at(text: &str) -> Result<DateTime, JsError> {
    DateTime::parse(text).map_err(|e| JsError::new(&e.to_string()))
}

/// The profile as JSON, after validation.
#[wasm_bindgen(js_name = loadProfile)]
pub fn load_profile(toml: &str) -> Result<String, JsError> {
    let p = profile(toml)?;
    let states: Vec<_> = p
        .tasks
        .states
        .iter()
        .map(|s| serde_json::json!({ "id": s.id, "label": s.label }))
        .collect();
    Ok(serde_json::json!({
        "author": p.author,
        "heading": p.activity.heading,
        "dayCallout": p.activity.day_callout,
        "messageCallout": p.activity.message_callout,
        "inbox": p.folders.inbox,
        "taskField": p.tasks.field,
        "taskStates": states,
        "noteSource": p.capture.note_source,
        "taskSource": p.capture.task_source,
    })
    .to_string())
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
        at: at(at_text)?,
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

/// `{ "note": …, "count": n }`. `from`/`to` are zero-based lines of a
/// selection; pass -1 for both to move the loose text below the title.
#[wasm_bindgen(js_name = noteToBubbles)]
pub fn note_to_bubbles(
    toml: &str,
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
            at: at(at_text)?,
            author: &p.author,
            source,
            lines,
        },
    )
    .map_err(|e| JsError::new(&e.to_string()))?;
    Ok(serde_json::json!({ "note": moved.note, "count": moved.count }).to_string())
}

/// `{ "path": …, "content": … }` for a Quick Note or Quick Task. `taken`
/// lists the vault-relative folders that already exist in the inbox.
#[wasm_bindgen(js_name = planCapture)]
pub fn plan_capture(
    toml: &str,
    task: bool,
    text: &str,
    at_text: &str,
    taken: Vec<String>,
) -> Result<String, JsError> {
    let p = profile(toml)?;
    let change = capture::plan(
        &p,
        &Capture {
            kind: if task { Kind::Task } else { Kind::Note },
            text,
            at: at(at_text)?,
            author: &p.author,
        },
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

/// Run every rule over a snapshot and return the findings as JSON.
///
/// The snapshot is `{ "entries": [{ "path", "kind": "file" | "folder" }],
/// "notes": { path: text }, "today": "YYYY-MM-DD" }`. Each finding is
/// `{ id, rule, path, line, message, auto, fix }`, where `fix` is null or a
/// list of `{ op: "create" | "replace" | "rename" | "delete-empty-folder", … }`.
#[wasm_bindgen]
pub fn check(toml: &str, snapshot_json: &str) -> Result<String, JsError> {
    use bubble_vault_core::date::Date;
    use bubble_vault_core::rules::{Entry, EntryKind, Snapshot, check_all};
    use serde_json::{Value, json};

    let p = profile(toml)?;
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

    let change = |c: &Change| match c {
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
    };
    let findings: Vec<Value> = check_all(
        &p,
        &Snapshot {
            entries,
            notes,
            today,
        },
    )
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
