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
use bubble_vault_core::links::LinkScope;
use bubble_vault_core::rules::empty_folder::SYSTEM_FILES;
use bubble_vault_core::rules::{Entry, EntryKind, Snapshot, is_skipped};
use bubble_vault_core::{Change, Profile, WriteSet};

mod transaction;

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
    let bases = bases(vault, profile, &entries, &links, &notes);
    Ok(Snapshot {
        entries,
        notes,
        today,
        time: None,
        base: vault
            .canonicalize()
            .ok()
            .and_then(|p| p.to_str().map(str::to_string)),
        snippets: snippets(vault),
        bases,
        peers: Default::default(),
    })
}

/// The `.base` files next to a folder note (`<dir>/<dir>.md`): the Bases of
/// wikis, reference wikis included. Hidden and ignored folders and symbolic
/// links are skipped, like notes; files that cannot be read are left out.
fn bases(
    vault: &Path,
    profile: &Profile,
    entries: &[Entry],
    links: &BTreeSet<String>,
    notes: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for entry in entries {
        let path = &entry.path;
        if entry.kind != EntryKind::File
            || !path.ends_with(".base")
            || links.contains(path)
            || is_skipped(path, &profile.folders.ignore)
        {
            continue;
        }
        let Some((folder, _)) = path.rsplit_once('/') else {
            continue;
        };
        let name = folder.rsplit('/').next().unwrap_or(folder);
        if !notes.contains_key(&format!("{folder}/{name}.md")) {
            continue;
        }
        if let Ok(text) = fs::read_to_string(vault.join(path)) {
            out.insert(path.clone(), text);
        }
    }
    out
}

/// The files besides the snapshot's notes whose links a move may update
/// (see [`bubble_vault_core::links::plan_scope_updates`]): every `.base`
/// and `.canvas` file, and the notes in ignored folders. Hidden folders
/// such as `.obsidian` are never read, nor are symbolic links. Files that
/// cannot be read are left out.
pub fn link_scope(
    vault: &Path,
    profile: &Profile,
    snapshot: &Snapshot,
    include_ignored: bool,
) -> LinkScope {
    let mut scope = LinkScope {
        include_ignored,
        ..LinkScope::default()
    };
    for entry in &snapshot.entries {
        let path = &entry.path;
        let other = path.ends_with(".base") || path.ends_with(".canvas");
        if entry.kind != EntryKind::File
            || is_skipped(path, &[])
            || !(other || path.ends_with(".md"))
        {
            continue;
        }
        let ignored = is_skipped(path, &profile.folders.ignore);
        if !ignored && !other {
            continue;
        }
        let file = vault.join(path);
        if fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_symlink()) {
            continue;
        }
        if let Ok(text) = fs::read_to_string(&file) {
            let map = if ignored {
                &mut scope.ignored
            } else {
                &mut scope.others
            };
            map.insert(path.clone(), text);
        }
    }
    scope
}

/// The CSS snippets enabled in `.obsidian/appearance.json`, by vault path.
/// A name that would leave the snippets folder is skipped.
fn snippets(vault: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Ok(text) = fs::read_to_string(vault.join(".obsidian/appearance.json")) else {
        return out;
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return out;
    };
    for name in json["enabledCssSnippets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str())
        .filter(|n| !n.is_empty() && !n.contains(['/', '\\']) && !n.contains(".."))
    {
        let path = format!(".obsidian/snippets/{name}.css");
        if let Ok(css) = fs::read_to_string(vault.join(&path)) {
            out.insert(path, css);
        }
    }
    out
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
        Change::Copy { from, to, .. } => format!("copy {from} -> {to}"),
    }
}

/// The size and SHA-256 (lowercase hex) of bytes already in memory.
pub fn digest_bytes(bytes: &[u8]) -> (u64, String) {
    use sha2::{Digest, Sha256};
    let hex = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    (bytes.len() as u64, hex)
}

/// The size and SHA-256 (lowercase hex) of the file at `path`, read in
/// chunks so large files are fine.
pub fn digest(path: &Path) -> Result<(u64, String)> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut file = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut size = 0u64;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        size += n as u64;
        hasher.update(&buf[..n]);
    }
    let hex = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok((size, hex))
}

/// Refuse unless `path` is a regular file of `size` bytes with SHA-256
/// `sha256`. `what` names the file in the message.
pub(crate) fn verify_digest(path: &Path, size: u64, sha256: &str, what: &str) -> Result<()> {
    let meta = fs::metadata(path).map_err(|e| format!("{what}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("{what} is not a file").into());
    }
    if meta.len() != size {
        return Err(format!(
            "{what} has {} bytes, not the {size} it had when planned",
            meta.len()
        )
        .into());
    }
    let (_, found) = digest(path)?;
    if found != sha256 {
        return Err(format!("{what} changed since planning (SHA-256 differs)").into());
    }
    Ok(())
}

/// Apply a write set to the vault at `root` as one transaction.
///
/// The whole plan is checked against the disk first ([`validate`]), so a
/// stale plan writes nothing. New file contents are then written to a
/// staging folder in the profile folder (`.bubble-vault/staging-…`) and moved into
/// place change by change. If a step fails, every step before it is undone
/// and the vault is left as it was. Replaced files and deleted folders are
/// kept in the staging folder until the end, so undoing never loses data.
pub fn apply(root: &Path, plan: &WriteSet) -> Result<()> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    validate(&root, plan)?;
    if plan.is_empty() {
        return Ok(());
    }
    transaction::run(&root, plan)
}

/// Check a whole plan against the disk without writing: renamed sources
/// exist and targets are free, created and copied files are free, copied
/// sources still have the planned size and SHA-256, and every edited
/// note still holds the text the plan was made from (an edit planned at a
/// renamed path is checked at the path it has now). A change at a path an
/// earlier change creates or frees is left to the in-order checks of
/// [`apply`].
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
    // A path under a folder that does not exist yet simply does not exist;
    // the applier checks that new folders stay inside the vault.
    let exists = |rel: &str| -> Result<bool> {
        check_relative(rel)?;
        if fs::symlink_metadata(root.join(rel)).is_err() {
            return Ok(false);
        }
        Ok(fs::symlink_metadata(inside(root, rel)?).is_ok())
    };
    // Paths that an earlier change in the plan creates or frees, and paths
    // that an earlier rename fills. A later change at such a path cannot
    // be checked against the disk as it is now; the transaction checks it
    // in order instead.
    let mut changed: Vec<&str> = Vec::new();
    let mut filled: Vec<&str> = Vec::new();
    let under = |list: &[&str], path: &str| {
        list.iter()
            .any(|p| path == *p || path.starts_with(&format!("{p}/")))
    };
    for change in &plan.changes {
        match change {
            Change::Create { path, .. } => {
                if !under(&changed, path) && exists(path)? {
                    return Err(format!("{path} already exists; nothing written").into());
                }
                changed.push(path);
            }
            Change::Replace { path, before, .. } => {
                if under(&changed, path) {
                    continue;
                }
                let now = before_renames(path);
                let text = fs::read_to_string(inside(root, &now)?)
                    .map_err(|e| format!("{now}: {e}; nothing written"))?;
                if &text != before {
                    return Err(format!("{now} changed since planning; nothing written").into());
                }
            }
            Change::Rename { from, to } => {
                let earlier = under(&changed, from) || under(&filled, from);
                if !earlier && !exists(from)? {
                    return Err(format!("{from} no longer exists; nothing written").into());
                }
                let case_only = from.to_lowercase() == to.to_lowercase();
                if !case_only && !under(&changed, to) && exists(to)? {
                    return Err(format!("{to} already exists; nothing written").into());
                }
                changed.push(from);
                filled.push(to);
            }
            Change::DeleteEmptyFolder { path } => changed.push(path),
            Change::Copy {
                from,
                to,
                size,
                sha256,
            } => {
                if !Path::new(from).is_absolute() {
                    return Err(format!("copy needs an absolute source path: {from}").into());
                }
                let vault =
                    fs::canonicalize(root).map_err(|e| format!("{}: {e}", root.display()))?;
                let source = fs::canonicalize(from).map_err(|e| format!("{from}: {e}"))?;
                if source.starts_with(&vault) {
                    return Err(format!(
                        "{from} is inside the vault; rename it instead of copying it"
                    )
                    .into());
                }
                verify_digest(Path::new(from), *size, sha256, from)
                    .map_err(|e| format!("{e}; nothing written"))?;
                if !under(&changed, to) && exists(to)? {
                    return Err(format!("{to} already exists; nothing written").into());
                }
                changed.push(to);
            }
        }
    }
    Ok(())
}

pub(crate) fn verify_empty(dir: &Path) -> std::result::Result<(), String> {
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
pub(crate) fn remove_empty(dir: &Path) -> std::io::Result<()> {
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
