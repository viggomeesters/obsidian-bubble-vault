# Bubble Vault — design

This document is the contract the code is built against; change it in the same pull request as the behaviour. It was written at the start (milestone M0) and is kept current; the milestones in section 10 are all delivered (see the [roadmap](roadmap.md) and the [changelog](../CHANGELOG.md)).

## 1. Why

A vault that works well is built on a small set of habits. Every topic gets a folder with one wiki note. Every meeting, mail or thought becomes a dated event note next to it. Updates are added as timestamped bubbles in an Activity log at the bottom of the note. Tasks are notes with a status, and folders hold no clutter.

Those habits are usually spread across tools: a link checker here, a layout script there, launcher scripts for quick capture and CSS snippets for the look. Each tool has its own idea of the rules, and none of them lets you act on the note you are looking at.

Bubble Vault puts the habits in one place:

- **One profile** describes your vault's conventions. Every surface reads it.
- **One Rust engine** checks the rules and plans every write.
- **One Obsidian plugin** shows a sidebar of actions for the open note, a checker with quick fixes and the styling.
- **One CLI** (`bvault`) gives launchers such as Raycast, Alfred, Shortcuts or a hotkey daemon the same actions, including while Obsidian is in the background or closed.

## 2. Concepts

| Concept | Shape on disk | Notes |
| --- | --- | --- |
| **Area** | top-level folder (`inbox/`, `dossiers/`, `daily/`, `contacts/`, `system/`) | Names come from the profile. |
| **Dossier** | `dossiers/<slug>/<slug>.md` plus its children | The folder note is the dossier's **wiki**: navigation, summary and sections. |
| **Event note** | `<dossier>/<YYYYMMDD>-<slug>/<YYYYMMDD>-<slug>.md` | A dated package. Attachments live in the same folder. Always shows up in the dossier's Events base. `wiki_status: processed` with `wiki_processed_on: YYYY-MM-DD` in its frontmatter records that it was worked into the wiki (`bvault processed` writes both); the events Bases and the cockpit count what is left. |
| **Activity** | last `## Activity` section of a note | A day header callout followed by message bubbles, oldest first. |
| **Bubble** | an `activity-message` callout | Author, text and a footer with time, author and source. |
| **Daily note** | `<daily>/<YYYY-MM-DD>.md` | A loose file, not a package, so daily-note and calendar plugins keep finding it. It has an Activity timeline like an event, but no owner, wiki status or buttons, and the event rules skip it. Asked in the note itself (Fix, Note to bubbles), every section above Activity becomes one bubble on the day of the note, labelled with its heading path (text above the first heading: a bubble per paragraph); a check of a folder or the vault never does this. |
| **Task** | an event note with a `status` field | States and labels come from the profile. |
| **Capture** | a new event package in the inbox | Created by Quick Note or Quick Task, processed later. |
| **Templates** | the folder in `folders.templates` | Left out of every rule; it can still be read as a source. |
| **Layers** | `<topic>/<raw>/` and `<topic>/<wiki>/` (names from `[layers]`) | Optional. Each source in the raw layer is a **raw package** `<raw>/<slug>/<slug>.md` next to the files it keeps. Wiki notes link to the package note, not to its files. |

A bubble on disk:

```markdown
## Activity

> [!activity-day|2026-12-02] Wednesday 2 December 2026

> [!activity-message|human] Alex
> Called the supplier. Delivery moves to Friday.
>
> *14:05 · Alex · Add Bubble*
```

The callout type, the heading text and the day header language come from the profile. A note with Activity keeps it as the **last** section. Writers refuse to append when another section follows, rather than writing into the wrong place.

## 3. The profile

The profile is a TOML file at `<vault>/.bubble-vault/profile.toml`. The plugin and the CLI read the same file, through the same parser in the Rust core. Without the file, the built-in defaults below apply. The defaults are the conventions this project grew out of. You only write the keys you want to change.

```toml
version = 1
locale = "en"          # day headers: "en" or "nl"
author = "Me"          # name on human bubbles

[folders]
inbox = "inbox"
dossiers = "dossiers"
daily = "daily"
contacts = "contacts"
system = "system"
templates = ""                    # templates folder: left out of every rule; "" = none
ignore = ["archive", ".trash"]    # never checked, never written

[naming]
case = "kebab"                    # kebab | any
event_package = true              # YYYYMMDD-slug/YYYYMMDD-slug.md
folder_notes = true               # <dir>/<dir>.md instead of README/index
keep = ["HOME.md", "**/attachments"]  # names name-case leaves alone (globs, case-sensitive; a folder covers its contents)

[activity]
heading = "Activity"
day_callout = "activity-day"
message_callout = "activity-message"
timezone = ""                     # zone of day headers and footer times; "" = the writer's local time,
                                  # or "UTC", "+05:30", a POSIX rule such as "CET-1CEST,M3.5.0,M10.5.0/3"

[tasks]
field = "status"
states = [
  { id = "backlog",     label = "🟣 backlog" },
  { id = "todo",        label = "🔴 to-do" },
  { id = "in-progress", label = "🟠 in progress" },
  { id = "waiting",     label = "🔵 waiting" },
  { id = "done",        label = "🟢 done", closed = true },
  { id = "cancelled",   label = "⚫ cancelled", closed = true },
]
plan_field = "work_date"          # date set by Plan and Today
deadline_field = "due"            # date set by Deadline
waiting_state = "waiting"         # state id that Wait sets
waiting_days = 3                  # Wait plans the task this many days ahead (old name: waiting_workdays)
workdays = false                  # true: +1, +3 and Wait count Monday to Friday only
id_pattern = "{code}-T{nn}"       # id of `bvault task stage`; {code} from the project note
code_field = "code"               # key of the project note that holds {code}
hide_paths = []                   # folders whose tasks the task lists and the cockpit leave out
hide_fields = []                  # frontmatter values that hide a task: "key" or "key=value"

[tasks.create]                    # bvault task create; allowed values go in [schema]
id_pattern = ""                   # id of a new task, e.g. "T-{n}"; empty: no id
required = []                     # fields besides the title, e.g. ["kind", "done_when", "request|source"]
kind_field = "kind"               # frontmatter key for the kind of task
priority_field = "priority"       # frontmatter key for the priority
assignee_field = "assignee"       # frontmatter key for who does it
assignee_values = {}              # assignee -> frontmatter value, e.g. { claude = "ai" }; empty: as given

[capture]
task_state = "todo"               # state id a new Quick Task starts in
note_source = "Quick Note"        # source label on the first bubble
task_source = "Quick Task"
bookmark_source = "Quick Bookmark" # source label on a Quick Bookmark

[layers]                          # topics with a raw and a wiki layer; "" = off
raw = ""                          # e.g. "raw"
wiki = ""                         # e.g. "wiki"
raw_id_pattern = "{code}-R{nn}"   # id of `bvault raw adopt`
adopt_bubble = false              # adopting adds a bubble to the topic note

[mail]                            # `bvault raw adopt` of an .eml with a Message-ID
manifest = "manifest.toml"        # the manifest in the package (rule mail-manifest)
attachments = ""                  # subfolder for attachments; "" = next to the mail
inbox_code = "INBOX"              # {code} of a mail adopted into the inbox
message_id_field = "message_id"   # folder-note fields
date_field = "mail_date"
subject_field = "subject"

[ai]                              # what AI prompt copies; placeholders {note} {wiki} {events} {tasks} {wikis} {today}
# wiki_prompt = """
# Wiki: {wiki}
# Unprocessed events:
# {events}
# Process the unprocessed events under this dossier and add new information to this wiki. …
# """
# event_prompt = "Event: {note}\nWiki: {wiki}\n\nProcess this note … Mark it with `wiki_status: processed` and `wiki_processed_on: {today}`.\n"

[templates]                       # the shape of new notes; the checks require it
activity_contract = "provenance-v1"
event_cssclasses = ["vault-navigation", "vault-dashboard", "vault-event", "vault-event-v1-1", "vault-event-compact"]
note_category = "source"          # category of a new note event
task_category = "task"            # category of a new task (a wiki template may set its own)
# event_status = "vault-event-status.base#Wiki status"  # embed under the owner of an event; new captures need this key, checks and moves fall back to that view when the Base exists
wiki_cssclasses = ["folder-note", "vault-navigation", "vault-dashboard", "vault-wiki", "vault-wiki-direct", "vault-wiki-events"]
project_meta = ["status", "start"]  # frontmatter fields of the [!info|project-meta] bar
# [templates.project_meta_labels]   # field → label, before the built-in labels of the locale
# client = "Opdrachtgever"
# [templates.project_meta_values]   # frontmatter value → shown value
# active = "actief"
# [[templates.wiki]]: category, type, folder, frontmatter, blocks, task_category, bases_from (a reference wiki whose Bases and anchors new and fixed wikis copy; a new wiki also takes the titles of its events and tasks callouts) — one per category; a profile's own templates merge into the built-in ones by category (same category replaces it in place, a new one is added after them, so dossier stays the fallback)
# (dossier, project, person, organization; see examples/profile.toml)

[identity]                        # frontmatter fields that identify a note vault-wide
keys = []                         # e.g. ["mail_id", "url"]: --source-id and resolve --key

[links]
aliases = "drop"                  # link-style: drop | keep the label of [[slug|label]]

[schema]                          # the frontmatter contract; empty = no checks
# [schema.formats]                # checked wherever the field has a value
# created = "date"                # date (YYYY-MM-DD) | month (YYYY-MM) | bool | wikilink
# [[schema.rules]]                # one per kind of note
# folder = "contacts"             # optional: only notes in this folder or below it
# match = { type = "task" }       # optional: every field must equal its value
# required = ["category", "status"]
# values = { status = ["todo", "done"] }   # list items are checked one by one
# unique = ["id"]                 # no two matched notes share the value;
                                  # with no folder or match: across the whole vault
# exclude = ["**/extracted.md"]   # optional: vault-relative globs the rule leaves alone
# defaults = { category = "daily" }  # optional: the fix writes these for a missing required field

[rules]                           # off | report | fix
empty-folder = "fix"
folder-note-missing = "fix"
readme-instead-of-folder-note = "fix"
event-package-mismatch = "fix"
name-case = "report"
activity-not-last = "report"
stray-file-in-area-root = "report"
folder-out-of-place = "report"
bubble-malformed = "report"
link-style = "report"
```

The profile is checked on load: `folders.templates` must be a visible folder inside the vault that is not the inbox, dossiers, daily or contacts folder, and `layers.raw` and `layers.wiki` must be single folder names that differ. `tasks.id_pattern` and `layers.raw_id_pattern` need exactly one counter (`{n}`, `{nn}`, …; the number of `n`s is the minimum width) and may hold `{code}`, the value of `tasks.code_field` (default `code`) in the frontmatter of the topic's folder note (`raw_id_pattern` uses the same key); other characters are letters, digits, `-`, `_` and `.`. Files in the templates folder are never reported.

`links.aliases` sets what `link-style` does with the label of a wikilink: `drop` (the default) rewrites `[[slug|label]]` to `[[slug]]`; `keep` leaves labels alone and reports only an unneeded folder path, for a vault whose agreement uses labelled links such as `[[note#Part|Source]]`. Older `bvault` versions reject a profile that sets it.

`layout.finder` sets how the Finder button of a folder note (`> - [Finder](file://…)` in `[!navigation|shortcuts]`) is written and checked. `absolute` (the default) wants this host's vault folder followed by the note's folder, so a button written on another host is rewritten. `relative-check` is for a vault synced between hosts with different vault folders: only the part inside the vault is compared, and any absolute start (`/…`, `C:/…`, or none for a vault at `/`) without `.`, `..` or empty segments counts as the vault root. A missing button, a wrong folder, a `..` in the path or a path that does not end in the note's folder is still a finding, and the fix writes it with this host's vault folder; a move rewrites it as before. `off` writes no Finder buttons in new notes and leaves existing ones alone in the check.

Profiles are versioned. A newer engine reads older versions. An older engine refuses a newer version instead of guessing.

## 4. Actions

Every action has one id. The same id is used as the Obsidian command, the sidebar button, the CLI subcommand and the URI action.

| Action | Id | Needs the open note | Writes |
| --- | --- | --- | --- |
| Quick Note | `capture.note`, `capture note [--into <folder> \| --route auto] [--placed-by <name>]` | no | new event package in the inbox, or with its owner (see below) |
| Quick Task | `capture.task` | no | the same, with status `todo` and a status bubble |
| Quick Bookmark | `capture.bookmark`, `capture bookmark <url> [--title] [--into]` | no | new event package with `url` in its frontmatter and the URL as its first bubble; the same URL in the target folder gives that note instead |
| New event in dossier | `dossier.new-event` | the open dossier (or `--dossier`) | new event package next to the wiki |
| Add Bubble | `bubble.add` | yes | one bubble appended to Activity |
| Note to Bubbles | `note.to-bubbles` | yes | loose paragraphs moved into bubbles (one per paragraph, a list stays one bubble, all stamped now) |
| Task from Note | `task.from-selection` | yes (selection) | new task package; the selection becomes a link to it |
| Task status | `task.status <state>` | yes | `status` field plus a bubble recording the change and reason |
| Plan / Today / Deadline | `task.plan`, `task.today`, `task.deadline` | yes | date fields |
| Wait | `task.wait` | yes | `status` set to `tasks.waiting_state`, plan date `tasks.waiting_days` days ahead, both logged as bubbles |
| Move note | `note.move`, `move --note <note> --to <folder> [--plain]` | yes | package moved, links updated; an event or task goes into the wiki `--to` with a "Moved from" bubble (CLI: refused for a folder that is no wiki unless `--plain`) |
| Assign to dossier | `note.assign`, `assign <note> <owner> [--new]` | yes (CLI: the note) | event or task package moved into the wiki, owner and task category set, the `[!event-owner]` block below the buttons added or updated, an "Assigned to" bubble, links updated |
| Stage task | `task stage <file>` (CLI only) | no (`--project`) | new raw package with a task folder note; the file moved in or copied |
| Adopt source | `raw adopt <file>` (CLI only) | no (`--into`) | new raw package with `id`, `source`, `adopted`; a bubble on the topic note with `layers.adopt_bubble` |
| Resolve id | `resolve <id>` (CLI only) | no | none |
| Find | `find <question>` (CLI only) | no (`--scope`) | none; ranked notes with path, heading and quote, or `no_evidence` |
| AI prompt | `note.ai-prompt` (CLI: `prompt <note>`) | yes (a wiki or an event) | none; the prompt goes to the clipboard. In the plugin an open task gets the prompt to pick it up, and is then set in progress and planned for today, as in the cockpit |
| AI prompt for all dossiers | `vault.ai-prompt` (plugin only; the CLI lists the same events with `backlog`) | no | none; one prompt for every wiki with unprocessed events goes to the clipboard |
| Check | `check.note`, `check.folder`, `check.vault` | scope | none |
| Fix | `fix <finding>` / `fix --all` | scope | as planned by the rule |

The sidebar has one layout for every kind of note: the capture buttons, a card for the open note (kind and name, its dossier, the Fix state next to **New bubble**, **New event** or **New wiki**, and the AI button), the tiles **New task**, **Sub task** (Task from selection) and **To task** / **To note**, and, on a task, a **Task** section. A part that does not apply stays in its place, dimmed and never disabled: a click says why it does nothing. The dossier row names the dossier of an event or task and warns when it has none. The Task section shows done, the status, the plan date and the deadline, and **Start**, **Today**, **Plan** and **Wait**; these are the cockpit's buttons, drawn from the same code (`taskactions.ts`, with the rules for which button applies in `cockpitlogic.ts`), so each asks why and writes the same bubble. **Check** of the folder or the vault is in the footer. **Move note** and **Note to Bubbles** stay commands.

Task details, as built in M4:

- A note is a task when its frontmatter has `type: task`. The status is stored as the state's label (`"🟠 in progress"`); a label or an id is recognised when reading.
- Every status change adds a bubble `Status: 🔴 to-do → 🟠 in progress`, with the reason below it when one is given. A note without a status can get one; its bubble has no arrow. Choosing the status, plan date or deadline the task already has reconfirms it: a bubble `Status stays 🟠 in progress` or `Plan stays 2026-12-05` with the optional reason, and only an existing `updated` field changes. A changed plan date or deadline adds a bubble `Plan: 2026-12-05 → 2026-12-07` (no arrow when there was none), and a clear adds `Plan cleared (was 2026-12-05)`, each with the optional reason; the CLI's `task plan`, `task today` and `task deadline` with `--note` do the same.
- Wait sets the status to `tasks.waiting_state` (default `waiting`) and the plan date `tasks.waiting_days` (default 3, at most 260) days ahead. With `tasks.workdays = true` those days, and the +1 and +3 shifts, count Monday to Friday only, so Wait on Friday plans the next Wednesday. Without that state in the profile the task views leave the Wait button out. The task views need Obsidian 1.10 or later; on an older app the plugin loads without them. The CLI's `task plan --date` also takes `today`, `tomorrow`, `+N` (N days ahead, workdays with `tasks.workdays`), `next-workday`, `next-monday`, `weekend` (the next Saturday), `next-week` (7 days) and `wait` (the date Wait would set).
- The cockpit (`plugin/src/cockpit.ts`, view `bubble-vault-cockpit`) reads the metadata cache and writes only through the task actions above, so each button is logged like the command. Which tasks it shows is the core's `task::hidden` (hidden, ignored and templates folders, `tasks.hide_paths`, `tasks.hide_fields`), the same filter `bvault task list` applies. Its Events tab uses the core's `processed::pending` (an event whose `wiki_status` is not `processed` or `skip`, or whose `updated` is after `wiki_processed_on`, as the generated events Bases count it), batched as `pendingEvents`; the WASM call `taskHidden` takes a batch of `[path, frontmatter]` pairs so the profile is parsed once. Its grouping is in `plugin/src/cockpitlogic.ts`, without Obsidian, and tested in Node.
- Two Bases view types show the tasks a base filters. The base keeps its filters; the plugin hides closed states. **Review** (`bubble-vault-review`) groups the open tasks into Incomplete (no dossier, meaning the task is not inside a wiki, or no plan date), Overdue (plan date before today) and Today; a task planned later is left out. **Agenda** (`bubble-vault-agenda`) shows a month grid, Monday first, with the number of open tasks per plan date, the overdue and unplanned counts, and the tasks of the day that is clicked. Every task row has Today, Wait, Next workday, Monday, Pick a day, Status and, without a dossier, Assign to dossier; each writes through the same core actions and bubbles as the sidebar. Labels follow `locale`.
- The writer of a task bubble (`Speaker::of`) is a person when the name is the profile's `author` and an agent (`assistant`) for any other name given with `--author`. `capture task --placed-by <name>` writes the text in that name too, unless `--author` names the writer; a captured note keeps its human bubble. Without `--note` the plugin writes as the profile's author, so another `--author` is then refused.
- Create (CLI only: `task create`, core `task_create`) writes one complete task from `field: value` lines on stdin, through the same planner and template as Quick Task. Ids come from `tasks.create.id_pattern`, one after the highest `id` in any note of the vault (ignored folders included); the command reads and writes under an exclusive lock on the vault folder, so two creates on one machine never share a number. Required fields come from `tasks.create.required`, allowed values and formats from `[schema]`; every problem is reported in one go and nothing is written. The `request` becomes a human bubble of the profile's author (source `Request`), the description and the status are bubbles of `--author` (source `Task create`, `Task status`). The package name is cut at a whole word (at most 48 characters) and then drops small words at its end; the title stays whole.
- Create compares the new title with every task outside ignored and templates folders, closed ones included. Each title word weighs `ln((tasks + 1) / titles with that word)`; the score is the weight of the shared words against the lighter title, with at least two shared words (or the same single word). From 0.6 a task is probably the same and the create stops (exit 1) unless `--allow-similar` is given; from 0.4 it is only shown as related. An equal title is always probably the same. A `search` term at the start of a word in the title of an open task counts as probably the same; elsewhere in its title or text as related.
- Plan, Today and Deadline write `tasks.plan_field` (default `work_date`) and `tasks.deadline_field` (default `due`) as `YYYY-MM-DD`, or remove the field. They only work on a task. Besides that frontmatter line they add a bubble that logs the change (see above).
- Every new event (Quick Note, Quick Task, Add on a wiki, Task from Note) comes from one template in the core: frontmatter `type`, `category`, `created`, `event_date`, `captured`, `source`, `cssclasses` and `activity_contract` from `[templates]`, the title, the Back and Finder buttons, the `[!event-owner]` block (the inbox or wiki it is in, and the status embed of `templates.event_status`), then the Activity section. A task in a wiki whose template sets `task_category` gets that category (a dossier task: `dossier-task`). A new task's first bubble is followed by a status bubble `Status: 🔴 to-do` (source `Task status`), as the Status button writes it; a note has none. Quick Note and Quick Task always go in the inbox, whatever note is open; Assign to dossier gives them an owner. A new event passes every check.
- Placing a capture (CLI, core `capture::plan_placed` and `route`): `capture note|task --into <folder>` puts the event straight in an owner, a dossier or contact wiki folder with its folder note (the same owners Assign to dossier offers); any other folder is refused (exit 2). The `[!event-owner]` block gets the shortest unique link to that wiki, as Assign writes it. `--route auto` lets the core decide from the text alone, without I/O: an owner's names are its folder slug (hyphens as spaces), the wiki's first heading, and the frontmatter `name`, `aliases` and `route_keywords`; a group folder that holds other owners (such as `contacts/people`) is no routing target. A name counts only as whole words, compared without case and accents (`Café` is `cafe`, an apostrophe splits, so `Alex's` holds `alex`), with at least two letters or digits, and a one-word name at least three (so `ai` never routes on its own; names of several words are not affected); `anime` is no match in `animeren`. Before matching, URLs (`scheme://…` up to whitespace), mail addresses and inline code spans are cut from the text, and a name never matches across a cut; wikilinks stay. A wiki with `route: false` in its frontmatter is never routed to: when it is the one owner named, the capture stays in the inbox with that wiki as `suggested_owner` (`--into` still places it there). A name inside a longer name of another owner at the same place does not count (`garden` in `garden party`). Exactly one owner left routes the capture there; none or several keep it in the inbox with `route_reason` and, when there is one, `suggested_owner` (the owner with the most names in the text, then the longest name, the earliest, the folder; else the owner of the best `find` hit). Full-text ranking only suggests, it never routes: precision over recall. A task placed with an owner takes that wiki's task category (`dossier-task` under a `category: dossier` wiki), as Assign gives it. `--placed-by <name>` writes `placed_by` and `route_reason` (`--route auto` always writes `route_reason`) and adds an Activity bubble by that name with source `Capture route`: `Placed in [[owner]] by <name>: <reason>` (nl: `Geplaatst in [[owner]] door …`), with `(suggested: <folder>)` for an inbox capture. The write is one checked write set (the create must still be free), retried with the next suffix only when the name was taken meanwhile; any other failure is reported. Without these flags capture is as before.
- Quick Bookmark (core: `bookmark`) makes the same event with `url` (the URL as given, trimmed, with any user info such as `user:password@` dropped, so credentials are never stored) and the source `capture.bookmark_source` (default `Quick Bookmark`); the first bubble holds the URL. Without a title the note is named after the URL's host (no `www.`, user info or port) and percent-decoded path (control and invisible format characters are dropped and `[ ] < > | # ^` and backticks become spaces, so the H1 is plain text on one line), so `https://www.example.com/blog/post-1?a=1#top` becomes `example.com/blog/post-1` and the package `YYYYMMDD-example-com-blog-post-1`; a URL that leaves no slug gives `YYYYMMDD-bookmark`. A given title keeps its text but loses control characters and line breaks. Only `http://` and `https://` URLs with a host and without spaces are taken; `file:`, `javascript:`, `data:`, `vbscript:` and every other scheme are refused. A `\` ends the host as in browsers, so `https://good.example\@evil.example/x` is on `good.example`. Before planning, only the notes directly in the target folder (package notes and loose notes) are searched for a `url` that is the same; other folders are not searched, so the same URL may be bookmarked in another dossier. Same means: scheme and host compared without case, no user info, a default port (`:80` for http, `:443` for https) left out, an empty path the same as `/`, a trailing `/` after a path dropped, query and fragment counted. A match is returned and nothing is written. Nothing fetches the page; a title from the network may come later. The plugin puts a bookmark made from a wiki in that wiki; the CLI uses the inbox or `--into <folder>`.
- Every new wiki (**+ New wiki** on a navigation page) comes from the wiki template of its folder (`[[templates.wiki]]`; the first, dossier, is the fallback): `type`, `category`, the template's frontmatter (or `layout.add` lines when they match the folder), `templates.wiki_cssclasses`, the title, the Back and Finder buttons, the blocks of its template (`blocks`: its own `<slug>-events.base` and `<slug>-taken.base` with embeds and buttons, locations, contents, and for a project first a one-line `[!info|project-meta]` bar with the fields of `templates.project_meta` (default `status` and `start`) from the new wiki's frontmatter, as `**Status** active · **Start** 2026-12`, leaving out a field it lacks; labels come from `templates.project_meta_labels`, else the built-in labels of the locale (nl: `client` → Klant, `project-code` → Projectcode, `owner` → Eigenaar, `end` → Einde), else the field name, and values from `templates.project_meta_values` (the project template sets `start: {month}`, the month of creation as `YYYY-MM`; template frontmatter may use `{title}`, `{date}`, `{month}` and `{id}`); persons and organizations have no locations) and `layout.wiki_blocks`. The Bases are created with the note, and the navigation page of its folder gets a tile for it in its `[!navigation]` tile block (`navigation::add_tile`; never in the shortcuts). From a folder that is no wiki area (not the dossiers folder, a contacts group, a template or `layout.add` folder or a `layout.navigation` folder) it goes to `folders.dossiers`. A new wiki passes every check.
- Task from Note takes the selected lines (in the CLI `--lines a-b`, counted from 1). List markers, checkboxes and quote marks are dropped from the text. The plugin proposes the first line as the title in a dialog where it can be changed (the CLI takes `--title`). The new task package lands next to the source: beside its package folder for an event package, in the same folder otherwise. It is an event note from the template above, with `source_note: "[[source]]"`; its first bubble holds the text and `From [[source]]`. In the source the selected lines become one bare link `[[task]]`, keeping the quote and list marks of the first line (a checkbox is dropped), any callout header and blank lines after the text. A selection that touches the frontmatter or a bubble footer, or runs into a second callout, is refused. A task made in or from a wiki gets the wiki's `task_category`, in the plugin, the CLI and the `event-frontmatter` fix alike. Links use the shortest unique form.
- AI prompt builds a ready-made instruction from `[ai] wiki_prompt` or `event_prompt` and copies it; nothing runs an agent, calls a network or starts a process. On a wiki it lists the events that wait to be processed whose nearest wiki is this one, by the same rule as the cockpit's Events and the events Bases (`processed::pending`: `wiki_status` is not `processed` or `skip`, or the note changed after `wiki_processed_on`), leaving out open tasks as the cockpit does, as absolute paths with their links; on an event it covers that event and the nearest wiki above it. The prompt for all dossiers (`wikis_prompt`) lists, by the same rule, each wiki below `folders.dossiers` with events that wait, as an absolute path with their number; contacts keep their own prompt. Placeholders: `{note}`, `{wiki}`, `{events}`, `{tasks}`, `{wikis}`, `{today}`; other `{name}`s are refused when the profile loads. With nothing unprocessed, or an event without a wiki above it, no prompt is built and a notice says why. The toast reads "Prompt copied (n events)" ("Prompt gekopieerd (n events)" with `locale = "nl"`).
- Stage task puts a file in a new raw package `<topic>/<raw>/<slug>/<slug>.md`, or, when the profile has no `[layers] raw`, in a dated event package in the topic itself, `<topic>/<YYYYMMDD>-<slug>/<YYYYMMDD>-<slug>.md` (the date of the staging), whose note gets the event fields and holds the link to the file as its first bubble. `{code}` in the id comes from the `tasks.code_field` key (default `code`) of the topic's folder note. The folder note gets `id` (the next free one from `tasks.id_pattern`, counted over every note in the vault, ignored folders included), `type: task`, the status of `capture.task_state`, `source` (the file's vault path, its absolute path when it came from outside, or `--source`) and `created`. A file in the vault is moved and its links are updated; a file from outside is copied byte for byte: a text file as a new note or attachment, any other file with a `copy` change that checks its size and SHA-256 before and after (see `docs/cli-json.md`). A note keeps its text as `<slug>-original.md`. The write set is checked like `bvault apply` before anything is written. `id` and `source` are never rewritten, so a moved package keeps both and `resolve` finds it, also after `bvault move <folder> <target>` (`move_note::plan_folder_move`).
- Adopt source works like Stage task, with an id from `layers.raw_id_pattern` and a folder note holding only `id`, `source` and `adopted`. With `layers.adopt_bubble` the topic's folder note gets a bubble `Adopted [[package]]` (`Opgenomen: [[package]]` with `locale = "nl"`) whose source is the original path or `--source` URI. The original is moved or copied unchanged, byte for byte; a binary file from outside the vault is copied with a verified `copy` change and stays where it was.
- Adopt source of a mail export (an `.eml` file with a `Message-ID` header; `--plain` adopts it as a plain file) also puts the attachments in the package (in `mail.attachments` when set), decoded from base64 or quoted-printable, and writes a manifest named `mail.manifest`. Attachment names are made safe: only the last path part, no control or invisible format characters (such as U+202E), `[ ] # ^ |` and characters Windows refuses become `_`, no leading dot or trailing dots and spaces, reserved Windows device names (`CON`, `NUL`, `COM1` …) get a `_` in front, and equal names get `-2`, `-3` …. A Markdown attachment (`.md`, `.markdown`) is stored with an extra `.txt` (`notes.md.txt`), so the sender's frontmatter never becomes a note in the vault. A mail with more than 1000 attachments is refused. The folder note gets the message id, the date with its offset and the subject under the `mail.*_field` names, and links to each attachment and the manifest. Adopted into the inbox (`--into` the `folders.inbox` folder), a topic without a `tasks.code_field` value, the id uses `mail.inbox_code` as `{code}`. Adopting the same message id with the same bytes again changes nothing (`"unchanged": true`); the same message id with other bytes is refused. The manifest is TOML:

  ```toml
  schema = "bubble-vault.mail-manifest.v1"
  message_id = "<id@example.test>"
  date = "2026-11-30T14:05:00+01:00"   # the Date header with its offset
  subject = "Offer"
  [[files]]                            # exactly one original, then the attachments
  name = "offer.eml"                   # path inside the package
  role = "original"                    # original | attachment
  size = 2048
  sha256 = "…"                         # 64 lowercase hex characters
  ```

  The core reads and validates it (`mail::read_manifest`, `mail::validate`) as a library for other tools.
- Move note on an event or task moves its package into another dossier or contact wiki (`move_note::plan_owner_move`): the list holds every owner wiki except the current one, under **+ New dossier…**. The note's own edit (Back, Finder, frontmatter links that point at the old wiki, an automatic task `category`, a "Moved from [[old]] to [[new]]" bubble) is one replace at its old path, followed by the renames; a taken name gets `-2`, `-3` …. Bases select by folder, so the move itself puts the note in the new wiki's Bases; no new frontmatter key is added.
- Move note moves a package note or folder note together with its folder; any other note moves alone. It refuses a target with `..`, a hidden or ignored folder, the folder it is already in, a folder inside itself and a name that is taken. The plugin moves through Obsidian, so its own link-update setting applies; the CLI always updates links.

### Bubble provenance

A bubble records when its source happened, not when it was written down. `bvault bubble --at` takes a wall time (`2026-12-02T09:00`, already in the profile's zone) or an instant with `Z` or an offset (`2026-12-02T08:00Z`, `2026-12-02T09:00+01:00`). The core converts an instant to `[activity] timezone`, so the day header and the footer time always come from the same zone, also when the conversion crosses midnight. The core has no zone database: `timezone` is empty (local time, which the CLI asks the system for), `UTC`, a fixed offset or a POSIX TZ rule; IANA names such as `Europe/Amsterdam` are refused with a hint to write the rule. Mind the POSIX sign: it counts west of UTC, so `UTC+1` and `CET-1` mean UTC−1 and UTC+1; the plain `+01:00` form uses the usual ISO sign. The text of a bubble may not contain a line that starts with `%%invocation:`. The plugin passes its own local time with an offset.

When the source has no time, `--at unknown` (today) or a bare date (`--at 2026-11-30`) writes `—` in the footer instead of a time: `> *— · author · source*`. The file, commit or import time is never filled in. Only `bubble` takes it; commands that need a time of day refuse it. Bubbles that Fix and Note to Bubbles make from text in a note always have a time, also under an earlier day: a section of a daily note the time its first line starts with, every other bubble the time of the run.

`--invocation <id>` (1–128 characters of `A-Z a-z 0-9 . _ : -`) makes a repeat safe. The bubble gets a hidden line `> %%invocation: <id>%%` above its footer. A second call with the same id and the same text, author and source adds nothing (`applied: false`, empty `changes`); with other content it is refused (exit 2). Existing footers are never rewritten.

## 5. Two routes for launchers

Actions fall into two groups, and the CLI routes them differently.

**Route A — headless.** `capture.note`, `capture.task`, `dossier.new-event --dossier <path>`, `check.*` and any action called with an explicit `--note <path>`. The CLI plans the write in the core, then applies it to disk atomically (temporary file plus rename, with the expected previous content checked). Obsidian may be in the background or closed; it picks the file up through its own file watcher. This is the route for hotkeys that must work while you are in another app.

**Route B — active note.** `bubble.add`, `note.to-bubbles`, `task.*` and `note.move` without `--note`. These depend on what is open and selected in Obsidian. The CLI hands the action to the plugin through the URI `obsidian://bubble-vault?do=<id>&...`, opened in the background (`open -g` on macOS), so Obsidian does not steal focus. The plugin runs the action inside the editor: the cursor stays put, undo works and nothing races the editor's own save. If Obsidian is not running, macOS starts it in the background and the plugin runs the action once loaded; `--note <path>` names the note explicitly. The parameter is `do`, not `action`: Obsidian fills `action` with the handler name itself.

```text
 launcher hotkey ──► bvault <action> ──┬─ Route A ─► core plans WriteSet ─► atomic write to disk
                                       │
                                       └─ Route B ─► obsidian://bubble-vault?do=… (background)
                                                        └─► plugin ─► core (WASM) plans ─► editor applies
 sidebar / command palette ──────────────────────────────► plugin ─► core (WASM) plans ─► editor/vault applies
```

M2 confirmed that `open -g` keeps Obsidian in the background on macOS. `bvault open <action>` builds the link (`--print` shows it without opening). When the note is open in a source or live-preview editor, the plugin applies the change there as one minimal edit; otherwise it rewrites the file through `vault.process`. The fallback for other platforms is the system URL opener (`xdg-open`, `explorer.exe`).

## 6. Rules and quick fixes

Every rule produces **findings**. A finding has a rule id, a path, an optional line, a message and, when the rule can fix it, a planned **WriteSet**. Nothing is written until you apply the fix.

- **Id.** `rule:path` or `rule:path:line`, for example `name-case:dossiers/Plan-B`. `bvault fix <id>` and the checker view use it.
- **Mode.** Each rule is `off`, `report` or `fix` in `[rules]` of the profile. `off` hides the rule. In `report` the fix is still offered, one finding at a time. In `fix` the finding is **automatic**: `bvault fix --all` and "Fix all automatic" apply it. Defaults: `fix` for `empty-folder`, `folder-note-missing`, `readme-instead-of-folder-note` and `event-package-mismatch`, `report` for the rest.
- **Applying.** Every fix is planned again from the current vault just before it runs, and stops at the first change that no longer fits (a target that exists, a note that changed, a folder that is no longer empty). `fix --all` plans after every fix, so one fix can make room for the next.
- **Links.** In Obsidian, renames go through Obsidian's file manager, so links follow its "Automatically update internal links" setting. The CLI plans the link edits itself and refuses a rename that changes links in other notes unless `--with-links` is given. It resolves links like Obsidian (case-insensitive, `.md` optional, partial paths), updates links to every moved file including attachments, writes a full path where the short form would become ambiguous, and leaves links it cannot resolve alone. Markdown links in notes (`[x](a/b.md)`, `![x](<a b.png>)`, `[x](a%20b.md#H)`) are updated too and keep their form: relative to the note, from the vault root or by name, with angle brackets or `%20` as before. A relative link in a note that moves itself is rewritten from the new place. External URLs (anything with a `:` scheme) and `#heading` links are left alone. `bvault move`, `package` and `adopt` also rewrite `.base` files (wikilinks and quoted paths such as `file.inFolder("…")`) and `.canvas` files (wikilinks and `file` fields) through `links::plan_scope_updates`. Files in ignored folders keep their links and are listed as a warning, unless `--include-ignored` is given; `.obsidian` is never read. Before writing, the CLI checks the whole plan against the disk, so a stale plan writes nothing.
- **Deleting.** Obsidian moves an empty folder to the trash. The CLI deletes it only when it still holds nothing but empty folders and system files.

| Rule | Finds | Quick fix |
| --- | --- | --- |
| `empty-folder` | a folder with no notes or attachments (system files such as `.DS_Store` do not count) | delete the folder |
| `folder-note-missing` | a used event package or top-level dossier folder without `<dir>/<dir>.md` | create `<dir>.md` the way Bubble Vault makes it there: an event package gets the event frontmatter (dates from its name, the package as `source`), title and navigation; a dossier the wiki template with its Bases; anything else a title |
| `readme-instead-of-folder-note` | `README.md` or `index.md` as folder note | rename to `<dir>.md` |
| `event-package-mismatch` | `20261202-foo/20261201-bar.md` | rename the only note to match its folder; report when there are several |
| `name-case` | names that break the naming case; agent files (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`), `__pycache__`, `node_modules` and `naming.keep` paths excepted | rename (report only by default) |
| `activity-not-last` | a section after `## Activity` | move that part, unchanged, above Activity; in an event its `#` and `##` sections become bubbles where they stand, below the bubbles there, each opening with its heading in bold (a `##` below a `#` with both: `**Review · Q1**`; a heading without text keeps its title), unless Activity has no day yet or the part holds a `##` section of `activity.event_sections` that is not below a `#`, or a heading that a note links to or that has a block id; report when it holds an open code fence or comment, another Activity heading or, in an event, a `#` heading that cannot become a bubble |
| `stray-file-in-area-root` | loose files directly in the inbox, dossiers or contacts root | move a note into its own inbox event package |
| `folder-out-of-place` | a folder directly in the contacts root that is not `people` or `companies` | move it to its contact group (from `contact_kind`) or to the dossiers |
| `bubble-malformed` | a bubble without footer or day header, an invalid or out-of-order day, callouts without a blank line between them | insert the missing blank lines; report the rest |
| `link-style` | aliased (unless `links.aliases = "keep"`) or path-qualified wikilinks where the profile wants bare `[[slug]]`; Markdown links to notes or attachments that point to nothing (one finding per note, without a line) | rewrite the link; broken Markdown links have no fix |
| `event-frontmatter` | an event without `type`, `category`, `created`, `event_date` (tasks too), `activity_contract` or one of `templates.event_cssclasses`, or with a class of `templates.wiki_cssclasses` that is no event class (`folder-note`): a dated package is no folder note, tasks included | add what is missing from the template and the date in the name and drop the wiki classes; other fields and classes stay |
| `event-source` | an event without `source` | an event with an empty body (title and navigation only): `source` is its package folder; otherwise report only |
| `event-owner` | an event without an `[!event-owner]` block at the top, or whose block links another note than the wiki or inbox it is in | add the block under the buttons: the wiki or inbox the event is in and the status embed (`templates.event_status`, else `vault-event-status.base#Wiki status` when the vault has that Base); a stale link is pointed at that owner |
| `event-unassigned` | an event or task in the inbox, straight under an area root or at the vault root: it belongs to no dossier or contact wiki | none: Assign to dossier picks the owner |
| `event-legacy` | an event with parts of the old capture format: an empty `vault-event-detail` block next to the status embed, an `[!event-context]` that only repeats the title, a day header with the bare date, a `text` block that repeats the bubble's first line, or the keys `task-id`, `capture-id`, `capture` (and `name` when it repeats the title). Also the traces of an older vault tool: the keys `legacy_source_anchors`, `request_sha256`, `uitvoerder` (not in a task when `[tasks.create]` names it as a field) and `history`; a `source_path` into the vault that no longer exists (with `source_observed_sha256`; not when the note names `source_vault` or `source_archive`); `<!-- viggobsidian:… -->` comment lines in bubbles; a `[Vorige versie](_source-assets/….md.txt)` line (the file stays); and `### Bijdrage` blocks above Activity, or any other `###` block there whose first line is such a byline (`### Status · 🟠 in progress · 26 Oct 2026` with `` `12:26 · Codex · vault-task` ``). Dated packages in the system folder are checked too, and other notes inside an event package lose their dead keys, comments and previous-version links (their `source_path` stays). | removes or rewrites those parts; the day header gets the long date in the profile's language; each such block becomes a bubble in Activity with the time, author and source of its byline, dated from that line, the heading's own date, the nearest dated heading above it, or `created`; another heading opens the bubble in bold, without its date |
| `wiki-frontmatter` | a wiki without `type` or one of `templates.wiki_cssclasses`, or with a `type` other than the template of its `category`; a `category` no template has, in a wiki inside (not the folder note of) a template's non-empty folder where more than half of the other wikis have that template's category | add what is missing from the wiki's template; other fields and classes stay; a wrong type or category is reported only |
| `wiki-bases-missing` | a wiki without its own `<slug>-events.base` or `<slug>-taken.base`, their embeds or their buttons, when its template lists `events` or `tasks` | create the Bases from the template and insert the embeds in template order and the buttons in the shortcuts callout; an existing Base is never replaced |
| `wiki-locations-missing` | a wiki whose template lists `locations` without a `[!navigation\|locations]` block | insert the block in template order |
| `wiki-toc-missing` | a wiki whose template lists `toc` without a `wiki-toc` block | insert the block in template order |
| `wiki-base-views` | a `![[<slug>-events.base#View]]` or `[[<slug>-taken.base#View\|…]]` naming a view its own Base lacks (only Bases in the snapshot's `bases`); with `bases_from`, an own Base whose view names differ from the reference wiki's copy (one finding per wiki); a Base whose `views:` list cannot be read is unknown and gets no finding | rename the anchor when exactly one view matches after lowercasing and dropping spaces and hyphens, else report only; with `bases_from`, one write set replaces the differing Bases with the reference copies (its folder and slug replaced by the wiki's, also as a quoted bare slug) and sets only the anchors that name a view the copy lacks to the reference wiki's views, keeping labels and valid anchors; report only when a Base has a view the reference lacks (after lowercasing and dropping spaces and hyphens) or when the reference slug would remain in the copy |
| `wiki-project-meta-missing` | a wiki whose template lists `project-meta` and whose frontmatter holds a `templates.project_meta` field no project-meta bar shows; when other wikis in the snapshot have a project-meta bar, only fields at least one of them shows (the house design; wikis outside `notes` count through the snapshot's `peers`, which the plugin fills for a note or folder check holding a wiki with every other wiki reduced by `peerText` to its `category` and project-meta bars, cached per mtime, so the result equals the vault check; no rule reports on peers) | titled bars get a new `[!info\|project-meta] Label` callout after the last one; a one-line bar with hand-written parts gets `**Label** value` appended (a bar rendered wholly from the frontmatter is left to `project-meta-format`); no bar: insert it in template order; values are never invented |
| `internal-link-in-locations` | a wikilink inside a `[!navigation|locations]` block | move it into the note as a bare link under Relations |
| `event-sections` | a `##` section above Activity in an event that `activity.event_sections` (default `["Context"]`) does not list | turn each into a bubble of the profile author with the time of the run, the heading in bold, on the note's date (`event_date`, else `created`, else the name): on top of that day, or as a new day before the first later day; a linked section gets a block id and links to it (wikilink, embed, markdown link, outside code) move to `#^id`; a report, with the reason, when the note has no date, Activity is not last, a note links to a heading through an alias or to a linked `###` in it, two headings share a linked name, the note holds a comment over more than one line, or a section holds a bubble, day header, bare `[!` line or a `#`/`##` or setext heading |
| `loose-activity-text` | text in the Activity section outside a bubble; in an event also loose text between the title and Activity (or in an event without an Activity section) | wrap it into bubbles, as Note to Bubbles does |
| `project-meta-format` | a `[!info|project-meta]` bar that differs from its frontmatter fields (`templates.project_meta`, default `status` and `start`), has bullets or more than one line; manual text next to those fields is reported without a fix | render the bar from the frontmatter as `**Label** value` separated by ` · ` (missing fields left out; labels and values from the locale and `templates.project_meta_labels` / `project_meta_values`), or, when it holds manual text, put its parts on one line |
| `index-missing-child` | a navigation page without a link to a direct subfolder or note (off by default) | add a row to its `[!navigation]` tile block |
| `index-dead-link` | a navigation page linking to a note that does not exist (off by default) | remove the dead rows from the tile block |
| `index-orphan` | a wiki or navigation page no folder note links to (off by default; needs every note) | report only |
| `wiki-missing-child` | a wiki without a link to the folder note of a direct, undated subfolder (off by default; event packages are left to the Bases) | report only |
| `navigation-content` | an Activity section or other content on a navigation page: the home note (`layout.home`), an area-root folder note or a `layout.navigation` folder note; a page with `layer: wiki` keeps its text | each bubble moves verbatim, with its day header, into its own event package in the inbox (date, time and source from its day header and footer) and the section leaves the page; text outside dated bubbles and other content: report only |
| `navigation-tile-style` | a CSS rule in an active snippet that styles one navigation tile (`a[data-href…]` under `.vault-dashboard`/`.vault-navigation`), on the page with the tile; rules for notes that no longer exist on the snippet | back up the snippet and remove only those rules |
| `raw-package` | with `[layers] raw` set: a loose file directly in a raw folder, or a raw package without its folder note | move the file into its own package with a folder note; create the missing folder note |
| `wiki-raw-link` | with `[layers]` set: a note in a wiki layer that links to a file inside a raw package (embeds are left alone) | link to the package note instead |
| `mail-manifest` | with `[layers] raw` set: a mail manifest (`mail.manifest` in a raw package that declares `schema = "bubble-vault.mail-manifest.v1"` or whose folder note has `mail.message_id_field`; other `manifest.toml` files are left alone) with a wrong shape, or a listed file that is missing or whose size or SHA-256 differs. Checked by `bvault check` only, since it reads every file's bytes | report only |
| `schema-required` | with `[schema]`: a note a `[[schema.rules]]` entry matches (by `folder`, `match` and not `exclude`) without one of its `required` fields, or with it empty; a field several rules require is reported once | writes the rule's `defaults` value for a missing field (with a frontmatter block when there is none); an empty value present, or no default, stays a report |
| `schema-value` | with `[schema]`: a value outside the rule's `values` (each list item checked), or a value that breaks its format in `[schema.formats]` (`date`, `month`, `bool`, `wikilink`; checked in every note) | report only |
| `schema-unique` | with `[schema]`: two notes a rule matches with the same value of a field in its `unique` list; the later path is reported | report only |

## 7. Architecture

```text
crates/bubble-vault-core   pure Rust: profile, rules, planners. Snapshot in, Findings/WriteSet out. No I/O.
crates/bubble-vault-fs     library: read a vault into a Snapshot, check and apply a WriteSet on disk.
                           Other Rust tools use the engine through this crate and the core.
crates/bvault              CLI on top of bubble-vault-fs: Route A and Route B dispatch.
crates/bubble-vault-wasm   wasm-bindgen wrapper around the core for the plugin.
plugin/                    TypeScript Obsidian plugin: sidebar view, commands, URI handler,
                           editor adapter and styles.css (M2); checker view and settings follow.
                           The WebAssembly is inlined into main.js, so the plugin is three files.
```

**WriteSet.** Every change is planned as a list of `Create`, `Replace { before, after }`, `Rename` and `DeleteEmptyFolder`. The applier checks `before` against the current content and refuses on drift. The same plan can be shown as a preview, applied by the CLI or applied by the plugin. Replaying an applied `Replace` is a no-op: when the file already holds `after`, the applier reports success instead of writing twice.

**Plugin API.** Other plugins write events through `plugin.api` ([plugin-api.md](plugin-api.md)): the core's `api::plan_event` and `activity::add_bubble`, applied and logged like the plugin's own actions. Its version is separate from the plugin's and follows semver.

**Why Rust and WASM.** The rules run in three places: the plugin, the CLI for launchers and coding agents that maintain the vault. One implementation compiled to native and to WASM keeps them from drifting apart.

**Privacy.** No network, no telemetry and no background scanning. Checks run when you ask for them.

## 8. Styling

`styles.css` ships with the plugin and styles everything the plugin creates: the navigation row on a wiki, event headers, Activity day headers and bubbles, the compact project-meta bar, the navigation tiles (each tile of a plain `[!navigation]` block gets the `layout.navigation_tile_icon` icon and one tile style), and the checker view. Classes are prefixed `bv-`, and callout styles key on the callout types from the profile. Colours use Obsidian theme variables, with overrides exposed through Style Settings when that plugin is installed. A vault that used separate CSS snippets for this can drop them.

## 9. Migration from predecessor tools

This project replaces a set of tools built around the same habits: a read-only link-style checker plugin, a layout CLI, launcher writer scripts and CSS snippets.

| Predecessor | Becomes |
| --- | --- |
| link-style checker plugin | rule `link-style` inside the checker |
| layout CLI | `bvault check` |
| launcher writer subcommands (`capture`, `bubble`, `task-active …`, `format-bubbles`, `move`) | `bvault` actions with the same ids as the plugin |
| CSS snippets | the plugin's `styles.css` |

Migration is gradual. A launcher entry moves to `bvault` once that action reaches parity, verified on a copy of a real vault. The predecessors are retired after that.

## 10. Roadmap

| Milestone | Delivers |
| --- | --- |
| **M0 foundation** | this design, the README, the repository, the core skeleton (profile defaults, event package naming, bubble rendering and insertion, `empty-folder`), and the first CLI commands including `bvault bubble --note` with atomic, drift-checked apply |
| **M1 CLI capture** | `bvault capture note/task` (atomic create, numbered suffix on a taken name, `--stdin`), launcher examples in `examples/launchers/` and `docs/launchers.md` |
| **M2 plugin shell** | WASM build, sidebar view, commands, URI bridge (Route B), Add Bubble and Note to Bubbles in the editor, `styles.css` |
| **M3 checker** | all rules in section 6, checker view, quick fixes with preview, `bvault fix` with `--with-links` |
| **M4 tasks** | `type: task` detection, status with a change bubble, plan/today/deadline fields, Task from Note, Move note with link updates; CLI `bvault task …` and `bvault move`, plugin commands, sidebar Task section and URI actions |
| **M5 release** | settings tab for the profile (comment-preserving writes through `toml_edit`, reset per key, inline validation), documentation and screenshots, version 1.0.0 with `versions.json` and `RELEASING.md`, Obsidian Community submission |

## 11. Open questions

These questions were written before the first release and are kept as a record; where one has been settled, the [changelog](../CHANGELOG.md) says how.

1. **Task registry.** Should a task be file-only (frontmatter is the truth) or also registered in an index for fast queries? The proposal is file-only, with Obsidian Bases for views.
2. **Several vaults.** Should the CLI choose the vault through `--vault`, an environment variable or a small config listing named vaults? The proposal is all three, in that order.
3. **Mobile.** Plugin actions can work on mobile, but the CLI and the launcher routes are desktop only. Is that acceptable for a first release?
4. **Day header language.** Does the first release need locales other than `en` and `nl`?
