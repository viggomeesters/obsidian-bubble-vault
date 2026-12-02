//! Vault rules. Each rule reads a snapshot and returns findings; a finding
//! may carry a planned fix.

pub mod empty_folder;

use crate::writeset::WriteSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Folder,
}

/// One entry of the vault tree, with a vault-relative `/`-separated path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub kind: EntryKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub rule: &'static str,
    pub path: String,
    pub line: Option<usize>,
    pub message: String,
    /// The planned fix; `None` when the rule only reports.
    pub fix: Option<WriteSet>,
}

/// True when a path is hidden (any component starts with `.`) or sits in a
/// folder the profile tells us to ignore.
pub fn is_skipped(path: &str, ignore: &[String]) -> bool {
    path.split('/')
        .any(|part| part.starts_with('.') || ignore.iter().any(|i| i == part))
}
