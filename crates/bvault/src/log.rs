//! `bvault log`: the latest entries of the action log the plugin writes to
//! `.bubble-vault/log.jsonl` (and `log.1.jsonl` after it rotates). Reads only.

use std::fs;
use std::path::Path;

use crate::{Flags, report};

const LOG_PATH: &str = ".bubble-vault/log.jsonl";
const LOG_OLD: &str = ".bubble-vault/log.1.jsonl";
const DEFAULT_LINES: usize = 20;

pub(crate) fn show(flags: &Flags) -> Result<(), String> {
    let vault = Path::new(flags.required("vault")?);
    if !vault.is_dir() {
        return Err(format!("vault folder not found: {}", vault.display()));
    }
    let lines = match flags.get("lines") {
        Some(n) => n
            .parse::<usize>()
            .map_err(|_| format!("--lines takes a number, not '{n}'"))?,
        None => DEFAULT_LINES,
    };
    let action = flags.get("action");
    let mut entries = Vec::new();
    let mut unreadable = 0;
    for file in [LOG_OLD, LOG_PATH] {
        // A torn write or a sync merge may leave bad bytes: that line is
        // unreadable, the rest still shows.
        let text = match fs::read(vault.join(file)) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("{file}: {e}")),
        };
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            match serde_json::from_str::<serde_json::Value>(line) {
                Ok(entry) if entry.is_object() => entries.push(entry),
                _ => unreadable += 1,
            }
        }
    }
    if let Some(action) = action {
        entries.retain(|e| e["action"].as_str() == Some(action));
    }
    let shown = &entries[entries.len().saturating_sub(lines)..];
    if flags.has("json") {
        let out = serde_json::json!({
            "schema": report::LOG_SCHEMA,
            "total": entries.len(),
            "unreadable": unreadable,
            "entries": shown,
        });
        println!("{out}");
        return Ok(());
    }
    if entries.is_empty() {
        match action {
            Some(action) => println!("No log entries for action '{action}'."),
            None => println!("No log entries in {LOG_PATH}."),
        }
    }
    for e in shown {
        println!("{}", human(e));
    }
    if unreadable > 0 {
        eprintln!("bvault: skipped {unreadable} unreadable log lines");
    }
    Ok(())
}

/// One entry as text: time, action, path and result on the first line, then
/// messages, the error and its stack indented below.
fn human(e: &serde_json::Value) -> String {
    let field = |k: &str| e[k].as_str().unwrap_or("");
    let mut head = format!("{}  {}", field("at"), field("action"));
    for k in ["path", "result"] {
        if !field(k).is_empty() {
            head.push_str("  ");
            head.push_str(field(k));
        }
    }
    let mut out = vec![head];
    if let Some(list) = e["messages"].as_array() {
        out.extend(
            list.iter()
                .filter_map(|m| m.as_str())
                .map(|m| format!("    {m}")),
        );
    }
    if !field("error").is_empty() {
        out.push(format!("    error: {}", field("error")));
    }
    // A V8 stack starts with the message again; a WebKit stack does not.
    let stack = field("stack");
    let error = field("error");
    let skip = usize::from(
        stack
            .lines()
            .next()
            .is_some_and(|l| !error.is_empty() && l.contains(error)),
    );
    out.extend(
        stack
            .lines()
            .skip(skip)
            .map(|l| format!("      {}", l.trim())),
    );
    out.join("\n")
}
