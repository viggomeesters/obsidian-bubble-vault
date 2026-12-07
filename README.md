<p align="center">
  <img src="assets/hero.png" alt="Bubble Vault: a note with an Activity timeline of message bubbles, next to a sidebar with Fix, New bubble, New task and task status actions" width="100%">
</p>

<p align="center">
  <strong>Dossiers, event notes and Activity bubbles for Obsidian.</strong><br>
  One profile · one Rust rule engine · a sidebar of actions · a CLI for launchers
</p>

<p align="center">
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-a78bfa"></a>
  <img alt="Version 1.0.0" src="https://img.shields.io/badge/version-1.0.0-60a5fa">
  <img alt="Core: Rust and WASM" src="https://img.shields.io/badge/core-Rust%20%2B%20WASM-f97316">
</p>

---

> **Status: 1.0.** Sidebar, Add bubble, Note to bubbles, Quick note and Quick task, task actions, Move note, the checker with quick fixes, a settings tab for the profile and the `obsidian://` bridge all work. The plugin is waiting for review for the Community plugins list; until then, [install it by hand](#install).

## What it is

Bubble Vault is a way of keeping an Obsidian vault tidy and alive, packaged as one plugin plus a small command-line tool:

- **Dossiers.** Every ongoing topic is a folder with a wiki note of the same name (`dossiers/new-office/new-office.md`). No `README.md`, no `index.md`, no loose files.
- **Event notes.** Anything that happens on a date gets its own package, `20261202-call-with-supplier/20261202-call-with-supplier.md`, next to the dossier it belongs to.
- **Activity bubbles.** Every note ends with an `## Activity` section: a dated timeline of short messages, written by you, by a launcher hotkey or by an assistant.
- **Vault rules.** Empty folders, missing folder notes, mismatched event packages and other drift are found and, where it is safe, fixed with one click.

All of this is driven by one **profile** file, so your folder names, language, task states and rule strictness are yours to choose.

```markdown
## Activity

> [!activity-day|2026-12-02] Wednesday 2 December 2026

> [!activity-message|human] Alex
> Delivery moves to Friday.
> Keys at reception.
>
> *09:12 · Alex · Quick Note*
```

## Why

Notes rot in two ways: they pile up in the wrong place, and the story of what happened gets scattered over daily notes, chat logs and task apps. Bubble Vault keeps each topic in one place and gives every note a running log you can add to in a second, from Obsidian or from anywhere else on your machine.

## How it works

```text
            ┌──────────────── profile.toml ────────────────┐
            ▼                                              ▼
  Obsidian plugin (TypeScript)                    bvault CLI (Rust)
  sidebar · commands · checker view               launchers · scripts · agents
            │                                              │
            └──────────►  bubble-vault-core (Rust)  ◄──────┘
                          compiled to WASM for the plugin
                          snapshot in → findings / planned writes out
```

The core never touches the disk. It reads a snapshot and returns a **write set**: `Create`, `Replace { before, after }`, `Rename` or `DeleteEmptyFolder`. The plugin or the CLI applies it, and refuses when the file changed in the meantime. That makes every action previewable, safe to retry and identical in Obsidian and on the command line.

### Two routes for launchers

Quick capture has to work while you are in another app. The CLI therefore routes actions two ways:

| Route | Actions | How |
| --- | --- | --- |
| **A — headless** | Quick note, Quick task, checks, anything with `--note <path>` | Writes the file directly and atomically. Obsidian may be in the background or closed. |
| **B — active note** | Add bubble, Note to bubbles, task actions on the open note | Hands the action to the plugin through `obsidian://bubble-vault?do=…`, opened in the background, so the cursor and undo history stay intact. |

Any launcher that can run a shell command (Raycast, Alfred, Shortcuts, a hotkey daemon) can drive Bubble Vault.

## Actions

Every action has one id, used for the Obsidian command, the sidebar button, the CLI and the URI.

| Action | Id | What it does |
| --- | --- | --- |
| Quick note | `capture.note` | New event package in the inbox |
| Quick task | `capture.task` | Same, with a task status |
| Add bubble | `bubble.add` | Appends a bubble to Activity |
| Note to bubbles | `note.to-bubbles` | Moves loose paragraphs into bubbles |
| Task from selection | `task.from-selection` | Turns the selection into a task, with a link back |
| New task | `task.new` | Makes a task from typed text next to the wiki or event, with a bubble linking to it |
| Convert | `task.convert-to-task`, `task.convert-to-note` | Turns an event into a task (category, status) or a task back into a note (status, plan and deadline go, with their values in the log bubble) |
| Task status | `task.status <state>` | Sets the status and logs the change as a bubble |
| Plan / Today / Deadline | `task.plan`, `task.today`, `task.deadline` | Sets date fields |
| Wait | `task.wait` | Sets the waiting state and plans the task 3 workdays ahead (`tasks.waiting_workdays`) |
| Move note | `note.move` | Moves a package and updates links |
| Assign to dossier | `note.assign` | Moves an event or task into a dossier or contact wiki |
| AI prompt | `note.ai-prompt` | Copies a prompt to process the unprocessed events of a wiki, or one event, into the wiki |
| Check | `check.note`, `check.folder`, `check.vault` | Runs the rules in the checker panel |
| Check report | `report.folder`, `report.vault` | Runs the rules on a folder (and below it) or the whole vault and keeps the findings as a note in the inbox |

### Task views in Bases

Bubble Vault adds two view types to Bases. Add them to a base that filters your tasks (for example `type == "task"`):

```yaml
views:
  - type: bubble-vault-review
    name: Review
  - type: bubble-vault-agenda
    name: Agenda
```

**Review** lists the open tasks to check today: Incomplete (no dossier or no plan date), Overdue and Today. **Agenda** shows a month with the number of tasks per plan date; click a day to see its tasks. Every task has buttons for Today, Wait, Next workday, Monday, Pick a day, Status and, when it has no dossier, Assign to dossier.

## Code blocks

The plugin renders these empty code blocks in reading view and Live Preview. Folders, task states and labels come from the profile.

| Block | Where it renders | What it shows |
| --- | --- | --- |
| `wiki-toc` | A wiki folder note (`layer: wiki`, cssclass `vault-wiki-direct`), a guide in a `wiki/` folder (`vault-wiki-overview`) or `wiki/wiki.md` | A table of contents of the H2 headings, from four headings on |
| `vault-event-detail` | Any event | Wiki status, the event or task date and when it was processed |
| `vault-task-detail` | A task (`type: task`) | Status and plan date |
| `vault-task-summary` | A dossier folder note with cssclass `vault-dossier-dashboard` | Tasks below it, open and closed per state; `closed = true` in `[tasks] states` marks the closed ones |
| `vault-raw-summary` | `raw/raw.md` | Processed, unprocessed and broken sources below it |
| `vault-template-summary` | The folder note of `folders.templates`, or of `<system>/templates` | Agent, folder-note and other templates |
| `vault-inbox-summary` | The folder note of `folders.inbox` | Inbox packages, tasks and others |

## Profile

The profile lives at `<vault>/.bubble-vault/profile.toml`. Without it, sensible defaults apply. Change it in **Settings → Bubble Vault**, or write only the keys you want to change by hand:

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

`folders.templates` names a templates folder that every rule leaves alone. `[layers]` with `raw = "raw"` and `wiki = "wiki"` turns on a raw and a wiki layer per topic: each source sits in its own raw package `<topic>/raw/<slug>/<slug>.md`, and wiki notes link to that package note. Both are off by default. `bvault task stage <file> --project <topic>` puts a file in a new raw package (without a raw layer: a dated event package `<topic>/<YYYYMMDD>-<slug>/` with the file as its first bubble) whose folder note is a task with the next id from `tasks.id_pattern` (default `{code}-T{nn}`, with `{code}` from the topic note's `tasks.code_field`, default `code`, e.g. `HOUSE-T08`) and the file's origin in `source`. A file in the vault is moved, a file from outside is copied: a text file as is, any other file (a PDF, an image) checked by size and SHA-256 before and after. The id and `source` stay when the package moves; `bvault resolve <id>` finds it again. `bvault raw adopt <file> --into <topic>` (needs a raw layer) takes in a source the same way, with an id from `layers.raw_id_pattern` (default `{code}-R{nn}`) and an `adopted` date instead of a task; with `layers.adopt_bubble = true` the topic note gets a bubble `Adopted [[package]]` with the original path or URI as its source. The original stays byte for byte the same. A mail export (an `.eml` file with a `Message-ID`) becomes a mail package: the original, its attachments and a manifest (`[mail] manifest`, default `manifest.toml`) with the message id, the date with its offset, the subject and each file's size and SHA-256; adopting the same mail again changes nothing, and `bvault check` validates the manifests (rule `mail-manifest`).

The `[!info|project-meta]` bar of a project shows the fields of `templates.project_meta` with labels in the profile's language (with `locale = "nl"`: `client` → **Klant**, `project-code` → **Projectcode**, `owner` → **Eigenaar**, `end` → **Einde**; other fields get their name as label). `[templates.project_meta_labels]` sets your own label per field, and `[templates.project_meta_values]` a shown value per frontmatter value, for example `active = "actief"` (this applies to every field of the bar; each field needs its own label); the frontmatter stays the source and Fix renders the bar with these labels and values.

`[ai] wiki_prompt` and `event_prompt` set the text that **AI prompt** copies (and `bvault prompt <note>` prints). Placeholders: `{note}`, `{wiki}`, `{events}` (one line per unprocessed event: absolute path and link) and `{today}`. An event is unprocessed until its frontmatter has `processed: YYYY-MM-DD`; filter a base on an empty `processed` to see what is left. The plugin only copies the prompt: nothing is sent, run or started.

Every key with its default is in [`examples/profile.toml`](examples/profile.toml). The profile is versioned: an older engine refuses a newer profile instead of guessing. Set `engine = ">=2.0, <3"` to pin the Bubble Vault versions a vault expects; a script can check the same with `bvault version --require ">=2.0, <3"`.

The settings tab writes into the same file and keeps your comments and other keys. A reset button appears next to every value that differs from its default; a reset removes the key again. **Create with comments** writes the example profile when there is none yet. Task states and the project-meta maps `templates.project_meta_labels` and `templates.project_meta_values` are edited in the file itself.

<p align="center">
  <img src="docs/images/settings-folders.png" alt="Bubble Vault settings: profile file, author, language and folder settings" width="49%">
  <img src="docs/images/settings-rules.png" alt="Bubble Vault settings: each rule set to Off, Report or Fix" width="49%">
</p>

## Rules

| Rule | Finds | Quick fix |
| --- | --- | --- |
| `empty-folder` | folders with no notes or attachments | delete the folder |
| `folder-note-missing` | a dossier or event package without `<dir>/<dir>.md` | create the wiki or event note |
| `readme-instead-of-folder-note` | `README.md` or `index.md` as folder note | rename to `<dir>.md` |
| `event-package-mismatch` | `20261202-foo/20261201-bar.md` | rename the note |
| `name-case` | names that break the naming case | rename |
| `activity-not-last` | a section after `## Activity` | report only |
| `stray-file-in-area-root` | loose files in an area root | offer "move to inbox" |
| `folder-out-of-place` | a dossier or contact directly in the contacts folder | move it to `people/`, `companies/` or the dossiers |
| `bubble-malformed` | bubbles without footer, days out of order | rewrite; a line inside a bubble that lost its `> ` gets it back when the footer follows without a blank line |
| `link-style` | aliased (unless `links.aliases = "keep"`) or path-qualified wikilinks (navigation buttons keep their labels); Markdown links that point to nothing | rewrite (broken Markdown links: report only) |
| `shortcuts` | a folder note without the Back and Finder buttons, or with a wrong Back or Finder button (`layout.finder`: `absolute`, `relative-check` for a vault synced between hosts, or `off`) | rewrite the button callout |
| `wiki-blocks` | a wiki without the blocks in `layout.wiki_blocks` | insert them after the buttons |
| `event-frontmatter` | an event without `type`, `category`, `created`, `event_date`, `activity_contract` or the event classes in `cssclasses` (`[templates]`), or with a wiki class such as `folder-note` | add what is missing and drop the wiki classes; other fields stay |
| `event-source` | an event without `source` | empty event: its package folder; otherwise the source in the first bubble footer (such as `Note to Bubbles`) |
| `event-owner` | an event without an `[!event-owner]` block at the top, or whose block links another note than the wiki or inbox it is in | add the block under the buttons: the wiki or inbox the event is in and the status embed (`templates.event_status`, else `vault-event-status.base#Wiki status` when the vault has that Base); a stale link is pointed at that owner |
| `event-unassigned` | an event or task in the inbox, straight under an area root or at the vault root: it belongs to no dossier or contact wiki | none: Assign to dossier picks the owner |
| `event-legacy` | an event with parts of the old capture format: an empty `vault-event-detail` block next to the status embed, an `[!event-context]` that only repeats the title, a day header with the bare date, a `text` block that repeats the bubble's first line, or the keys `task-id`, `capture-id`, `capture` (and `name` when it repeats the title) | removes or rewrites those parts; the day header gets the long date in the profile's language |
| `wiki-frontmatter` | a wiki without `type` or the wiki classes in `cssclasses`, or with a `type` other than its category's template (`[[templates.wiki]]`); a `category` no template has, inside a template's folder where most other wikis have that template's category | add what is missing from the template; a wrong type or category is reported only |
| `wiki-bases-missing` | a wiki without its own `<slug>-events.base` or `<slug>-taken.base`, their embeds or their buttons (template `blocks`) | create the Bases and add the embeds and buttons; an existing Base stays |
| `wiki-locations-missing` | a wiki whose template has `locations` but no `[!navigation\|locations]` block | add the block |
| `wiki-toc-missing` | a wiki whose template has `toc` but no `wiki-toc` block | add the block |
| `wiki-base-views` | an embed or button `[[<slug>-events.base#View]]` naming a view its own Base lacks; with `bases_from` in the template, own Bases whose views differ from the reference wiki's | rename the anchor when one view matches loosely (case, spaces, hyphens); copy the differing reference Bases and fix only anchors to views the copy lacks, keeping labels; report only when an own view would be lost or the copy would keep the reference slug |
| `wiki-project-meta-missing` | a field of `templates.project_meta` in a wiki's frontmatter that no `[!info\|project-meta]` bar shows (template `project-meta`); when other wikis have bars, only fields one of them shows count | add it in the bar's style: a titled callout, a `**Label** value` part, or a new bar; values come from the frontmatter |
| `internal-link-in-locations` | a wikilink inside a `[!navigation|locations]` block | move it into the note as a bare link under Relations |
| `loose-activity-text` | text in the Activity section outside a bubble; in an event also text above it, or an event without Activity | wrap it into bubbles, as Note to Bubbles does |
| `project-meta-format` | a `[!info|project-meta]` bar that differs from its frontmatter fields (`templates.project_meta`, default `status` and `start`), has bullets or more than one line; manual text next to those fields is reported without a fix | render the bar from the frontmatter as `**Label** value` separated by ` · ` (missing fields left out; labels and values from the locale and `templates.project_meta_labels` / `project_meta_values`), or, when it holds manual text, put its parts on one line |
| `index-missing-child` | a navigation page without a link to a direct subfolder or note (off by default) | add a row to its `[!navigation]` tile block |
| `index-dead-link` | a navigation page linking to a note that does not exist (off by default) | remove the dead rows from the tile block |
| `index-orphan` | a wiki or navigation page no folder note links to (off by default; needs every note) | report only |
| `wiki-missing-child` | a wiki without a link to the folder note of a direct, undated subfolder (off by default; event packages are left to the Bases) | report only |
| `navigation-tile-style` | a CSS rule in an active snippet that styles one navigation tile (`a[data-href…]` under `.vault-dashboard`/`.vault-navigation`), on the page with the tile; rules for notes that no longer exist on the snippet | back up the snippet and remove only those rules |
| `raw-package` | with `[layers] raw`: a loose file in a raw folder, or a raw package without its folder note | move the file into its own package; create the folder note |
| `wiki-raw-link` | with `[layers]`: a wiki-layer note linking to a file inside a raw package | link to the package note |
| `schema-required` | with `[schema]`: a note a `[[schema.rules]]` entry matches (by `folder` and `match`) without one of its `required` fields, or with it empty | report only |
| `schema-value` | with `[schema]`: a value outside the rule's `values` (each list item checked), or a value that breaks its format in `[schema.formats]` (`date`, `month`, `bool`, `wikilink`; checked in every note) | report only |
| `schema-unique` | with `[schema]`: two notes a rule matches with the same value of a field in its `unique` list; the later path is reported | report only |

Each rule can be set to `off`, `report` or `fix` in the profile.

## The CLI

`bvault` is built from source. You need Rust 1.89 or newer.

```bash
cargo build --release
./target/release/bvault check --vault ~/Notes
./target/release/bvault fix --all --dry-run --vault ~/Notes
./target/release/bvault event path --date 2026-12-02 --title "Call with supplier" --parent dossiers/new-office
./target/release/bvault bubble --vault ~/Notes --note dossiers/new-office/new-office.md --text "Keys at reception."
./target/release/bvault capture note --vault ~/Notes --text "Call supplier about delivery"
echo "Renew passport" | ./target/release/bvault capture task --vault ~/Notes --stdin
```

`check` lists every finding with its id and exits with 1 when there are any (0 when clean, 2 on an error); `--paths <path>…` or `--folder <dir>` limit it to part of the vault, `--changed-since <rev>` to the files changed in git since that revision, and `--json` prints a versioned JSON report for scripts; `[auto]` marks the fixes that `fix --all` applies, `[fix]` the ones you apply one at a time with `bvault fix <id>`. A rename that changes links in other notes needs `--with-links`.

`capture` makes a new event package in the inbox, with the first line as title and the full text as the first bubble, and prints the new note's path. It never overwrites: a taken name gets `-2`, `-3` and so on. Ready-made launcher scripts for Raycast, Alfred, Shortcuts and plain shells are in [`docs/launchers.md`](docs/launchers.md).

`bvault move <folder> <target>` moves a whole folder into `<target>` when that is a folder, and otherwise renames it to `<target>`; a folder note is renamed along with its folder. `bvault package <note>` turns a loose note into `<slug>/<slug>.md`. Both rewrite every link to the moved files in the vault's notes, `.base` files (wikilinks, paths and filters such as `file.inFolder("…")`) and `.canvas` files (the `file` of each card), leave the rest of each note (its `id` included) as it is, and write like `bvault apply`: one transaction, refused when it would add findings unless you pass `--allow-findings`. `--dry-run` and `--json` work as for `apply`. Files in ignored folders (such as `archive`) keep their links and are listed as a warning; `--include-ignored` updates them too (also for `bvault move --note` and `bvault adopt plan`). `.obsidian` is never touched. While `move`, `package` and `assign` write, their plan sits in `.bubble-vault/move-recovery.json`; if a run stops halfway, `bvault move recover --vault <dir>` undoes the part that was applied (new files go aside, nothing is deleted).

To bring an existing vault in line with the profile, `bvault adopt plan --vault <dir> > plan.json` lists, as JSON, the folders it would rename to the profile's folders (`00-inbox` → `inbox`), the notes whose links change, and the conflicts it leaves alone (for example when both `20-daily` and `daily` exist). Nothing is written. `bvault adopt apply plan.json --vault <dir>` applies that plan in one transaction, only while the vault is unchanged since the plan, and keeps the undo in `.bubble-vault/adopt-recovery.json`; `bvault adopt recover --vault <dir>` undoes it.

Tools that write notes themselves can let `bvault` check and apply their changes: `bvault write-check` lists the findings a write set would add, and `bvault apply` writes it as one transaction that is undone completely when a step fails. `bvault fix --stdin --path <note>` cleans a note's text before it is saved. The JSON formats are in [`docs/cli-json.md`](docs/cli-json.md).

The plugin keeps an action log in `.bubble-vault/log.jsonl`: one JSON line per applied change set, Fix result (what was done, skipped and left to fix by hand) and error with its stack, moved to `log.1.jsonl` past about 1 MB. It holds paths and messages, never note text. `bvault log --vault <dir> [--lines <n>] [--action <name>] [--json]` prints the latest entries, so you (or an agent) can read what went wrong without the developer console.

Both write atomically and never outside the vault, also not through a symbolic link. `bubble` also refuses when the note changed while it was planning. Add `--dry-run` to print the result instead. Without `--at` they read the local clock on macOS and Linux; on Windows, pass `--at` for now.

## Install

Once the plugin is listed, install **Bubble Vault** from Settings → Community plugins. Until then, download `main.js`, `manifest.json` and `styles.css` from the [latest release](https://github.com/viggomeesters/obsidian-bubble-vault/releases/latest) into `<vault>/.obsidian/plugins/bubble-vault/`, reload Obsidian and enable the plugin.

### Build the plugin

To build it yourself, you need Rust 1.89+, the `wasm32-unknown-unknown` target, `wasm-bindgen-cli` 0.2.130 and Node 22.18+.

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130
cd plugin
npm install
npm run build          # Rust core to WebAssembly, type check, bundle main.js
npm test               # diff helper and the WebAssembly bindings
npm run install:vault -- ~/Notes
```

Then enable **Bubble Vault** under Settings → Community plugins. The sidebar opens from the ribbon icon or the command **Bubble Vault: Open sidebar**.

| Action | What it does |
| --- | --- |
| **Add bubble** | Appends a bubble to the Activity of the open note, with a day header when the day is new. In the sidebar, **New bubble** does this. |
| **Note to bubbles** | A command; in the sidebar, Fix does it as part of its round. Moves the loose paragraphs below the title and those typed inside the Activity section, or the selected ones, into bubbles. A list stays one bubble. Headings, callouts, code, tables, comments and embeds stay where they are; an image embed is loose content and moves with its paragraph. |
| **Quick note / Quick task** | Creates a new event note in the inbox, whatever note is open, and opens it. A task shows its status as a bubble too. |
| **Task status** | Changes the status of a task and logs it as a bubble, with an optional reason. |
| **Plan / Today / Deadline** | Sets or clears the plan date (`work_date`) or deadline (`due`) of a task and logs it as a bubble (`Plan: 2026-12-05 → 2026-12-07`). |
| **Task from selection** | Asks for a task name (the selection's first line is proposed), makes a task note next to the note with the selection in its first bubble, and replaces the selection with a link to the task. |
| **New task** | On a wiki or event: asks what needs doing, makes a task note in the same dossier with a link back, and adds a bubble here that links to the task. |
| **Quick bookmark** | Keeps a URL as a note in the inbox. The same URL anywhere in the vault (ignored folders and templates left out) opens that note instead. |
| **Move note** | Moves the note, or its whole package folder, to another folder. Obsidian updates the links. On an event or task it does Assign to dossier, so the sidebar shows only Assign there. |
| **Assign to dossier** | On an event or task: the same move into a dossier or contact wiki (or a new dossier), sets the task category for that wiki, puts the `[!event-owner]` block with the wiki below the buttons and adds the bubble "Assigned to [[wiki]]". `bvault assign <note> <owner> [--new]` does it from the command line. |
| **Fix** | Green ("In order") when the note has no checks, red while it has: `Fix (n)` or, when nothing can be fixed automatically, `n checks · see Details`. A click always runs a full round. |
| **Check: This folder / Whole vault** | Makes a check report note in the inbox: totals, then per rule every note with its message. The checker panel stays under the commands `check.*`. |

Launchers reach the open note through the CLI, which opens the link in the background:

```bash
bvault open bubble.add --vault ~/Notes --text "Keys at reception."
bvault open note.to-bubbles --vault ~/Notes --note dossiers/new-office/new-office.md
bvault open capture.task --vault ~/Notes --print   # only print the obsidian:// link
bvault task status done --vault ~/Notes --reason "Sent"   # the open note
bvault task deadline --vault ~/Notes --note inbox/20261202-roof/20261202-roof.md --date 2026-12-09
bvault task wait --vault ~/Notes --note inbox/20261202-roof/20261202-roof.md --reason "Asked the roofer"
bvault task plan --vault ~/Notes --note inbox/20261202-roof/20261202-roof.md --date next-monday
bvault task from-note --vault ~/Notes --note dossiers/house/house.md --lines 12-14 --title "Book the roofer"
bvault move --vault ~/Notes --note inbox/20261202-roof/20261202-roof.md --to dossiers/house
bvault task stage inbox/offer.pdf --vault ~/Notes --project dossiers/house --json
bvault raw adopt ~/Downloads/export.csv --vault ~/Notes --into dossiers/house --source https://example.com/export
bvault resolve HOUSE-T08 --vault ~/Notes
bvault prompt dossiers/house/house.md --vault ~/Notes
```

With `--note` the task commands and `move` edit the file directly, also when Obsidian is closed; `move` then updates the links itself. On an event or task, `move --note … --to <wiki>` goes into that dossier or contact wiki like Move note in the plugin (Back, Finder, owner links, task category and a "Moved from" bubble) and writes like `bvault apply`; a `--to` that is no such wiki is refused unless you pass `--plain`, which moves the package into that folder as it is (`--plain` only goes with `--note`). An event here is a dated package note (`<folder>/<slug>/<slug>.md`), as in the plugin; a loose note moves as it is. Without it they act on the note open in Obsidian.

The link is `obsidian://bubble-vault?vault=<name>&do=<action>&file=<path>&text=<text>`. Any app on your computer can open such a link, so the plugin only accepts the actions above and the checks. None of them deletes anything: they add bubbles, set task fields, create notes or move a note inside the vault.

## Roadmap

| Milestone | Delivers |
| --- | --- |
| **M0 foundation** | design, profile defaults, event package naming, bubble insertion, `empty-folder`, the first `bvault` commands |
| **M1 CLI capture** | `bvault capture note/task`, launcher examples |
| **M2 plugin shell** | WASM build, sidebar, commands, URI bridge, Add Bubble and Note to Bubbles in the editor, `styles.css` |
| **M3 checker** | all rules, checker view, quick fixes with preview, `bvault fix` |
| **M4 tasks** | Task from selection, status, plan, today, deadline, move |
| **M5 release** ← you are here | settings tab, docs and screenshots, version 1.0.0, Community plugins submission |

The full design, including open questions, is in [`docs/design.md`](docs/design.md).

## Privacy

No network access, no telemetry, no background scanning. Checks run when you ask. Fixes are previewed and only written when you apply them.

## Contributing

Issues and ideas are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first. Security issues go through [SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE)
