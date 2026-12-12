//! Route B: `obsidian://bubble-vault?do=<action>&…` hands an action to the
//! plugin, which runs it in the open editor.
//!
//! The parameter is `do`, not `action`: Obsidian fills `action` itself.

/// Actions the plugin accepts through the URI.
pub const ACTIONS: [&str; 14] = [
    "bubble.add",
    "note.to-bubbles",
    "capture.note",
    "capture.task",
    "open",
    "task.status",
    "task.plan",
    "task.today",
    "task.deadline",
    "task.wait",
    "task.from-selection",
    "note.move",
    "note.assign",
    "tasks.cockpit",
];

/// Build the URI. `params` are added in order; empty values are skipped.
pub fn build(vault: &str, action: &str, params: &[(&str, &str)]) -> Result<String, String> {
    if !ACTIONS.contains(&action) {
        return Err(format!(
            "unknown action '{action}'; use one of: {}",
            ACTIONS.join(", ")
        ));
    }
    if vault.is_empty() {
        return Err("the vault name is empty".into());
    }
    let mut uri = format!(
        "obsidian://bubble-vault?vault={}&do={}",
        encode(vault),
        encode(action)
    );
    for (key, value) in params {
        if !value.is_empty() {
            uri.push_str(&format!("&{}={}", encode(key), encode(value)));
        }
    }
    Ok(uri)
}

/// Percent-encode everything except RFC 3986 unreserved characters.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_encoded_uri() {
        let uri = build(
            "My Vault",
            "bubble.add",
            &[
                ("file", "dossiers/a b.md"),
                ("text", "Hi & bye 😀\nnext"),
                ("x", ""),
            ],
        )
        .unwrap();
        assert_eq!(
            uri,
            "obsidian://bubble-vault?vault=My%20Vault&do=bubble.add&file=dossiers%2Fa%20b.md&text=Hi%20%26%20bye%20%F0%9F%98%80%0Anext"
        );
    }

    #[test]
    fn rejects_unknown_action_and_empty_vault() {
        assert!(build("v", "rm", &[]).is_err());
        assert!(build("", "open", &[]).is_err());
    }
}
