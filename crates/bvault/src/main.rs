//! `bvault`: the Bubble Vault command line. Launchers, scripts and agents
//! call it to act on a vault while Obsidian is closed or in the background.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use bubble_vault_core::activity::{Bubble, Speaker, add_bubble};
use bubble_vault_core::capture::{self, Capture, Kind};
use bubble_vault_core::date::{Date, DateTime};
use bubble_vault_core::event::package_note_path;
use bubble_vault_core::profile::PROFILE_PATH;
use bubble_vault_core::uri;
use bubble_vault_core::{Change, Profile};

mod checker;
mod tasks;

const USAGE: &str = "\
bvault — Bubble Vault command line

USAGE:
  bvault version
  bvault profile check --vault <dir>
  bvault check --vault <dir> [--json] [--today <YYYY-MM-DD>]
  bvault fix <id> --vault <dir> [--with-links] [--dry-run] [--today <YYYY-MM-DD>]
  bvault fix --all --vault <dir> [--with-links] [--dry-run] [--today <YYYY-MM-DD>]
  bvault event path --date <YYYY-MM-DD> --title <text> [--parent <folder>]
  bvault bubble --vault <dir> --note <path> --text <text>
                [--at <YYYY-MM-DDTHH:MM>] [--author <name>] [--source <label>] [--dry-run]
  bvault capture note|task --vault <dir> (--text <text> | --stdin)
                [--at <YYYY-MM-DDTHH:MM>] [--author <name>] [--dry-run]
  bvault task status <state> --vault <dir> [--note <path>] [--reason <text>]
                [--at <YYYY-MM-DDTHH:MM>] [--dry-run]
  bvault task plan|deadline --vault <dir> [--note <path>] (--date <YYYY-MM-DD> | --clear) [--dry-run]
  bvault task today --vault <dir> [--note <path>] [--today <YYYY-MM-DD>] [--dry-run]
  bvault task from-note --vault <dir> [--note <path> --lines <first>-<last>] [--dry-run]
  bvault move --vault <dir> --to <folder> [--note <path>] [--dry-run]
  bvault open <action> --vault <dir> [--note <path>] [--text <text>] [--print]
                actions: bubble.add, note.to-bubbles, capture.note, capture.task, open,
                task.status, task.plan, task.today, task.deadline,
                task.from-selection, note.move

Paths given to --note and --parent are relative to the vault root.
capture prints the vault-relative path of the new note.
Without --at, bubbles use the local time from the system clock
(macOS and Linux; on Windows --at is required for now).
open hands the action to the Obsidian plugin in the background (Route B);
--print only prints the obsidian:// link. task and move without --note do
the same for the note open in Obsidian (from-note uses its selection).
move takes a package or folder note's whole folder and updates links.
check lists findings as `<id>  <message>`; [fix] marks a fix you can apply
with `bvault fix <id>`, [auto] a fix that `fix --all` applies (rule mode fix).
A fix that renames a note other notes link to needs --with-links, which also
rewrites those links.
Use --text=<value> for text that starts with --.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("bvault: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let words: Vec<&str> = args
        .iter()
        .take_while(|a| !a.starts_with("--"))
        .map(String::as_str)
        .collect();
    let flags = Flags::parse(&args[words.len()..])?;
    match words.as_slice() {
        ["version"] => {
            println!("bvault {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["profile", "check"] => {
            let (_, profile, source) = load(&flags)?;
            println!(
                "profile ok ({source}), version {}, locale {:?}",
                profile.version, profile.locale
            );
            Ok(())
        }
        ["check"] => checker::check(&flags),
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
            println!("{path}");
            Ok(())
        }
        ["bubble"] => bubble(&flags),
        ["capture", "note"] => capture(&flags, Kind::Note),
        ["capture", "task"] => capture(&flags, Kind::Task),
        ["open", action] => open(&flags, action),
        ["task", "status", state] => tasks::status(&flags, state),
        ["task", which @ ("plan" | "today" | "deadline")] => tasks::date(&flags, which),
        ["task", "from-note"] => tasks::from_note(&flags),
        ["move"] => tasks::move_note(&flags),
        [] | ["help"] => {
            println!("{USAGE}");
            Ok(())
        }
        _ => Err(format!("unknown command '{}'\n\n{USAGE}", words.join(" "))),
    }
}

pub(crate) struct Flags(Vec<(String, Option<String>)>);

impl Flags {
    const SWITCHES: [&'static str; 7] = [
        "dry-run",
        "print",
        "stdin",
        "json",
        "all",
        "with-links",
        "clear",
    ];

    fn parse(args: &[String]) -> Result<Self, String> {
        let mut out = Vec::new();
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            let flag = arg
                .strip_prefix("--")
                .ok_or_else(|| format!("unexpected argument '{arg}'"))?;
            if let Some((name, value)) = flag.split_once('=') {
                out.push((name.to_string(), Some(value.to_string())));
            } else if Self::SWITCHES.contains(&flag) {
                out.push((flag.to_string(), None));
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

    pub(crate) fn has(&self, name: &str) -> bool {
        self.0.iter().any(|(n, _)| n == name)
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
    let at = match flags.get("at") {
        Some(text) => DateTime::parse(text).map_err(|e| e.to_string())?,
        None => now()?,
    };
    let author = flags.get("author").unwrap_or(&profile.author);
    let bubble = Bubble {
        at,
        speaker: Speaker::Human,
        author,
        source: flags.get("source").unwrap_or("Add Bubble"),
        text: flags.required("text")?,
    };
    let before =
        fs::read_to_string(&note_path).map_err(|e| format!("{}: {e}", note_path.display()))?;
    let after = add_bubble(&profile, &before, &bubble).map_err(|e| e.to_string())?;
    let change = Change::Replace {
        path: note_rel.to_string(),
        before,
        after,
    };
    if flags.has("dry-run") {
        if let Change::Replace { after, .. } = &change {
            print!("{after}");
        }
        return Ok(());
    }
    apply_replace(&note_path, &change)?;
    println!("added bubble to {note_rel}");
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
    let at = match flags.get("at") {
        Some(value) => DateTime::parse(value).map_err(|e| e.to_string())?,
        None => now()?,
    };
    let request = Capture {
        kind,
        text: &text,
        at,
        author: flags.get("author").unwrap_or(&profile.author),
    };
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    // A second capture can take the same name between planning and
    // creating (a hotkey fired twice); plan again with the next suffix.
    for _ in 0..5 {
        let change = capture::plan(&profile, &request, |rel| {
            fs::symlink_metadata(root.join(rel)).is_ok()
        })
        .map_err(|e| e.to_string())?;
        let Change::Create { path, content } = &change else {
            return Err("internal: expected a Create change".into());
        };
        if flags.has("dry-run") {
            println!("{path}");
            print!("{content}");
            return Ok(());
        }
        match apply_create(&root, path, content) {
            Ok(()) => {
                println!("{path}");
                return Ok(());
            }
            Err(CreateError::Taken) => continue,
            Err(CreateError::Other(message)) => return Err(message),
        }
    }
    Err("the package name kept being taken while planning; nothing written".into())
}

pub(crate) enum CreateError {
    /// The package folder appeared between planning and creating.
    Taken,
    Other(String),
}

impl From<String> for CreateError {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}

/// Create `<package>/<name>.md` atomically in a package folder that must not
/// exist yet. Missing parent folders (the inbox) are created inside the vault.
pub(crate) fn apply_create(root: &Path, rel: &str, content: &str) -> Result<(), CreateError> {
    let (package_rel, _) = rel
        .rsplit_once('/')
        .ok_or_else(|| format!("internal: {rel} has no package folder"))?;
    let parent_rel = package_rel.rsplit_once('/').map_or("", |(p, _)| p);
    check_relative(rel)?;
    let parent = root.join(parent_rel);
    // Check the nearest existing ancestor before creating anything, so a
    // symbolic link never makes us create folders outside the vault.
    let mut existing = parent.as_path();
    while fs::symlink_metadata(existing).is_err() {
        existing = existing.parent().unwrap_or(root);
    }
    let real_existing = existing
        .canonicalize()
        .map_err(|e| format!("{}: {e}", existing.display()))?;
    if !real_existing.starts_with(root) {
        return Err(format!("path must stay inside the vault: {rel}").into());
    }
    fs::create_dir_all(&parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    let real_parent = parent
        .canonicalize()
        .map_err(|e| format!("{}: {e}", parent.display()))?;
    if !real_parent.starts_with(root) {
        return Err(format!("path must stay inside the vault: {rel}").into());
    }
    let package = real_parent.join(package_rel.rsplit('/').next().unwrap_or(package_rel));
    fs::create_dir(&package).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            CreateError::Taken
        } else {
            CreateError::Other(format!("{}: {e}", package.display()))
        }
    })?;
    let file = package.join(rel.rsplit('/').next().unwrap_or(rel));
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = package.join(format!(".{name}.bvault-tmp"));
    let result = fs::write(&tmp, content).and_then(|()| fs::rename(&tmp, &file));
    result.map_err(|e| {
        let _ = fs::remove_file(&tmp);
        let _ = fs::remove_dir(&package);
        CreateError::Other(format!("{}: {e}", file.display()))
    })
}

/// Refuse absolute paths and `..` in a vault-relative path.
pub(crate) fn check_relative(rel: &str) -> Result<(), String> {
    let path = Path::new(rel);
    if path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(format!("path must stay inside the vault: {rel}"));
    }
    Ok(())
}

/// Resolve a vault-relative path and refuse anything that leaves the vault,
/// including through symbolic links. A symlinked note itself is refused too,
/// because an atomic rename would replace the link with a plain file.
pub(crate) fn inside(vault: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel_path = Path::new(rel);
    let escape = || format!("path must stay inside the vault: {rel}");
    check_relative(rel)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let joined = root.join(rel_path);
    if fs::symlink_metadata(&joined).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!("refusing to write through a symbolic link: {rel}"));
    }
    let parent = joined.parent().ok_or_else(escape)?;
    let real_parent = parent
        .canonicalize()
        .map_err(|e| format!("{}: {e}", parent.display()))?;
    if !real_parent.starts_with(&root) {
        return Err(escape());
    }
    Ok(joined)
}

/// Write `after` atomically, but only when the file still holds `before`.
pub(crate) fn apply_replace(path: &Path, change: &Change) -> Result<(), String> {
    let Change::Replace { before, after, .. } = change else {
        return Err("internal: expected a Replace change".into());
    };
    let current = fs::read_to_string(path).map_err(|e| e.to_string())?;
    if &current == after {
        return Ok(()); // already applied
    }
    if &current != before {
        return Err(format!(
            "{} changed while planning; nothing written",
            path.display()
        ));
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.bvault-tmp"));
    fs::write(&tmp, after).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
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
