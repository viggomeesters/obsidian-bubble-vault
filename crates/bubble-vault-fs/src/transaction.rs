//! All-or-nothing apply: stage contents, move them into place, and undo
//! every step taken when a later one fails.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use bubble_vault_core::{Change, WriteSet};

use crate::{
    Error, Result, check_relative, describe, inside, remove_empty, verify_digest, verify_empty,
};

/// One step that was taken and how to take it back.
enum Undo {
    /// A created file: remove it.
    Remove(PathBuf),
    /// A moved file or folder: move it back from `now` to `was`.
    Move { now: PathBuf, was: PathBuf },
    /// A created folder: remove it when it is empty again.
    Folder(PathBuf),
}

struct Transaction<'a> {
    root: &'a Path,
    staging: PathBuf,
    undo: Vec<Undo>,
    /// Deleted folders, parked in staging until the end.
    trash: Vec<(String, PathBuf)>,
}

/// Staging folders live in the hidden profile folder, on the same disk as
/// the vault (so moves are renames) but outside the notes that sync tools
/// and the rules look at.
const STAGING_DIR: &str = ".bubble-vault";
const STAGING_PREFIX: &str = "staging-";
/// A staging folder this old is left over from a crash and is removed.
const STALE_AFTER: Duration = Duration::from_secs(60 * 60);

pub(crate) fn run(root: &Path, plan: &WriteSet) -> Result<()> {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let parent = root.join(STAGING_DIR);
    let made_parent = fs::symlink_metadata(&parent).is_err();
    if made_parent {
        fs::create_dir(&parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    } else {
        remove_stale(&parent);
    }
    let staging = parent.join(format!(
        "{STAGING_PREFIX}{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&staging).map_err(|e| format!("{}: {e}", staging.display()))?;
    let mut tx = Transaction {
        root,
        staging,
        undo: Vec::new(),
        trash: Vec::new(),
    };
    let result = tx.stage(plan).and_then(|()| tx.commit(plan));
    let result = match result {
        Ok(()) => tx.finish(),
        Err(e) => Err(tx.rollback(e)),
    };
    if made_parent {
        // Only removed when nothing was kept in it.
        let _ = fs::remove_dir(&parent);
    }
    result
}

/// Remove staging folders of earlier runs that are older than
/// [`STALE_AFTER`]. Only folders with our own prefix are touched; a folder
/// that cannot be read or removed is left alone.
fn remove_stale(parent: &Path) {
    let Ok(items) = fs::read_dir(parent) else {
        return;
    };
    for item in items.flatten() {
        let ours = item
            .file_name()
            .to_string_lossy()
            .starts_with(STAGING_PREFIX);
        let Ok(meta) = item.metadata() else { continue };
        let old = meta
            .modified()
            .ok()
            .and_then(|m| m.elapsed().ok())
            .is_some_and(|age| age > STALE_AFTER);
        if ours && meta.is_dir() && old {
            let _ = fs::remove_dir_all(item.path());
        }
    }
}

impl Transaction<'_> {
    fn staged(&self, index: usize) -> PathBuf {
        self.staging.join(index.to_string())
    }

    /// Write every new content to staging before touching the vault. A
    /// copied file is copied into staging and checked against its planned
    /// size and SHA-256 there.
    fn stage(&self, plan: &WriteSet) -> Result<()> {
        for (index, change) in plan.changes.iter().enumerate() {
            if let Change::Copy {
                from, size, sha256, ..
            } = change
            {
                let staged = self.staged(index);
                fs::copy(from, &staged)
                    .map_err(|e| format!("could not stage {}: {e}", change.target()))?;
                // A read-only original must not give a read-only vault file
                // that rollback or cleanup cannot remove.
                let mut permissions = fs::metadata(&staged)
                    .map_err(|e| format!("could not stage {}: {e}", change.target()))?
                    .permissions();
                if permissions.readonly() {
                    #[allow(clippy::permissions_set_readonly_false)]
                    permissions.set_readonly(false);
                    fs::set_permissions(&staged, permissions)
                        .map_err(|e| format!("could not stage {}: {e}", change.target()))?;
                }
                verify_digest(&staged, *size, sha256, from)?;
                continue;
            }
            let content = match change {
                Change::Create { content, .. } => content,
                Change::Replace { after, .. } => after,
                _ => continue,
            };
            fs::write(self.staged(index), content)
                .map_err(|e| format!("could not stage {}: {e}", change.target()))?;
        }
        Ok(())
    }

    fn commit(&mut self, plan: &WriteSet) -> Result<()> {
        for (index, change) in plan.changes.iter().enumerate() {
            let step = match change {
                Change::Create { path, .. } => self.create(index, path),
                Change::Replace {
                    path,
                    before,
                    after,
                } => self.replace(index, path, before, after),
                Change::Rename { from, to } => self.rename(from, to),
                Change::DeleteEmptyFolder { path } => self.delete_empty(index, path),
                Change::Copy {
                    from,
                    to,
                    size,
                    sha256,
                } => self.copy(index, from, to, *size, sha256),
            };
            step.map_err(|e| Error(format!("{}: {e}", describe(change))))?;
        }
        Ok(())
    }

    fn create(&mut self, index: usize, rel: &str) -> Result<()> {
        let (parent, name) = rel.rsplit_once('/').unwrap_or(("", rel));
        let file = self.ensure_dir(parent)?.join(name);
        let staged = self.staged(index);
        // A hard link never replaces an existing file, and the content
        // appears all at once.
        match fs::hard_link(&staged, &file) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err("already exists".to_string().into());
            }
            Err(_) => {
                // No hard links on this disk: create it exclusively instead.
                let content = fs::read(&staged).map_err(|e| e.to_string())?;
                let mut out = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&file)
                    .map_err(|e| e.to_string())?;
                self.undo.push(Undo::Remove(file.clone()));
                return std::io::Write::write_all(&mut out, &content)
                    .map_err(|e| Error(e.to_string()));
            }
        }
        self.undo.push(Undo::Remove(file));
        Ok(())
    }

    /// Put the staged copy in place, then check both the copy and the
    /// original against the planned size and SHA-256.
    fn copy(&mut self, index: usize, from: &str, to: &str, size: u64, sha256: &str) -> Result<()> {
        self.create(index, to)?;
        verify_digest(&inside(self.root, to)?, size, sha256, to)?;
        verify_digest(Path::new(from), size, sha256, from)
    }

    fn replace(&mut self, index: usize, rel: &str, before: &str, after: &str) -> Result<()> {
        let file = inside(self.root, rel)?;
        let current = fs::read_to_string(&file).map_err(|e| e.to_string())?;
        if current == after {
            return Ok(()); // already applied
        }
        if current != before {
            return Err("changed since planning".to_string().into());
        }
        // Keep the old file in staging (a hard link, or a copy), then move
        // the new content over it in one rename.
        let backup = self.staging.join(format!("{index}.before"));
        if fs::hard_link(&file, &backup).is_err() {
            fs::copy(&file, &backup).map_err(|e| e.to_string())?;
        }
        fs::rename(self.staged(index), &file).map_err(|e| e.to_string())?;
        self.undo.push(Undo::Move {
            now: backup,
            was: file,
        });
        Ok(())
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<()> {
        let source = inside(self.root, from)?;
        if fs::symlink_metadata(&source).is_err() {
            return Err("no longer exists".to_string().into());
        }
        let (parent, name) = to.rsplit_once('/').unwrap_or(("", to));
        let target = self.ensure_dir(parent)?.join(name);
        if fs::symlink_metadata(&target).is_ok() {
            // On a case-insensitive disk a case-only rename finds itself.
            let same = source.canonicalize().ok() == target.canonicalize().ok()
                && from.to_lowercase() == to.to_lowercase();
            if !same {
                return Err("target already exists".to_string().into());
            }
        }
        fs::rename(&source, &target).map_err(|e| e.to_string())?;
        self.undo.push(Undo::Move {
            now: target,
            was: source,
        });
        Ok(())
    }

    fn delete_empty(&mut self, index: usize, rel: &str) -> Result<()> {
        let dir = inside(self.root, rel)?;
        if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
            return Err("not a folder".to_string().into());
        }
        verify_empty(&dir).map_err(|why| format!("no longer empty ({why})"))?;
        let parked = self.staging.join(format!("{index}.deleted"));
        fs::rename(&dir, &parked).map_err(|e| e.to_string())?;
        self.undo.push(Undo::Move {
            now: parked.clone(),
            was: dir,
        });
        self.trash.push((rel.to_string(), parked));
        Ok(())
    }

    /// Create the folder `rel` and its missing parents inside the vault,
    /// remembering each one for undo. The nearest existing ancestor is
    /// checked first, so a symbolic link never makes us create folders
    /// outside the vault.
    fn ensure_dir(&mut self, rel: &str) -> Result<PathBuf> {
        check_relative(rel)?;
        let dir = self.root.join(rel);
        let escape = || Error(format!("path must stay inside the vault: {rel}"));
        let mut missing = Vec::new();
        let mut existing = dir.as_path();
        while existing != self.root && fs::symlink_metadata(existing).is_err() {
            missing.push(existing.to_path_buf());
            existing = existing.parent().unwrap_or(self.root);
        }
        let real = existing
            .canonicalize()
            .map_err(|e| format!("{}: {e}", existing.display()))?;
        if !real.starts_with(self.root) {
            return Err(escape());
        }
        for folder in missing.into_iter().rev() {
            fs::create_dir(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
            self.undo.push(Undo::Folder(folder));
        }
        let real = dir
            .canonicalize()
            .map_err(|e| format!("{}: {e}", dir.display()))?;
        if !real.starts_with(self.root) {
            return Err(escape());
        }
        Ok(real)
    }

    /// Undo every step in reverse order and remove the staging folder.
    fn rollback(self, error: Error) -> Error {
        let mut failed = Vec::new();
        for step in self.undo.iter().rev() {
            let result = match step {
                Undo::Remove(file) => fs::remove_file(file),
                Undo::Move { now, was } => fs::rename(now, was),
                Undo::Folder(dir) => fs::remove_dir(dir),
            };
            if let Err(e) = result {
                failed.push(e.to_string());
            }
        }
        if failed.is_empty() {
            let _ = fs::remove_dir_all(&self.staging);
            Error(format!("{error}; nothing written"))
        } else {
            Error(format!(
                "{error}; undoing failed ({}); earlier files are kept in {}",
                failed.join(", "),
                self.staging.display()
            ))
        }
    }

    /// Everything is in place: drop the parked folders and the staging
    /// folder. A file that appeared in a deleted folder meanwhile is kept.
    fn finish(self) -> Result<()> {
        for (rel, parked) in &self.trash {
            if let Err(e) = remove_empty(parked) {
                return Err(format!(
                    "applied, but {rel} got a new file while it was deleted ({e}); it is kept in {}",
                    self.staging.display()
                )
                .into());
            }
        }
        fs::remove_dir_all(&self.staging)
            .map_err(|e| format!("{}: {e}", self.staging.display()))?;
        Ok(())
    }
}
