//! `bvault task …` and `bvault move`. With `--note` they edit the vault
//! directly (Route A); without it they hand the action to the plugin, which
//! acts on the note open in Obsidian (Route B).

use std::fs;

use bubble_vault_core::Change;
use bubble_vault_core::activity::Speaker;
use bubble_vault_core::date::{Date, DateTime};
use bubble_vault_core::move_note::{
    MoveError, OwnerAction, OwnerMove, plan_folder_move, plan_move, plan_owner_move_links,
    plan_package,
};
use bubble_vault_core::rules::EntryKind;
use bubble_vault_core::rules::layout::{NoteKind, note_kind};
use bubble_vault_core::task::{self, DateField, FromNote};

use crate::checker::{apply, describe, snapshot, today, with_link_updates};
use bubble_vault_fs::{CreateError, apply_create, apply_replace, inside};

use crate::{Exit, Flags, handoff, load, report, writes};

fn at(flags: &Flags, profile: &bubble_vault_core::Profile) -> Result<DateTime, String> {
    crate::clock::at(flags, profile)
}

/// Read a note, change it, and write it back (or print it with --dry-run).
fn edit(
    flags: &Flags,
    rel: &str,
    change: impl FnOnce(&str) -> Result<String, String>,
    done: &str,
) -> Result<(), String> {
    let (vault, _, _) = load(flags)?;
    let path = inside(&vault, rel)?;
    if !path.is_file() {
        return Err(format!("not a note file: {rel}"));
    }
    let before = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let expects = crate::expect::parse(flags)?;
    crate::expect::check(&expects, &vault, Some(rel), |p| {
        (p == rel).then(|| before.clone())
    })?;
    let after = change(&before)?;
    let unchanged = after == before;
    let before_text = before.clone();
    let change = Change::Replace {
        path: rel.to_string(),
        before,
        after,
    };
    let changes = if unchanged {
        &[][..]
    } else {
        std::slice::from_ref(&change)
    };
    if flags.has("dry-run") {
        if !report::result_with(flags, false, Some(rel), changes, Some(&before_text))
            && let Change::Replace { after, .. } = &change
        {
            print!("{after}");
        }
        return Ok(());
    }
    if unchanged {
        if !report::result_with(flags, false, Some(rel), changes, Some(&before_text)) {
            println!("{rel} unchanged");
        }
        return Ok(());
    }
    apply_replace(&path, &change)?;
    if !report::result(flags, true, Some(rel), changes) {
        println!("{done} {rel}");
    }
    Ok(())
}

/// Hand a task action to the plugin. It writes as the profile's author, so
/// another `--author` is refused instead of lost.
fn handoff_task(flags: &Flags, action: &str, params: &[(&str, &str)]) -> Result<(), String> {
    if let Some(author) = flags.get("author") {
        let (_, profile, _) = load(flags)?;
        if Speaker::of(&profile, author) != Speaker::Human {
            return Err(format!(
                "--author {author} needs --note <path>: without it the plugin writes the bubble as {}",
                profile.author
            ));
        }
    }
    handoff(flags, action, params)
}

pub(crate) fn status(flags: &Flags, state: &str) -> Result<(), String> {
    let reason = flags.get("reason").unwrap_or("");
    let Some(rel) = flags.get("note") else {
        return handoff_task(
            flags,
            "task.status",
            &[("state", state), ("reason", reason)],
        );
    };
    let (_, profile, _) = load(flags)?;
    let at = at(flags, &profile)?;
    let author = flags.get("author").unwrap_or(&profile.author).to_string();
    edit(
        flags,
        rel,
        |note| {
            task::set_status(&profile, note, state, Some(reason), at, &author)
                .map_err(|e| e.to_string())
        },
        "set status of",
    )
}

/// `task convert task|note --note <path>`: a note becomes a task, a task a
/// note, with a bubble that logs it.
pub(crate) fn convert(flags: &Flags, to: &str) -> Result<(), String> {
    let rel = flags
        .get("note")
        .ok_or("task convert needs --note <path>")?;
    let (vault, profile, _) = load(flags)?;
    let at = at(flags, &profile)?;
    let author = flags.get("author").unwrap_or(&profile.author).to_string();
    // The category of the wiki the note is in, for the task category.
    let owner = bubble_vault_core::capture::owner(&profile, rel).and_then(|folder| {
        let name = folder.rsplit('/').next().unwrap_or(&folder).to_string();
        let text = fs::read_to_string(inside(&vault, &format!("{folder}/{name}.md")).ok()?).ok()?;
        bubble_vault_core::frontmatter::get(&text, "category")
    });
    edit(
        flags,
        rel,
        |note| {
            match to {
                "task" => task::to_task(&profile, rel, note, owner.as_deref(), at, &author),
                _ => task::to_note(&profile, rel, note, at, &author),
            }
            .map_err(|e| e.to_string())
        },
        &format!("converted to {to}:"),
    )
}

/// `task plan`, `task today` and `task deadline`.
pub(crate) fn date(flags: &Flags, which: &str) -> Result<(), String> {
    let (field, action) = match which {
        "plan" | "today" => (DateField::Plan, format!("task.{which}")),
        _ => (DateField::Deadline, "task.deadline".to_string()),
    };
    let date: Option<Date> = match (which, flags.get("date"), flags.has("clear")) {
        ("today", None, false) => Some(today(flags)?),
        ("today", ..) => return Err("task today takes no --date or --clear".into()),
        (_, Some(_), true) | (_, None, false) => {
            return Err(format!("task {which} needs --date <YYYY-MM-DD> or --clear"));
        }
        (_, Some(text), false) => match task::Shift::parse(text) {
            Some(shift) => {
                let (_, profile, _) = load(flags)?;
                Some(task::shift_date(&profile, shift, today(flags)?))
            }
            None => Some(Date::parse(text).map_err(|e| e.to_string())?),
        },
        (_, None, true) => None,
    };
    let Some(rel) = flags.get("note") else {
        let text = date.map(|d| d.to_string()).unwrap_or_default();
        let value = if which == "today" { "" } else { text.as_str() };
        let clear = if flags.has("clear") { "1" } else { "" };
        let reason = flags.get("reason").unwrap_or("");
        return handoff_task(
            flags,
            &action,
            &[("date", value), ("clear", clear), ("reason", reason)],
        );
    };
    let (_, profile, _) = load(flags)?;
    let at = at(flags, &profile)?;
    let author = flags.get("author").unwrap_or(&profile.author).to_string();
    let reason = flags.get("reason");
    edit(
        flags,
        rel,
        |note| {
            task::set_or_confirm_date(&profile, note, field, date, reason, at, &author)
                .map_err(|e| e.to_string())
        },
        if date.is_some() {
            "set date in"
        } else {
            "cleared date in"
        },
    )
}

/// `task wait`: status `tasks.waiting_state` and a plan date
/// `tasks.waiting_days` days after today (`--today` overrides it).
pub(crate) fn wait(flags: &Flags) -> Result<(), String> {
    let reason = flags.get("reason").unwrap_or("");
    let Some(rel) = flags.get("note") else {
        return handoff_task(flags, "task.wait", &[("reason", reason)]);
    };
    let (_, profile, _) = load(flags)?;
    let at = at(flags, &profile)?;
    let today = today(flags)?;
    let author = flags.get("author").unwrap_or(&profile.author).to_string();
    let reason = flags.get("reason");
    edit(
        flags,
        rel,
        |note| task::wait(&profile, note, today, reason, at, &author).map_err(|e| e.to_string()),
        "waiting:",
    )
}

/// `task from-note --note <path> --lines <a-b>` (one-based, inclusive).
pub(crate) fn from_note(flags: &Flags) -> Result<(), String> {
    let Some(rel) = flags.get("note") else {
        return handoff_task(flags, "task.from-selection", &[]);
    };
    let lines = flags.required("lines")?;
    let parse = |n: &str| {
        n.trim()
            .parse::<usize>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(|| format!("--lines takes <first>-<last>, counted from 1: {lines}"))
    };
    let (from, to) = match lines.split_once('-') {
        Some((a, b)) => (parse(a)?, parse(b)?),
        None => (parse(lines)?, parse(lines)?),
    };
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let snap = snapshot(&root, &profile, today(flags)?)?;
    let source = snap
        .notes
        .get(rel)
        .ok_or_else(|| format!("not a note in this vault: {rel}"))?;
    let files: Vec<&str> = snap
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .map(|e| e.path.as_str())
        .collect();
    let author = flags.get("author").unwrap_or(&profile.author).to_string();
    let owner = bubble_vault_core::capture::owner_category(&profile, rel, |p| {
        snap.notes.get(p).map(String::as_str)
    });
    let plan = task::from_note(
        &profile,
        &FromNote {
            source_path: rel,
            source,
            from: from.min(to) - 1,
            to: from.max(to) - 1,
            at: at(flags, &profile)?,
            author: &author,
            files: &files,
            base: root.to_str(),
            title: flags.get("title"),
            owner: owner.as_deref(),
        },
        |path| fs::symlink_metadata(root.join(path)).is_ok(),
    )
    .map_err(|e| e.to_string())?;
    let [
        Change::Create { path, content },
        replace @ Change::Replace { .. },
    ] = plan.changes.as_slice()
    else {
        return Err("internal: Task from Note planned an unexpected change".into());
    };
    if flags.has("dry-run") {
        if report::result(flags, false, Some(path), &plan.changes) {
            return Ok(());
        }
        println!("{path}");
        print!("{content}");
        if let Change::Replace { after, .. } = replace {
            println!("\n{rel}");
            print!("{after}");
        }
        return Ok(());
    }
    // Check the source first, so a stale plan creates nothing.
    let source_file = inside(&root, rel)?;
    if fs::read_to_string(&source_file).ok().as_ref() != Some(source) {
        return Err(format!("{rel} changed while planning; nothing written"));
    }
    match apply_create(&root, path, content) {
        Ok(()) => {}
        Err(CreateError::Taken) => {
            return Err(format!("{path} appeared while planning; try again"));
        }
        Err(CreateError::Other(message)) => return Err(message.into()),
    }
    apply_replace(&source_file, replace)
        .map_err(|e| format!("created {path}, but could not add the bubble to {rel}: {e}"))?;
    if !report::result(flags, true, Some(path), &plan.changes) {
        println!("{path}");
    }
    Ok(())
}

/// `bvault move --note <note> --to <folder>`. An event or task goes into
/// the wiki `--to` through the owner route (Back, Finder, owner links, task
/// category, a bubble), written like `apply`; a folder that is no dossier or
/// contact wiki is refused unless `--plain` moves the package as it is.
/// Other notes move their folder (or themselves) and update links.
pub(crate) fn move_note(flags: &Flags) -> Result<Exit, String> {
    let to = flags.required("to")?;
    let Some(rel) = flags.get("note") else {
        if flags.has("plain") {
            return Err("--plain needs --note".into());
        }
        handoff(flags, "note.move", &[("to", to)])?;
        return Ok(Exit::Clean);
    };
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let rel = rel.trim_start_matches("./").trim_matches('/');
    inside(&root, rel)?;
    let snap = snapshot(&root, &profile, today(flags)?)?;
    let expects = crate::expect::parse(flags)?;
    crate::expect::check(&expects, &root, Some(rel), |p| snap.notes.get(p).cloned())?;
    if !flags.has("plain") && note_kind(&profile, rel) == Some(NoteKind::Event) {
        return move_to_owner(flags, &root, &profile, &snap, rel, to);
    }
    let change = plan_move(&profile, rel, to, &snap.entries).map_err(|e| e.to_string())?;
    let mut plan = with_link_updates(&snap, &bubble_vault_core::WriteSet::single(change), true)?;
    let skipped = writes::add_scope_links(flags, &root, &profile, &snap, &mut plan)?;
    let dry = flags.has("dry-run");
    if !dry {
        apply(&root, &plan)?;
    }
    for path in &skipped {
        eprintln!("{}", writes::skipped_note(path));
    }
    let primary = snap.notes.get(rel).map(|t| (rel, t.as_str()));
    if report::result_plan(flags, !dry, Some(rel), &plan, primary) {
        return Ok(Exit::Clean);
    }
    for change in &plan.changes {
        println!("{} {}", if dry { "would" } else { "did" }, describe(change));
    }
    Ok(Exit::Clean)
}

/// Move the event or task `note` into the wiki `to` (its folder or its
/// note), as Move note in the plugin does.
fn move_to_owner(
    flags: &Flags,
    root: &std::path::Path,
    profile: &bubble_vault_core::Profile,
    snap: &bubble_vault_core::rules::Snapshot,
    note: &str,
    to: &str,
) -> Result<Exit, String> {
    let to = to.trim_matches('/');
    // The wiki note names its folder too.
    let owner = match to.strip_suffix(".md").and_then(|o| o.rsplit_once('/')) {
        Some((folder, _)) => folder,
        None => to,
    };
    let text = snap
        .notes
        .get(note)
        .ok_or_else(|| format!("not a note file: {note}"))?;
    let m = OwnerMove {
        note,
        text,
        owner,
        action: OwnerAction::Move,
        at: at(flags, profile)?,
        base: root.to_str(),
        old_category: None,
        new_category: None,
    };
    let mut plan = plan_owner_move_links(profile, snap, &m).map_err(|e| match e {
        MoveError::NotAnOwner(folder) => format!(
            "'{folder}' is not a dossier or contact wiki; an event or task moves into a wiki (its owner). Use --plain to move the package into that folder as it is"
        ),
        other => other.to_string(),
    })?;
    let skipped = writes::add_scope_links(flags, root, profile, snap, &mut plan)?;
    writes::apply_move_plan(flags, root, profile, &plan, &skipped, Some((note, text)))
}

/// `bvault move <folder> <target>`: move or rename a whole folder and
/// update every link, through the same check and transaction as `apply`.
pub(crate) fn move_folder(flags: &Flags, from: &str, to: &str) -> Result<Exit, String> {
    if flags.has("note") || flags.has("to") {
        return Err("move <folder> <target> takes no --note or --to".into());
    }
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let snap = snapshot(&root, &profile, today(flags)?)?;
    // A bare --expect-sha256 is for the folder note.
    let from_clean = from.trim_start_matches("./").trim_matches('/');
    let name = from_clean.rsplit('/').next().unwrap_or(from_clean);
    let folder_note = format!("{from_clean}/{name}.md");
    let primary = snap
        .notes
        .get(&folder_note)
        .map(|t| (folder_note.as_str(), t.as_str()));
    let expects = crate::expect::parse(flags)?;
    crate::expect::check(&expects, &root, primary.map(|p| p.0), |p| {
        snap.notes.get(p).cloned()
    })?;
    let mut plan = plan_folder_move(&profile, &snap, from, to).map_err(|e| e.to_string())?;
    let skipped = writes::add_scope_links(flags, &root, &profile, &snap, &mut plan)?;
    writes::apply_move_plan(flags, &root, &profile, &plan, &skipped, primary)
}

/// `bvault package <note>`: turn a loose note into `<slug>/<slug>.md` and
/// update every link, through the same check and transaction as `apply`.
pub(crate) fn package(flags: &Flags, note: &str) -> Result<Exit, String> {
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    inside(&root, note)?;
    let snap = snapshot(&root, &profile, today(flags)?)?;
    let expects = crate::expect::parse(flags)?;
    crate::expect::check(&expects, &root, Some(note), |p| snap.notes.get(p).cloned())?;
    let mut plan = plan_package(&profile, &snap, note).map_err(|e| e.to_string())?;
    let skipped = writes::add_scope_links(flags, &root, &profile, &snap, &mut plan)?;
    let primary = snap.notes.get(note).map(|t| (note, t.as_str()));
    writes::apply_move_plan(flags, &root, &profile, &plan, &skipped, primary)
}

/// `bvault task list`: the task notes and when each open one is due. Reads
/// only.
pub(crate) fn list(flags: &Flags) -> Result<(), String> {
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let scope = crate::find::scope(flags, &root)?;
    let today = today(flags)?;
    let snap = snapshot(&root, &profile, today)?;
    let notes = crate::find::scoped(&snap, &profile, scope.as_deref());
    let tasks = task::list(&profile, notes, today, flags.has("all"));
    if flags.has("json") {
        let out = serde_json::json!({
            "schema": report::TASKS_SCHEMA,
            "today": today.to_string(),
            "scope": scope,
            "tasks": tasks.iter().map(|t| serde_json::json!({
                "path": t.path,
                "title": t.title,
                "state": t.state,
                "status": t.status,
                "plan": t.plan,
                "deadline": t.deadline,
                "closed": t.closed,
                "bucket": t.bucket.map(|b| b.id()),
            })).collect::<Vec<_>>(),
        });
        println!("{out}");
        return Ok(());
    }
    for t in &tasks {
        let bucket = t.bucket.map_or("closed", |b| b.id());
        let mut line = format!(
            "{bucket:<9}  {}  {}  {}",
            t.path,
            t.title,
            t.status.as_deref().unwrap_or("-")
        );
        if let Some(plan) = &t.plan {
            line.push_str(&format!("  plan {plan}"));
        }
        if let Some(deadline) = &t.deadline {
            line.push_str(&format!("  deadline {deadline}"));
        }
        println!("{line}");
    }
    Ok(())
}
