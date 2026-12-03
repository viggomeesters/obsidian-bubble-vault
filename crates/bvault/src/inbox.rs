//! `bvault inbox list`: what still waits in the inbox. Reads only.

use bubble_vault_core::inbox;

use crate::checker::{snapshot, today};
use crate::{Flags, load, report};

pub(crate) fn list(flags: &Flags) -> Result<(), String> {
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let folder = profile.folders.inbox.trim_matches('/').to_string();
    if folder.is_empty() {
        return Err("the profile sets no inbox folder ([folders] inbox)".into());
    }
    if !bubble_vault_fs::inside(&root, &folder)?.is_dir() {
        return Err(format!("the inbox folder does not exist: {folder}"));
    }
    let today = today(flags)?;
    let snap = snapshot(&root, &profile, today)?;
    let items = inbox::list(&folder, &snap.entries, &snap.notes, today);
    if flags.has("json") {
        let out = serde_json::json!({
            "schema": report::INBOX_SCHEMA,
            "today": today.to_string(),
            "inbox": folder,
            "items": items.iter().map(|i| serde_json::json!({
                "path": i.path,
                "package": i.package,
                "title": i.title,
                "type": i.kind,
                "date": i.date.map(|d| d.to_string()),
                "age": i.age,
                "files": i.files,
            })).collect::<Vec<_>>(),
        });
        println!("{out}");
        return Ok(());
    }
    for i in &items {
        let date = i.date.map_or("-".to_string(), |d| d.to_string());
        let age = i.age.map_or("-".to_string(), |a| format!("{a}d"));
        let mut line = format!("{date:<10}  {age:>5}  {}  {}", i.path, i.title);
        if let Some(kind) = &i.kind {
            line.push_str(&format!("  [{kind}]"));
        }
        if i.files > 0 {
            let s = if i.files == 1 { "" } else { "s" };
            line.push_str(&format!("  +{} file{s}", i.files));
        }
        println!("{line}");
    }
    Ok(())
}
