//! Bubble Vault on disk: read a vault into a [`Snapshot`] for the core and
//! apply the core's [`WriteSet`]s to the files.
//!
//! The core (`bubble-vault-core`) is pure and never touches the disk. This
//! crate is the adapter the `bvault` CLI uses, and other Rust tools can use
//! it the same way:
//!
//! ```no_run
//! use std::path::Path;
//! use bubble_vault_core::{Profile, date::Date, rules::check_all};
//!
//! let vault = Path::new("/path/to/vault");
//! let profile = Profile::default();
//! let today = Date::parse("2026-12-02").unwrap();
//! let snapshot = bubble_vault_fs::snapshot(vault, &profile, today)?;
//! for finding in check_all(&profile, &snapshot) {
//!     if let Some(fix) = &finding.fix {
//!         bubble_vault_fs::apply(vault, fix)?;
//!     }
//! }
//! # Ok::<(), bubble_vault_fs::Error>(())
//! ```
//!
//! Every path in a write set is relative to the vault root and `/`-separated.
//! Paths that leave the vault (absolute, `..`, or through a symbolic link)
//! are refused.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use bubble_vault_core::date::Date;
use bubble_vault_core::rules::empty_folder::SYSTEM_FILES;
use bubble_vault_core::rules::{Entry, EntryKind, Snapshot, is_skipped};
use bubble_vault_core::{Change, Profile, WriteSet};

/// An error with a message meant for a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<String> for Error {
    fn from(message: String) -> Self {
        Self(message)
    }
}

impl From<Error> for String {
    fn from(error: Error) -> Self {
        error.0
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Read the tree below `vault` and the text of every note the rules may
/// read. Hidden folders are listed but not entered; symbolic links are
/// listed as files and never read. Notes that cannot be read are left out.
pub fn snapshot(vault: &Path, profile: &Profile, today: Date) -> Result<Snapshot> {
    snapshot_with(vault, profile, today, |_| {})
}

/// [`snapshot`], calling `skipped` with a message for every note that could
/// not be read.
pub fn snapshot_with(
    vault: &Path,
    profile: &Profile,
    today: Date,
    mut skipped: impl FnMut(String),
) -> Result<Snapshot> {
    let mut entries = Vec::new();
    let mut links = BTreeSet::new();
    walk(vault, vault, &mut entries, &mut links)
        .map_err(|e| format!("{}: {e}", vault.display()))?;
    let mut notes = BTreeMap::new();
    for entry in &entries {
        // A symlinked note is never read: we could not write it back.
        if entry.kind == EntryKind::File
            && entry.path.ends_with(".md")
            && !links.contains(&entry.path)
            && !is_skipped(&entry.path, &profile.folders.ignore)
        {
            match fs::read_to_string(vault.join(&entry.path)) {
                Ok(text) => {
                    notes.insert(entry.path.clone(), text);
                }
                Err(e) => skipped(format!("skipping {}: {e}", entry.path)),
            }
        }
    }
    Ok(Snapshot {
        entries,
        notes,
        today,
        base: vault
            .canonicalize()
            .ok()
            .and_then(|p| p.to_str().map(str::to_string)),
    })
}

/// Collect every file and folder below `dir`, without entering hidden
/// folders or following symbolic links. Symbolic links are listed as files
/// and also collected in `links`.
fn walk(
    root: &Path,
    dir: &Path,
    out: &mut Vec<Entry>,
    links: &mut BTreeSet<String>,
) -> std::io::Result<()> {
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
                walk(root, &path, out, links)?;
            }
        } else {
            if kind.is_symlink() {
                links.insert(rel.clone());
            }
            out.push(Entry {
                path: rel,
                kind: EntryKind::File,
            });
        }
    }
    Ok(())
}

/// Refuse absolute paths and `..` in a vault-relative path.
pub fn check_relative(rel: &str) -> Result<()> {
    let path = Path::new(rel);
    if path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!("path must stay inside the vault: {rel}").into());
    }
    Ok(())
}

/// Resolve a vault-relative path and refuse anything that leaves the vault,
/// including through symbolic links. A symlinked note itself is refused too,
/// because an atomic rename would replace the link with a plain file.
pub fn inside(vault: &Path, rel: &str) -> Result<PathBuf> {
    let escape = || Error(format!("path must stay inside the vault: {rel}"));
    check_relative(rel)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let joined = root.join(rel);
    if fs::symlink_metadata(&joined).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!("refusing to write through a symbolic link: {rel}").into());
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

/// Write a `Replace` change's `after` to `path` atomically, but only when
/// the file still holds `before`. A file that already holds `after` counts
/// as applied.
pub fn apply_replace(path: &Path, change: &Change) -> Result<()> {
    let Change::Replace { before, after, .. } = change else {
        return Err("internal: expected a Replace change".to_string().into());
    };
    let current = fs::read_to_string(path).map_err(|e| e.to_string())?;
    if &current == after {
        return Ok(()); // already applied
    }
    if &current != before {
        return Err(format!("{} changed while planning; nothing written", path.display()).into());
    }
    let tmp = tmp_name(path);
    fs::write(&tmp, after).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        Error(e.to_string())
    })
}

fn tmp_name(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!(".{name}.bvault-tmp"))
}

/// Why [`apply_create`] did not create a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateError {
    /// The package folder appeared between planning and creating; plan
    /// again with another name.
    Taken,
    Other(Error),
}

impl From<Error> for CreateError {
    fn from(error: Error) -> Self {
        Self::Other(error)
    }
}

impl From<String> for CreateError {
    fn from(message: String) -> Self {
        Self::Other(Error(message))
    }
}

/// Create `<package>/<name>.md` atomically in a package folder that must not
/// exist yet. Missing parent folders (the inbox) are created inside the vault.
pub fn apply_create(root: &Path, rel: &str, content: &str) -> std::result::Result<(), CreateError> {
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
            CreateError::from(format!("{}: {e}", package.display()))
        }
    })?;
    let file = package.join(rel.rsplit('/').next().unwrap_or(rel));
    let tmp = tmp_name(&file);
    let result = fs::write(&tmp, content).and_then(|()| fs::rename(&tmp, &file));
    result.map_err(|e| {
        let _ = fs::remove_file(&tmp);
        let _ = fs::remove_dir(&package);
        CreateError::from(format!("{}: {e}", file.display()))
    })
}

/// A short description of a change, for previews and error messages.
pub fn describe(change: &Change) -> String {
    match change {
        Change::Create { path, .. } => format!("create {path}"),
        Change::Replace { path, .. } => format!("edit {path}"),
        Change::Rename { from, to } => format!("rename {from} -> {to}"),
        Change::DeleteEmptyFolder { path } => format!("delete {path}/"),
    }
}

/// Apply a write set to the vault at `root`, in order. The whole plan is
/// checked against the disk first ([`validate`]), so a stale plan writes
/// nothing; if a later step still fails, the error says which changes were
/// already applied.
pub fn apply(root: &Path, plan: &WriteSet) -> Result<()> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    validate(&root, plan)?;
    for (done, change) in plan.changes.iter().enumerate() {
        let step = match change {
            Change::Create { path, content } => create(&root, path, content),
            Change::Replace { path, .. } => {
                inside(&root, path).and_then(|file| apply_replace(&file, change))
            }
            Change::Rename { from, to } => rename(&root, from, to),
            Change::DeleteEmptyFolder { path } => delete_empty(&root, path),
        };
        if let Err(e) = step {
            if done == 0 {
                return Err(e);
            }
            let applied: Vec<String> = plan.changes[..done].iter().map(describe).collect();
            return Err(format!(
                "{e}; already applied: {}. Check these by hand.",
                applied.join(", ")
            )
            .into());
        }
    }
    Ok(())
}

/// Check a whole plan against the disk without writing: renamed sources
/// exist and targets are free, created files are free, and every edited
/// note still holds the text the plan was made from (an edit planned at a
/// renamed path is checked at the path it has now).
pub fn validate(root: &Path, plan: &WriteSet) -> Result<()> {
    let renames: Vec<(&str, &str)> = plan
        .changes
        .iter()
        .filter_map(|c| match c {
            Change::Rename { from, to } => Some((from.as_str(), to.as_str())),
            _ => None,
        })
        .collect();
    let before_renames = |path: &str| -> String {
        let mut path = path.to_string();
        for (from, to) in renames.iter().rev() {
            if path == *to {
                path = from.to_string();
            } else if let Some(rest) = path.strip_prefix(&format!("{to}/")) {
                path = format!("{from}/{rest}");
            }
        }
        path
    };
    let exists =
        |rel: &str| -> Result<bool> { Ok(fs::symlink_metadata(inside(root, rel)?).is_ok()) };
    for change in &plan.changes {
        match change {
            Change::Create { path, .. } if exists(path)? => {
                return Err(format!("{path} already exists; nothing written").into());
            }
            Change::Replace { path, before, .. } => {
                let now = before_renames(path);
                let text = fs::read_to_string(inside(root, &now)?)
                    .map_err(|e| format!("{now}: {e}; nothing written"))?;
                if &text != before {
                    return Err(format!("{now} changed since planning; nothing written").into());
                }
            }
            Change::Rename { from, to } => {
                if !exists(from)? {
                    return Err(format!("{from} no longer exists; nothing written").into());
                }
                let case_only = from.to_lowercase() == to.to_lowercase();
                if exists(to)? && !case_only {
                    return Err(format!("{to} already exists; nothing written").into());
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Create the folder `rel` (and its missing parents) inside the vault and
/// return its real path. The nearest existing ancestor is checked first, so
/// a symbolic link never makes us create folders outside the vault.
fn ensure_dir(root: &Path, rel: &str) -> Result<PathBuf> {
    check_relative(rel)?;
    let dir = root.join(rel);
    let escape = || Error(format!("path must stay inside the vault: {rel}"));
    let mut existing = dir.as_path();
    while fs::symlink_metadata(existing).is_err() {
        existing = existing.parent().unwrap_or(root);
    }
    let real = existing
        .canonicalize()
        .map_err(|e| format!("{}: {e}", existing.display()))?;
    if !real.starts_with(root) {
        return Err(escape());
    }
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let real = dir
        .canonicalize()
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    if !real.starts_with(root) {
        return Err(escape());
    }
    Ok(real)
}

fn parent_and_name(rel: &str) -> (&str, &str) {
    rel.rsplit_once('/').unwrap_or(("", rel))
}

fn create(root: &Path, rel: &str, content: &str) -> Result<()> {
    let (parent, name) = parent_and_name(rel);
    let file = ensure_dir(root, parent)?.join(name);
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&file)
        .map_err(|e| format!("{rel}: {e}"))?;
    std::io::Write::write_all(&mut out, content.as_bytes())
        .map_err(|e| Error(format!("{rel}: {e}")))
}

fn rename(root: &Path, from: &str, to: &str) -> Result<()> {
    let source = inside(root, from)?;
    if fs::symlink_metadata(&source).is_err() {
        return Err(format!("{from} no longer exists; nothing renamed").into());
    }
    let (parent, name) = parent_and_name(to);
    let target = ensure_dir(root, parent)?.join(name);
    if fs::symlink_metadata(&target).is_ok() {
        // On a case-insensitive disk a case-only rename finds itself.
        let same = source.canonicalize().ok() == target.canonicalize().ok()
            && from.to_lowercase() == to.to_lowercase();
        if !same {
            return Err(format!("{to} already exists; nothing renamed").into());
        }
    }
    fs::rename(&source, &target).map_err(|e| Error(format!("rename {from}: {e}")))
}

/// Delete a folder that still holds only empty folders and system files.
fn delete_empty(root: &Path, rel: &str) -> Result<()> {
    let dir = inside(root, rel)?;
    if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
        return Err(format!("{rel} is not a folder").into());
    }
    verify_empty(&dir)
        .map_err(|why| format!("{rel} is no longer empty ({why}); nothing deleted"))?;
    remove_empty(&dir).map_err(|e| Error(format!("{rel}: {e}")))
}

fn verify_empty(dir: &Path) -> std::result::Result<(), String> {
    for item in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let item = item.map_err(|e| e.to_string())?;
        let name = item.file_name().to_string_lossy().into_owned();
        let kind = item.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() && !name.starts_with('.') {
            verify_empty(&item.path())?;
        } else if !(kind.is_file() && SYSTEM_FILES.contains(&name.as_str())) {
            return Err(name);
        }
    }
    Ok(())
}

/// Remove a folder verified empty: only folders and system files go; any
/// other file that appeared since is an error, not a deletion.
fn remove_empty(dir: &Path) -> std::io::Result<()> {
    for item in fs::read_dir(dir)? {
        let item = item?;
        let kind = item.file_type()?;
        let name = item.file_name();
        if kind.is_dir() {
            remove_empty(&item.path())?;
        } else if kind.is_file() && SYSTEM_FILES.iter().any(|s| name == *s) {
            fs::remove_file(item.path())?;
        } else {
            return Err(std::io::Error::other(format!(
                "{} appeared; nothing more deleted",
                name.to_string_lossy()
            )));
        }
    }
    fs::remove_dir(dir)
}
