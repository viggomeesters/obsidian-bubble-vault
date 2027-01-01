//! Raw packages: one source per package in a topic's raw layer
//! (`<topic>/<raw>/<slug>/<slug>.md` next to the source file). The folder
//! note carries a stable `id` and where the source came from (`source`), so
//! the package can move without losing either. `bvault task stage` and
//! `bvault raw adopt` plan their packages here.

use std::collections::BTreeSet;

use crate::activity::{Bubble, Speaker, add_bubble};
use crate::capture::shorten;
use crate::clean::clean_note;
use crate::date::DateTime;
use crate::frontmatter::{self, yaml_string};
use crate::links::link_to;
use crate::profile::{Locale, Profile};
use crate::rules::{EntryKind, Snapshot, join, split};
use crate::slug::slugify;
use crate::writeset::{Change, WriteSet, apply_to_snapshot};

/// An id pattern such as `{code}-T{nn}`: optional `{code}` placeholders and
/// exactly one counter `{n…}`, whose number of `n`s is the minimum width.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdPattern {
    before: String,
    width: usize,
    after: String,
}

/// Characters an id (and a project code) may hold besides letters and
/// digits, so it is safe in frontmatter, file names and links.
pub(crate) fn id_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '-' | '_' | '.')
}

impl IdPattern {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut before = String::new();
        let mut after = String::new();
        let mut width = None;
        let mut rest = text;
        while !rest.is_empty() {
            let out = if width.is_some() {
                &mut after
            } else {
                &mut before
            };
            if let Some(inner) = rest.strip_prefix('{') {
                let end = inner
                    .find('}')
                    .ok_or_else(|| format!("{text:?} has a {{ without }}"))?;
                let token = &inner[..end];
                if token == "code" {
                    out.push_str("{code}");
                } else if !token.is_empty() && token.chars().all(|c| c == 'n') {
                    if width.is_some() {
                        return Err(format!("{text:?} has more than one counter"));
                    }
                    width = Some(token.len());
                } else {
                    return Err(format!(
                        "{text:?}: unknown placeholder {{{token}}}; use {{code}} and one counter such as {{nn}}"
                    ));
                }
                rest = &inner[end + 1..];
            } else {
                let c = rest.chars().next().expect("rest is not empty");
                if !id_char(c) {
                    return Err(format!(
                        "{text:?}: use letters, digits, -, _ and . around the placeholders"
                    ));
                }
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
        let width = width.ok_or_else(|| format!("{text:?} needs a counter such as {{nn}}"))?;
        Ok(Self {
            before,
            width,
            after,
        })
    }

    pub fn uses_code(&self) -> bool {
        self.before.contains("{code}") || self.after.contains("{code}")
    }

    pub fn render(&self, code: &str, n: u32) -> String {
        format!(
            "{}{n:0width$}{}",
            self.before.replace("{code}", code),
            self.after.replace("{code}", code),
            width = self.width
        )
    }

    /// The counter of `id` when it was made from this pattern for `code`.
    pub fn counter(&self, code: &str, id: &str) -> Option<u32> {
        let digits = id
            .strip_prefix(&self.before.replace("{code}", code))?
            .strip_suffix(&self.after.replace("{code}", code))?;
        (digits.len() >= self.width && digits.chars().all(|c| c.is_ascii_digit()))
            .then(|| digits.parse().ok())
            .flatten()
    }

    /// The id after the highest one in `ids` made from this pattern.
    pub fn next(&self, code: &str, ids: &[String]) -> Result<String, RawError> {
        let highest = ids
            .iter()
            .filter_map(|id| self.counter(code, id))
            .max()
            .unwrap_or(0);
        (highest.saturating_add(1)..u32::MAX)
            .map(|n| self.render(code, n))
            .find(|id| !ids.contains(id))
            .ok_or(RawError::NoFreeId)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum RawError {
    /// The profile has no `[layers] raw`.
    NoLayers,
    /// The topic folder does not exist.
    NoTopic(String),
    /// The pattern needs `{code}` but the topic note has no valid code in
    /// the field (the note, the field).
    NoCode(String, String),
    /// The source file is not a file in the vault.
    NoFile(String),
    /// The topic note to write the bubble on is missing.
    NoOwner(String),
    NoFreeId,
    NoFreeName(String),
    Other(String),
}

impl std::fmt::Display for RawError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoLayers => write!(
                f,
                "the profile has no raw layer; set [layers] raw to adopt sources"
            ),
            Self::NoTopic(t) => write!(f, "no folder {t} in the vault"),
            Self::NoCode(note, field) => write!(
                f,
                "{note} needs a `{field}` in its frontmatter (letters, digits, -, _ and .) for the id"
            ),
            Self::NoFile(p) => write!(f, "not a file in the vault: {p}"),
            Self::NoOwner(note) => write!(f, "no topic note {note} to write the bubble on"),
            Self::NoFreeId => write!(f, "no free id left for this pattern"),
            Self::NoFreeName(n) => write!(f, "no free package name for {n}"),
            Self::Other(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for RawError {}

/// Every `id` in the frontmatter of `notes`, with the note's path.
pub fn ids<'a>(notes: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<(String, &'a str)> {
    notes
        .into_iter()
        .filter_map(|(path, text)| frontmatter::get(text, "id").map(|id| (id, path)))
        .collect()
}

/// The notes whose frontmatter `id` is `id`.
pub fn resolve<'a>(id: &str, notes: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<&'a str> {
    ids(notes)
        .into_iter()
        .filter(|(found, _)| found == id)
        .map(|(_, path)| path)
        .collect()
}

/// The topic folder for `--project` or `--into`: the folder itself, or the
/// topic above it when it names the raw folder.
pub fn topic_of(profile: &Profile, folder: &str) -> String {
    let folder = folder.trim_matches('/');
    match split(folder) {
        (topic, name) if !topic.is_empty() && name == profile.layers.raw => topic.to_string(),
        _ => folder.to_string(),
    }
}

/// Where the source comes from.
#[derive(Debug, Clone, Copy)]
pub enum Origin<'a> {
    /// A file in the vault, moved into the package unchanged.
    Moved { from: &'a str },
    /// A text file from outside the vault, copied in byte for byte.
    Copied { name: &'a str, content: &'a str },
    /// Any file from outside the vault (an absolute path), copied in byte
    /// for byte by the applier, which checks `size` and `sha256` before and
    /// after the copy.
    External {
        name: &'a str,
        from: &'a str,
        size: u64,
        sha256: &'a str,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// `task stage`: the folder note is a task.
    Task,
    /// `raw adopt`: the folder note records when the source was adopted.
    Adopt,
}

#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    /// The topic folder (or its raw folder).
    pub topic: &'a str,
    pub origin: Origin<'a>,
    /// What `source` records: the original path or a URI.
    pub source: &'a str,
    pub purpose: Purpose,
    pub at: DateTime,
    pub author: &'a str,
    /// `{code}` for the id when the topic note has none (a mail adopted
    /// into the inbox uses `mail.inbox_code`).
    pub code: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Planned {
    pub id: String,
    /// The package's folder note.
    pub path: String,
    /// Where the source file ends up.
    pub file: String,
    pub source: String,
    pub plan: WriteSet,
}

/// Plan a raw package for `request`. `ids` holds every id already in the
/// vault (ignored folders included), so the new id is unique.
pub fn plan(
    profile: &Profile,
    snapshot: &Snapshot,
    ids: &[String],
    request: &Request<'_>,
) -> Result<Planned, RawError> {
    let topic = topic_of(profile, request.topic);
    // Without a raw layer a task becomes a dated event package in the topic
    // itself, as Quick Task makes it: `<topic>/<YYYYMMDD>-<slug>/`.
    let (raw, dated) = match profile.layers.raw_of(&topic) {
        Some(raw) => (raw, false),
        None if request.purpose == Purpose::Task => (topic.clone(), true),
        None => return Err(RawError::NoLayers),
    };
    let is = |path: &str, kind: EntryKind| {
        snapshot
            .entries
            .iter()
            .any(|e| e.path == path && e.kind == kind)
    };
    if topic.is_empty() || !is(&topic, EntryKind::Folder) {
        return Err(RawError::NoTopic(topic));
    }
    let topic_note = join(&topic, &format!("{}.md", split(&topic).1));
    let pattern = match request.purpose {
        Purpose::Task => &profile.tasks.id_pattern,
        Purpose::Adopt => &profile.layers.raw_id_pattern,
    };
    let pattern = IdPattern::parse(pattern).map_err(RawError::Other)?;
    let code = if pattern.uses_code() {
        snapshot
            .notes
            .get(&topic_note)
            .and_then(|text| frontmatter::get(text, &profile.tasks.code_field))
            .or_else(|| request.code.map(str::to_string))
            .filter(|c| !c.is_empty() && c.chars().all(id_char))
            .ok_or_else(|| RawError::NoCode(topic_note.clone(), profile.tasks.code_field.clone()))?
    } else {
        String::new()
    };
    let id = pattern.next(&code, ids)?;

    let name = match request.origin {
        Origin::Moved { from } => {
            if !is(from, EntryKind::File) {
                return Err(RawError::NoFile(from.to_string()));
            }
            split(from).1
        }
        Origin::Copied { name, .. } | Origin::External { name, .. } => name,
    };
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s).trim();
    let title = if stem.is_empty() { name } else { stem };
    let base = slugify(title)
        .map(|s| shorten(&s))
        .unwrap_or_else(|| "source".to_string());
    let base = if dated {
        // A name that already starts with a date keeps only the new one.
        let rest = crate::rules::folders::dated(&base).map_or(base.as_str(), |(_, rest)| rest);
        format!("{}-{rest}", request.at.date.compact())
    } else {
        base
    };
    let taken: BTreeSet<String> = snapshot
        .entries
        .iter()
        .map(|e| e.path.to_lowercase())
        .collect();
    let package_name = std::iter::once(base.clone())
        .chain((2..=999).map(|n| format!("{base}-{n}")))
        .find(|n| !taken.contains(&join(&raw, n).to_lowercase()))
        .ok_or_else(|| RawError::NoFreeName(base.clone()))?;
    let package = join(&raw, &package_name);
    let path = join(&package, &format!("{package_name}.md"));
    // A note keeps its text; its name gives way to the folder note.
    let file_name = if name.to_lowercase().ends_with(".md") {
        format!("{package_name}-original.md")
    } else {
        name.to_string()
    };
    let file = join(&package, &file_name);

    let mut changes = match request.origin {
        Origin::Moved { from } => vec![Change::Rename {
            from: from.to_string(),
            to: file.clone(),
        }],
        Origin::Copied { content, .. } => vec![Change::Create {
            path: file.clone(),
            content: content.to_string(),
        }],
        Origin::External {
            from, size, sha256, ..
        } => vec![Change::Copy {
            from: from.to_string(),
            to: file.clone(),
            size,
            sha256: sha256.to_string(),
        }],
    };
    let after = apply_to_snapshot(
        profile,
        snapshot,
        &WriteSet {
            changes: changes.clone(),
        },
    )
    .map_err(RawError::Other)?;
    let files: Vec<&str> = after
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .map(|e| e.path.as_str())
        .chain([path.as_str()])
        .collect();
    let date = request.at.date;
    // An id of digits only is quoted, so YAML keeps it a string.
    let numeric = id.chars().all(|c| c.is_ascii_digit() || c == '.');
    let mut fields = vec![if numeric {
        format!("id: {}", yaml_string(&id))
    } else {
        format!("id: {id}")
    }];
    match request.purpose {
        Purpose::Task => {
            let state = &profile.capture.task_state;
            let label = profile
                .task_label(state)
                .ok_or_else(|| RawError::Other(format!("unknown task state {state:?}")))?;
            fields.push("type: task".into());
            fields.push(format!("{}: {}", profile.tasks.field, yaml_string(label)));
            fields.push(format!("source: {}", yaml_string(request.source)));
            fields.push(format!("created: {date}"));
        }
        Purpose::Adopt => {
            fields.push(format!("source: {}", yaml_string(request.source)));
            fields.push(format!("adopted: {date}"));
        }
    }
    let embed = if file_name.ends_with(".md") { "" } else { "!" };
    let link = format!("{embed}[[{}]]", link_to(&files, &file));
    let text = if dated {
        // An event keeps its text in bubbles: the link is the first one.
        let note = format!("---\n{}\n---\n\n# {title}\n", fields.join("\n"));
        let bubble = Bubble {
            at: request.at,
            speaker: match request.purpose {
                Purpose::Task => Speaker::of(profile, request.author),
                Purpose::Adopt => Speaker::Human,
            },
            author: request.author,
            source: request.source,
            text: &link,
        };
        add_bubble(profile, &note, &bubble).map_err(|e| RawError::Other(e.to_string()))?
    } else {
        format!("---\n{}\n---\n\n# {title}\n\n{link}\n", fields.join("\n"))
    };
    // Give the note the parts the rules ask for (buttons, wiki blocks).
    let text = clean_note(profile, &after, &path, &text).after;
    changes.insert(
        0,
        Change::Create {
            path: path.clone(),
            content: text,
        },
    );

    if request.purpose == Purpose::Adopt && profile.layers.adopt_bubble {
        let before = snapshot
            .notes
            .get(&topic_note)
            .ok_or_else(|| RawError::NoOwner(topic_note.clone()))?;
        let word = match profile.locale {
            Locale::En => "Adopted",
            Locale::Nl => "Opgenomen:",
        };
        let message = format!("{word} [[{}]]", link_to(&files, &path));
        // The bubble's source is where the file came from.
        let bubble = Bubble {
            at: request.at,
            speaker: Speaker::Human,
            author: request.author,
            source: request.source,
            text: &message,
        };
        let after =
            add_bubble(profile, before, &bubble).map_err(|e| RawError::Other(e.to_string()))?;
        changes.push(Change::Replace {
            path: topic_note,
            before: before.clone(),
            after,
        });
    }
    Ok(Planned {
        id,
        path,
        file,
        source: request.source.to_string(),
        plan: WriteSet { changes },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::move_note::plan_move;
    use crate::rules::{Entry, check_all};

    fn layered(extra: &str) -> Profile {
        Profile::from_toml(&format!(
            "[layers]\nraw = \"raw\"\nwiki = \"wiki\"\n{extra}"
        ))
        .unwrap()
    }

    fn snap(paths: &[&str], notes: &[(&str, &str)]) -> Snapshot {
        Snapshot {
            entries: paths
                .iter()
                .map(|p| match p.strip_suffix('/') {
                    Some(folder) => Entry {
                        path: folder.into(),
                        kind: EntryKind::Folder,
                    },
                    None => Entry {
                        path: (*p).into(),
                        kind: EntryKind::File,
                    },
                })
                .collect(),
            notes: notes
                .iter()
                .map(|(p, t)| (p.to_string(), t.to_string()))
                .collect(),
            today: crate::rules::folders::test_day(),
            base: None,
            time: None,
            snippets: Default::default(),
            bases: Default::default(),
            peers: Default::default(),
        }
    }

    const PROJECT: &str = "---\ncode: HOUSE\n---\n\n# House\n";

    fn vault() -> Snapshot {
        snap(
            &[
                "dossiers/",
                "dossiers/house/",
                "dossiers/house/house.md",
                "dossiers/house/raw/",
                "dossiers/house/raw/old/",
                "dossiers/house/raw/old/old.md",
                "inbox/",
                "inbox/Offer 2026.pdf",
                "inbox/Fix the roof.md",
            ],
            &[
                ("dossiers/house/house.md", PROJECT),
                ("dossiers/house/raw/old/old.md", "---\nid: HOUSE-T07\n---\n"),
                ("inbox/Fix the roof.md", "Call the roofer.\n"),
            ],
        )
    }

    fn at() -> DateTime {
        DateTime::parse("2026-12-02T09:30").unwrap()
    }

    #[test]
    fn patterns_parse_render_and_count() {
        let p = IdPattern::parse("{code}-T{nn}").unwrap();
        assert!(p.uses_code());
        assert_eq!(p.render("HOUSE", 3), "HOUSE-T03");
        assert_eq!(p.render("HOUSE", 123), "HOUSE-T123");
        assert_eq!(p.counter("HOUSE", "HOUSE-T07"), Some(7));
        assert_eq!(p.counter("HOUSE", "HOUSE-T7"), None);
        assert_eq!(p.counter("CAR", "HOUSE-T07"), None);
        let ids = vec!["HOUSE-T07".to_string(), "CAR-T09".to_string()];
        assert_eq!(p.next("HOUSE", &ids).unwrap(), "HOUSE-T08");
        assert_eq!(p.next("NEW", &ids).unwrap(), "NEW-T01");
        assert_eq!(
            IdPattern::parse("R{nnn}").unwrap().next("", &[]).unwrap(),
            "R001"
        );
        for bad in [
            "{code}-T",
            "{n}{n}",
            "{code}-{x}{nn}",
            "a b{nn}",
            "{nn",
            "a/{n}",
        ] {
            assert!(IdPattern::parse(bad).is_err(), "{bad}");
        }
        assert!(Profile::from_toml("[tasks]\nid_pattern = \"T\"\n").is_err());
    }

    #[test]
    fn a_staged_task_moves_the_file_into_a_new_package() {
        let s = vault();
        let all_ids: Vec<String> = ids(s.notes.iter().map(|(p, t)| (p.as_str(), t.as_str())))
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let req = Request {
            topic: "dossiers/house",
            origin: Origin::Moved {
                from: "inbox/Offer 2026.pdf",
            },
            source: "inbox/Offer 2026.pdf",
            purpose: Purpose::Task,
            at: at(),
            author: "Me",
            code: None,
        };
        let planned = plan(&layered(""), &s, &all_ids, &req).unwrap();
        assert_eq!(planned.id, "HOUSE-T08");
        assert_eq!(planned.path, "dossiers/house/raw/offer-2026/offer-2026.md");
        assert_eq!(planned.file, "dossiers/house/raw/offer-2026/Offer 2026.pdf");
        let Change::Create { content, .. } = &planned.plan.changes[0] else {
            panic!()
        };
        assert!(
            content.starts_with(
                "---\nid: HOUSE-T08\ntype: task\nstatus: \"🔴 to-do\"\nsource: \"inbox/Offer 2026.pdf\"\ncreated: 2026-12-02\n---\n"
            ),
            "{content}"
        );
        assert!(content.contains("![[Offer 2026.pdf]]"), "{content}");
        assert_eq!(
            planned.plan.changes[1],
            Change::Rename {
                from: "inbox/Offer 2026.pdf".into(),
                to: "dossiers/house/raw/offer-2026/Offer 2026.pdf".into()
            }
        );
        // The raw layer rules are happy with the new package.
        let after = apply_to_snapshot(&layered(""), &s, &planned.plan).unwrap();
        assert!(
            check_all(&layered(""), &after)
                .iter()
                .all(|f| !f.path.starts_with("dossiers/house/raw/offer-2026")),
            "{:?}",
            check_all(&layered(""), &after)
        );
        // Moving the package keeps its id and source.
        let moved = plan_move(&layered(""), &planned.path, "dossiers", &after.entries).unwrap();
        let moved = apply_to_snapshot(&layered(""), &after, &WriteSet::single(moved)).unwrap();
        let found = resolve(
            "HOUSE-T08",
            moved.notes.iter().map(|(p, t)| (p.as_str(), t.as_str())),
        );
        assert_eq!(found, ["dossiers/offer-2026/offer-2026.md"]);
        let text = &moved.notes["dossiers/offer-2026/offer-2026.md"];
        assert_eq!(
            frontmatter::get(text, "source").as_deref(),
            Some("inbox/Offer 2026.pdf")
        );
    }

    #[test]
    fn adopting_copies_text_and_can_write_a_bubble() {
        let s = vault();
        let req = Request {
            topic: "dossiers/house/raw",
            origin: Origin::Copied {
                name: "Mail.eml",
                content: "From: a\r\n\r\nHi\r\n",
            },
            source: "https://example.com/mail/1",
            purpose: Purpose::Adopt,
            at: at(),
            author: "Me",
            code: None,
        };
        let profile = layered("adopt_bubble = true\n");
        let planned = plan(&profile, &s, &[], &req).unwrap();
        assert_eq!(planned.id, "HOUSE-R01");
        assert_eq!(planned.file, "dossiers/house/raw/mail/Mail.eml");
        assert_eq!(
            planned.plan.changes[1],
            Change::Create {
                path: "dossiers/house/raw/mail/Mail.eml".into(),
                content: "From: a\r\n\r\nHi\r\n".into()
            }
        );
        let Change::Create { content, .. } = &planned.plan.changes[0] else {
            panic!()
        };
        assert!(content.contains(
            "id: HOUSE-R01\nsource: \"https://example.com/mail/1\"\nadopted: 2026-12-02\n"
        ));
        let Change::Replace { path, after, .. } = &planned.plan.changes[2] else {
            panic!()
        };
        assert_eq!(path, "dossiers/house/house.md");
        assert!(
            after.contains("https://example.com/mail/1") && after.contains("Adopted [[mail]]\n"),
            "{after}"
        );
        // Without the profile switch there is no bubble.
        let quiet = plan(&layered(""), &s, &[], &req).unwrap();
        assert_eq!(quiet.plan.changes.len(), 2);
    }

    #[test]
    fn adopting_a_binary_file_from_outside_plans_a_verified_copy() {
        let s = vault();
        let hash = "ab".repeat(32);
        let req = Request {
            topic: "dossiers/house",
            origin: Origin::External {
                name: "Scan.pdf",
                from: "/somewhere/Scan.pdf",
                size: 7,
                sha256: &hash,
            },
            source: "/somewhere/Scan.pdf",
            purpose: Purpose::Adopt,
            at: at(),
            author: "Me",
            code: None,
        };
        let profile = layered("adopt_bubble = true\n");
        let nl = Profile::from_toml(
            "locale = \"nl\"\n[layers]\nraw = \"raw\"\nwiki = \"wiki\"\nadopt_bubble = true\n",
        )
        .unwrap();
        let planned = plan(&profile, &s, &[], &req).unwrap();
        assert_eq!(
            planned.plan.changes[1],
            Change::Copy {
                from: "/somewhere/Scan.pdf".into(),
                to: "dossiers/house/raw/scan/Scan.pdf".into(),
                size: 7,
                sha256: hash.clone(),
            }
        );
        let Change::Create { content, .. } = &planned.plan.changes[0] else {
            panic!()
        };
        assert!(content.contains("![[Scan.pdf]]"), "{content}");
        let Change::Replace { after, .. } = &planned.plan.changes[2] else {
            panic!()
        };
        assert!(
            after.contains("/somewhere/Scan.pdf") && after.contains("Adopted [[scan]]"),
            "{after}"
        );
        let planned = plan(&nl, &s, &[], &req).unwrap();
        let Change::Replace { after, .. } = &planned.plan.changes[2] else {
            panic!()
        };
        assert!(after.contains("Opgenomen: [[scan]]"), "{after}");
    }

    #[test]
    fn a_note_keeps_its_text_under_another_name() {
        let s = vault();
        let req = Request {
            topic: "dossiers/house",
            origin: Origin::Moved {
                from: "inbox/Fix the roof.md",
            },
            source: "inbox/Fix the roof.md",
            purpose: Purpose::Adopt,
            at: at(),
            author: "Me",
            code: None,
        };
        let planned = plan(&layered(""), &s, &[], &req).unwrap();
        assert_eq!(
            planned.file,
            "dossiers/house/raw/fix-the-roof/fix-the-roof-original.md"
        );
        let Change::Create { content, .. } = &planned.plan.changes[0] else {
            panic!()
        };
        assert!(
            content.contains("\n[[fix-the-roof-original]]\n"),
            "{content}"
        );
    }

    /// Without a raw layer a task is a dated event package in the topic,
    /// with its code from `tasks.code_field`, that passes every rule.
    #[test]
    fn without_a_raw_layer_a_task_is_a_dated_package_in_the_topic() {
        let profile = Profile::from_toml(
            "[tasks]\ncode_field = \"project-code\"\nid_pattern = \"{code}-{nnn}\"\n",
        )
        .unwrap();
        let mut s = vault();
        s.notes.insert(
            "dossiers/house/house.md".into(),
            "---\nproject-code: HS\ncode: HS-00\n---\n\n# House\n".into(),
        );
        s.notes.insert(
            "dossiers/house/raw/old/old.md".into(),
            "---\nid: HS-004\n---\n".into(),
        );
        let all_ids: Vec<String> = ids(s.notes.iter().map(|(p, t)| (p.as_str(), t.as_str())))
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let req = Request {
            topic: "dossiers/house",
            origin: Origin::Moved {
                from: "inbox/Fix the roof.md",
            },
            source: "inbox/Fix the roof.md",
            purpose: Purpose::Task,
            at: at(),
            author: "Me",
            code: None,
        };
        let planned = plan(&profile, &s, &all_ids, &req).unwrap();
        assert_eq!(planned.id, "HS-005");
        let package = "dossiers/house/20261202-fix-the-roof";
        assert_eq!(planned.path, format!("{package}/20261202-fix-the-roof.md"));
        assert_eq!(
            planned.file,
            format!("{package}/20261202-fix-the-roof-original.md")
        );
        let Change::Create { content, .. } = &planned.plan.changes[0] else {
            panic!()
        };
        assert!(content.contains("type: task\n"), "{content}");
        assert!(content.contains("event_date: 2026-12-02\n"), "{content}");
        let mut all = profile.clone();
        for rule in crate::settings::RULE_IDS {
            all.rules
                .insert(rule.into(), crate::profile::RuleMode::Report);
        }
        let after = apply_to_snapshot(&profile, &s, &planned.plan).unwrap();
        let left: Vec<_> = check_all(&all, &after)
            .into_iter()
            .filter(|f| f.path.starts_with(package))
            .collect();
        assert!(left.is_empty(), "{left:#?}\n{content}");
        // The project note without the code field is named in the error.
        s.notes
            .insert("dossiers/house/house.md".into(), PROJECT.into());
        assert_eq!(
            plan(&profile, &s, &all_ids, &req),
            Err(RawError::NoCode(
                "dossiers/house/house.md".into(),
                "project-code".into()
            ))
        );
    }

    #[test]
    fn errors_name_what_is_missing() {
        let s = vault();
        let mut req = Request {
            topic: "dossiers/house",
            origin: Origin::Moved {
                from: "inbox/none.pdf",
            },
            source: "x",
            purpose: Purpose::Task,
            at: at(),
            author: "Me",
            code: None,
        };
        req.purpose = Purpose::Adopt;
        assert_eq!(
            plan(&Profile::default(), &s, &[], &req),
            Err(RawError::NoLayers)
        );
        req.purpose = Purpose::Task;
        assert_eq!(
            plan(&layered(""), &s, &[], &req),
            Err(RawError::NoFile("inbox/none.pdf".into()))
        );
        req.topic = "dossiers/car";
        assert_eq!(
            plan(&layered(""), &s, &[], &req),
            Err(RawError::NoTopic("dossiers/car".into()))
        );
        req.topic = "inbox";
        assert_eq!(
            plan(&layered(""), &s, &[], &req),
            Err(RawError::NoCode("inbox/inbox.md".into(), "code".into()))
        );
    }
}
