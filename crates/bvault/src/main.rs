//! `bvault`: the Bubble Vault command line. Launchers, scripts and agents
//! call it to act on a vault while Obsidian is closed or in the background.

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use bubble_vault_core::activity::{Bubble, Provenance, Speaker, add_bubble_with};
use bubble_vault_core::capture::{self, Capture, Kind};
use bubble_vault_core::date::{Date, DateTime};
use bubble_vault_core::event::package_note_path;
use bubble_vault_core::profile::PROFILE_PATH;
use bubble_vault_core::uri;
use bubble_vault_core::{Change, Profile};
use bubble_vault_fs::{CreateError, apply_create, apply_replace, inside};

mod adopt;
mod assign;
mod backlog;
mod bookmark;
mod changed;
mod checker;
mod clock;
mod create;
mod expect;
mod find;
mod identity;
mod inbox;
mod journal;
mod log;
mod mail;
mod processed;
mod raw;
mod report;
mod route;
mod tasks;
mod wiki;
mod writes;

/// How a command ended when it did not fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Exit {
    /// Done, nothing to report.
    Clean,
    /// Done, with findings (exit code 1).
    Findings,
}

const USAGE: &str = "\
bvault — Bubble Vault command line

USAGE:
  bvault version [--require <range>] [--json]
  bvault profile check --vault <dir> [--json]
  bvault check --vault <dir> [--paths <path>... | --folder <dir> | --changed-since <rev>] [--json] [--today <YYYY-MM-DD>]
  bvault fix <id> --vault <dir> [--with-links] [--dry-run] [--json] [--today <YYYY-MM-DD>]
  bvault fix --all --vault <dir> [--rule <rule>] [--paths <path>… | --folder <dir>] [--with-links] [--dry-run] [--json] [--today <YYYY-MM-DD>]
  bvault fix --stdin --path <note> [--vault <dir>] [--json] [--today <YYYY-MM-DD>]
  bvault write-check --vault <dir> [--json] [--today <YYYY-MM-DD>]   (write set JSON on stdin)
  bvault apply --vault <dir> [--dry-run] [--allow-findings] [--json] [--today <YYYY-MM-DD>]
  bvault event path --date <YYYY-MM-DD> --title <text> [--parent <folder>] [--json]
  bvault bubble --vault <dir> --note <path> --text <text>
                [--at <YYYY-MM-DDTHH:MM[±HH:MM|Z]> | --at <YYYY-MM-DD> | --at unknown]
                [--invocation <id>] [--author <name>] [--source <label>] [--dry-run]
  bvault capture note|task --vault <dir> (--text <text> | --stdin)
                [--into <folder> | --route auto] [--placed-by <name>]
                [--at <YYYY-MM-DDTHH:MM>] [--author <name>] [--dry-run] [--json]
  bvault capture bookmark <url> --vault <dir> [--title <title>] [--into <folder>] [--anywhere]
                [--at <YYYY-MM-DDTHH:MM>] [--author <name>] [--dry-run] [--json]
  bvault task create --vault <dir> --author <name> [--allow-similar] [--dry-run] [--json]
                [--at <YYYY-MM-DDTHH:MM>]   (the task on stdin; --help shows an example)
  bvault task status <state> --vault <dir> [--note <path>] [--reason <text>]
                [--at <YYYY-MM-DDTHH:MM>] [--author <name>] [--dry-run]
  bvault task plan|deadline --vault <dir> [--note <path>] (--date <YYYY-MM-DD|today|tomorrow|+N|next-workday|next-monday|weekend|next-week|wait> | --clear) [--today <YYYY-MM-DD>] [--reason <text>] [--at <time>] [--author <name>] [--dry-run]
  bvault task wait --vault <dir> [--note <path>] [--today <YYYY-MM-DD>] [--reason <text>] [--at <time>] [--author <name>] [--dry-run]
  bvault task today --vault <dir> [--note <path>] [--today <YYYY-MM-DD>] [--reason <text>] [--at <time>] [--author <name>] [--dry-run]
  bvault task from-note --vault <dir> [--note <path> --lines <first>-<last>] [--title <title>] [--dry-run]
  bvault task convert task|note --vault <dir> --note <path> [--at <YYYY-MM-DDTHH:MM>] [--dry-run]
  bvault task list --vault <dir> [--scope <folder>] [--all] [--today <YYYY-MM-DD>] [--json]
  bvault inbox list --vault <dir> [--today <YYYY-MM-DD>] [--json]
  bvault log --vault <dir> [--lines <n>] [--action <name>] [--json]
  bvault move --vault <dir> --to <folder> [--note <path>] [--plain] [--at <YYYY-MM-DDTHH:MM>]
                [--include-ignored] [--dry-run] [--allow-findings] [--json]
  bvault move <folder> <target> --vault <dir> [--include-ignored] [--dry-run] [--allow-findings] [--json]
  bvault move recover --vault <dir> [--dry-run] [--json]
  bvault package <note> --vault <dir> [--include-ignored] [--dry-run] [--allow-findings] [--json]
  bvault assign <note> <owner> --vault <dir> [--new] [--at <YYYY-MM-DDTHH:MM>]
                [--include-ignored] [--dry-run] [--allow-findings] [--json]
  bvault wiki new <title> --vault <dir> --in <folder> [--at <YYYY-MM-DDTHH:MM>]
                [--dry-run] [--allow-findings] [--json]
  bvault processed <note> --vault <dir> --target <wiki>[#Heading] [--on <YYYY-MM-DD>]
                [--at <YYYY-MM-DDTHH:MM>] [--dry-run] [--allow-findings] [--json]
  bvault adopt plan --vault <dir> [--include-ignored]
  bvault adopt apply <plan.json> --vault <dir> [--dry-run] [--allow-findings] [--json]
  bvault adopt recover --vault <dir> [--dry-run] [--json]
  bvault task stage <file> --vault <dir> --project <folder> [--source <uri>]
                [--at <YYYY-MM-DDTHH:MM>] [--dry-run] [--allow-findings] [--json]
  bvault raw adopt <file> --vault <dir> --into <folder> [--source <uri>] [--plain]
                [--at <YYYY-MM-DDTHH:MM>] [--author <name>] [--dry-run] [--allow-findings] [--json]
  bvault resolve <id> --vault <dir> [--json]
  bvault resolve --key <key>=<value> --vault <dir> [--json]
  bvault prompt <note> --vault <dir> [--today <YYYY-MM-DD>] [--json]
  bvault backlog --vault <dir> [--owner <folder>] [--json]
  bvault find <question> --vault <dir> [--scope <folder>] [--limit <n>] [--json]
  bvault open <action> --vault <dir> [--note <path>] [--text <text>] [--print]
                actions: bubble.add, note.to-bubbles, capture.note, capture.task,
                capture.bookmark, open,
                task.status, task.plan, task.today, task.deadline, task.wait,
                task.from-selection, note.move, note.assign, tasks.cockpit

Paths given to --note and --parent are relative to the vault root.
capture prints the vault-relative path of the new note.
capture note|task goes to the inbox. --into <folder> puts it straight in
that dossier or contact wiki (a folder with its folder note; any other
folder is refused), linked to it as Assign to dossier does. --route auto
puts it in the one owner whose name the text says as whole words (folder
slug, title, frontmatter name, aliases or route_keywords; case and accents
do not matter); with none or several it stays in the inbox with
suggested_owner and route_reason. Full-text ranking only suggests.
--placed-by <name> writes placed_by and route_reason and an Activity
bubble that says where and why; on capture task that name is also the
writer of the text, unless --author says who wrote it. --json adds owner, routed, reason,
matches and suggested; without --json the reason goes to stderr.
capture bookmark keeps an http(s) URL as a note with `url` in its
frontmatter (user info dropped), in the inbox or --into; without --title it
is named after the host and path. When a note directly in that folder
already has the URL, it prints that note and writes nothing (`existing:
true` with --json). Other folders are searched only with --anywhere, or
when `url` is in [identity] keys: then a note anywhere in the vault (ignored
folders and templates left out) counts, and two such notes are an error.
No network is used.
--source-id <key>=<value> on capture note|task|bookmark, raw adopt and task
stage: a key from [identity] keys. When a note anywhere in the vault
(ignored folders left out) has it, that note is printed and nothing is
written (`existing: true` with --json); otherwise the new note gets the
field. resolve --key prints the note with that value.
Without --at, bubbles and captures (note, task, bookmark) use the time from
the system clock (macOS and Linux; on Windows --at is required for now). --at with Z or an offset is converted
to [activity] timezone (default: local time); without one it is already in
that zone. bubble takes --at unknown (or a bare date) for a source without
a time: the footer shows — instead of a time. bubble --invocation <id> is
repeat-safe: the same id with the same content adds no second bubble, with
other content it is refused.
backlog lists, per dossier or contact wiki, the events that wait to be
processed into it: the events `prompt <wiki>` lists, for every wiki in one
read of the vault (wikis without any are left out). --owner <folder> gives
one wiki, also when it has none. Most events first; --json adds per event
its path, type, date and wiki_status, and the total.
open hands the action to the Obsidian plugin in the background (Route B);
--print only prints the obsidian:// link. task and move without --note do
the same for the note open in Obsidian (from-note uses its selection).
move takes a package or folder note's whole folder and updates links. An
event or task goes into the dossier or contact wiki --to like Move note in
the plugin (Back, Finder, owner links, task category, a Moved from bubble)
and writes like package; a --to that is no such wiki is refused, unless
--plain moves the package into that folder as it is.
move <folder> <target> moves a whole folder into <target> when that is a
folder, else renames it to <target>; its folder note is renamed along.
package turns a loose note into <slug>/<slug>.md. Both update every link in the notes
(wikilinks and relative Markdown links, angle brackets kept),
.base and .canvas files (paths and inFolder filters too) and write like apply:
one transaction, refused on new findings. Links in ignored folders are only
listed, unless --include-ignored is given; .obsidian is never touched.
assign moves an event or task package into the dossier or contact wiki
<owner> (a folder), with Back, Finder, owner links, an automatic task
category and an Assigned to bubble; --new makes <owner> as a new dossier
first, or, when <owner> is a path such as contacts/people/ada, a new wiki
at exactly that path from its parent's navigation page and template.
It updates links and writes like package.
wiki new makes a wiki as + New wiki does from the navigation page of
--in (<folder>/<name>.md): a dossier, or a person or organization contact
card, from the profile's wiki template for that folder, with a new {id},
its Bases and a tile on the navigation page. A taken name gets -2, -3 ….
A wiki that would land outside --in is refused. It writes like apply.
--expect-sha256 <sha256> or <path>=<sha256> (repeatable) on bubble, apply,
move, package, assign and task status|plan|deadline|today|wait --note refuses the
write (exit 3, code changed_since_read, nothing written) when the file no
longer has that SHA-256: read it again and retry. A bare hash is the
command's own note. With --json the result lists the new `sha256` of every
file written, at its final path, for the next --expect-sha256.
adopt plan prints, as JSON, how the vault's folders would be renamed to the
profile's folders (00-inbox -> inbox), the links that change and the
folders left alone (conflicts); it writes nothing. adopt apply applies a
saved plan, only when the vault is unchanged since, together with
.bubble-vault/adopt-recovery.json; adopt recover undoes it with that file.
move, package and assign keep their plan in .bubble-vault/move-recovery.json
while they write. When a run stops halfway (a crash or a killed process) the
file stays, the next move refuses, and move recover undoes the part that was
applied: new files go aside to .bubble-vault/move-recovered-<n>/, nothing is
deleted, and the journal is kept as move-recovered-<n>.json.
task stage puts a file in a new package in the project's raw folder
([layers] raw), or without a raw layer in a dated package in the project
itself (<project>/<YYYYMMDD>-<slug>/), with the next id from [tasks]
id_pattern ({code} from the project note's [tasks] code_field) and its
origin in `source`; a file outside the vault must be text and is copied, a
file in the vault is moved. raw adopt (needs [layers] raw) does the same
with an `adopted` date and an id from [layers] raw_id_pattern, plus a
bubble on the topic note when [layers] adopt_bubble is on. An .eml file with a Message-ID is a mail
export: its package also gets the attachments and a manifest ([mail]) with
the message id, the date with its offset, the subject and each file's size
and SHA-256; a Markdown attachment is stored as .md.txt, not as a note.
Into the inbox it uses [mail] inbox_code as {code}. The same
mail with the same bytes again changes nothing; the same Message-ID with
other bytes is refused. --plain adopts an .eml as a plain file.
resolve prints the note with that id.
task create makes one complete task from `field: value` lines on stdin, with
the next id, the required fields and the allowed values of the profile
([tasks.create] and [schema]). It first compares the task with every task outside
ignored folders, closed ones included, and writes nothing (exit 1) when one is
probably the same, unless --allow-similar is given. All problems with the
input are listed at once. `bvault task create --help` shows every field.
--author <name> on capture task, task create and the other task commands says
who writes: the profile's author is a person (human bubble), any other name
an agent (assistant bubble). It needs --note: the plugin writes as the
profile's author.
task list prints the task notes (type: task) and, for each open one, its
bucket: overdue (deadline before today), today (plan date or deadline today
or earlier), scheduled (a later date) or unplanned (no date). Tasks in a
state marked closed in [tasks] states are left out unless --all is given.
It reads only; --scope limits it to one folder.
inbox list prints what still waits in the inbox folder: each package (by its
main note) or loose note, with its date (created, else the YYYYMMDD prefix),
age in days, title, type and the other files in the package, oldest first.
It reads only; file an item away with assign or move.
log prints the latest entries of the action log the plugin writes to
.bubble-vault/log.jsonl (actions, Fix results and errors with their stack),
oldest first; --lines sets how many (default 20), --action keeps one action.
find lists the notes whose words match the question, best first, each with
its path, line, heading and a quote as source. It searches words locally
(common words of the profile's locale dropped, simple word forms and
compounds joined); no network, no embeddings, no index. An empty result is
no_evidence: no note matched these words, which does not mean the fact is
absent. Questions about passwords, tokens or keys are refused, and a line
that looks like a secret is never quoted.
prompt prints the AI prompt for a wiki (its unprocessed events) or an event
([ai] wiki_prompt / event_prompt); with nothing to process it fails.
check lists findings as `<id>  <message>`; [fix] marks a fix you can apply
with `bvault fix <id>`, [auto] a fix that `fix --all` applies (rule mode fix).
fix --all --rule <rule> applies that rule's fixes whatever its mode;
--paths or --folder keep fix --all to part of the vault.
--changed-since <rev> checks only the files git sees as changed or added
since that revision, uncommitted and untracked ones included.
A fix that renames a note other notes link to needs --with-links, which also
rewrites those links.
check also reads each mail manifest and compares its files' sizes and
SHA-256 (rule mail-manifest, report by default).
fix --stdin cleans the note text on stdin as if it were at --path and
prints the result; it writes nothing. Without --vault it uses the default
profile and an empty vault.
write-check reads a bubble-vault.write-set.v1 document from stdin and lists
the findings the write set would add; apply writes it as one transaction
(all or nothing) and refuses new findings unless --allow-findings is given.
--json prints one JSON object (see docs/cli-json.md) for check, fix,
write-check, apply, version, profile check, event path, bubble, capture,
task (with --note), task list, inbox list, task stage, raw adopt, move, package, assign, wiki new, resolve, prompt, find
and adopt apply|recover (adopt plan always prints JSON).
Exit codes: 0 done and clean, 1 findings (check, write-check, apply)
or a similar task (task create),
2 error (bad arguments, profile, or a read or write that failed),
3 changed_since_read (--expect-sha256).
Use --text=<value> for text that starts with --.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(Exit::Clean) => ExitCode::SUCCESS,
        Ok(Exit::Findings) => ExitCode::from(1),
        Err(message) => {
            eprintln!("bvault: {message}");
            // With --expect-sha256, a file that changed between reading and
            // writing (the write set's drift check) is the same refusal.
            let changed = message.starts_with(&format!("{}:", expect::CHANGED_SINCE_READ))
                || (args.iter().any(|a| a.starts_with("--expect-sha256"))
                    && message.contains("changed since planning"));
            if args.iter().any(|a| a == "--json") {
                let mut out = serde_json::json!({"schema": report::ERROR_SCHEMA, "error": message});
                if changed {
                    out["code"] = serde_json::json!(expect::CHANGED_SINCE_READ);
                }
                println!("{out}");
            }
            // A note changed since it was read: read again and retry.
            ExitCode::from(if changed { 3 } else { 2 })
        }
    }
}

fn run(args: &[String]) -> Result<Exit, String> {
    let words: Vec<&str> = args
        .iter()
        .take_while(|a| !a.starts_with("--"))
        .map(String::as_str)
        .collect();
    if args.iter().any(|a| a == "--help") {
        println!(
            "{}",
            match words.as_slice() {
                ["task", "create"] => create::HELP,
                _ => USAGE,
            }
        );
        return Ok(Exit::Clean);
    }
    let flags = Flags::parse(&args[words.len()..])?;
    if flags.has("expect-sha256") {
        let supported = match words.as_slice() {
            [
                "task",
                "status" | "plan" | "deadline" | "today" | "wait" | "convert",
                ..,
            ] => flags.has("note"),
            ["task", ..] => false,
            ["move"] => flags.has("note"),
            [first, ..] => expect::COMMANDS.contains(first),
            [] => false,
        };
        if !supported {
            return Err(format!(
                "--expect-sha256 is not supported by '{}'; it works with move, assign, package, processed, bubble, apply and task status|plan|deadline|today|wait|convert --note",
                words.join(" ")
            ));
        }
    }
    if flags.has("source-id") && !identity::supported(&words) {
        return Err(format!(
            "--source-id is not supported by '{}'; it works with capture note|task|bookmark, raw adopt and task stage",
            words.join(" ")
        ));
    }
    match words.as_slice() {
        ["write-check"] => return writes::write_check(&flags),
        ["apply"] => return writes::apply(&flags),
        ["check"] => return checker::check(&flags),
        ["move"] => return tasks::move_note(&flags),
        ["move", "recover"] => return journal::recover_cmd(&flags),
        ["move", from, to] => return tasks::move_folder(&flags, from, to),
        ["package", note] => return tasks::package(&flags, note),
        ["assign", note, owner] => return assign::assign(&flags, note, owner),
        ["processed", note] => return processed::processed(&flags, note),
        ["wiki", "new", title @ ..] if !title.is_empty() => {
            return wiki::new(&flags, &title.join(" "));
        }
        ["adopt", "plan"] => return adopt::plan_cmd(&flags),
        ["adopt", "apply", file] => return adopt::apply_cmd(&flags, file),
        ["adopt", "recover"] => return adopt::recover_cmd(&flags),
        ["task", "create"] => return create::create(&flags),
        ["task", "stage", file] => {
            return raw::package(&flags, file, bubble_vault_core::raw::Purpose::Task);
        }
        ["raw", "adopt", file] => {
            return raw::package(&flags, file, bubble_vault_core::raw::Purpose::Adopt);
        }
        ["fix"] if flags.has("stdin") => return checker::fix_stdin(&flags),
        ["fix", ..] if flags.has("stdin") => {
            return Err("fix --stdin takes no finding id; it cleans the note from stdin".into());
        }
        _ => {}
    }
    let done = match words.as_slice() {
        ["version"] => {
            if let Some(range) = flags.get("require") {
                let wanted = bubble_vault_core::version::Range::parse(range)?;
                let version = bubble_vault_core::version::Version::engine();
                if !wanted.matches(version) {
                    return Err(format!("bvault {version} does not match {range:?}"));
                }
            }
            if flags.has("json") {
                let out = serde_json::json!({
                    "schema": report::VERSION_SCHEMA,
                    "version": env!("CARGO_PKG_VERSION"),
                    "commit": env!("BVAULT_COMMIT"),
                    "profile_version": bubble_vault_core::profile::PROFILE_VERSION,
                    "schemas": report::SCHEMAS,
                });
                println!("{out}");
            } else {
                println!("bvault {}", env!("CARGO_PKG_VERSION"));
            }
            Ok(())
        }
        ["profile", "check"] => {
            let (_, profile, source) = load(&flags)?;
            if flags.has("json") {
                let out = serde_json::json!({
                    "schema": report::PROFILE_SCHEMA,
                    "ok": true,
                    "source": source,
                    "version": profile.version,
                    "locale": format!("{:?}", profile.locale).to_lowercase(),
                    "templates": profile.folders.templates,
                    "layers": {"raw": profile.layers.raw, "wiki": profile.layers.wiki},
                });
                println!("{out}");
            } else {
                println!(
                    "profile ok ({source}), version {}, locale {:?}",
                    profile.version, profile.locale
                );
                if !profile.folders.templates.is_empty() {
                    println!("templates: {}", profile.folders.templates);
                }
                if !profile.layers.raw.is_empty() || !profile.layers.wiki.is_empty() {
                    println!(
                        "layers: raw {:?}, wiki {:?}",
                        profile.layers.raw, profile.layers.wiki
                    );
                }
            }
            Ok(())
        }
        ["fix", id] => checker::fix(&flags, Some(id)),
        ["fix"] => checker::fix(&flags, None),
        ["event", "path"] => {
            let date = Date::parse(flags.required("date")?).map_err(|e| e.to_string())?;
            let path = package_note_path(
                flags.get("parent").unwrap_or(""),
                date,
                flags.required("title")?,
            )
            .map_err(|e| e.to_string())?;
            if flags.has("json") {
                let out = serde_json::json!({"schema": report::PATH_SCHEMA, "path": path});
                println!("{out}");
            } else {
                println!("{path}");
            }
            Ok(())
        }
        ["bubble"] => bubble(&flags),
        ["capture", "note"] => capture(&flags, Kind::Note),
        ["capture", "task"] => capture(&flags, Kind::Task),
        ["capture", "bookmark", url] => bookmark::capture(&flags, url),
        ["open", action] => open(&flags, action),
        ["task", "status", state] => tasks::status(&flags, state),
        ["task", which @ ("plan" | "today" | "deadline")] => tasks::date(&flags, which),
        ["task", "from-note"] => tasks::from_note(&flags),
        ["task", "convert", to @ ("task" | "note")] => tasks::convert(&flags, to),
        ["task", "wait"] => tasks::wait(&flags),
        ["task", "list"] => tasks::list(&flags),
        ["inbox", "list"] => inbox::list(&flags),
        ["log"] => log::show(&flags),
        ["resolve", _] if flags.has("key") => {
            Err("resolve takes an id or --key key=value, not both".into())
        }
        ["resolve", id] => raw::resolve(&flags, id),
        ["resolve"] => identity::resolve(&flags, flags.required("key")?),
        ["prompt", note] => raw::prompt(&flags, note),
        ["backlog"] => backlog::backlog(&flags),
        ["find", question @ ..] if !question.is_empty() => find::find(&flags, &question.join(" ")),
        [] | ["help"] => {
            println!("{USAGE}");
            Ok(())
        }
        _ => Err(format!("unknown command '{}'\n\n{USAGE}", words.join(" "))),
    };
    done.map(|()| Exit::Clean)
}

pub(crate) struct Flags(Vec<(String, Option<String>)>);

impl Flags {
    const SWITCHES: [&'static str; 13] = [
        "allow-similar",
        "allow-findings",
        "anywhere",
        "new",
        "plain",
        "include-ignored",
        "dry-run",
        "print",
        "stdin",
        "json",
        "all",
        "with-links",
        "clear",
    ];

    /// Flags that take every value up to the next flag.
    const LISTS: [&'static str; 1] = ["paths"];

    fn parse(args: &[String]) -> Result<Self, String> {
        let mut out = Vec::new();
        let mut iter = args.iter().peekable();
        while let Some(arg) = iter.next() {
            let flag = arg
                .strip_prefix("--")
                .ok_or_else(|| format!("unexpected argument '{arg}'"))?;
            if let Some((name, value)) = flag.split_once('=') {
                out.push((name.to_string(), Some(value.to_string())));
            } else if Self::SWITCHES.contains(&flag) {
                out.push((flag.to_string(), None));
            } else if Self::LISTS.contains(&flag) {
                let before = out.len();
                while let Some(value) = iter.next_if(|v| !v.starts_with("--")) {
                    out.push((flag.to_string(), Some(value.clone())));
                }
                if out.len() == before {
                    return Err(format!("--{flag} needs at least one value"));
                }
            } else {
                let value = iter
                    .next()
                    .filter(|v| !v.starts_with("--"))
                    .ok_or_else(|| {
                        format!("--{flag} needs a value (use --{flag}=<value> for text starting with --)")
                    })?;
                out.push((flag.to_string(), Some(value.clone())));
            }
        }
        Ok(Self(out))
    }

    pub(crate) fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.as_deref())
    }

    /// Every value given to a flag, in order.
    pub(crate) fn all(&self, name: &str) -> Vec<&str> {
        self.0
            .iter()
            .filter(|(n, _)| n == name)
            .filter_map(|(_, v)| v.as_deref())
            .collect()
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        self.0.iter().any(|(n, _)| n == name)
    }

    /// The first flag that is not in `known`.
    pub(crate) fn unknown(&self, known: &[&str]) -> Option<&str> {
        self.0
            .iter()
            .map(|(n, _)| n.as_str())
            .find(|n| !known.contains(n))
    }

    pub(crate) fn required(&self, name: &str) -> Result<&str, String> {
        self.get(name)
            .ok_or_else(|| format!("--{name} is required"))
    }
}

/// The vault root, its profile, and where the profile came from.
pub(crate) fn load(flags: &Flags) -> Result<(PathBuf, Profile, String), String> {
    let vault = PathBuf::from(flags.required("vault")?);
    if !vault.is_dir() {
        return Err(format!("vault folder not found: {}", vault.display()));
    }
    let path = vault.join(PROFILE_PATH);
    match fs::read_to_string(&path) {
        Ok(text) => {
            let profile =
                Profile::from_toml(&text).map_err(|e| format!("{}: {e}", path.display()))?;
            Ok((vault, profile, PROFILE_PATH.to_string()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Ok((vault, Profile::default(), "built-in defaults".to_string()))
        }
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn bubble(flags: &Flags) -> Result<(), String> {
    let (vault, profile, _) = load(flags)?;
    let note_rel = flags.required("note")?;
    let note_path = inside(&vault, note_rel)?;
    if !note_path.is_file() {
        return Err(format!("not a note file: {note_rel}"));
    }
    let stamp = clock::stamp(flags, &profile)?;
    let author = flags.get("author").unwrap_or(&profile.author);
    let bubble = Bubble {
        at: stamp.at,
        speaker: Speaker::Human,
        author,
        source: flags.get("source").unwrap_or("Add Bubble"),
        text: flags.required("text")?,
    };
    let before =
        fs::read_to_string(&note_path).map_err(|e| format!("{}: {e}", note_path.display()))?;
    let expects = expect::parse(flags)?;
    expect::check(&expects, &vault, Some(note_rel), |p| {
        (p == note_rel).then(|| before.clone())
    })?;
    let provenance = Provenance {
        time_unknown: !stamp.known,
        invocation: flags.get("invocation"),
    };
    let after =
        add_bubble_with(&profile, &before, &bubble, &provenance).map_err(|e| e.to_string())?;
    if after == before {
        if !report::result_with(flags, false, Some(note_rel), &[], Some(&before)) {
            println!("bubble already in {note_rel} (same invocation)");
        }
        return Ok(());
    }
    let change = Change::Replace {
        path: note_rel.to_string(),
        before,
        after,
    };
    if flags.has("dry-run") {
        if report::result(flags, false, Some(note_rel), std::slice::from_ref(&change)) {
            return Ok(());
        }
        if let Change::Replace { after, .. } = &change {
            print!("{after}");
        }
        return Ok(());
    }
    apply_replace(&note_path, &change)?;
    if !report::result(flags, true, Some(note_rel), std::slice::from_ref(&change)) {
        println!("added bubble to {note_rel}");
    }
    Ok(())
}

fn capture(flags: &Flags, kind: Kind) -> Result<(), String> {
    let (vault, profile, _) = load(flags)?;
    let text = match (flags.get("text"), flags.has("stdin")) {
        (Some(_), true) => return Err("use --text or --stdin, not both".into()),
        (Some(text), false) => text.to_string(),
        (None, true) => {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut std::io::stdin(), &mut text)
                .map_err(|e| format!("could not read stdin: {e}"))?;
            text
        }
        (None, false) => return Err("--text or --stdin is required".into()),
    };
    let at = clock::at(flags, &profile)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let source_id = identity::source_id(flags, &profile)?;
    if let Some(id) = &source_id
        && let Some(path) = identity::existing_in(flags, &root, &profile, id)?
    {
        identity::print_existing(flags, &path, id);
        return Ok(());
    }
    // Who places a task wrote it too, unless --author names the writer.
    let placed_by = flags
        .get("placed-by")
        .map(str::trim)
        .filter(|name| kind == Kind::Task && !name.is_empty());
    let request = Capture {
        kind,
        text: &text,
        at,
        author: flags.get("author").or(placed_by).unwrap_or(&profile.author),
        base: root.to_str(),
        title: None,
        owner: None,
    };
    if route::wanted(flags) {
        return route::capture(flags, &profile, &root, &request, source_id.as_ref());
    }
    // A second capture can take the same name between planning and
    // creating (a hotkey fired twice); plan again with the next suffix.
    for _ in 0..5 {
        let change = capture::plan(&profile, &request, |rel| {
            fs::symlink_metadata(root.join(rel)).is_ok()
        })
        .map_err(|e| e.to_string())?;
        let mut change = change;
        if let (Some(id), Change::Create { path, .. }) = (&source_id, &change) {
            let path = path.clone();
            identity::stamp_create(std::slice::from_mut(&mut change), &path, id)?;
        }
        let Change::Create { path, content } = &change else {
            return Err("internal: expected a Create change".into());
        };
        if flags.has("dry-run") {
            if !report::result(flags, false, Some(path), std::slice::from_ref(&change)) {
                println!("{path}");
                print!("{content}");
            }
            return Ok(());
        }
        match apply_create(&root, path, content) {
            Ok(()) => {
                if !report::result(flags, true, Some(path), std::slice::from_ref(&change)) {
                    println!("{path}");
                }
                return Ok(());
            }
            Err(CreateError::Taken) => continue,
            Err(CreateError::Other(message)) => return Err(message.into()),
        }
    }
    Err("the package name kept being taken while planning; nothing written".into())
}

/// Route B: hand an action to the plugin through an `obsidian://` link,
/// opened in the background so Obsidian does not take focus.
fn open(flags: &Flags, action: &str) -> Result<(), String> {
    let text = flags.get("text").unwrap_or("");
    if action == "bubble.add" && text.trim().is_empty() {
        return Err("bubble.add needs --text".into());
    }
    handoff(flags, action, &[("text", text)])
}

/// Build the Route B link for `action` with `--note` (when given) and
/// `params`, then open it, or print it with --print.
pub(crate) fn handoff(flags: &Flags, action: &str, params: &[(&str, &str)]) -> Result<(), String> {
    let vault = flags.required("vault")?;
    let root = fs::canonicalize(vault).map_err(|e| format!("{vault}: {e}"))?;
    let name = root
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("{vault}: no vault folder name"))?;
    let note = flags.get("note").unwrap_or("");
    if !note.is_empty() {
        inside(&root, note)?;
    }
    let mut all = vec![("file", note)];
    all.extend_from_slice(params);
    let uri = uri::build(name, action, &all)?;
    if flags.has("print") {
        println!("{uri}");
        return Ok(());
    }
    launch(&uri)
}

#[cfg(target_os = "macos")]
fn launch(uri: &str) -> Result<(), String> {
    run_launcher("open", &["-g", uri])
}

#[cfg(all(unix, not(target_os = "macos")))]
fn launch(uri: &str) -> Result<(), String> {
    run_launcher("xdg-open", &[uri])
}

#[cfg(windows)]
fn launch(uri: &str) -> Result<(), String> {
    run_launcher("explorer.exe", &[uri])
}

fn run_launcher(program: &str, args: &[&str]) -> Result<(), String> {
    let status = std::process::Command::new(program)
        .args(args)
        .status()
        .map_err(|e| format!("could not start {program}: {e}"))?;
    // explorer.exe reports 1 even when it opened the link.
    if status.success() || cfg!(windows) {
        Ok(())
    } else {
        Err(format!(
            "{program} could not open the link; is Obsidian installed?"
        ))
    }
}

/// Local wall-clock time. The core stays clock-free; the CLI asks the OS.
/// Uses `date`, so on Windows pass `--at` explicitly.
#[cfg(not(unix))]
pub(crate) fn now() -> Result<DateTime, String> {
    Err("no local clock on this platform yet; pass --at <YYYY-MM-DDTHH:MM>".into())
}

#[cfg(unix)]
pub(crate) fn now() -> Result<DateTime, String> {
    let output = std::process::Command::new("date")
        .arg("+%Y-%m-%dT%H:%M")
        .output()
        .map_err(|e| format!("could not read the clock ({e}); pass --at"))?;
    DateTime::parse(String::from_utf8_lossy(&output.stdout).trim()).map_err(|e| e.to_string())
}
