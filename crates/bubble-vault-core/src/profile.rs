//! The vault profile: one description of a vault's conventions, read by
//! every surface. Missing keys fall back to the built-in defaults.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::version::{Range, Version};

/// Highest profile version this engine understands.
pub const PROFILE_VERSION: u32 = 1;

/// Path of the profile file, relative to the vault root.
pub const PROFILE_PATH: &str = ".bubble-vault/profile.toml";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub version: u32,
    /// The engine versions this vault expects, such as `>=1.1, <2`.
    pub engine: Option<String>,
    pub locale: Locale,
    pub author: String,
    pub folders: Folders,
    pub naming: Naming,
    pub activity: Activity,
    pub tasks: Tasks,
    pub capture: Capture,
    pub layout: Layout,
    pub layers: Layers,
    pub mail: Mail,
    pub ai: Ai,
    pub templates: Templates,
    pub links: Links,
    pub schema: Schema,
    pub identity: Identity,
    pub rules: BTreeMap<String, RuleMode>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    #[default]
    En,
    Nl,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Folders {
    pub inbox: String,
    pub dossiers: String,
    pub daily: String,
    pub contacts: String,
    pub system: String,
    /// Templates: left out of every rule. Empty means none.
    pub templates: String,
    pub ignore: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NameCase {
    Kebab,
    Any,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Naming {
    pub case: NameCase,
    pub event_package: bool,
    pub folder_notes: bool,
    /// Globs (`**` for any folders, `*` and `?` within a name) of paths
    /// whose names `name-case` leaves as they are, such as originals or
    /// course material; a matching folder keeps everything under it.
    pub keep: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Activity {
    pub heading: String,
    pub day_callout: String,
    pub message_callout: String,
    /// Zone of day headers and footer times: `""` (the writer's local
    /// time), `UTC`, `±HH:MM` or a POSIX TZ rule. See [`crate::zone`].
    pub timezone: String,
    /// The `##` sections an event may hold above Activity. Any other
    /// section there becomes a bubble (`event-sections`).
    pub event_sections: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tasks {
    pub field: String,
    pub states: Vec<TaskState>,
    /// Date field written by Plan and Today.
    pub plan_field: String,
    /// Date field written by Deadline.
    pub deadline_field: String,
    /// State id that Wait sets. Not checked on load, so a profile with its
    /// own states still loads; Wait refuses an unknown id.
    pub waiting_state: String,
    /// Days from today to the plan date Wait sets; workdays when
    /// `workdays` is on. `waiting_workdays` is the old name.
    #[serde(alias = "waiting_workdays")]
    pub waiting_days: u32,
    /// Count the day shifts (+1, +3, Wait) in workdays (Monday to Friday)
    /// instead of calendar days.
    pub workdays: bool,
    /// Id of a task staged with `bvault task stage`: `{code}` and one
    /// counter such as `{nn}` (at least two digits).
    pub id_pattern: String,
    /// The frontmatter key of the project note that holds `{code}`.
    pub code_field: String,
    /// Folders whose tasks task lists and the task cockpit leave out, such
    /// as old source archives. Hidden, ignored and templates folders are
    /// always left out.
    pub hide_paths: Vec<String>,
    /// Frontmatter values that leave a task out of task lists: `key` (any
    /// value) or `key=value` (that value, or that item of a list).
    pub hide_fields: Vec<String>,
    /// What `bvault task create` needs and writes.
    pub create: TaskCreate,
}

/// `bvault task create`. Which values a field may hold comes from
/// `[schema]`, so it is said in one place.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TaskCreate {
    /// Id of a new task, such as `T-{n}`, like `tasks.id_pattern`; empty:
    /// no id.
    pub id_pattern: String,
    /// Input fields a new task must have, besides the title; `a|b` needs
    /// one of them.
    pub required: Vec<String>,
    /// Frontmatter key for the kind of task.
    pub kind_field: String,
    /// Frontmatter key for the priority.
    pub priority_field: String,
    /// Frontmatter key for who does the task.
    pub assignee_field: String,
    /// The frontmatter value per assignee, such as `claude = "ai"`; an
    /// assignee that is not listed is only named in the text. Empty: the
    /// name as it is given.
    pub assignee_values: BTreeMap<String, String>,
}

impl Default for TaskCreate {
    fn default() -> Self {
        Self {
            id_pattern: String::new(),
            required: Vec::new(),
            kind_field: "kind".into(),
            priority_field: "priority".into(),
            assignee_field: "assignee".into(),
            assignee_values: BTreeMap::new(),
        }
    }
}

impl Tasks {
    pub(crate) fn validate_create(&self) -> Result<(), String> {
        let create = &self.create;
        if !create.id_pattern.is_empty() {
            crate::raw::IdPattern::parse(&create.id_pattern)
                .map_err(|e| format!("tasks.create.id_pattern: {e}"))?;
        }
        for entry in &create.required {
            if let Some(bad) = entry
                .split('|')
                .map(str::trim)
                .find(|f| !crate::task_create::is_field(f))
            {
                return Err(format!(
                    "tasks.create.required: {bad:?} is no field of `bvault task create`"
                ));
            }
        }
        let mut used = vec![
            "type",
            "id",
            "category",
            "created",
            "event_date",
            "captured",
            "source",
            "cssclasses",
            "activity_contract",
            self.field.as_str(),
            self.plan_field.as_str(),
            self.deadline_field.as_str(),
        ];
        for (key, field) in [
            ("kind_field", &create.kind_field),
            ("priority_field", &create.priority_field),
            ("assignee_field", &create.assignee_field),
        ] {
            if !crate::frontmatter::is_plain_key(field) {
                return Err(format!(
                    "tasks.create.{key}: {field:?} is not a frontmatter key (letters, digits, - and _)"
                ));
            }
            if used.contains(&field.as_str()) {
                return Err(format!(
                    "tasks.create.{key}: a new task already uses {field:?}"
                ));
            }
            used.push(field);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskState {
    pub id: String,
    pub label: String,
    /// A finished state: `bvault task list` leaves these tasks out unless
    /// asked for all.
    #[serde(default)]
    pub closed: bool,
}

/// Quick Note, Quick Task and Quick Bookmark.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Capture {
    /// Task state id a new Quick Task starts in.
    pub task_state: String,
    /// Source label on the first bubble of a Quick Note.
    pub note_source: String,
    /// Source label on the first bubble of a Quick Task.
    pub task_source: String,
    /// Source label on the first bubble of a Quick Bookmark.
    pub bookmark_source: String,
}

/// The standard parts of folder notes: navigation buttons and wiki blocks.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layout {
    /// The note (without `.md`) that root navigation pages go back to.
    pub home: String,
    /// The label of the Back button.
    pub back: String,
    /// Folders whose folder notes are navigation pages, besides the area roots.
    pub navigation: Vec<String>,
    /// Blocks every wiki must contain.
    pub wiki_blocks: Vec<WikiBlock>,
    /// Frontmatter for a new wiki made with Add, per folder.
    pub add: Vec<AddTemplate>,
    /// The one icon every navigation tile shows (a Lucide name).
    pub navigation_tile_icon: String,
    /// How Finder buttons are written and checked.
    pub finder: FinderMode,
}

/// How the Finder button of a folder note is written and checked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FinderMode {
    /// The button must hold this host's vault folder followed by the note's
    /// folder; a button from another host is rewritten.
    #[default]
    Absolute,
    /// Only the part inside the vault is checked: any absolute start of the
    /// path counts as the vault root, so a vault synced between hosts keeps
    /// the button each host wrote. A missing or wrong button is still written
    /// with this host's vault folder.
    RelativeCheck,
    /// No Finder buttons: new notes get none and the check leaves existing
    /// ones alone.
    Off,
}

/// The frontmatter fields that identify a note across the whole vault,
/// such as a mail's message id: `bvault resolve --key` finds a note by one,
/// and `--source-id` gives back the note that already has it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Identity {
    pub keys: Vec<String>,
}

/// The frontmatter contract: field formats and rules per kind of note,
/// checked by `schema-required`, `schema-value` and `schema-unique`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Schema {
    /// The format of a field, checked wherever the field holds a value.
    pub formats: BTreeMap<String, FieldFormat>,
    pub rules: Vec<SchemaRule>,
}

/// The format a frontmatter value must have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldFormat {
    /// `YYYY-MM-DD`, a real day.
    Date,
    /// `YYYY-MM`.
    Month,
    /// `true` or `false`.
    Bool,
    /// One wikilink, `[[slug]]`.
    Wikilink,
}

/// What a kind of note must hold. A note is matched when it sits in
/// `folder` (or below it) and every `match` field equals its value; an
/// empty `folder` and `match` match every note.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SchemaRule {
    pub folder: String,
    #[serde(rename = "match")]
    pub matches: BTreeMap<String, String>,
    /// Fields that must be present with a value.
    pub required: Vec<String>,
    /// The values a field may hold; every item of a list is checked.
    pub values: BTreeMap<String, Vec<String>>,
    /// Fields whose value no two matched notes may share.
    pub unique: Vec<String>,
    /// Vault-relative path globs the rule leaves alone: `*` and `?` within
    /// one name, a `**` segment across folders (`**/extracted.md`).
    pub exclude: Vec<String>,
    /// Values the `schema-required` fix writes for a missing required field
    /// (`defaults = { type = "entry" }`); a field without one stays a report.
    pub defaults: BTreeMap<String, String>,
}

/// How wikilinks are written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Links {
    /// What `link-style` does with a label such as `[[slug|label]]`.
    pub aliases: AliasMode,
}

/// What `link-style` does with the label of a wikilink.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AliasMode {
    /// A label is dropped: links are bare `[[slug]]`.
    #[default]
    Drop,
    /// A label is kept; only an unneeded folder path is reported.
    Keep,
}

/// The frontmatter lines (without `---`) of a new wiki under `folder` or a
/// subfolder of it. May use `{title}`, `{date}`, `{month}` and `{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddTemplate {
    pub folder: String,
    pub frontmatter: String,
}

/// A wiki block: present when the note contains `find`; otherwise `text` is
/// inserted. Both may use `{folder}` (the wiki's folder) and `{name}`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WikiBlock {
    pub find: String,
    pub text: String,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            home: "HOME".into(),
            back: "Back".into(),
            navigation: Vec::new(),
            wiki_blocks: Vec::new(),
            add: Vec::new(),
            navigation_tile_icon: "folder".into(),
            finder: FinderMode::default(),
        }
    }
}

/// Optional layers inside a topic folder: a `raw` layer of source packages
/// and a `wiki` layer of processed notes. Empty names switch a layer off.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layers {
    /// Name of the raw layer folder, such as `raw`.
    pub raw: String,
    /// Name of the wiki layer folder, such as `wiki`.
    pub wiki: String,
    /// Id of a source adopted with `bvault raw adopt`, like `id_pattern`.
    pub raw_id_pattern: String,
    /// `raw adopt` also writes a bubble on the topic's own note.
    pub adopt_bubble: bool,
}

impl Default for Layers {
    fn default() -> Self {
        Self {
            raw: String::new(),
            wiki: String::new(),
            raw_id_pattern: "{code}-R{nn}".into(),
            adopt_bubble: false,
        }
    }
}

impl Mail {
    fn validate(&self) -> Result<(), String> {
        let visible_name = |name: &str| {
            !name.is_empty()
                && !name.contains(['/', '\\'])
                && !name.starts_with('.')
                && name.trim() == name
        };
        if !visible_name(&self.manifest) || self.manifest.to_ascii_lowercase().ends_with(".md") {
            return Err(format!(
                "mail.manifest = {:?}: use one visible file name that is not a note",
                self.manifest
            ));
        }
        if !self.attachments.is_empty() && !visible_name(&self.attachments) {
            return Err(format!(
                "mail.attachments = {:?}: use one visible folder name, without /",
                self.attachments
            ));
        }
        if self.inbox_code.is_empty()
            || !self
                .inbox_code
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            return Err(format!(
                "mail.inbox_code = {:?}: use letters, digits, -, _ and .",
                self.inbox_code
            ));
        }
        let fields = [
            ("message_id_field", &self.message_id_field),
            ("date_field", &self.date_field),
            ("subject_field", &self.subject_field),
        ];
        for (key, field) in fields {
            if !crate::frontmatter::is_plain_key(field) {
                return Err(format!(
                    "mail.{key} = {field:?}: use a frontmatter key (letters, digits, - and _)"
                ));
            }
            if ["id", "source", "adopted"].contains(&field.as_str()) {
                return Err(format!(
                    "mail.{key} = {field:?}: the package note already uses that field"
                ));
            }
        }
        if fields[0].1 == fields[1].1 || fields[0].1 == fields[2].1 || fields[1].1 == fields[2].1 {
            return Err("mail.message_id_field, date_field and subject_field must differ".into());
        }
        Ok(())
    }
}

impl Layers {
    /// The raw layer folder of `topic`, when the profile has a raw layer.
    pub fn raw_of(&self, topic: &str) -> Option<String> {
        (!self.raw.is_empty()).then(|| crate::rules::join(topic, &self.raw))
    }
}

/// Mail exports (`.eml`) adopted with `bvault raw adopt`: where the parts
/// go and which frontmatter fields the package note gets.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Mail {
    /// File name of the manifest in a mail package.
    pub manifest: String,
    /// Folder inside the package for the attachments; empty: next to the
    /// original.
    pub attachments: String,
    /// `{code}` of the id for a mail adopted into the inbox when the inbox
    /// note has no `tasks.code_field` value.
    pub inbox_code: String,
    /// Frontmatter field of the package note for the Message-ID.
    pub message_id_field: String,
    /// Frontmatter field for the sent date with its offset.
    pub date_field: String,
    /// Frontmatter field for the subject.
    pub subject_field: String,
}

impl Default for Mail {
    fn default() -> Self {
        Self {
            manifest: "manifest.toml".into(),
            attachments: String::new(),
            inbox_code: "INBOX".into(),
            message_id_field: "message_id".into(),
            date_field: "mail_date".into(),
            subject_field: "subject".into(),
        }
    }
}

/// The prompts `AI prompt` copies for an agent. Placeholders: `{note}`,
/// `{wiki}`, `{events}` and `{today}`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ai {
    /// The prompt for a wiki and the unprocessed events below it.
    pub wiki_prompt: String,
    /// The prompt for one event.
    pub event_prompt: String,
    /// The prompt for one task, from the task cockpit.
    pub task_prompt: String,
    /// The prompt for a group of tasks, from a group in the task cockpit.
    pub tasks_prompt: String,
    /// The prompt for every dossier with unprocessed events at once.
    pub wikis_prompt: String,
}

impl Default for Ai {
    fn default() -> Self {
        Self {
            wiki_prompt: crate::prompt::WIKI_PROMPT.into(),
            event_prompt: crate::prompt::EVENT_PROMPT.into(),
            task_prompt: crate::prompt::TASK_PROMPT.into(),
            tasks_prompt: crate::prompt::TASKS_PROMPT.into(),
            wikis_prompt: crate::prompt::WIKIS_PROMPT.into(),
        }
    }
}

/// The shape of the notes Bubble Vault creates, and the fields the checks
/// require of existing ones.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Templates {
    /// `activity_contract` of every event.
    pub activity_contract: String,
    /// The classes every event has in `cssclasses`.
    pub event_cssclasses: Vec<String>,
    /// `category` of a new note event.
    pub note_category: String,
    /// `category` of a new task.
    pub task_category: String,
    /// The embed under the owner in an event's `[!event-owner]` block, such
    /// as `vault-event-status.base#Wiki status`. Empty: the status view of
    /// `vault-event-status.base` when the vault has that Base, else none.
    pub event_status: String,
    /// The classes every wiki has in `cssclasses`.
    pub wiki_cssclasses: Vec<String>,
    /// The wiki templates, one per `category`. The first is the fallback.
    /// A profile's own templates merge into the built-in ones by
    /// `category`: the same category replaces it in place, a new one is
    /// added at the end, so the built-in fallback stays first.
    #[serde(deserialize_with = "merge_wiki")]
    pub wiki: Vec<WikiTemplate>,
    /// The frontmatter fields the `[!info|project-meta]` bar shows, in
    /// order, as `**Label** value` separated by ` · `.
    pub project_meta: Vec<String>,
    /// The label a project-meta field shows (field → label), before the
    /// built-in labels of the locale.
    pub project_meta_labels: BTreeMap<String, String>,
    /// The value a project-meta field shows for a frontmatter value (raw
    /// value → shown value, such as `active` → `actief`).
    pub project_meta_values: BTreeMap<String, String>,
}

/// The shape of a wiki of one `category`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WikiTemplate {
    /// The `category` this template is for.
    pub category: String,
    /// The `type` of a wiki of this category.
    #[serde(rename = "type")]
    pub kind: String,
    /// Where new wikis of this category live (vault-relative); empty for
    /// `folders.dossiers`. A new wiki in this folder gets this template.
    #[serde(default)]
    pub folder: String,
    /// More frontmatter lines (without `---`) of a new wiki. May use
    /// `{title}`, `{date}`, `{month}` (`YYYY-MM`) and `{id}`.
    #[serde(default)]
    pub frontmatter: String,
    /// The blocks of the wiki, in order, below the navigation buttons:
    /// `events` and `tasks` (the wiki's own Bases, embedded, with buttons
    /// to their lists), `locations`, `toc` and `project-meta`.
    #[serde(default)]
    pub blocks: Vec<String>,
    /// The `category` of a task made in or from a wiki of this category;
    /// empty for `templates.task_category`.
    #[serde(default)]
    pub task_category: String,
    /// The folder of a reference wiki (vault-relative, such as
    /// `dossiers/ai-minuut`); empty for none. A wiki of this template gets
    /// copies of the reference's own Bases (its folder and name replaced by
    /// the wiki's), and `wiki-base-views` reports own Bases whose views
    /// differ from that copy. Without the reference Bases in the vault the
    /// built-in Bases apply.
    #[serde(default)]
    pub bases_from: String,
}

/// The built-in wiki templates with a profile's own merged in by
/// `category` (see [`Templates::wiki`]).
fn merge_wiki<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<WikiTemplate>, D::Error> {
    let own = Vec::<WikiTemplate>::deserialize(d)?;
    for (i, t) in own.iter().enumerate() {
        if own[..i].iter().any(|o| o.category == t.category) {
            return Err(serde::de::Error::custom(format!(
                "templates.wiki: category {:?} has two templates; keep one",
                t.category
            )));
        }
    }
    let mut all = Templates::default().wiki;
    for t in own {
        match all.iter_mut().find(|b| b.category == t.category) {
            Some(slot) => *slot = t,
            None => all.push(t),
        }
    }
    Ok(all)
}

impl WikiTemplate {
    fn new(category: &str, kind: &str, folder: &str, frontmatter: &str, blocks: &[&str]) -> Self {
        Self {
            category: category.into(),
            kind: kind.into(),
            folder: folder.into(),
            frontmatter: frontmatter.into(),
            blocks: blocks.iter().map(|b| b.to_string()).collect(),
            task_category: String::new(),
            bases_from: String::new(),
        }
    }
}

/// The extra frontmatter of a dossier wiki.
const TOPIC: &str =
    "status: active\nlayer: wiki\ncreated: {date}\ntitle: {title}\nobsidianUIMode: preview";

/// The extra frontmatter of a project wiki: as a dossier, with the month it
/// starts (for the project-meta bar).
const PROJECT: &str = "status: active\nstart: {month}\nlayer: wiki\ncreated: {date}\ntitle: {title}\nobsidianUIMode: preview";

/// The blocks of a dossier wiki.
const TOPIC_BLOCKS: &[&str] = &["events", "tasks", "locations", "toc"];

/// The blocks of a project wiki: as a dossier, with the project-meta bar first.
const PROJECT_BLOCKS: &[&str] = &["project-meta", "events", "tasks", "locations", "toc"];

/// The blocks of a contact wiki: as a dossier, without locations.
const CONTACT_BLOCKS: &[&str] = &["events", "tasks", "toc"];

/// The extra frontmatter of a contact wiki.
fn contact(kind: &str) -> String {
    format!(
        "id: {{id}}\ncontact_kind: {kind}\nname: {{title}}\nlayer: wiki\ncreated: {{date}}\nobsidianUIMode: preview"
    )
}

impl Default for Templates {
    fn default() -> Self {
        Self {
            activity_contract: "provenance-v1".into(),
            event_cssclasses: [
                "vault-navigation",
                "vault-dashboard",
                "vault-event",
                "vault-event-v1-1",
                "vault-event-compact",
            ]
            .map(String::from)
            .to_vec(),
            note_category: "source".into(),
            task_category: "task".into(),
            event_status: String::new(),
            wiki_cssclasses: [
                "folder-note",
                "vault-navigation",
                "vault-dashboard",
                "vault-wiki",
                "vault-wiki-direct",
                "vault-wiki-events",
            ]
            .map(String::from)
            .to_vec(),
            project_meta: vec!["status".into(), "start".into()],
            project_meta_labels: BTreeMap::new(),
            project_meta_values: BTreeMap::new(),
            wiki: vec![
                WikiTemplate {
                    task_category: "dossier-task".into(),
                    ..WikiTemplate::new("dossier", "collection", "", TOPIC, TOPIC_BLOCKS)
                },
                WikiTemplate::new("project", "project", "", PROJECT, PROJECT_BLOCKS),
                WikiTemplate::new(
                    "person",
                    "entity",
                    "contacts/people",
                    &contact("person"),
                    CONTACT_BLOCKS,
                ),
                WikiTemplate::new(
                    "organization",
                    "entity",
                    "contacts/companies",
                    &contact("organization"),
                    CONTACT_BLOCKS,
                ),
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleMode {
    Off,
    Report,
    Fix,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ProfileError {
    Parse(String),
    UnsupportedVersion(u32),
    /// A key holds a value the engine cannot use.
    Invalid(String),
    /// `engine` does not include this engine's version.
    Engine {
        range: String,
        version: String,
    },
}

impl std::fmt::Display for ProfileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(message) => write!(f, "profile could not be read: {message}"),
            Self::Invalid(message) => write!(f, "profile is not valid: {message}"),
            Self::UnsupportedVersion(version) => write!(
                f,
                "profile version {version} is newer than this engine supports ({PROFILE_VERSION}); update Bubble Vault"
            ),
            Self::Engine { range, version } => write!(
                f,
                "profile needs engine {range:?}, but this is Bubble Vault {version}"
            ),
        }
    }
}

impl std::error::Error for ProfileError {}

impl Profile {
    /// The zone of day headers and footer times (`activity.timezone`).
    pub fn zone(&self) -> crate::zone::Zone {
        // validate() already accepted the value.
        crate::zone::Zone::parse(&self.activity.timezone).unwrap_or(crate::zone::Zone::Local)
    }

    /// Parse a profile, filling every missing key from the defaults.
    pub fn from_toml(text: &str) -> Result<Self, ProfileError> {
        let profile: Self = toml::from_str(text).map_err(|e| ProfileError::Parse(e.to_string()))?;
        if profile.version > PROFILE_VERSION {
            return Err(ProfileError::UnsupportedVersion(profile.version));
        }
        if let Some(range) = &profile.engine {
            let wanted = Range::parse(range).map_err(ProfileError::Parse)?;
            let version = Version::engine();
            if !wanted.matches(version) {
                return Err(ProfileError::Engine {
                    range: range.clone(),
                    version: version.to_string(),
                });
            }
        }
        profile.validate().map_err(ProfileError::Invalid)?;
        Ok(profile)
    }

    /// Check the keys that have rules beyond their type.
    fn validate(&self) -> Result<(), String> {
        crate::zone::Zone::parse(&self.activity.timezone).map_err(|e| e.to_string())?;
        for name in &self.activity.event_sections {
            if name.trim().is_empty()
                || name.trim() != name
                || name.chars().any(char::is_control)
                || name == &self.activity.heading
            {
                return Err(format!(
                    "activity.event_sections holds {name:?}: use a one-line section name without outer spaces, other than activity.heading"
                ));
            }
        }
        let templates = self.folders.templates.trim_matches('/');
        if !templates.is_empty() {
            if templates
                .split('/')
                .any(|p| p.is_empty() || p == "." || p == ".." || p.starts_with('.'))
                || templates.contains('\\')
            {
                return Err(format!(
                    "folders.templates = {:?}: use a visible folder inside the vault, with / between folders",
                    self.folders.templates
                ));
            }
            let areas = [
                ("inbox", &self.folders.inbox),
                ("dossiers", &self.folders.dossiers),
                ("daily", &self.folders.daily),
                ("contacts", &self.folders.contacts),
            ];
            for (key, area) in areas {
                if area.trim_matches('/') == templates {
                    return Err(format!(
                        "folders.templates is the same folder as folders.{key}"
                    ));
                }
            }
        }
        for (key, name) in [("raw", &self.layers.raw), ("wiki", &self.layers.wiki)] {
            if !name.is_empty()
                && (name.contains(['/', '\\']) || name.starts_with('.') || name.trim() != name)
            {
                return Err(format!(
                    "layers.{key} = {name:?}: use one visible folder name, without /"
                ));
            }
        }
        if !self.layers.raw.is_empty() && self.layers.raw == self.layers.wiki {
            return Err("layers.raw and layers.wiki must be different folders".into());
        }
        crate::raw::IdPattern::parse(&self.tasks.id_pattern)
            .map_err(|e| format!("tasks.id_pattern: {e}"))?;
        crate::raw::IdPattern::parse(&self.layers.raw_id_pattern)
            .map_err(|e| format!("layers.raw_id_pattern: {e}"))?;
        if !crate::frontmatter::is_plain_key(&self.tasks.code_field) {
            return Err(format!(
                "tasks.code_field: {:?} is not a frontmatter key (letters, digits, - and _)",
                self.tasks.code_field
            ));
        }
        for rule in &self.tasks.hide_fields {
            let (key, value) = rule.split_once('=').unwrap_or((rule.as_str(), "x"));
            if !crate::frontmatter::is_plain_key(key.trim()) || value.trim().is_empty() {
                return Err(format!(
                    "tasks.hide_fields: {rule:?} needs a frontmatter key (letters, digits, - and _), optionally =value"
                ));
            }
        }
        // A profile without these settings loads as it always did, whatever
        // its other field names are; `task create` checks it again.
        if self.tasks.create != TaskCreate::default() {
            self.tasks.validate_create()?;
        }
        self.mail.validate()?;
        for t in &self.templates.wiki {
            let from = t.bases_from.trim_matches('/');
            if !t.bases_from.is_empty()
                && (from.is_empty()
                    || from.contains('\\')
                    || from.trim() != from
                    || from
                        .split('/')
                        .any(|p| p.is_empty() || p == "." || p == ".." || p.starts_with('.')))
            {
                return Err(format!(
                    "templates.wiki ({}): bases_from = {:?}: use the folder of a wiki inside the vault, with / between folders",
                    t.category, t.bases_from
                ));
            }
        }
        for field in &self.templates.project_meta {
            if !crate::frontmatter::is_plain_key(field) {
                return Err(format!(
                    "templates.project_meta: {field:?} is not a frontmatter key (letters, digits, - and _)"
                ));
            }
        }
        // A label or value with ` · ` or `**` would not read back from the bar.
        let shown = |key: &str, text: &str| {
            let t = text.trim();
            if t.is_empty() || t.contains(['\n', '\r']) || t.contains("**") || t.contains(" · ") {
                Err(format!(
                    "{key}: {text:?} must be one line of text, without ** or \" · \""
                ))
            } else if key.ends_with("labels") && t.contains('*') {
                Err(format!("{key}: {text:?} must not contain *"))
            } else {
                Ok(())
            }
        };
        for (field, label) in &self.templates.project_meta_labels {
            if !crate::frontmatter::is_plain_key(field) {
                return Err(format!(
                    "templates.project_meta_labels: {field:?} is not a frontmatter key (letters, digits, - and _)"
                ));
            }
            shown("templates.project_meta_labels", label)?;
        }
        for (value, shown_value) in &self.templates.project_meta_values {
            if value.trim() != value || value.is_empty() || value.contains(['\n', '\r']) {
                return Err(format!(
                    "templates.project_meta_values: the key {value:?} must be one line of text without surrounding spaces"
                ));
            }
            shown("templates.project_meta_values", shown_value)?;
        }
        // Two fields with one label would read back as the first.
        let mut labels: Vec<String> = Vec::new();
        for field in &self.templates.project_meta {
            let label = crate::template::project_meta_label(self, field).to_lowercase();
            if labels.contains(&label) {
                return Err(format!(
                    "templates.project_meta: two fields have the label {label:?}; set another in templates.project_meta_labels"
                ));
            }
            labels.push(label);
        }
        self.validate_schema()?;
        crate::prompt::check_template(&self.ai.wiki_prompt)
            .map_err(|e| format!("ai.wiki_prompt: {e}"))?;
        crate::prompt::check_template(&self.ai.event_prompt)
            .map_err(|e| format!("ai.event_prompt: {e}"))?;
        crate::prompt::check_template(&self.ai.task_prompt)
            .map_err(|e| format!("ai.task_prompt: {e}"))?;
        crate::prompt::check_template(&self.ai.tasks_prompt)
            .map_err(|e| format!("ai.tasks_prompt: {e}"))?;
        if !self.ai.tasks_prompt.contains("{tasks}") {
            return Err("ai.tasks_prompt: the prompt needs {tasks}, the list of tasks".into());
        }
        crate::prompt::check_template(&self.ai.wikis_prompt)
            .map_err(|e| format!("ai.wikis_prompt: {e}"))?;
        if !self.ai.wikis_prompt.contains("{wikis}") {
            return Err("ai.wikis_prompt: the prompt needs {wikis}, the list of dossiers".into());
        }
        Ok(())
    }

    fn validate_schema(&self) -> Result<(), String> {
        let key = |where_: &str, field: &str| {
            if crate::frontmatter::is_plain_key(field) {
                Ok(())
            } else {
                Err(format!(
                    "{where_}: {field:?} is not a frontmatter key (letters, digits, - and _)"
                ))
            }
        };
        for field in self.schema.formats.keys() {
            key("schema.formats", field)?;
        }
        for (n, field) in self.identity.keys.iter().enumerate() {
            key("identity.keys", field)?;
            if field == "id" {
                return Err(
                    "identity.keys: \"id\" is the package id bvault sets itself; use a field of the source (mail_id, url, ...)".into(),
                );
            }
            if self.identity.keys[..n].contains(field) {
                return Err(format!("identity.keys: {field:?} is listed twice"));
            }
        }
        for (i, rule) in self.schema.rules.iter().enumerate() {
            let at = format!("schema.rules[{i}]");
            let folder = rule.folder.trim_matches('/');
            if folder.split('/').any(|p| p == "." || p == "..") || folder.contains('\\') {
                return Err(format!(
                    "{at}.folder = {:?}: use a folder inside the vault, with / between folders",
                    rule.folder
                ));
            }
            for pattern in &rule.exclude {
                if pattern.starts_with('/') {
                    return Err(format!(
                        "{at}.exclude = {pattern:?}: write the glob vault-relative, without a leading /"
                    ));
                }
                if let Some(dir) = pattern.strip_suffix('/') {
                    return Err(format!(
                        "{at}.exclude = {pattern:?}: write {:?} for everything in a folder",
                        format!("{dir}/**")
                    ));
                }
                if pattern.trim().is_empty()
                    || pattern.contains('\\')
                    || pattern
                        .split('/')
                        .any(|p| p.is_empty() || p == "." || p == "..")
                {
                    return Err(format!(
                        "{at}.exclude = {pattern:?}: use a path glob inside the vault, with / between folders"
                    ));
                }
            }
            for (field, want) in &rule.matches {
                key(&format!("{at}.match"), field)?;
                if want.trim().is_empty() {
                    return Err(format!("{at}.match.{field}: an empty value never matches"));
                }
            }
            for (name, list) in [("required", &rule.required), ("unique", &rule.unique)] {
                for (n, field) in list.iter().enumerate() {
                    key(&format!("{at}.{name}"), field)?;
                    if list[..n].contains(field) {
                        return Err(format!("{at}.{name}: {field:?} is listed twice"));
                    }
                }
            }
            for (field, allowed) in &rule.values {
                key(&format!("{at}.values"), field)?;
                if allowed.is_empty() {
                    return Err(format!("{at}.values.{field}: list at least one value"));
                }
                if allowed.iter().any(|v| v.trim().is_empty()) {
                    return Err(format!("{at}.values.{field}: an empty value is never held"));
                }
            }
            for (field, value) in &rule.defaults {
                if !rule.required.contains(field) {
                    return Err(format!(
                        "{at}.defaults.{field}: list {field:?} in required, or drop the default"
                    ));
                }
                if value.trim().is_empty() || value.trim() != value || value.contains(['\n', '\r'])
                {
                    return Err(format!(
                        "{at}.defaults.{field}: use a non-empty value on one line, without outer spaces"
                    ));
                }
                if rule
                    .values
                    .get(field)
                    .is_some_and(|allowed| !allowed.contains(value))
                {
                    return Err(format!(
                        "{at}.defaults.{field} = {value:?} is not in {at}.values.{field}"
                    ));
                }
                if let Some(format) = self.schema.formats.get(field)
                    && !crate::rules::schema::fits(*format, value)
                {
                    return Err(format!(
                        "{at}.defaults.{field} = {value:?} is not {}, as schema.formats.{field} asks",
                        crate::rules::schema::describe(*format)
                    ));
                }
            }
            if rule.required.is_empty() && rule.values.is_empty() && rule.unique.is_empty() {
                return Err(format!(
                    "{at}: set required, values or unique, or remove the rule"
                ));
            }
        }
        Ok(())
    }

    /// True when `path` is the templates folder or inside it.
    pub fn is_template(&self, path: &str) -> bool {
        let templates = self.folders.templates.trim_matches('/');
        !templates.is_empty() && (path == templates || path.starts_with(&format!("{templates}/")))
    }

    /// The mode for a rule; rules not named in the profile use their default.
    pub fn rule_mode(&self, rule: &str) -> RuleMode {
        self.rules
            .get(rule)
            .copied()
            .unwrap_or_else(|| default_rule_mode(rule))
    }

    /// The label written to the status field for a task state id.
    pub fn task_label(&self, state: &str) -> Option<&str> {
        self.tasks
            .states
            .iter()
            .find(|s| s.id == state)
            .map(|s| s.label.as_str())
    }
}

fn default_rule_mode(rule: &str) -> RuleMode {
    match rule {
        "empty-folder"
        | "folder-note-missing"
        | "readme-instead-of-folder-note"
        | "event-package-mismatch" => RuleMode::Fix,
        // The navigation group is opt-in.
        "index-missing-child" | "index-dead-link" | "index-orphan" | "wiki-missing-child" => {
            RuleMode::Off
        }
        _ => RuleMode::Report,
    }
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            version: PROFILE_VERSION,
            engine: None,
            locale: Locale::En,
            author: "Me".into(),
            folders: Folders::default(),
            naming: Naming::default(),
            activity: Activity::default(),
            tasks: Tasks::default(),
            capture: Capture::default(),
            layout: Layout::default(),
            layers: Layers::default(),
            mail: Mail::default(),
            ai: Ai::default(),
            templates: Templates::default(),
            links: Links::default(),
            schema: Schema::default(),
            identity: Identity::default(),
            rules: BTreeMap::new(),
        }
    }
}

impl Default for Folders {
    fn default() -> Self {
        Self {
            inbox: "inbox".into(),
            dossiers: "dossiers".into(),
            daily: "daily".into(),
            contacts: "contacts".into(),
            system: "system".into(),
            templates: String::new(),
            ignore: vec!["archive".into(), ".trash".into()],
        }
    }
}

impl Default for Naming {
    fn default() -> Self {
        Self {
            case: NameCase::Kebab,
            event_package: true,
            folder_notes: true,
            keep: Vec::new(),
        }
    }
}

impl Default for Activity {
    fn default() -> Self {
        Self {
            heading: "Activity".into(),
            day_callout: "activity-day".into(),
            message_callout: "activity-message".into(),
            timezone: String::new(),
            event_sections: vec!["Context".into()],
        }
    }
}

impl Default for Tasks {
    fn default() -> Self {
        let state = |id: &str, label: &str| TaskState {
            id: id.into(),
            label: label.into(),
            closed: matches!(id, "done" | "cancelled"),
        };
        Self {
            field: "status".into(),
            states: vec![
                state("backlog", "🟣 backlog"),
                state("todo", "🔴 to-do"),
                state("in-progress", "🟠 in progress"),
                state("waiting", "🔵 waiting"),
                state("done", "🟢 done"),
                state("cancelled", "⚫ cancelled"),
            ],
            plan_field: "work_date".into(),
            deadline_field: "due".into(),
            waiting_state: "waiting".into(),
            waiting_days: 3,
            workdays: false,
            id_pattern: "{code}-T{nn}".into(),
            code_field: "code".into(),
            hide_paths: Vec::new(),
            hide_fields: Vec::new(),
            create: TaskCreate::default(),
        }
    }
}

impl Default for Capture {
    fn default() -> Self {
        Self {
            task_state: "todo".into(),
            note_source: "Quick Note".into(),
            task_source: "Quick Task".into(),
            bookmark_source: "Quick Bookmark".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_range_is_enforced() {
        assert!(Profile::from_toml("engine = \">=1, <99\"").is_ok());
        let old = Profile::from_toml("engine = \"<1\"").unwrap_err();
        assert!(matches!(old, ProfileError::Engine { .. }), "{old}");
        let bad = Profile::from_toml("engine = \"soon\"").unwrap_err();
        assert!(matches!(bad, ProfileError::Parse(_)), "{bad}");
    }

    #[test]
    fn example_profile_equals_the_defaults() {
        let example = Profile::from_toml(include_str!("../../../examples/profile.toml")).unwrap();
        let defaults = Profile::default();
        for (rule, mode) in &example.rules {
            assert_eq!(*mode, defaults.rule_mode(rule), "rule {rule}");
        }
        assert_eq!(
            Profile {
                rules: BTreeMap::new(),
                ..example
            },
            defaults
        );
    }

    #[test]
    fn timezone_is_validated() {
        let p = Profile::from_toml("[activity]\ntimezone = \"UTC\"\n").unwrap();
        assert_eq!(p.zone(), crate::zone::Zone::Fixed(0));
        assert_eq!(Profile::default().zone(), crate::zone::Zone::Local);
        let bad = Profile::from_toml("[activity]\ntimezone = \"Region/City\"\n").unwrap_err();
        assert!(matches!(bad, ProfileError::Invalid(_)), "{bad}");
        let accent = Profile::from_toml("[activity]\ntimezone = \"+1é1\"\n").unwrap_err();
        assert!(matches!(accent, ProfileError::Invalid(_)), "{accent}");
    }

    #[test]
    fn empty_profile_is_the_default() {
        assert_eq!(Profile::from_toml("").unwrap(), Profile::default());
    }

    #[test]
    fn partial_profile_keeps_other_defaults() {
        let p = Profile::from_toml("locale = \"nl\"\n[folders]\ninbox = \"00-inbox\"\n").unwrap();
        assert_eq!(p.locale, Locale::Nl);
        assert_eq!(p.folders.inbox, "00-inbox");
        assert_eq!(p.folders.dossiers, "dossiers");
        assert_eq!(p.activity.heading, "Activity");
    }

    #[test]
    fn newer_version_is_refused() {
        assert_eq!(
            Profile::from_toml("version = 2").unwrap_err(),
            ProfileError::UnsupportedVersion(2)
        );
    }

    #[test]
    fn unknown_keys_are_refused() {
        assert!(matches!(
            Profile::from_toml("colour = \"red\""),
            Err(ProfileError::Parse(_))
        ));
    }

    #[test]
    fn own_wiki_templates_merge_into_the_built_in_ones() {
        let built_in: Vec<String> = Profile::default()
            .templates
            .wiki
            .iter()
            .map(|t| t.category.clone())
            .collect();
        // A new category is added at the end: the built-in fallback stays first.
        let p = Profile::from_toml(
            "[[templates.wiki]]\ncategory = \"work\"\ntype = \"project\"\nbases_from = \"dossiers/ai-minuut\"\n",
        )
        .unwrap();
        let cats: Vec<&str> = p
            .templates
            .wiki
            .iter()
            .map(|t| t.category.as_str())
            .collect();
        assert_eq!(cats.len(), built_in.len() + 1);
        assert_eq!(
            cats[..built_in.len()],
            built_in.iter().map(String::as_str).collect::<Vec<_>>()[..]
        );
        assert_eq!(cats.last(), Some(&"work"));
        // The same category replaces the built-in one in place.
        let p = Profile::from_toml(
            "[[templates.wiki]]\ncategory = \"dossier\"\ntype = \"topic\"\nblocks = [\"toc\"]\n",
        )
        .unwrap();
        assert_eq!(p.templates.wiki.len(), built_in.len());
        assert_eq!(p.templates.wiki[0].category, "dossier");
        assert_eq!(p.templates.wiki[0].kind, "topic");
        assert_eq!(p.templates.wiki[0].blocks, vec!["toc".to_string()]);
        assert_eq!(
            p.templates.wiki[1..],
            Profile::default().templates.wiki[1..]
        );
        // Two templates for one category are refused.
        let twice = "[[templates.wiki]]\ncategory = \"work\"\ntype = \"project\"\n";
        assert!(matches!(
            Profile::from_toml(&format!("{twice}{twice}")),
            Err(ProfileError::Parse(_))
        ));
    }

    #[test]
    fn bases_from_must_be_a_vault_folder() {
        let toml = |v: &str| {
            format!(
                "[[templates.wiki]]\ncategory = \"work\"\ntype = \"project\"\nfrontmatter = \"\"\nbases_from = \"{v}\"\n"
            )
        };
        assert!(Profile::from_toml(&toml("dossiers/ai-minuut")).is_ok());
        assert!(Profile::from_toml(&toml("dossiers/ai-minuut/")).is_ok());
        for bad in [
            "../x",
            "dossiers/../x",
            "/",
            "dossiers/.hidden",
            " dossiers",
            "a\\\\b",
            "a//b",
        ] {
            assert!(Profile::from_toml(&toml(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn rule_modes_default_and_override() {
        let p = Profile::from_toml("[rules]\nempty-folder = \"report\"\n").unwrap();
        assert_eq!(p.rule_mode("empty-folder"), RuleMode::Report);
        assert_eq!(p.rule_mode("folder-note-missing"), RuleMode::Fix);
        assert_eq!(p.rule_mode("name-case"), RuleMode::Report);
    }

    #[test]
    fn templates_and_layers_are_validated() {
        let p = Profile::from_toml(
            "[folders]\ntemplates = \"system/templates\"\n[layers]\nraw = \"raw\"\nwiki = \"wiki\"\n",
        )
        .unwrap();
        assert!(p.is_template("system/templates"));
        assert!(p.is_template("system/templates/day.md"));
        assert!(!p.is_template("system/templates-old/day.md"));
        assert!(!Profile::default().is_template("templates/day.md"));
        assert_eq!(
            p.layers.raw_of("dossiers/x").as_deref(),
            Some("dossiers/x/raw")
        );
        assert_eq!(Profile::default().layers.raw_of("dossiers/x"), None);
        for bad in [
            "[folders]\ntemplates = \"../t\"\n",
            "[folders]\ntemplates = \".templates\"\n",
            "[folders]\ntemplates = \"inbox\"\n",
            "[layers]\nraw = \"a/raw\"\n",
            "[layers]\nwiki = \".wiki\"\n",
            "[layers]\nraw = \"x\"\nwiki = \"x\"\n",
        ] {
            assert!(
                matches!(Profile::from_toml(bad), Err(ProfileError::Invalid(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn task_labels_come_from_the_profile() {
        assert_eq!(Profile::default().task_label("done"), Some("🟢 done"));
        assert_eq!(Profile::default().task_label("nope"), None);
    }

    #[test]
    fn mail_settings_are_checked() {
        let p = Profile::from_toml(
            "[mail]\nmanifest = \"mail.toml\"\nattachments = \"files\"\nsubject_field = \"onderwerp\"\n",
        )
        .unwrap();
        assert_eq!(p.mail.manifest, "mail.toml");
        assert_eq!(p.mail.attachments, "files");
        assert_eq!(p.mail.subject_field, "onderwerp");
        assert_eq!(p.mail.inbox_code, "INBOX");
        for bad in [
            "[mail]\nmanifest = \"\"",
            "[mail]\nmanifest = \"a/b.toml\"",
            "[mail]\nmanifest = \"mail.md\"",
            "[mail]\nattachments = \".files\"",
            "[mail]\ninbox_code = \"\"",
            "[mail]\ninbox_code = \"IN BOX\"",
            "[mail]\nsubject_field = \"two words\"",
            "[mail]\ndate_field = \"id\"",
            "[mail]\ndate_field = \"subject\"",
            "[mail]\nunknown = 1",
        ] {
            assert!(Profile::from_toml(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn task_create_settings_are_checked() {
        for (bad, part) in [
            ("id_pattern = \"T-\"", "tasks.create.id_pattern"),
            ("required = [\"colour\"]", "\"colour\" is no field"),
            ("required = [\"request|sauce\"]", "\"sauce\" is no field"),
            ("kind_field = \"my kind\"", "tasks.create.kind_field"),
            ("kind_field = \"status\"", "already uses \"status\""),
            ("kind_field = \"priority\"", "already uses \"priority\""),
        ] {
            let error = Profile::from_toml(&format!("[tasks.create]\n{bad}\n")).unwrap_err();
            assert!(error.to_string().contains(part), "{bad}: {error}");
        }
        // A profile without these settings loads whatever its other keys are.
        assert!(Profile::from_toml("[tasks]\nplan_field = \"priority\"\n").is_ok());
    }
}
