# Profile

Every choice Bubble Vault makes for a vault comes from one file: `<vault>/.bubble-vault/profile.toml`. Without it, sensible defaults apply. Change it in **Settings → Bubble Vault**, or write only the keys you want to change by hand:

```toml
version = 1
locale = "nl"       # day headers in Dutch
author = "Alex"

[folders]
dossiers = "projects"
ignore = ["archive", ".trash", "templates"]

[rules]
name-case = "off"
empty-folder = "report"   # off | report | fix
```

`[schema]` holds the vault's frontmatter contract, so it lives in the profile instead of separate schema files. `[schema.formats]` gives a field a format (`date`, `month`, `bool` or `wikilink`), checked wherever the field has a value. Each `[[schema.rules]]` entry applies to the notes in its `folder` (optional) whose frontmatter has every `match` value (optional), and lists the fields they need (`required`), the values a field may hold (`values`) and the fields no two of them may share (`unique`). `exclude` lists path globs the entry leaves alone, relative to the vault root rather than to `folder` (`*` and `?` match within one name, a `**` segment any number of folders; write `dir/**` for a whole folder), for source files such as a web extract that keep their bytes and so get no frontmatter. The rules `schema-required`, `schema-value` and `schema-unique` report what breaks the contract; they have no fix, since the right value is not in the note.

```toml
[schema.formats]
created = "date"

[[schema.rules]]
match = { type = "task" }
required = ["category", "status"]
values = { status = ["todo", "in-progress", "done"] }

[[schema.rules]]
folder = "contacts"
required = ["id", "name"]
unique = ["id"]

[[schema.rules]]
folder = "topics"
required = ["type"]
exclude = ["**/extracted.md", "topics/*/sources/**"]
```

`tasks.hide_paths` and `tasks.hide_fields` keep tasks out of the task cockpit and `bvault task list`: `hide_paths` lists folders (a task in one of them or below is left out), `hide_fields` lists `key` (any non-empty value) or `key=value` (that value, or that item of a list), such as `hide_fields = ["uitvoerder=ai", "external_work_items"]`. Tasks in hidden, ignored and templates folders are always left out; the templates folder of the system folder (`system/templates` by default) counts as one even without `folders.templates`, and unlike `folders.templates` the rules still check it.

`[tasks.create]` sets what `bvault task create` needs. `id_pattern` is the id of a new task, such as `T-{n}` (one series for the vault, `{nnn}` for at least three digits, `{code}` for the dossier's `tasks.code_field`); the next number counts every note in the vault. `required` lists the input fields a task must have besides its title: `dossier`, `kind`, `priority`, `assignee`, `search`, `request`, `source`, `done_when`, `plan`, `deadline`, `deadline_reason` (only asked for when there is a deadline), `depends_on` and `description`; `request|source` asks for one of the two. `kind_field`, `priority_field` and `assignee_field` name the frontmatter keys. With `assignee_values` only the assignees listed there get a frontmatter value (`claude = "ai"`) and the others are named in the text. The values a field may hold stay in `[schema]`, so they are written down once:

```toml
[tasks.create]
id_pattern = "T-{n}"
required = ["dossier", "kind", "priority", "assignee", "done_when", "request|source", "deadline_reason"]
assignee_values = { claude = "ai", codex = "ai" }

[[schema.rules]]
match = { type = "task" }
required = ["status"]
values = { priority = ["low", "normal", "high"], kind = ["action", "research", "decision"] }
```

These settings change nothing for Quick Tasks or the plugin, but a Bubble Vault older than 2.26 refuses a profile that has them: update the plugin and `bvault` on every device first.

`folders.templates` names a templates folder that every rule leaves alone. `[layers]` with `raw = "raw"` and `wiki = "wiki"` turns on a raw and a wiki layer per topic: each source sits in its own raw package `<topic>/raw/<slug>/<slug>.md`, and wiki notes link to that package note. Both are off by default. `bvault task stage <file> --project <topic>` puts a file in a new raw package (without a raw layer: a dated event package `<topic>/<YYYYMMDD>-<slug>/` with the file as its first bubble) whose folder note is a task with the next id from `tasks.id_pattern` (default `{code}-T{nn}`, with `{code}` from the topic note's `tasks.code_field`, default `code`, e.g. `HOUSE-T08`) and the file's origin in `source`. A file in the vault is moved, a file from outside is copied: a text file as is, any other file (a PDF, an image) checked by size and SHA-256 before and after. The id and `source` stay when the package moves; `bvault resolve <id>` finds it again. `bvault raw adopt <file> --into <topic>` (needs a raw layer) takes in a source the same way, with an id from `layers.raw_id_pattern` (default `{code}-R{nn}`) and an `adopted` date instead of a task; with `layers.adopt_bubble = true` the topic note gets a bubble `Adopted [[package]]` with the original path or URI as its source. The original stays byte for byte the same. A mail export (an `.eml` file with a `Message-ID`) becomes a mail package: the original, its attachments and a manifest (`[mail] manifest`, default `manifest.toml`) with the message id, the date with its offset, the subject and each file's size and SHA-256; adopting the same mail again changes nothing, and `bvault check` validates the manifests (rule `mail-manifest`).

The `[!info|project-meta]` bar of a project shows the fields of `templates.project_meta` with labels in the profile's language (with `locale = "nl"`: `client` → **Klant**, `project-code` → **Projectcode**, `owner` → **Eigenaar**, `end` → **Einde**; other fields get their name as label). `[templates.project_meta_labels]` sets your own label per field, and `[templates.project_meta_values]` a shown value per frontmatter value, for example `active = "actief"` (this applies to every field of the bar; each field needs its own label); the frontmatter stays the source and Fix renders the bar with these labels and values.

`[ai] wiki_prompt` and `event_prompt` set the text that **AI prompt** copies (and `bvault prompt <note>` prints); `task_prompt` is the text the AI button of a task in the cockpit copies, to pick the task up with an agent (`{note}` the task, `{wiki}` its dossier or "none (inbox)"; `{events}` is empty); `tasks_prompt` is the text the AI button of a group in the task cockpit copies, for one agent session to pick up all tasks of the group (`{tasks}`: one line per task with its absolute path and its dossier; the text must hold it, and `{note}`, `{wiki}` and `{events}` are empty there); `wikis_prompt` is the text **Process** at the dossiers in both cockpits copies, to process the unprocessed events of every dossier (`{wikis}`: one line per wiki with its absolute path and its number of events; the text must hold it, and only `{today}` is filled besides). Placeholders: `{note}`, `{wiki}`, `{events}` (one line per unprocessed event: absolute path and link), `{tasks}`, `{wikis}` and `{today}`. An event is unprocessed until its frontmatter has `wiki_status: processed`, and again when it changed after `wiki_processed_on`; `wiki_status: skip` leaves it out. Nothing is sent or run. The task AI button also sets an open task that is not yet in progress to in progress, with a bubble, and plans it for today when its plan date has passed or is empty; the group button plans every open task of the group whose plan date has passed for today and leaves the status and tasks without a plan date as they are.

Every key with its default is in [`examples/profile.toml`](../examples/profile.toml). The profile is versioned: an older engine refuses a newer profile instead of guessing. Set `engine = ">=2.0, <3"` to pin the Bubble Vault versions a vault expects; a script can check the same with `bvault version --require ">=2.0, <3"`.

The settings tab writes into the same file and keeps your comments and other keys. A reset button appears next to every value that differs from its default; a reset removes the key again. **Create with comments** writes the example profile when there is none yet. Task states and the project-meta maps `templates.project_meta_labels` and `templates.project_meta_values` are edited in the file itself.

<p align="center">
  <img src="images/settings-folders.png" alt="Bubble Vault settings: profile file, author, language and folder settings" width="49%">
  <img src="images/settings-rules.png" alt="Bubble Vault settings: each rule set to Off, Report or Fix" width="49%">
</p>
