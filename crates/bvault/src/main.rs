//! `bvault`: the Bubble Vault command line. Launchers, scripts and agents
//! call it to act on a vault while Obsidian is closed or in the background.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use bubble_vault_core::activity::{Bubble, Speaker, add_bubble};
use bubble_vault_core::date::{Date, DateTime};
use bubble_vault_core::event::package_note_path;
use bubble_vault_core::profile::PROFILE_PATH;
use bubble_vault_core::rules::{Entry, EntryKind, empty_folder};
use bubble_vault_core::{Change, Profile};

const USAGE: &str = "\
bvault — Bubble Vault command line

USAGE:
  bvault version
  bvault profile check --vault <dir>
  bvault check --vault <dir>
  bvault event path --date <YYYY-MM-DD> --title <text> [--parent <folder>]
  bvault bubble --vault <dir> --note <path> --text <text>
                [--at <YYYY-MM-DDTHH:MM>] [--author <name>] [--source <label>] [--dry-run]

Paths given to --note and --parent are relative to the vault root.
Without --at, the bubble uses the local time from the system clock.";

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
        ["check"] => check(&flags),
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
        [] | ["help"] => {
            println!("{USAGE}");
            Ok(())
        }
        _ => Err(format!("unknown command '{}'\n\n{USAGE}", words.join(" "))),
    }
}

struct Flags(Vec<(String, Option<String>)>);

impl Flags {
    const SWITCHES: [&'static str; 1] = ["dry-run"];

    fn parse(args: &[String]) -> Result<Self, String> {
        let mut out = Vec::new();
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            let name = arg
                .strip_prefix("--")
                .ok_or_else(|| format!("unexpected argument '{arg}'"))?;
            if Self::SWITCHES.contains(&name) {
                out.push((name.to_string(), None));
            } else {
                let value = iter
                    .next()
                    .ok_or_else(|| format!("--{name} needs a value"))?;
                out.push((name.to_string(), Some(value.clone())));
            }
        }
        Ok(Self(out))
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.as_deref())
    }

    fn has(&self, name: &str) -> bool {
        self.0.iter().any(|(n, _)| n == name)
    }

    fn required(&self, name: &str) -> Result<&str, String> {
        self.get(name)
            .ok_or_else(|| format!("--{name} is required"))
    }
}

/// The vault root, its profile, and where the profile came from.
fn load(flags: &Flags) -> Result<(PathBuf, Profile, String), String> {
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

fn check(flags: &Flags) -> Result<(), String> {
    let (vault, profile, _) = load(flags)?;
    let mut entries = Vec::new();
    walk(&vault, &vault, &mut entries).map_err(|e| e.to_string())?;
    let findings = empty_folder::check(&profile, &entries);
    for f in &findings {
        let fix = if f.fix.is_some() { " [fixable]" } else { "" };
        println!("{}  {}  {}{fix}", f.rule, f.path, f.message);
    }
    println!("{} finding(s)", findings.len());
    Ok(())
}

/// Collect every file and folder below `dir`, skipping hidden folders.
fn walk(root: &Path, dir: &Path, out: &mut Vec<Entry>) -> std::io::Result<()> {
    for item in fs::read_dir(dir)? {
        let item = item?;
        let path = item.path();
        let rel = path
            .strip_prefix(root)
            .map_err(std::io::Error::other)?
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let kind = item.file_type()?;
        if kind.is_dir() {
            let hidden = item.file_name().to_string_lossy().starts_with('.');
            out.push(Entry {
                path: rel,
                kind: EntryKind::Folder,
            });
            if !hidden {
                walk(root, &path, out)?;
            }
        } else {
            out.push(Entry {
                path: rel,
                kind: EntryKind::File,
            });
        }
    }
    Ok(())
}

fn bubble(flags: &Flags) -> Result<(), String> {
    let (vault, profile, _) = load(flags)?;
    let note_rel = flags.required("note")?;
    let note_path = inside(&vault, note_rel)?;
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

/// Resolve a vault-relative path and refuse anything that leaves the vault.
fn inside(vault: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel_path = Path::new(rel);
    if rel_path.is_absolute()
        || rel_path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(format!("path must stay inside the vault: {rel}"));
    }
    Ok(vault.join(rel_path))
}

/// Write `after` atomically, but only when the file still holds `before`.
fn apply_replace(path: &Path, change: &Change) -> Result<(), String> {
    let Change::Replace { before, after, .. } = change else {
        return Err("internal: expected a Replace change".into());
    };
    let current = fs::read_to_string(path).map_err(|e| e.to_string())?;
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

/// Local wall-clock time. The core stays clock-free; the CLI asks the OS.
fn now() -> Result<DateTime, String> {
    let output = std::process::Command::new("date")
        .arg("+%Y-%m-%dT%H:%M")
        .output()
        .map_err(|e| format!("could not read the clock ({e}); pass --at"))?;
    DateTime::parse(String::from_utf8_lossy(&output.stdout).trim()).map_err(|e| e.to_string())
}
