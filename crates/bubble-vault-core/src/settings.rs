//! Settings: read and change one profile key at a time. The profile file
//! keeps its comments, order and other keys; a change that would make the
//! profile invalid is refused.

use toml_edit::{Array, DocumentMut, Item, Table, Value};

use crate::frontmatter::is_plain_key;
use crate::profile::{AliasMode, Locale, NameCase, Profile, RuleMode};

/// Every checker rule, in the order the settings show them.
pub const RULE_IDS: [&str; 39] = [
    "empty-folder",
    "folder-note-missing",
    "readme-instead-of-folder-note",
    "event-package-mismatch",
    "name-case",
    "activity-not-last",
    "stray-file-in-area-root",
    "folder-out-of-place",
    "bubble-malformed",
    "link-style",
    "shortcuts",
    "wiki-blocks",
    "event-frontmatter",
    "event-source",
    "event-owner",
    "event-unassigned",
    "event-legacy",
    "wiki-frontmatter",
    "wiki-bases-missing",
    "wiki-locations-missing",
    "wiki-toc-missing",
    "wiki-base-views",
    "wiki-project-meta-missing",
    "internal-link-in-locations",
    "loose-activity-text",
    "event-sections",
    "project-meta-format",
    "index-missing-child",
    "index-dead-link",
    "index-orphan",
    "wiki-missing-child",
    "navigation-content",
    "navigation-tile-style",
    "raw-package",
    "wiki-raw-link",
    "mail-manifest",
    "schema-required",
    "schema-value",
    "schema-unique",
];

/// The value of one setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Setting {
    Text(String),
    Flag(bool),
    List(Vec<String>),
}

#[derive(Debug, PartialEq, Eq)]
pub enum SettingError {
    /// Not a key the settings can change.
    UnknownKey(String),
    /// The value does not fit the key.
    BadValue { key: String, reason: String },
    /// The profile file itself cannot be read.
    BadFile(String),
}

impl std::fmt::Display for SettingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownKey(key) => write!(f, "'{key}' is not a setting"),
            Self::BadValue { key, reason } => write!(f, "{key}: {reason}"),
            Self::BadFile(message) => write!(f, "profile.toml: {message}"),
        }
    }
}

impl std::error::Error for SettingError {}

#[derive(Clone, Copy)]
enum Kind {
    Name,
    Folder,
    /// A folder, or empty for none.
    OptionalFolder,
    /// One folder name, or empty for none.
    Layer,
    /// An id pattern such as `{code}-T{nn}`.
    IdPattern,
    /// A prompt template with placeholders, several lines allowed.
    Prompt,
    Folders,
    /// A list of frontmatter keys.
    Fields,
    /// A list of `key` or `key=value` entries.
    FieldMatches,
    Field,
    Callout,
    Flag,
    Locale,
    Case,
    Aliases,
    State,
    Rule,
}

fn kind(key: &str) -> Option<Kind> {
    Some(match key {
        "author"
        | "activity.heading"
        | "capture.note_source"
        | "capture.task_source"
        | "capture.bookmark_source" => Kind::Name,
        "locale" => Kind::Locale,
        "folders.inbox" | "folders.dossiers" | "folders.daily" | "folders.contacts"
        | "folders.system" => Kind::Folder,
        "folders.templates" => Kind::OptionalFolder,
        "layers.raw" | "layers.wiki" => Kind::Layer,
        "folders.ignore" | "tasks.hide_paths" => Kind::Folders,
        "tasks.hide_fields" => Kind::FieldMatches,
        "templates.project_meta" => Kind::Fields,
        "naming.case" => Kind::Case,
        "links.aliases" => Kind::Aliases,
        "naming.event_package" | "naming.folder_notes" | "layers.adopt_bubble" => Kind::Flag,
        "tasks.id_pattern" | "layers.raw_id_pattern" => Kind::IdPattern,
        "ai.wiki_prompt" | "ai.event_prompt" | "ai.task_prompt" | "ai.tasks_prompt"
        | "ai.wikis_prompt" => Kind::Prompt,
        "activity.day_callout" | "activity.message_callout" => Kind::Callout,
        "tasks.field" | "tasks.plan_field" | "tasks.deadline_field" | "tasks.code_field" => {
            Kind::Field
        }
        "capture.task_state" => Kind::State,
        _ => match key.strip_prefix("rules.") {
            Some(rule) if RULE_IDS.contains(&rule) => Kind::Rule,
            _ => return None,
        },
    })
}

/// Every setting with its value in this profile, defaults included.
pub fn values(p: &Profile) -> Vec<(String, Setting)> {
    let text = |s: &str| Setting::Text(s.to_string());
    let mut out = vec![
        ("author", text(&p.author)),
        (
            "locale",
            text(match p.locale {
                Locale::En => "en",
                Locale::Nl => "nl",
            }),
        ),
        ("folders.inbox", text(&p.folders.inbox)),
        ("folders.dossiers", text(&p.folders.dossiers)),
        ("folders.daily", text(&p.folders.daily)),
        ("folders.contacts", text(&p.folders.contacts)),
        ("folders.system", text(&p.folders.system)),
        ("folders.templates", text(&p.folders.templates)),
        ("folders.ignore", Setting::List(p.folders.ignore.clone())),
        (
            "naming.case",
            text(match p.naming.case {
                NameCase::Kebab => "kebab",
                NameCase::Any => "any",
            }),
        ),
        (
            "naming.event_package",
            Setting::Flag(p.naming.event_package),
        ),
        ("naming.folder_notes", Setting::Flag(p.naming.folder_notes)),
        (
            "links.aliases",
            text(match p.links.aliases {
                AliasMode::Drop => "drop",
                AliasMode::Keep => "keep",
            }),
        ),
        ("activity.heading", text(&p.activity.heading)),
        ("activity.day_callout", text(&p.activity.day_callout)),
        (
            "activity.message_callout",
            text(&p.activity.message_callout),
        ),
        ("tasks.field", text(&p.tasks.field)),
        ("tasks.plan_field", text(&p.tasks.plan_field)),
        ("tasks.deadline_field", text(&p.tasks.deadline_field)),
        ("capture.task_state", text(&p.capture.task_state)),
        ("capture.note_source", text(&p.capture.note_source)),
        ("capture.task_source", text(&p.capture.task_source)),
        ("capture.bookmark_source", text(&p.capture.bookmark_source)),
        ("layers.raw", text(&p.layers.raw)),
        ("layers.wiki", text(&p.layers.wiki)),
        ("tasks.id_pattern", text(&p.tasks.id_pattern)),
        ("tasks.code_field", text(&p.tasks.code_field)),
        (
            "tasks.hide_paths",
            Setting::List(p.tasks.hide_paths.clone()),
        ),
        (
            "tasks.hide_fields",
            Setting::List(p.tasks.hide_fields.clone()),
        ),
        ("layers.raw_id_pattern", text(&p.layers.raw_id_pattern)),
        ("layers.adopt_bubble", Setting::Flag(p.layers.adopt_bubble)),
        ("ai.wiki_prompt", text(&p.ai.wiki_prompt)),
        ("ai.event_prompt", text(&p.ai.event_prompt)),
        ("ai.task_prompt", text(&p.ai.task_prompt)),
        ("ai.tasks_prompt", text(&p.ai.tasks_prompt)),
        ("ai.wikis_prompt", text(&p.ai.wikis_prompt)),
        (
            "templates.project_meta",
            Setting::List(p.templates.project_meta.clone()),
        ),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect::<Vec<_>>();
    for rule in RULE_IDS {
        let mode = match p.rule_mode(rule) {
            RuleMode::Off => "off",
            RuleMode::Report => "report",
            RuleMode::Fix => "fix",
        };
        out.push((format!("rules.{rule}"), text(mode)));
    }
    out
}

fn bad(key: &str, reason: &str) -> SettingError {
    SettingError::BadValue {
        key: key.to_string(),
        reason: reason.to_string(),
    }
}

/// A vault-relative folder: no leading or trailing `/`, no `.` or `..`.
fn folder(key: &str, text: &str) -> Result<String, SettingError> {
    let parts: Vec<&str> = text
        .split('/')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return Err(bad(key, "a folder name is needed"));
    }
    if parts
        .iter()
        .any(|p| *p == "." || *p == ".." || p.contains('\\'))
    {
        return Err(bad(
            key,
            "use a folder inside the vault, with / between folders and no . or ..",
        ));
    }
    Ok(parts.join("/"))
}

/// Check and tidy a value; `profile` is the profile before the change.
fn clean(key: &str, value: Setting, profile: &Profile) -> Result<Value, SettingError> {
    let kind = kind(key).ok_or_else(|| SettingError::UnknownKey(key.to_string()))?;
    let one_of = |text: &str, options: &[&str]| {
        if options.contains(&text) {
            Ok(Value::from(text))
        } else {
            Err(bad(key, &format!("choose one of {}", options.join(", "))))
        }
    };
    match (kind, value) {
        (Kind::Flag, Setting::Flag(on)) => Ok(Value::from(on)),
        (Kind::Folders, Setting::List(items)) => {
            let mut array = Array::new();
            for item in items.iter().filter(|i| !i.trim().is_empty()) {
                array.push(folder(key, item)?);
            }
            Ok(Value::Array(array))
        }
        (Kind::Fields, Setting::List(items)) => {
            let mut array = Array::new();
            for item in items.iter().map(|i| i.trim()).filter(|i| !i.is_empty()) {
                if !is_plain_key(item) {
                    return Err(bad(
                        key,
                        &format!("{item:?}: use letters, digits, - and _ only"),
                    ));
                }
                array.push(item);
            }
            Ok(Value::Array(array))
        }
        (Kind::FieldMatches, Setting::List(items)) => {
            let mut array = Array::new();
            for item in items.iter().map(|i| i.trim()).filter(|i| !i.is_empty()) {
                let (name, value) = match item.split_once('=') {
                    Some((k, v)) => (k.trim(), Some(v.trim())),
                    None => (item, None),
                };
                if !is_plain_key(name) || value.is_some_and(str::is_empty) {
                    return Err(bad(
                        key,
                        &format!(
                            "{item:?}: use a key of letters, digits, - and _, optionally =value"
                        ),
                    ));
                }
                array.push(match value {
                    Some(v) => format!("{name}={v}"),
                    None => name.to_string(),
                });
            }
            Ok(Value::Array(array))
        }
        (Kind::Flag | Kind::Folders | Kind::Fields | Kind::FieldMatches, _)
        | (_, Setting::Flag(_) | Setting::List(_)) => Err(bad(key, "wrong kind of value")),
        (kind, Setting::Text(text)) => {
            // A prompt keeps its line breaks and indentation as typed.
            let text = if matches!(kind, Kind::Prompt) {
                text.as_str()
            } else {
                text.trim()
            };
            match kind {
                Kind::Name if text.is_empty() => Err(bad(key, "this cannot be empty")),
                Kind::Name if text.contains(['\n', '\r']) => Err(bad(key, "use one line")),
                Kind::Name => Ok(Value::from(text)),
                Kind::Folder => {
                    let path = folder(key, text)?;
                    if path.split('/').any(|p| p.starts_with('.')) {
                        return Err(bad(key, "use a folder that is not hidden"));
                    }
                    Ok(Value::from(path))
                }
                Kind::OptionalFolder | Kind::Layer if text.is_empty() => Ok(Value::from("")),
                Kind::OptionalFolder => {
                    let path = folder(key, text)?;
                    if path.split('/').any(|p| p.starts_with('.')) {
                        return Err(bad(key, "use a folder that is not hidden"));
                    }
                    Ok(Value::from(path))
                }
                Kind::Layer
                    if text.contains(['/', '\\'])
                        || text.starts_with('.')
                        || text.contains(['\n', '\r']) =>
                {
                    Err(bad(key, "use one visible folder name, without /"))
                }
                Kind::Layer => Ok(Value::from(text)),
                Kind::IdPattern => crate::raw::IdPattern::parse(text)
                    .map(|_| Value::from(text))
                    .map_err(|e| bad(key, &e)),
                Kind::Prompt if key == "ai.tasks_prompt" && !text.contains("{tasks}") => {
                    Err(bad(key, "the prompt needs {tasks}, the list of tasks"))
                }
                Kind::Prompt if key == "ai.wikis_prompt" && !text.contains("{wikis}") => {
                    Err(bad(key, "the prompt needs {wikis}, the list of dossiers"))
                }
                Kind::Prompt => crate::prompt::check_template(text)
                    .map(|()| Value::from(text))
                    .map_err(|e| bad(key, &e)),
                Kind::Field if is_plain_key(text) => Ok(Value::from(text)),
                Kind::Field => Err(bad(key, "use letters, digits, - and _ only")),
                Kind::Callout
                    if !text.is_empty()
                        && text
                            .chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') =>
                {
                    Ok(Value::from(text))
                }
                Kind::Callout => Err(bad(key, "use lowercase letters, digits and - only")),
                Kind::Locale => one_of(text, &["en", "nl"]),
                Kind::Case => one_of(text, &["kebab", "any"]),
                Kind::Aliases => one_of(text, &["drop", "keep"]),
                Kind::Rule => one_of(text, &["off", "report", "fix"]),
                Kind::State => {
                    let ids: Vec<&str> =
                        profile.tasks.states.iter().map(|s| s.id.as_str()).collect();
                    one_of(text, &ids)
                }
                Kind::Flag | Kind::Folders | Kind::Fields | Kind::FieldMatches => unreachable!(),
            }
        }
    }
}

/// Change one setting in the profile text. `None` removes the key, so it
/// falls back to its default. A key that is missing keeps missing when the
/// new value equals its default.
pub fn set(text: &str, key: &str, value: Option<Setting>) -> Result<String, SettingError> {
    let profile = Profile::from_toml(text).map_err(|e| SettingError::BadFile(e.to_string()))?;
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| SettingError::BadFile(e.to_string()))?;
    let (table_name, name) = match key.split_once('.') {
        Some((t, n)) => (Some(t), n),
        None => (None, key),
    };
    let value = match value {
        Some(v) => Some(clean(key, v, &profile)?),
        None if kind(key).is_none() => return Err(SettingError::UnknownKey(key.to_string())),
        None => None,
    };

    let table = match table_name {
        None => Some(doc.as_table_mut() as &mut dyn toml_edit::TableLike),
        Some(t) => match doc.get_mut(t) {
            Some(item) => Some(
                item.as_table_like_mut()
                    .ok_or_else(|| SettingError::BadFile(format!("'{t}' is not a table")))?,
            ),
            None => None,
        },
    };
    let existing = table.as_ref().is_some_and(|t| t.contains_key(name));

    match value {
        None => {
            if let Some(table) = table {
                // The comment above a key belongs to it in toml_edit; hand it
                // to the next key so a reset keeps the file's comments.
                let prefix = table
                    .key(name)
                    .and_then(|k| k.leaf_decor().prefix())
                    .and_then(|p| p.as_str())
                    .unwrap_or("")
                    .to_string();
                let names: Vec<String> = table.iter().map(|(k, _)| k.to_string()).collect();
                let next = names
                    .iter()
                    .position(|k| k == name)
                    .and_then(|i| names.get(i + 1));
                table.remove(name);
                if prefix.contains('#')
                    && let Some(next) = next
                {
                    let join = |decor: &mut toml_edit::Decor| {
                        let rest = decor.prefix().and_then(|p| p.as_str()).unwrap_or("");
                        let joined = format!("{prefix}{}", rest.trim_start_matches(' '));
                        decor.set_prefix(joined);
                    };
                    // The next entry is a [table] header, a [[table]]
                    // header or a plain key.
                    if let Some(t) = table.get_mut(next).and_then(Item::as_table_mut) {
                        join(t.decor_mut());
                    } else if let Some(t) = table
                        .get_mut(next)
                        .and_then(Item::as_array_of_tables_mut)
                        .and_then(|a| a.get_mut(0))
                    {
                        join(t.decor_mut());
                    } else if let Some(mut key) = table.key_mut(next) {
                        join(key.leaf_decor_mut());
                    }
                }
            }
        }
        Some(new) => {
            if !existing {
                let defaults = values(&Profile::default());
                let default = defaults.iter().find(|(k, _)| k == key).map(|(_, v)| v);
                let same = match (default, &new) {
                    (Some(Setting::Text(d)), Value::String(s)) => d == s.value(),
                    (Some(Setting::Flag(d)), Value::Boolean(b)) => d == b.value(),
                    (Some(Setting::List(d)), Value::Array(a)) => {
                        let items: Vec<&str> = a.iter().filter_map(Value::as_str).collect();
                        d.iter().map(String::as_str).eq(items)
                    }
                    _ => false,
                };
                if same {
                    return Ok(text.to_string());
                }
            }
            let table: &mut dyn toml_edit::TableLike = match table {
                Some(t) => t,
                None => {
                    let t = table_name.expect("top-level table always exists");
                    doc.insert(t, Item::Table(Table::new()));
                    doc.get_mut(t)
                        .and_then(Item::as_table_like_mut)
                        .expect("table just inserted")
                }
            };
            match table.get_mut(name).and_then(Item::as_value_mut) {
                Some(old) => {
                    // Keep the spacing and the comment after the value.
                    let decor = old.decor().clone();
                    *old = new;
                    *old.decor_mut() = decor;
                }
                None => {
                    table.insert(name, Item::Value(new));
                }
            }
        }
    }
    let mut out = doc.to_string();
    // A removed first key leaves the blank line before the next table.
    if !text.starts_with('\n') {
        out = out.trim_start_matches('\n').to_string();
    }
    Profile::from_toml(&out).map_err(|e| SettingError::BadFile(e.to_string()))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_keeps_the_comments_above_a_key() {
        let text = "# top\nauthor = \"S\"\n# keep me\nlocale = \"nl\"\n\n[folders]\n# section\ninbox = \"in\"\ndaily = \"d\"\n";
        let out = set(text, "locale", None).unwrap();
        assert_eq!(
            out,
            "# top\nauthor = \"S\"\n# keep me\n\n[folders]\n# section\ninbox = \"in\"\ndaily = \"d\"\n"
        );
        let out = set(text, "folders.inbox", None).unwrap();
        assert!(out.contains("[folders]\n# section\ndaily = \"d\""), "{out}");
        assert!(matches!(
            set("", "folders.inbox", Some(Setting::Text("..\\x".into()))),
            Err(SettingError::BadValue { .. })
        ));
        assert!(matches!(
            set("", "folders.inbox", Some(Setting::Text(".obsidian".into()))),
            Err(SettingError::BadValue { .. })
        ));
        assert!(
            set(
                "",
                "folders.ignore",
                Some(Setting::List(vec![".trash".into()]))
            )
            .is_ok()
        );
        let comments = |t: &str| {
            t.lines()
                .filter(|l| l.trim_start().starts_with('#'))
                .count()
        };
        let mut out = EXAMPLE.to_string();
        for (key, _) in values(&Profile::default()) {
            out = set(&out, &key, None).unwrap();
        }
        assert_eq!(comments(&out), comments(EXAMPLE), "{out}");
    }

    const EXAMPLE: &str = include_str!("../../../examples/profile.toml");

    fn text(s: &str) -> Option<Setting> {
        Some(Setting::Text(s.into()))
    }

    #[test]
    fn rule_ids_match_the_example_profile() {
        let doc: DocumentMut = EXAMPLE.parse().unwrap();
        let rules: Vec<&str> = doc["rules"]
            .as_table()
            .unwrap()
            .iter()
            .map(|(k, _)| k)
            .collect();
        assert_eq!(rules, RULE_IDS);
    }

    #[test]
    fn keeps_comments_and_other_keys() {
        let out = set(EXAMPLE, "author", text("Sam")).unwrap();
        assert_eq!(
            out,
            EXAMPLE.replace(
                "author = \"Me\"          # name",
                "author = \"Sam\"          # name"
            )
        );
        let out = set(EXAMPLE, "rules.name-case", text("off")).unwrap();
        assert!(out.contains("name-case = \"off\"\n"), "{out}");
        let out = set(EXAMPLE, "naming.folder_notes", Some(Setting::Flag(false))).unwrap();
        assert!(
            out.contains("folder_notes = false               # <dir>"),
            "{out}"
        );
        let out = set(
            EXAMPLE,
            "folders.ignore",
            Some(Setting::List(vec![
                "archive".into(),
                " old/ ".into(),
                "".into(),
            ])),
        )
        .unwrap();
        assert!(out.contains("ignore = [\"archive\", \"old\"]"), "{out}");
        let out = set(
            EXAMPLE,
            "templates.project_meta",
            Some(Setting::List(vec![
                " start ".into(),
                "".into(),
                "client".into(),
            ])),
        )
        .unwrap();
        assert!(
            out.contains("project_meta = [\"start\", \"client\"]"),
            "{out}"
        );
        let p = Profile::from_toml(&out).unwrap();
        assert_eq!(p.templates.project_meta, ["start", "client"]);
    }

    #[test]
    fn adds_only_what_differs_from_the_default() {
        assert_eq!(set("", "author", text("Me")).unwrap(), "");
        assert_eq!(
            set("", "folders.inbox", text(" /Inbox/ ")).unwrap(),
            "[folders]\ninbox = \"Inbox\"\n"
        );
        let out = set("author = \"Sam\"\n", "rules.link-style", text("fix")).unwrap();
        assert_eq!(out, "author = \"Sam\"\n\n[rules]\nlink-style = \"fix\"\n");
        // Reset removes the key.
        assert_eq!(
            set(&out, "author", None).unwrap(),
            "[rules]\nlink-style = \"fix\"\n"
        );
        // Inline tables work too.
        assert_eq!(
            set(
                "folders = { inbox = \"in\" }\n",
                "folders.daily",
                text("days")
            )
            .unwrap(),
            "folders = { inbox = \"in\" , daily = \"days\" }\n"
        );
    }

    #[test]
    fn refuses_bad_values() {
        let err = |key: &str, value: Option<Setting>| set(EXAMPLE, key, value).unwrap_err();
        assert!(matches!(
            err("folders.inbox", text("../x")),
            SettingError::BadValue { .. }
        ));
        assert!(matches!(
            err("folders.inbox", text(" / ")),
            SettingError::BadValue { .. }
        ));
        assert!(matches!(
            err("tasks.field", text("my status")),
            SettingError::BadValue { .. }
        ));
        assert!(matches!(
            err(
                "templates.project_meta",
                Some(Setting::List(vec!["start date".into()]))
            ),
            SettingError::BadValue { .. }
        ));
        assert!(matches!(
            err("tasks.id_pattern", text("T-{x}")),
            SettingError::BadValue { .. }
        ));
        assert!(matches!(
            err("ai.event_prompt", text("Do {it}")),
            SettingError::BadValue { .. }
        ));
        assert!(matches!(
            err("ai.tasks_prompt", text("Do {note}")),
            SettingError::BadValue { .. }
        ));
        assert!(matches!(
            err("ai.wikis_prompt", text("Do {wiki}")),
            SettingError::BadValue { .. }
        ));
        // A prompt is stored as typed, trailing line break included.
        let kept = set("", "ai.event_prompt", text("  Do {note}\n")).unwrap();
        let p = Profile::from_toml(&kept).unwrap();
        assert_eq!(p.ai.event_prompt, "  Do {note}\n");
        assert!(matches!(
            err("activity.day_callout", text("Day")),
            SettingError::BadValue { .. }
        ));
        assert!(matches!(
            err("locale", text("de")),
            SettingError::BadValue { .. }
        ));
        assert!(matches!(
            err("capture.task_state", text("nope")),
            SettingError::BadValue { .. }
        ));
        assert!(matches!(
            err("author", text("  ")),
            SettingError::BadValue { .. }
        ));
        assert!(matches!(
            err("author", Some(Setting::Flag(true))),
            SettingError::BadValue { .. }
        ));
        assert!(matches!(
            err("rules.nope", text("off")),
            SettingError::UnknownKey(_)
        ));
        assert!(matches!(
            err("tasks.states", None),
            SettingError::UnknownKey(_)
        ));
        assert!(matches!(
            set("author = [", "author", text("x")),
            Err(SettingError::BadFile(_))
        ));
        assert!(matches!(
            set("folders = 3\n", "folders.inbox", text("x")),
            Err(SettingError::BadFile(_))
        ));
    }

    #[test]
    fn hide_fields_take_keys_and_key_values() {
        let out = set(
            "",
            "tasks.hide_fields",
            Some(Setting::List(vec![
                " uitvoerder = ai ".into(),
                "external".into(),
                "".into(),
            ])),
        )
        .unwrap();
        assert!(
            out.contains(r#"hide_fields = ["uitvoerder=ai", "external"]"#),
            "{out}"
        );
        assert!(matches!(
            set(
                "",
                "tasks.hide_fields",
                Some(Setting::List(vec!["bad key=x".into()]))
            ),
            Err(SettingError::BadValue { .. })
        ));
        assert!(matches!(
            set(
                "",
                "tasks.hide_fields",
                Some(Setting::List(vec!["key=".into()]))
            ),
            Err(SettingError::BadValue { .. })
        ));
        let out = set(
            "",
            "tasks.hide_paths",
            Some(Setting::List(vec!["old/sources/".into()])),
        )
        .unwrap();
        assert!(out.contains(r#"hide_paths = ["old/sources"]"#), "{out}");
    }

    #[test]
    fn values_cover_every_setting() {
        let list = values(&Profile::default());
        assert_eq!(list.len(), 37 + RULE_IDS.len());
        for (key, _) in &list {
            assert!(kind(key).is_some(), "{key}");
        }
        assert!(list.contains(&("rules.empty-folder".into(), Setting::Text("fix".into()))));
    }

    #[test]
    fn link_aliases_is_a_choice_in_its_own_table() {
        let base = "author = \"Sam\"\n";
        assert_eq!(set(base, "links.aliases", text("drop")).unwrap(), base);
        let keep = set(base, "links.aliases", text("keep")).unwrap();
        assert_eq!(keep, "author = \"Sam\"\n\n[links]\naliases = \"keep\"\n");
        assert!(set(base, "links.aliases", text("label")).is_err());
        assert!(
            !set(&keep, "links.aliases", None)
                .unwrap()
                .contains("aliases")
        );
    }
}
