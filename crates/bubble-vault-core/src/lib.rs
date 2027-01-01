//! Bubble Vault core: profile, rules and write planning.
//!
//! The core is pure. Callers pass in text and snapshots and get back
//! findings or a [`WriteSet`]. Applying a write set is the job of the CLI
//! or the Obsidian plugin.

pub mod activity;
pub mod add;
pub mod adopt;
pub mod api;
pub mod bases;
pub mod bookmark;
pub mod capture;
pub mod clean;
pub mod date;
pub mod event;
pub mod find;
pub mod frontmatter;
pub mod guard;
pub mod identity;
pub mod inbox;
pub mod links;
pub mod mail;
pub mod markdown_links;
pub mod move_note;
pub mod processed;
pub mod profile;
pub mod prompt;
pub mod raw;
pub mod route;
pub mod rules;
pub mod settings;
pub mod slug;
pub mod task;
pub mod task_create;
pub mod template;
pub mod to_bubbles;
pub mod uri;
pub mod version;
pub mod writeset;
pub mod zone;

pub use profile::Profile;
pub use writeset::{Change, WriteSet};
