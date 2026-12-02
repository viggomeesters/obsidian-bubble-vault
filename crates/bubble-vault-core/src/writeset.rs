//! Planned changes. A write set is computed by the core and applied by the
//! CLI or the plugin. Appliers must refuse a change when the file no longer
//! matches what the plan was based on.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Create a new file. Refuse when the path already exists.
    Create { path: String, content: String },
    /// Replace a file's content. Refuse when the current content is not `before`.
    Replace {
        path: String,
        before: String,
        after: String,
    },
    /// Rename a file or folder. Refuse when `to` already exists.
    Rename { from: String, to: String },
    /// Delete a folder that holds no notes or attachments. Refuse otherwise.
    DeleteEmptyFolder { path: String },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WriteSet {
    pub changes: Vec<Change>,
}

impl WriteSet {
    pub fn single(change: Change) -> Self {
        Self {
            changes: vec![change],
        }
    }

    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
}

impl Change {
    /// The path this change writes or removes, for previews and locking.
    pub fn target(&self) -> &str {
        match self {
            Self::Create { path, .. }
            | Self::Replace { path, .. }
            | Self::DeleteEmptyFolder { path } => path,
            Self::Rename { to, .. } => to,
        }
    }
}
