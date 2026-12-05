//! Identity keys: frontmatter fields that identify a note across the vault
//! (`[identity] keys`), so an importer finds the note it made before instead
//! of making a second one.

use crate::frontmatter::{self, yaml_string};
use crate::profile::Profile;
use crate::rules::is_skipped;

/// One `key=value` pair, checked against the profile's identity keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceId {
    pub key: String,
    pub value: String,
}

impl SourceId {
    /// Parse `key=value`; the key must be one of `[identity] keys`.
    pub fn parse(profile: &Profile, arg: &str) -> Result<Self, String> {
        let (key, value) = arg
            .split_once('=')
            .ok_or_else(|| format!("expected key=value: {arg}"))?;
        let (key, value) = (key.trim(), value.trim());
        if value.is_empty() {
            return Err(format!("{key}: the value is empty"));
        }
        if value.contains(['\n', '\r']) {
            return Err(format!("{key}: the value holds a line break"));
        }
        if !profile.identity.keys.iter().any(|k| k == key) {
            return Err(if profile.identity.keys.is_empty() {
                format!("{key} is no identity key: the profile lists none in [identity] keys")
            } else {
                format!(
                    "{key} is no identity key; [identity] keys = {:?}",
                    profile.identity.keys
                )
            });
        }
        Ok(Self {
            key: key.to_string(),
            value: value.to_string(),
        })
    }
}

/// The notes whose frontmatter holds `id`, in path order. Ignored and
/// hidden folders are left out, as are templates.
pub fn find<'a>(
    profile: &Profile,
    id: &SourceId,
    notes: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<&'a str> {
    let mut found: Vec<&str> = notes
        .into_iter()
        .filter(|(path, _)| {
            path.ends_with(".md")
                && !is_skipped(path, &profile.folders.ignore)
                && !profile.is_template(path)
        })
        .filter(|(_, text)| frontmatter::get(text, &id.key).is_some_and(|v| v.trim() == id.value))
        .map(|(path, _)| path)
        .collect();
    found.sort_unstable();
    found
}

/// `text` with the identity field set. A field the note already holds with
/// another value (a URL the planner cleaned up, say) is never overwritten.
pub fn stamp(text: &str, id: &SourceId) -> Result<String, String> {
    match frontmatter::get(text, &id.key) {
        Some(v) if v.trim() == id.value => Ok(text.to_string()),
        Some(v) => Err(format!(
            "the new note already sets {} to {:?}; --source-id {}={} would change it",
            id.key,
            v.trim(),
            id.key,
            id.value
        )),
        None => frontmatter::set(text, &id.key, Some(&yaml_string(&id.value)))
            .map_err(|e| e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> Profile {
        let mut p = Profile::default();
        p.identity.keys = vec!["mail_id".into(), "url".into()];
        p
    }

    #[test]
    fn parses_only_identity_keys() {
        let p = profile();
        let id = SourceId::parse(&p, "mail_id = <a@b>").unwrap();
        assert_eq!(id.value, "<a@b>");
        assert!(SourceId::parse(&p, "title=x").is_err());
        assert!(SourceId::parse(&p, "mail_id=").is_err());
        assert!(SourceId::parse(&p, "mail_id").is_err());
        assert!(SourceId::parse(&Profile::default(), "mail_id=x").is_err());
    }

    #[test]
    fn finds_quoted_values_outside_ignored_folders() {
        let p = profile();
        let id = SourceId::parse(&p, "mail_id=<a@b>").unwrap();
        let notes = [
            ("inbox/b.md", "---\nmail_id: \"<a@b>\"\n---\n"),
            ("dossiers/x/a.md", "---\nmail_id: '<a@b>'\n---\n"),
            ("archive/c.md", "---\nmail_id: <a@b>\n---\n"),
            ("inbox/d.md", "---\nmail_id: <other>\n---\n"),
            ("inbox/e.md", "no frontmatter mail_id: <a@b>\n"),
        ];
        assert_eq!(find(&p, &id, notes), ["dossiers/x/a.md", "inbox/b.md"]);
        let stamped = stamp("---\ntype: note\n---\n\n# A\n", &id).unwrap();
        assert_eq!(find(&p, &id, [("n.md", stamped.as_str())]), ["n.md"]);
        assert_eq!(
            stamp(&stamped, &id).unwrap(),
            stamped,
            "same value: no change"
        );
        assert!(stamp("---\nmail_id: other\n---\n", &id).is_err());
    }
}
