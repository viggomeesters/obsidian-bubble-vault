//! `bvault task create`: one complete task from stdin, with the next id, in
//! one checked write. What the task needs and looks like is decided in
//! [`bubble_vault_core::task_create`]; this module reads the vault, keeps
//! two creates on one machine apart and prints the result.

use std::fs;
use std::io::IsTerminal;
use std::path::Path;

use bubble_vault_core::task_create::{self, Input, Match, Planned, Request, labels};
use bubble_vault_core::{Profile, WriteSet};
use serde_json::{Value, json};

use crate::checker::{snapshot, today};
use crate::{Exit, Flags, clock, load, report};

pub(crate) const HELP: &str = "\
bvault task create — one complete task in one command

USAGE:
  bvault task create --vault <dir> --author <name> [--allow-similar] [--dry-run]
                [--json] [--at <YYYY-MM-DDTHH:MM>] [--today <YYYY-MM-DD>] < task.txt

EXAMPLE:
  bvault task create --vault ~/Notes --author Claude <<'TASK'
  title: Have the cargo bike serviced before the holiday
  dossier: bikes
  kind: action
  priority: normal
  assignee: Alex
  search: bike repair, brakes
  request: the brakes squeal again,
    can you put that on the list?
  source: [[20300102-call-bike-shop]]
  plan: 2030-01-07
  deadline: 2030-02-01
  deadline reason: the holiday starts on 2 February
  depends on: T-12
  done when: the brakes are quiet and the invoice is in the dossier

  **Why:** the shop needs two weeks in spring.

  - [ ] make an appointment
  - [ ] take the bike there
  TASK

INPUT:
  `field: value` lines, a blank line, then an optional description in Markdown.
  An indented line goes on with the field above it; `request` and `done when`
  keep their line breaks. Case does not matter; the Dutch names work too.

  title            the whole title (titel)
  dossier          folder name, path or link of a dossier or contact wiki, or
                   inbox; without it the inbox
  kind             kind of task (soort)
  priority         priority (prioriteit)
  assignee         who does it (uitvoerder)
  search           words that find the same task, comma-separated (zoek)
  request          the user's literal words; written in the name of the
                   profile's author (vraag)
  source           link or description of where it comes from (bron)
  done when        outcomes that can be checked (klaar als)
  plan, deadline   YYYY-MM-DD, today, tomorrow, +N, next-monday (plandatum,
                   uiterlijk)
  deadline reason  why that date (deadline reden)
  depends on       ids of tasks that exist, comma-separated (hangt af van)

  Which fields are required, the id and the frontmatter keys come from
  [tasks.create] in the profile; the allowed values come from [schema].

--author names who writes the task; everything but the request is in that name.
A task that is probably the same stops the create (exit 1, nothing written):
update that task, or repeat with --allow-similar. Related tasks are only shown.
Problems with the input are listed together (exit 2, nothing written).
--dry-run does everything except writing.";

const FLAGS: [&str; 8] = [
    "vault",
    "author",
    "allow-similar",
    "dry-run",
    "json",
    "at",
    "today",
    "stdin",
];

pub(crate) fn create(flags: &Flags) -> Result<Exit, String> {
    if let Some(flag) = flags.unknown(&FLAGS) {
        return Err(format!(
            "task create takes no --{flag}; the task's fields go on stdin (see bvault task create --help)"
        ));
    }
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let mut stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Err("give the task on stdin; see bvault task create --help".into());
    }
    let mut text = String::new();
    std::io::Read::read_to_string(&mut stdin, &mut text)
        .map_err(|e| format!("could not read stdin: {e}"))?;
    let (input, mut errors) = task_create::parse(&text);
    let author = flags.get("author").map(str::trim).unwrap_or("");
    if author.is_empty() {
        errors.push(format!(
            "--author <name> is missing: who writes this task, such as the agent's name or {}",
            profile.author
        ));
    }
    // The author is checked with the rest, under a name that always works.
    let author = if author.is_empty() { "?" } else { author };
    let at = clock::at(flags, &profile)?;
    let today = today(flags)?;
    let dry = flags.has("dry-run");

    // The vault is read and written under one lock, so two creates never
    // take the same id.
    let _lock = (!dry).then(|| lock(&root)).transpose()?;
    // Something else (a capture) can still take the package name between
    // planning and writing; plan again with the next suffix.
    for _ in 0..5 {
        let snap = snapshot(&root, &profile, today)?;
        let notes = crate::raw::all_notes(&root, &snap);
        let planned = task_create::plan(
            &profile,
            Request {
                input: &input,
                errors: errors.clone(),
                author,
                at,
                today,
                notes: &notes,
                entries: &snap.entries,
                base: root.to_str(),
            },
            |rel| fs::symlink_metadata(root.join(rel)).is_ok(),
        )
        .map_err(|errors| format!("nothing written:\n- {}", errors.join("\n- ")))?;
        let refused = !planned.similar.duplicates.is_empty() && !flags.has("allow-similar");
        if !dry && !refused {
            let plan = WriteSet {
                changes: vec![planned.change.clone()],
            };
            if let Err(error) = bubble_vault_fs::apply(&root, &plan) {
                let message = String::from(error);
                if message.ends_with("already exists; nothing written") {
                    continue;
                }
                return Err(message);
            }
        }
        print(flags, &profile, &input, &planned, !dry && !refused, refused);
        return Ok(if refused { Exit::Findings } else { Exit::Clean });
    }
    Err("the package name kept being taken while planning; nothing written".into())
}

/// An exclusive lock for this vault on this machine, held until the file is
/// dropped. The vault folder itself is locked, so no lock file is left
/// behind or synced.
#[cfg(unix)]
fn lock(root: &Path) -> Result<fs::File, String> {
    let file = fs::File::open(root).map_err(|e| format!("{}: {e}", root.display()))?;
    file.lock()
        .map_err(|e| format!("could not lock {}: {e}", root.display()))?;
    Ok(file)
}

/// A folder cannot be locked here, so a file in the profile folder is.
#[cfg(not(unix))]
fn lock(root: &Path) -> Result<fs::File, String> {
    let dir = root.join(".bubble-vault");
    let path = dir.join("task-create.lock");
    let fail = |e: std::io::Error| format!("could not lock {}: {e}", path.display());
    fs::create_dir_all(&dir).map_err(fail)?;
    let file = fs::File::create(&path).map_err(fail)?;
    file.lock().map_err(fail)?;
    Ok(file)
}

fn print(
    flags: &Flags,
    profile: &Profile,
    input: &Input,
    planned: &Planned,
    applied: bool,
    refused: bool,
) {
    let changes = std::slice::from_ref(&planned.change);
    if flags.has("json") {
        // A refused create planned nothing the caller can use.
        let changes = if refused { &[][..] } else { changes };
        let path = (!refused).then_some(planned.path.as_str());
        let mut out = report::result_value(flags, applied, path, changes, None);
        out["refused"] = json!(refused.then_some("similar"));
        out["task"] = json!({
            "id": planned.id.as_ref().filter(|_| !refused),
            "title": planned.title,
            "owner": planned.owner,
            "kind": input.get("kind"),
            "priority": input.get("priority"),
            "assignee": input.get("assignee"),
            "plan": planned.plan.map(|d| d.to_string()),
            "deadline": planned.deadline.map(|d| d.to_string()),
            "done_when": input.get("done_when"),
        });
        out["duplicates"] = planned.similar.duplicates.iter().map(match_json).collect();
        out["related"] = planned.similar.related.iter().map(match_json).collect();
        println!("{out}");
        return;
    }
    if applied {
        println!("{}", planned.path);
    } else if !refused {
        println!("would create {}", planned.path);
    }
    for (name, list) in [
        ("probably the same", &planned.similar.duplicates),
        ("related", &planned.similar.related),
    ] {
        for m in list {
            println!(
                "{name}: {}  {}  {}  ({})",
                m.id.as_deref().unwrap_or("-"),
                m.status.as_deref().unwrap_or("-"),
                m.title,
                m.path
            );
        }
    }
    if planned.similar.duplicates.is_empty() && planned.similar.related.is_empty() {
        println!("no similar task found");
    }
    if refused {
        println!("nothing written: update that task, or repeat with --allow-similar");
        return;
    }
    let l = labels(profile.locale);
    let dates: Vec<String> = [(l.deadline, planned.deadline), (l.plan, planned.plan)]
        .iter()
        .filter_map(|(name, date)| date.map(|d| format!("{} {d}", name.to_lowercase())))
        .collect();
    let row = [
        planned.id.as_deref().unwrap_or("-").to_string(),
        planned.title.clone(),
        input.get("priority").unwrap_or("-").to_string(),
        if dates.is_empty() {
            "-".to_string()
        } else {
            dates.join(", ")
        },
        input.get("done_when").unwrap_or("-").to_string(),
    ]
    .map(|cell| cell.replace('|', "\\|").replace('\n', " "));
    println!(
        "\n| {} |\n|---|---|---|---|---|\n| {} |",
        [l.number, l.task, l.priority, l.date, l.done_when].join(" | "),
        row.join(" | ")
    );
}

fn match_json(m: &Match) -> Value {
    json!({
        "id": m.id,
        "title": m.title,
        "status": m.status,
        "closed": m.closed,
        "owner": m.owner,
        "path": m.path,
        "score": m.score,
    })
}
