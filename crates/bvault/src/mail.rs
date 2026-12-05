//! `bvault raw adopt` of a mail export: an `.eml` file with a `Message-ID`
//! becomes a raw package with the original, its attachments and a manifest
//! (`[mail]` in the profile). `bvault check` validates those manifests with
//! the rule `mail-manifest`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use bubble_vault_core::Profile;
use bubble_vault_core::date::{Date, DateTime};
use bubble_vault_core::frontmatter;
use bubble_vault_core::mail::{self, Digest, Existing, MailRequest, Part};
use bubble_vault_core::raw::Origin;
use bubble_vault_core::rules::layers::package_of;
use bubble_vault_core::rules::{Finding, Snapshot};
use serde_json::json;

use crate::checker::with_link_updates;
use crate::report::{RAW_SCHEMA, change_summary, finding_json};
use crate::writes::{new_findings, print_findings};
use crate::{Exit, Flags};

/// Everything `raw adopt` already worked out about the vault and the file.
pub(crate) struct Adopt<'a> {
    pub flags: &'a Flags,
    pub root: &'a Path,
    pub profile: &'a Profile,
    pub snap: &'a Snapshot,
    pub ids: &'a [String],
    pub topic: &'a str,
    pub at: DateTime,
    pub day: Date,
    /// How the original arrives (moved, or copied in byte for byte).
    pub origin: Origin<'a>,
    /// The original's bytes, read once by [`is_export`].
    pub bytes: &'a [u8],
    pub source: &'a str,
    pub author: &'a str,
    /// `--source-id`, set on the new package note.
    pub source_id: Option<&'a bubble_vault_core::identity::SourceId>,
}

fn digest_of(path: &Path) -> Result<Digest, String> {
    let (size, sha256) = bubble_vault_fs::digest(path)?;
    Ok(Digest { size, sha256 })
}

/// The manifests in the vault with their text.
fn manifests(root: &Path, profile: &Profile, snap: &Snapshot) -> BTreeMap<String, String> {
    mail::manifest_paths(profile, snap)
        .into_iter()
        .filter_map(|p| {
            let text = fs::read_to_string(root.join(&p)).ok()?;
            Some((p, text))
        })
        .collect()
}

/// The findings of the rule `mail-manifest`, for `bvault check`.
pub(crate) fn check(root: &Path, profile: &Profile, snap: &Snapshot) -> Vec<Finding> {
    if profile.rule_mode(mail::RULE) == bubble_vault_core::profile::RuleMode::Off {
        return Vec::new();
    }
    let manifests = manifests(root, profile, snap);
    mail::check(profile, snap, &manifests, |path| {
        let full = root.join(path);
        full.is_file().then(|| digest_of(&full).ok()).flatten()
    })
}

/// The bytes of a mail export (an `.eml` file with a `Message-ID`), or
/// `None` for any other file; files without `.eml` are not read.
pub(crate) fn is_export(path: &Path, name: &str) -> Result<Option<Vec<u8>>, String> {
    if !name.to_ascii_lowercase().ends_with(".eml") {
        return Ok(None);
    }
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(mail::is_mail_export(name, &bytes).then_some(bytes))
}

/// A fresh folder only this user can read, with the decoded attachments;
/// removed when dropped.
struct Staging(PathBuf);

impl Staging {
    fn new() -> Result<Self, String> {
        let base = std::env::temp_dir();
        let mut last = String::new();
        for attempt in 0..16u32 {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos());
            let dir = base.join(format!(
                "bvault-mail-{}-{nanos:09}-{attempt}",
                std::process::id()
            ));
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            // `create`, not `create_all`: an existing folder is never reused.
            match builder.create(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    last = format!("{}: {e}", dir.display());
                }
                Err(e) => return Err(format!("{}: {e}", dir.display())),
            }
        }
        Err(format!("no fresh staging folder: {last}"))
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// One attachment on disk, ready to plan.
struct Staged {
    name: String,
    absolute: String,
    digest: Digest,
}

pub(crate) fn adopt(a: Adopt<'_>) -> Result<Exit, String> {
    let parsed = mail::parse(a.bytes).map_err(|e| e.to_string())?;
    let (size, sha256) = bubble_vault_fs::digest_bytes(a.bytes);
    let original = Digest { size, sha256 };
    let known = manifests(a.root, a.profile, a.snap);
    match mail::existing(
        known.iter().map(|(p, t)| (p.as_str(), t.as_str())),
        &parsed.meta.message_id,
        &original,
    ) {
        Existing::New => {}
        Existing::Same(manifest) => return unchanged(&a, &parsed.meta, &manifest),
        Existing::Conflict(manifest) => {
            return Err(format!(
                "{} is already adopted in {manifest} with other bytes; nothing written",
                parsed.meta.message_id
            ));
        }
    }

    let staging = Staging::new()?;
    let mut staged = Vec::new();
    for (i, attachment) in parsed.attachments.iter().enumerate() {
        let dir = staging.0.join(i.to_string());
        fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let file = dir.join(&attachment.name);
        fs::write(&file, &attachment.bytes).map_err(|e| format!("{}: {e}", file.display()))?;
        let (size, sha256) = bubble_vault_fs::digest_bytes(&attachment.bytes);
        staged.push(Staged {
            name: attachment.name.clone(),
            absolute: file.to_string_lossy().to_string(),
            digest: Digest { size, sha256 },
        });
    }
    let parts: Vec<Part<'_>> = staged
        .iter()
        .map(|s| Part {
            // Markdown attachments arrive as `.md.txt` (see
            // `mail::inert_name`), so every attachment is a byte copy.
            origin: Origin::External {
                name: &s.name,
                from: &s.absolute,
                size: s.digest.size,
                sha256: &s.digest.sha256,
            },
            digest: &s.digest,
        })
        .collect();
    let request = MailRequest {
        topic: a.topic,
        original: Part {
            origin: a.origin,
            digest: &original,
        },
        meta: &parsed.meta,
        attachments: &parts,
        source: a.source,
        at: a.at,
        author: a.author,
    };
    let mut planned = mail::plan(a.profile, a.snap, a.ids, &request).map_err(|e| e.to_string())?;
    if let Some(id) = a.source_id {
        crate::identity::stamp_create(&mut planned.raw.plan.changes, &planned.raw.path, id)?;
    }
    let plan = with_link_updates(a.snap, &planned.raw.plan, true)?;
    let new = new_findings(a.root, a.profile, &plan, a.day)?;
    let dry = a.flags.has("dry-run");
    let refused = !new.is_empty() && !a.flags.has("allow-findings");
    let applied = !dry && !refused;
    if applied {
        bubble_vault_fs::apply(a.root, &plan)?;
    }
    drop(staging);
    if a.flags.has("json") {
        let out = json!({
            "schema": RAW_SCHEMA,
            "id": planned.raw.id,
            "path": planned.raw.path,
            "file": planned.raw.file,
            "source": planned.raw.source,
            "applied": applied,
            "dry_run": dry,
            "unchanged": false,
            "mail": mail_json(&parsed.meta, &planned.manifest, &planned.attachments),
            "changes": plan.changes.iter().map(change_summary).collect::<Vec<_>>(),
            "findings": new.iter().map(|f| finding_json(a.profile, f)).collect::<Vec<_>>(),
        });
        println!("{out}");
    } else {
        print_findings(&new);
        if refused {
            println!(
                "{} new finding(s); nothing written (use --allow-findings to write anyway)",
                new.len()
            );
        }
        let verb = if applied { "did" } else { "would" };
        for change in &plan.changes {
            println!("{verb} {}", bubble_vault_fs::describe(change));
        }
        println!("{}  {}", planned.raw.id, planned.raw.path);
    }
    Ok(if refused { Exit::Findings } else { Exit::Clean })
}

fn mail_json(meta: &mail::Meta, manifest: &str, attachments: &[String]) -> serde_json::Value {
    json!({
        "message_id": meta.message_id,
        "date": meta.date,
        "subject": meta.subject,
        "manifest": manifest,
        "attachments": attachments,
    })
}

/// The same mail with the same bytes is already in the vault: change
/// nothing and say where it is.
fn unchanged(a: &Adopt<'_>, meta: &mail::Meta, manifest: &str) -> Result<Exit, String> {
    let note = match package_of(a.profile, manifest) {
        Some(Some((_, note))) => note,
        _ => manifest.to_string(),
    };
    let folder = manifest.rsplit_once('/').map_or("", |(f, _)| f);
    let text = fs::read_to_string(a.root.join(manifest)).map_err(|e| e.to_string())?;
    let read = mail::read_manifest(&text).map_err(|p| p.join("; "))?;
    let in_package = |name: &str| format!("{folder}/{name}");
    let file = read
        .original()
        .map(|f| in_package(&f.name))
        .unwrap_or_default();
    let attachments: Vec<String> = read
        .files
        .iter()
        .filter(|f| f.role == mail::Role::Attachment)
        .map(|f| in_package(&f.name))
        .collect();
    let note_text = fs::read_to_string(a.root.join(&note)).unwrap_or_default();
    let id = frontmatter::get(&note_text, "id").unwrap_or_default();
    let source = frontmatter::get(&note_text, "source").unwrap_or_default();
    if a.flags.has("json") {
        let out = json!({
            "schema": RAW_SCHEMA,
            "id": id,
            "path": note,
            "file": file,
            "source": source,
            "applied": false,
            "dry_run": a.flags.has("dry-run"),
            "unchanged": true,
            "mail": mail_json(meta, manifest, &attachments),
            "changes": [],
            "findings": [],
        });
        println!("{out}");
    } else {
        println!(
            "{} is already adopted with the same bytes; nothing changed",
            meta.message_id
        );
        println!("{id}  {note}");
    }
    Ok(Exit::Clean)
}
