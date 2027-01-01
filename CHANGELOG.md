# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [2.26.0] - 2027-01-01

### Added

- `bvault task create` makes a complete task in one command from a compact text on stdin: title, dossier, kind, priority, assignee, plan date, deadline with its reason, dependencies, "done when", the user's literal words and a free description. It gives the next id, lists every problem with the input at once, and first compares the task with every task outside ignored folders, closed ones included; with a probable duplicate it writes nothing until `--allow-similar` is given. The new profile block `[tasks.create]` sets the id pattern, the required fields and the frontmatter keys; an older Bubble Vault refuses a profile with that block, so update every device first (#405).
- `--help` works after every `bvault` command (#405).

### Changed

- `--author <name>` on a task command without `--note` is refused when it is not the profile's author: the plugin would write the bubble in the author's name (#405).

### Fixed

- A task command with `--author <agent>` records the agent as an agent instead of as a person, also for the reason of `task status` (#405).
- `capture task --placed-by <agent>` writes the text in the agent's name instead of the vault owner's; `--author` still names another writer (#405).
- Fix leaves `uitvoerder` in a task alone when the profile uses it as the assignee field (#405).

## [2.25.1] - 2026-12-29

### Changed

- Cockpit: the *Process* buttons are as small as the badges and show what they do. A press is visible at once, the one for the dossiers says *Working…* and then *Copied*, and the one for the inbox lights up the item it opened (#393).

### Fixed

- Fix no longer gets stuck on an event with a `#` heading typed below Activity: its sections become bubbles as `##` sections do, labelled with both headings (**Review · Q1**). A heading without text keeps its title instead of being removed (#398).
- Cockpit: the *Note*, *Task* and *Bookmark* buttons no longer shrink to a line when the inbox and dossiers fill the view (#400).

## [2.25.0] - 2026-12-28

### Changed

- Cockpit: the open note's panel is calmer. Its heading is the note's title and kind; a check is changed by a click on its own value (the dossier, the status, the plan date, *Check and fix*); one main action, *Process with AI* or *Pick up with AI*, stands out, with the next item to add beside it and the other actions by name in a ⋯ menu. Capture (*Note*, *Task*, *Bookmark*) carries text, and the tools of the settings are tiles below the note, each with its label under the icon. A tool whose command has no icon takes the one its plugin uses on the ribbon or on an open view, instead of a letter. For CSS snippets: `.bv-np-chip`, `.bv-np-warn`, `.bv-np-empty` and `.bv-cockpit-tools-rule` are gone, the capture buttons are no longer a `.bv-cockpit-tool`; see the class list in the Cockpit docs (#385).

### Fixed

- Bubbles that Fix and Note to Bubbles put under an earlier day no longer show `—` for their time: they get the time of the run (a section of a daily note keeps the time its first line starts with) (#387).
- The Cockpit and the task cockpit no longer slow Obsidian down in a large vault. Every save of a note made them read the whole vault again, also behind another tab or in a collapsed sidebar. Out of view they now wait until they show again, text typed in a note no longer makes them read the vault (only the Log, an unfolded task and a closed task that moves up do), and the draw that is needed takes about half the time (#390).

## [2.24.0] - 2026-12-23

### Added

- One button for all dossiers: **Process all** on the Dossiers tab of the task cockpit and **Process** in the Dossiers heading of the Cockpit copy one AI prompt that processes the unprocessed events of every dossier, with the full path of each wiki and how many events wait; contacts keep their own prompt. Also as the command *AI prompt for all dossiers*. The text is the new profile key `ai.wikis_prompt` with the placeholder `{wikis}` (#382).

## [2.23.0] - 2026-12-22

### Added

- `bvault backlog --vault <dir> [--owner <folder>] [--json]` lists, per dossier or contact wiki, the events that wait to be processed into it, most first: the events `bvault prompt <wiki>` lists, for every wiki in one read of the vault instead of one read per wiki (#379).

## [2.22.1] - 2026-12-22

### Fixed

- `shortcuts` no longer asks for a Back button on an area root (a folder note directly under the vault root) when the vault has no home note (`layout.home`) to go back to. Deeper folder notes still need theirs. `bvault clean` without `--vault` sees an empty vault, so it no longer adds a Back button to an area root (#376).

## [2.22.0] - 2026-12-22

### Added

- Task cockpit: a **Log** tab with what changed in the tasks over the last 14 days, by day and newest first: status changes, new plan dates and deadlines, and notes, each with its reason, read from the bubbles in the tasks' Activity. Filters for Status, Dates and Notes, and *Show older* (#370).

## [2.21.0] - 2026-12-22

### Changed

- Task cockpit: **Triage** is its own tab, first in the row, instead of a view of Tasks. Its **In the inbox** group lists everything directly in the inbox, mails, recordings and notes as well as tasks, so its count matches the Cockpit's inbox; an item that is not a task has buttons to assign it to a dossier and to copy its AI prompt. Then come the tasks, open or closed, without a dossier outside the inbox, and the open tasks with an unknown status or a date that has passed. The tab follows changes in the inbox folder, and a cockpit last left on the Triage view opens on the Triage tab (#368).
- Task cockpit: **Dossiers** is a table with the columns *Open tasks* and *New events* (#368).

## [2.20.2] - 2026-12-22

### Fixed

- Task lists (the task cockpit with Triage, the Cockpit counts and `bvault task list`) counted a template with `type: task` as a task when the profile set no `folders.templates`. They now always leave out the templates folder of the system folder (`system/templates` by default). `bvault check` still checks it (#365).

## [2.20.1] - 2026-12-22

### Fixed

- Task cockpit Triage: a done or cancelled task still in the inbox is listed under "In the inbox", as it still needs a dossier. Before, Triage listed open tasks only (#362).

## [2.20.0] - 2026-12-22

### Changed

- The default AI task prompt has one session close one task: it reads the whole task note, works out what the task asks and where it stands (the dossier wiki and its other open tasks), asks what is unclear in one survey round, logs it all as a bubble in the note (linking related open tasks of the dossier with a wikilink, without merging them), proposes how to go on, and sets the task's status itself (done, cancelled with the reason, waiting, or in progress with a plan date), so tasks can be ticked off. The group prompt starts one session per task with the same instructions. A profile with its own `task_prompt` or `tasks_prompt` keeps its text (#359).

## [2.19.0] - 2026-12-22

### Changed

- The default AI prompts for a task and a group aim to close each task, done or cancelled: they check whether it is still current and propose what closes it. They look for a duplicate only in the task's own dossier (`bvault task list --scope`) and no longer bundle tasks across the vault. For a task in the inbox they propose a dossier instead. The sidebar's AI button on an open task reads "Close with AI". A profile with its own `task_prompt` or `tasks_prompt` keeps its text (#356).

### Added

- Task cockpit: a **Triage** view, first in the row, with only what needs sorting out before the work: tasks still in the inbox, tasks with a status the profile does not know, and tasks whose plan date or deadline has passed. Each group says what to do; a task with more than one goes to the first (#355).

## [2.18.0] - 2026-12-22

### Changed

- Cockpit: the open note's panel is compact, in the task cockpit's style: three checks (Format, Dossier, and for a task its status and dates), each with the button that fixes it, then the note's actions as small icons. The kind and name of the note are left out (the tab shows them). The separate Bubble Vault sidebar keeps its large buttons (#352).
- Cockpit: Note, Task and Bookmark capture sit as icons at the start of the tool row, and the profile line moved to the very bottom, below the dossiers. A tool whose command has no icon shows the first letter of its label instead of a terminal icon (#352).

## [2.17.0] - 2026-12-22

### Changed

- Task cockpit rows: Start, Today and Plan are one button with one menu (Start on top for a task not yet started). The status and the dossier (assign or move) have a button of their own on every row, closed tasks included, instead of being only under ⋯ (#349).
- The default AI prompts for a task and for a group of tasks first look for duplicate open tasks and bundle them into one: the others are set to cancelled with the reason "Duplicate of [[…]]" and what they add goes into a bubble on the task that stays. The tooltips say so. A profile with its own `task_prompt` or `tasks_prompt` keeps its text (#349).

## [2.16.0] - 2026-12-22

### Added

- Cockpit settings: **Add command** picks a command by name for a tool button, so no command id has to be typed. A tool line takes an icon as third part (`command id | label | icon`) (#345).

### Changed

- Cockpit: the search field is at the very top, and the tools are a row of small icon buttons under it, the label as tooltip; without an icon of its own a tool shows the command's icon. A tool whose command does not exist is dimmed with a warning icon, and a click on a tool that cannot run now says so instead of doing nothing (#345).
- The commands Open sidebar, Open task cockpit and Open cockpit have an icon (#345).

### Fixed

- AI prompt on a dossier listed more events than the cockpit's Events showed (11 instead of 1): it went by a `processed:` field and counted open tasks. It now uses the cockpit's rule (`wiki_status` and `wiki_processed_on`, as `bvault processed` writes them and the events Bases count them) and leaves open tasks out; the default prompts ask the agent to set `wiki_status: processed` and `wiki_processed_on` instead of `processed`. A profile with its own `wiki_prompt` or `event_prompt` keeps its text: change a custom prompt that sets `processed:` to set `wiki_status: processed` and `wiki_processed_on: {today}`. Events marked only with `processed:` count as waiting, as they already did in the cockpit (#346).

## [2.15.0] - 2026-12-22

### Changed

- Cockpit: one view instead of two. The open note's panel (the Bubble Vault sidebar: card, Fix, add, AI and task buttons) sits in the cockpit under the search field, foldable, so there is no switching between the Cockpit and Bubble Vault tabs. The separate sidebar stays available (#342).
- Cockpit: the tool buttons are a compact row right under the header instead of a block at the bottom (#342).
- Cockpit: the inbox lists the newest item first, like the events, and Process opens the newest (#342).
- Cockpit: a dossier's open tasks and new events are badges with an icon and a count (new ones filled in the accent colour), with a thin bar under the row for its open work against the busiest dossier (#342).

## [2.14.0] - 2026-12-22

### Added

- Cockpit: a view for the left sidebar that can take the place of the file explorer (command *Open cockpit*, or *Open on startup* in the settings). A header for the vault's CSS, a search over events and dossiers that shows where each one lives, the inbox with chips per kind (mail, recording, note, task) and a Process button that opens the first item, the dossiers with open work and their badges ("8 tasks", "3 new"), each unfolding to its events with their paths, the quiet dossiers folded into one line, and a Tools block of buttons that run other plugins' commands (`command id | label` per line in the settings). It reads the same tasks and events as the task cockpit and follows the theme through Obsidian's CSS variables; a vault snippet sets `--bv-cockpit-accent`. See [docs/cockpit.md](docs/cockpit.md) (#339).

### Changed

- The task cockpit's tab and title read *Task cockpit*, so it is told apart from the new Cockpit view (#339).

## [2.13.0] - 2026-12-16

### Added

- Plugin API for other plugins: `app.plugins.getPlugin("bubble-vault")?.api` with `version` (1.0.0), `eventPath`, `createEvent`, `addBubble` and `createWiki`. Events come from the vault's profile like Add makes them, with the caller's properties; nothing is overwritten and every call is logged. `wiki: false` marks an event that needs no wiki processing (`wiki_status: "skip"`): it stays out of the cockpit's Events, the AI prompt and the open count of new events Bases. See [docs/plugin-api.md](docs/plugin-api.md) (#245).

### Fixed

- A folder note inside an event package (such as `dossier/20261129-interior/kitchen/kitchen.md`) is no longer treated as a wiki of its own. Add there makes no event inside the event, a capture or task from it goes to the wiki around the package and takes that wiki's category, and the AI prompt never picks it as the wiki of a nested event. Its subfolders must still be linked from it (`wiki-missing-child`), so they stay reachable (#152).

## [2.12.0] - 2026-12-15

### Changed

- Sidebar: one layout for every kind of note, with the cockpit's task buttons. The open note is a card with its kind and name, its dossier, the Fix state next to New bubble / New event / New wiki, and the AI button. This note has three tiles (New task, Sub task, To task / To note) and a task gets done, status, plan date and deadline with Start, Today, Plan and Wait. A part that does not apply stays in place, dimmed; a click says why. More is gone: nothing is folded away, and Check of the folder or the vault moved to the footer (#328).
- Sidebar: the task buttons are the cockpit's. Each asks why (required, with a pasted screenshot) and offers the same status and plan menus, Start also plans an undated task for today, and Done and Start are new in the sidebar. The commands `task.today` and `task.wait` still write at once (#328).
- Sidebar: the dossier of an event or task has its own row. It names the dossier (click to move the note) or warns "No dossier yet" (click to assign). Move note and Assign to dossier are no longer buttons under More; both stay commands (#328).
- AI prompt on an open task (the sidebar button, now "Pick up with AI", and the command `note.ai-prompt`) copies the prompt to pick the task up, sets it in progress and plans it for today, as the AI button of the cockpit does. Before, it copied the prompt to process the task into its wiki; that prompt is behind the arrow next to the button. On an event the button reads "Process with AI", on a wiki "Process events with AI" (#328).
- Task from selection is called Sub task in the sidebar; the command keeps its name (#328).

## [2.11.0] - 2026-12-15

### Added

- Daily notes are timelines too. A note named `YYYY-MM-DD.md` directly in the daily folder (`folders.daily`) shows as Daily in the sidebar, with New bubble. Fix and Note to bubbles turn each section of the note into one bubble on the day of the note: the bubble starts with its heading path in bold (`**Today · Meetings**`), a section that starts with a time (`14:00 Call`) gets that time, a heading that is left with nothing below it goes too, and text above the first heading becomes a bubble per paragraph. Converted on a later day, a bubble without a time of its own shows `—`. The file stays where it is, and a check of a folder or the vault leaves the sections of a daily alone (#319).
- Drop a file from the file explorer, or from another list of vault files, on an event or a daily, or under Activity of a dossier (anywhere on a dossier in reading view): it becomes a bubble that links to it. A selection becomes one bubble with a link per file. A dragged folder stands for its folder note (`folder/folder.md`), the note the file explorer shows for it; a folder without one is skipped with a notice (#323).
- Cockpit: a sort menu at the top right of Tasks ▸ Dossier and of Events picks the order of the dossiers: name A–Z, name Z–A, most tasks (or events), fewest, or earliest date. The cockpit remembers the choice (#325).

### Changed

- Cockpit: the dossiers of Tasks ▸ Dossier and of Events are listed by name instead of largest first, so a dossier keeps its place while its tasks are closed. Pick *Most tasks* in the sort menu for the old order (#325).

## [2.10.0] - 2026-12-15

### Added

- The popups of Quick note, Quick task, New task, Add bubble, Add event and the optional reason of a status or date change take a pasted screenshot: it shows as a thumbnail you can remove, and on save it becomes an attachment embedded with the text (#316).

### Fixed

- Fix on an event: `##` sections typed below the bubbles become bubbles where they stand, in the order typed, after the bubbles already there. Before, they moved above Activity and ended up on top of the day. The part still moves above Activity when Activity has no day yet, or when it holds a section the profile keeps above Activity or a heading a note links to (#316).

## [2.9.1] - 2026-12-14

### Changed

- Cockpit: the AI button of a task group also plans every open task of the group whose plan date has passed for today; the toast says how many. The status and tasks without a plan date stay as they are (#310).

## [2.9.0] - 2026-12-14

### Added

- Cockpit: every task group has an AI button that copies one prompt for all tasks of the group, for one main agent session that starts a session per task; the text is the new profile key `ai.tasks_prompt` with the placeholder `{tasks}`. It writes nothing to the tasks (#306).

### Changed

- Cockpit: the AI button of a task also plans the task for today when its plan date has passed or is empty, also when the task is already in progress (#306).
- The default `ai.task_prompt` lets the agent work on its own: all questions in one survey round with a recommended option, repository work through issue, pull request and merge, and the task closed with a bubble that links them. A profile with its own `task_prompt` keeps its text (#306).

## [2.8.0] - 2026-12-14

### Changed

- Cockpit: a click on a task row, outside its title and buttons, opens it and shows its last update (the last bubble) and its assignment (the sections above Activity and the first bubble); the ⋯ menu has Show details. The Context toggle of 2.7.0, with its panel in every row, is gone: by default the cockpit shows plain rows again (#301, #303).

## [2.7.1] - 2026-12-14

### Changed

- The plugin's WebAssembly core ships without its function-name section, which had tripled with the newer Rust toolchain: `main.js` goes from 3.6 MB back to about 2.1 MB. A crash inside the core now shows no function names in its stack (#298).

## [2.7.0] - 2026-12-14

### Changed

- Releases are made on the development machine and ship a `bvault` binary for that machine; the binary for Apple silicon is added afterwards from a Mac with `scripts/release-add-binary.sh` (#292).

### Added

- Cockpit: a Context toggle next to the views shows below every task row what its note says (its sections, such as Context, and the Activity bubbles), so a task can be read without opening it; the tab remembers the toggle (#295).
- Cockpit: the ⋯ menu of a task that has a dossier offers "Move to another dossier…" (#294).
- Cockpit: every action confirms with a toast naming the action and the task once the change is written (#273).
- `event-legacy` also moves every other `###` block above Activity whose first line is a byline (such as `### Status · 🟠 in progress · 26 Oct 2026` with `` `12:26 · Codex · vault-task` ``) into Activity as a bubble, its heading in bold; a byline may end in a status change (`· 🔴 to-do → 🟢 done`), and `# Bijdrage` counts as `### Bijdrage` (#272).
- `navigation-content`: the home note, area-root folder notes and `layout.navigation` pages hold only navigation. An Activity section there moves to the inbox, one event per bubble, verbatim; other content is reported (#269).
- Cockpit: an AI button on every task copies a prompt to pick the task up with an agent, with the absolute paths of the task and its dossier; the text is the new profile key `ai.task_prompt` (#268).
- Cockpit: Marquee-style header with Tasks, Events and Dossiers as pills with counts and the views Today, Focus, Status, Dossier and Calendar; the tiles are gone. Today shows overdue and today. Calendar shows a week or month, with drag-and-drop planning (asking a reason) and a No date tray. The Dossiers area lists dossiers with open/all tasks and unprocessed/all events, with buttons for a new task, a new note and the AI prompt (#266).
- Every cockpit button asks for a reason in a small popup, where a screenshot can be pasted; the reason and the screenshot go into the change's bubble (#258); the popup names the task, its dossier and status (#260).
- Cockpit Events tab: the events not yet processed into their dossier's wiki, per dossier, with buttons to open the wiki and copy the AI prompt, so open work is reviewed in one place instead of on every wiki (#256).
- Task cockpit: all open tasks as tiles (today, overdue, waiting, no date, open), sections (focus, per status, per dossier) and recently closed, with buttons to close or reopen, start, plan the next workday, wait, and a menu for status, plan date, deadline and assigning. It opens as a tab (command and ribbon icon) and has a New task button. Every button writes through the core, with a bubble per change (#252). Its labels are always English (#254).
- `event-legacy` also finds and fixes the traces of an older vault tool: dead keys (`legacy_source_anchors`, `request_sha256`, `uitvoerder`, `history`, a `source_path` into the vault that no longer exists), `viggobsidian` comments in bubbles, `[Vorige versie]` links, and `### Bijdrage` blocks, which move into Activity as bubbles. Dated packages in the system folder are checked too (#262).
- `event-legacy` also cleans the other notes inside an event package (attachments, second notes): dead migration keys, `viggobsidian` comments and previous-version links; their `source_path` stays (#264).
- `bvault fix --all --rule <rule>` applies one rule's fixes whatever its mode, and `--paths`/`--folder` keep `fix --all` to part of the vault, so a large cleanup runs in rounds (#262).
- Profile keys `tasks.hide_paths` and `tasks.hide_fields` leave tasks out of the cockpit and `bvault task list`, for example old source archives or tasks for an agent (#252).

### Changed

- Sidebar: the check of the open note runs only on a click on Fix (or on a "Fix this one" row), no longer on every change of the note. A check lists every file in the vault, which made typing stutter in a large vault. Before a click the button is neutral (`Fix`); after it, the button and Details show what the round left until the note changes or another note is opened. Loose text still counts live and shows as `Fix (1)` (#284).
- Cockpit task buttons: ▶ Start also plans an undated task for today, ☀ plans today, the calendar button opens the plan menu (+1 day, +3 days, weekend, next Monday, +1 week, date, clear, deadline); the → button is gone and ⋯ keeps status, assign and open. +1, +3 and Wait count calendar days; `tasks.workdays = true` keeps workdays. `tasks.waiting_workdays` is now `tasks.waiting_days` (the old name still loads). New `--date` keywords `tomorrow`, `+N`, `weekend` and `next-week` (#278).
- Cockpit: the AI button of a task also sets it in progress, with the bubble "Picked up with AI." (#276).

## [2.6.2] - 2026-12-12

### Added

- CI on GitHub Actions runs `scripts/check.sh` on every pull request and push to `main`, once Actions is available on the account. Releases are built by a workflow from the version tag, with a build provenance attestation for `main.js`, `manifest.json` and `styles.css`, and Dependabot keeps actions, npm and cargo current (#241).
- Local CI and release for as long as GitHub Actions is unavailable: `scripts/ci-local.sh` reports `scripts/check.sh` on a clean clone as the required status `ci/local`, and `scripts/release-local.sh` builds and publishes a release from a clean clone of `main`, with the `bvault` binary and `SHA256SUMS.txt` (#250).

### Changed

- `bvault processed` no longer adds a "Processed [[source]]" bubble to the wiki: it only sets `wiki_status`, `wiki_processed_on` and `wiki_target` on the source. A wiki is the readable knowledge document and gets no Activity bubbles (#246). Bubbles that earlier versions added stay until you remove them.
- A new wiki whose template has `bases_from` also takes the titles of the reference wiki's events and tasks callouts (such as "Dossiertaken" instead of the built-in "Taken"), so it reads like the reference, not only links like it (#248).

## [2.6.1] - 2026-12-11

### Changed

- `scripts/check-obsidian.sh` v2 fails on a lint warning and on `:has` in `styles.css`, as the community review shows both (#239).

- The settings tab uses Obsidian's declarative settings on 1.13 and later, so every setting shows up in the settings search; older versions draw the same rows as before (#239).
- The plugin needs Obsidian 1.8.7 or later (was 1.6.6), for the progress notice of a fix run (#239).

### Fixed

- The task summary block reflows by its own width without a `:has` selector, and the reading-view paste handler uses `activeDocument`; the plugin passes the Obsidian lint and the community review's CSS lint without warnings (#239).
- The README says which plugin features list the files in your vault and when the clipboard is used (#239).

## [2.6.0] - 2026-12-11

### Added

- `bvault capture note|task --into <folder>` puts a capture straight in a dossier or contact wiki, linked to it as Assign to dossier does; a folder that is no owner is refused (exit 2). `--route auto` routes it to the one owner the text names as whole words (folder slug, title, frontmatter `name`, `aliases` or `route_keywords`; case and accents ignored, a name inside a longer name of another owner does not count) and otherwise keeps it in the inbox with `route_reason` and `suggested_owner`; full-text ranking only suggests. `--placed-by <name>` writes `placed_by` and `route_reason` and an Activity bubble saying where and why. `--json` adds `owner`, `routed`, `reason`, `matches` and `suggested`; `--dry-run` writes nothing. A task placed with an owner takes that wiki's task category, as with Assign. A wiki with `route: false` is only suggested, never routed to; a one-word name needs at least three letters; URLs, mail addresses and inline code spans in the text are ignored. The matcher is a pure core module (`route`) (#227).
- One local check, `scripts/check.sh`, runs every check before a push or release: Rust, plugin build and tests, the official Obsidian lint rules, matching versions across all manifests and a scan for your home folder path and plugin settings. `.githooks/pre-push` runs it before every push (#230).
- `scripts/check.sh` now ends with the shared Obsidian plugin check, `scripts/check-obsidian.sh`: manifest rules, root files, a bundle scan for dynamic code and lookbehind regexes, and with `--release` the GitHub release for the manifest version (#235).

### Fixed

- A `bubble.add` link from another app no longer copies a local image whose path is the link's text into the vault; only a bubble added or pasted in Obsidian does (#235).
- The fix dialog, the paste handler and the image-path reader use `instanceOf` and `window` instead of `instanceof` and `globalThis`, as the Obsidian lint asks (#235).
- The README says what the plugin reads outside the vault (an image whose path is a bubble's text, on desktop) and no longer says the plugin is waiting for review (#235).
- The task views only touch the Bases API on Obsidian 1.10 or later, task titles strip emphasis without a lookbehind regex (which broke on iOS before 16.4), and an object in `status` or a date field shows the fallback instead of `[object Object]`. The plugin now passes the Obsidian lint without suppressions (#233).
- A frontmatter flow list with a quoted item holding a comma (`aliases: ["Doe, Jane"]`) reads as one item; a malformed item is dropped (#227).

## [2.5.1] - 2026-12-11

### Changed

- The plugin description in the manifest is the same promise as the README: "Every topic in one place, with a running log you add to in a second: dossiers, event notes and Activity timelines."
- The plugin's fix guard also checks the link updates a rename needs, like the CLI's `--with-links`: it reads the notes that link to a moved file and checks them after the rewrite (#221).
- Fix refuses a fix whose result would hold a finding that no fix resolves, and writes nothing: `bvault fix` (one, `--all` and rounds) and the plugin's Fix, Fix all and Fix note buttons share one check in the core. A new finding with a fix of its own still goes ahead as the next round (#218).
- Fix for `event-sections` takes over a section of nothing but days of bubbles (an earlier timeline such as "Eerdere activiteit") into Activity instead of refusing it: its bubbles go to the top of the same day there, or its day goes in by date with the long date header. A section that also holds other text, a quote, a code fence or a day header with a block id stays a report (#215).

### Fixed

- `bvault check` builds the link index once for the event-owner rule instead of once per event note: a check on a vault with many files and events takes seconds instead of minutes, with the same findings (#225).
- Fix repairs a bubble footer that names only the author (`> *Codex*`) to `> *— · Codex · —*`, leaving time and source unknown (#217).

## [2.5.0] - 2026-12-07

### Added

- `event-legacy`: an event that still has parts of the old capture format is reported, and its fix removes the empty `vault-event-detail` block (only when the status embed is there), an `[!event-context]` that only repeats the title, a `text` block that repeats the bubble, and the unused keys `task-id`, `capture-id`, `capture` and `name` (when it repeats the title), and rewrites a bare-date day header to the long date (#194).
- `event-unassigned`: an event or task in the inbox or outside a dossier or contact wiki is reported as incomplete, with Assign to dossier as the way out. `event-owner` also reports an `[!event-owner]` block that links another wiki than the one the event is in, and its fix points the link at that wiki (#191). `bvault fix --stdin` on an inbox note now ends with exit 1 and `event-unassigned` in `remaining`.
- Plan, Today and Deadline log a changed date as a bubble `Plan: 2026-12-05 → 2026-12-07` (no arrow when there was none) and a clear as `Plan cleared (was 2026-12-05)`, with the optional reason below it, like a status change. `bvault task plan|today|deadline --note` does the same and takes `--reason` (#189).
- Fix all shows a progress bar with the round, the rule it is fixing and a Stop button that ends the run after the current fix (#187).
- Fix for `event-sections` keeps links working: a section that notes link to gets a block id from its name (`**Result** ^result`, unique in the note), and every wikilink, embed and markdown link to that heading, in other notes and in the note itself, moves to `#^id` (alias, `\|` in tables and angle brackets kept). Block ids in a section move along inside its bubble. Links in code are not counted. It stays a report, now with the reason in the message ("No fix: …"), when a note links to the heading through an alias, two headings share the linked name, a link cannot be rewritten, or a linked `###` sits in the section (#185).
- Rule `event-sections` (report): above Activity an event holds only the `##` sections of the new `activity.event_sections` list (default `["Context"]`). The fix turns each other section into a bubble of the profile author with an unknown time, opening with the heading in bold, on the note's date (`event_date`, else `created`, else the date in its name): on top of that day, or as a new day before the first later day or at the end. It stays a report when the note has no date, Activity is not the last section, a note links to one of the headings or to a sub-heading or block id in them (wikilink, markdown link or alias), the note holds a comment over more than one line, a section holds a bubble, day header, bare `[!` line or a `#`/`##` or setext heading, or a day header has no readable date (#183).
- Fix for `schema-required`: a schema rule can name `defaults = { field = "value" }`, and the fix writes that value for a missing required field, with a frontmatter block when the note has none. A field several rules require is reported once, with the first default that every matching rule's `values` allows; a field present with an empty value stays a report, and a `bool` field gets a YAML bool. The profile refuses a default for a field outside `required`, outside `values` or not in its `schema.formats` format (#181).
- Fix for `bubble-malformed` completes a two-part footer: `*time · source*` gets the header label as author, `*author · source*` (the label) gets `—` as time (#179).
- `name-case` leaves agent files (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`), `__pycache__` and `node_modules` alone, and every path matching a glob in the new `naming.keep` list, a folder with its contents (#176).
- Fix for `activity-not-last` moves everything from the first `#`/`##` heading after Activity to the end of the note, unchanged, above the Activity heading. It stays a report when that part holds an open code fence or comment, or another Activity heading (#177).
- Fix for `event-source` gives an event with a message ID (`mail.message_id_field`) the source `mail`, or `mail (<source_system>)` when `source_system` is filled, before the footer of the bubble that processed it or the package folder of an empty body (#174).
- Fix for `loose-activity-text` keeps text that follows a day header in its place: each run becomes a bubble of the profile author with an unknown time (`— · author · Note to Bubbles`), instead of moving under today's date. Text before the first day, or above Activity in an event, still moves as Note to Bubbles does (#172).
- Fix repairs `bubble-malformed` on bubbles that keep their time, author and source in an older form: `<span class="activity-meta">time · source</span>` in the header (the label is the author) or a `` > `time · author · source` `` line under it. The fix moves them into the footer line; other forms and missing parts stay a report (#170).
- Plugin **Fix all** works in rounds: one rules run per round applies every fix that edits notes no other fix of the round touches, while a fix that creates, renames or moves runs alone. Each rule and note may try as many fixes as it had fixable findings when Fix all was confirmed, so a fix that shifts lines no longer drops later findings, other notes and rules stay untouched and every run ends; a fix that failed or comes back unchanged is not retried (#171).
- Wiki design: rule `wiki-base-views` (report) checks that embeds and buttons with a view anchor name a view of the wiki's own Base and renames an anchor that matches one view loosely; rule `wiki-project-meta-missing` (report) adds a `templates.project_meta` field the frontmatter holds but the project-meta bar lacks, as a titled callout or a `**Label** value` part. New wiki template key `bases_from` names a reference wiki: `wiki-bases-missing`, **+ New wiki**, `bvault wiki new` and `folder-note-missing` copy its Bases (folder and slug replaced) and its anchors, and `wiki-base-views` replaces own Bases whose views differ from it, only when no own view is lost and the reference slug is fully replaced (else report only), moving only anchors to views the copy lacks. `wiki-project-meta-missing` only counts fields that another wiki's bar shows, when other wikis have bars; a note or folder check in the plugin that holds a wiki passes the other wikis as snapshot `peers`, reduced by the new `peerText` to their `category` and project-meta bars and cached per mtime, so it finds the same as the vault check; no rule reports on peers. View anchors in inline code and `~~~` fences are ignored, and a `views:` list at indent 0 is read. `wiki-frontmatter` mentions a `category` no template has in the folder of a template whose category most other wikis there have. The snapshot gets `bases` (the `.base` files next to wikis and of reference wikis); `planAdd` takes the reference files and `loadProfile` lists them as `referenceFiles` (#162).
- Action log: the plugin appends applied change sets, Fix results and errors (with stack) to `.bubble-vault/log.jsonl`, rotated to `log.1.jsonl` at about 1 MB; `bvault log [--lines] [--action] [--json]` prints the latest entries (schema `bubble-vault.log.v1`) (#160).
- Convert (commands `task.convert-to-task`, `task.convert-to-note`, sidebar row in This note on an event): an event becomes a task with the task category of its owner and the capture status, a task becomes a note again without status, plan and deadline; both log a bubble with the old values. CLI: `bvault task convert task|note --note <path> [--at] [--dry-run] [--expect-sha256]`. Core: `task::to_task`, `task::to_note` (#156).
- Fix repairs `bubble-malformed` when a line in a bubble lost its `> ` and the footer follows without a blank line, and `event-source` on an event with bubbles, from the source in the first bubble footer (#154).
- Move journal: `move`, `package` and `assign` keep their plan in `.bubble-vault/move-recovery.json` while they write and remove it when the transaction ends. A run that stopped halfway (a crash or a killed process) leaves it behind; the next move then refuses, and `bvault move recover [--dry-run] [--json]` undoes the part that was applied in one transaction. New files go aside to `.bubble-vault/move-recovered-<n>/`, nothing is deleted, deleted empty folders come back, and the journal is kept as `move-recovered-<n>.json` (#134).
- `capture bookmark --anywhere` finds a note with the same URL anywhere in the vault (ignored folders and templates left out), also without the flag when `url` is in `[identity] keys`; two such notes are exit 2 (#132).
- `bvault wiki new <title> --in <folder> [--at] [--dry-run] [--allow-findings] [--json]`: make a dossier or a person or organization contact card from the CLI, the way **+ New wiki** does from the navigation page of that folder: the folder's wiki template with a new `{id}`, its Bases and a tile. It writes like `apply`; `assign --new` now uses the same planner, so it refuses a dossiers folder that is no navigation page instead of making an event there (#115).
- Rule `event-owner` (report by default): an event without a `> [!event-owner]` block at the top gets a fix that adds it under the buttons, with the inbox or wiki it is in and the status embed, so an unassigned inbox event shows its place and "Onverwerkt" as an assigned one does. New profile key `templates.event_status` sets that embed; the check, `folder-note-missing`, Move and Assign fall back to `vault-event-status.base#Wiki status` when the vault has that Base, while Quick Note, Quick Task and Add write the embed only when the key is set. Every new event gets the block; Move and Assign then point it at the new owner (#124).
- `--expect-sha256 <sha256>` or `<path>=<sha256>` on `bubble`, `apply`, `move`, `package`, `assign`, `processed` and `task status|plan|deadline|today --note`: refuses the write with exit 3 and `code: "changed_since_read"` when the file changed since it was read. `apply.v1` and `result.v1` list the new `sha256` of every file written (#125).
- `bvault processed <note> --target <wiki>[#Heading] [--on <YYYY-MM-DD>]`: sets `wiki_status`, `wiki_processed_on` and `wiki_target` on a source and adds the bubble "Processed [[source]]" on the wiki, safe to repeat, through the check and transaction of `apply`; takes `--expect-sha256` (#126).
- Sidebar **New task** (command `task.new`) on a wiki or event: type what needs doing; it makes a task note in the same dossier with `source_note` back to the note and adds a bubble linking to the task. Core: `task::new_task` (#146).
- Check report: **This folder** and **Whole vault** in the sidebar (commands `report.folder`, `report.vault`) make a note in the inbox listing the findings per rule, with totals and a wikilink per note; messages stay code, so the report adds no findings of its own. On an event, This folder checks the folder around its package (#147).
- Identity keys: profile section `[identity] keys = [...]` names frontmatter fields that identify a note vault-wide. `--source-id <key>=<value>` on `capture note|task|bookmark`, `raw adopt` and `task stage` returns the note that already has it (`existing: true`, nothing written) or sets it on the new note; `bvault resolve --key <key>=<value>` finds that note (#129). Rebuild the Obsidian plugin before adding `[identity]` to a vault's profile: an older plugin refuses the unknown table.

### Changed
- `bvault fix --all` works through every fixable finding: it plans in rounds and applies, per round, every fix that only replaces text in a file no earlier fix of the round touched, then plans afresh; a rename, create or delete runs on its own. The guard against a rule that keeps planning work now allows three tries per fixable finding (at least 1000) and says when it stops, where it stopped silently at 1000 before. The plugin's fix-all likewise tries every confirmed fix (#167).
- A day header in Activity that repeats the date of the one above it gets a fix: the header goes and its bubbles join that day, with one blank line between them. A header with an earlier date stays report-only (#168).
- `wiki-project-meta-missing` on a wiki without a project-meta bar follows the bar style most other wikis with a bar have: a titled callout per field (`> [!info|project-meta] Startmaand` / `> oktober 2026`, a `YYYY-MM` value written out as a month in the profile's locale; adding to existing titled bars keeps the value as it is) when those are the majority, else the one-line bar as before (#165).
- `[[templates.wiki]]` in a profile merges into the built-in wiki templates by `category` instead of replacing the whole list: the same category replaces the built-in one in place, a new one is added after them, so the dossier template stays the fallback; the built-ins cannot be removed, so a wiki whose `type` matches a built-in template (such as `project`) gets that one when its own category has none, and two own templates for one category are refused. Before, one own template (such as `work`) became the fallback for every wiki with another category, which gave contact wikis hundreds of false findings (#164).
- `project-meta-format` keeps a titled bar (`> [!info|project-meta] Startmaand` with the value below it) when its title is the label of a `templates.project_meta` field the frontmatter holds, instead of asking to fix it by hand (#158).
- The Fix notice says what Fix did and lists what is left to fix by hand; it stays until closed when something is left, and Details opens (#155).
- Quick bookmark always lands in the inbox, also with a wiki open, and finds the same URL anywhere in the vault instead of only in the target folder. `bookmarkFolder` is gone from the WebAssembly API and `planBookmark` takes no folder (#142).
- Sidebar Fix shows the state in color: green "In order", red `Fix (n)` or `n checks · see Details`. The accent color moves to New bubble / New event / New wiki (#143).
- Move note on an event or task does Assign to dossier; the sidebar shows only Assign for events (#144).
- The sidebar drops Add bubble, Note to bubbles and Check This note: New bubble, Fix and the Fix state cover them. Their commands stay (#145).
- The sidebar has a fixed capture bar at the top with Note, Task and Bookmark, always visible; the Capture section in More is gone (#136).
- Quick Note and Quick Task always go in the inbox, also when a wiki or an event in one is open (#119).
- Move and Assign to dossier add the `> [!event-owner]` block with the new owner below the buttons (with `![[vault-event-status.base#Wiki status]]` when the vault has that Base), or update the owner line of an existing block (#120).

### Fixed

- `event-unassigned` no longer reports an event below a plain folder note inside a dossier (a sources index, say): an event counts as assigned once any folder above it has a dossier or contact wiki (#193).
- The `schema-required` message reads `in daily` instead of `for in daily` (#181).
- Adding frontmatter to a note that starts with a byte-order mark keeps the mark first in the file (#181).
- A backtick line with a backtick in its info string (inline code such as ```` ```` x ```` ````) no longer opens a code block, as in CommonMark; bubbles and footers after such a line were read as code (#179).
- Note to bubbles moves a paragraph with an image embed into a bubble in its place, instead of leaving it above Activity and breaking the order. Other embeds (Bases, notes) still stay (#122).
- `assign <note> <owner> --new` with a path as owner (such as `contacts/people/ada`) makes the wiki at that path, from the navigation page of its parent folder and with that folder's template (a person card under `contacts/people`), instead of a dossier named `contacts-people-ada`. The last part is the title, its slug the folder. A plain name still makes a dossier; a path out of the vault, or one where the wiki would land elsewhere (a taken name, a folder that is no wiki area), is refused (#138).

## [2.4.0] - 2026-12-03

### Added

- `bvault task list [--scope <folder>] [--all] [--json]`: a read-only list of the task notes, each open one in a bucket (`overdue`, `today`, `scheduled`, `unplanned`) from its plan date and deadline. JSON schema `bubble-vault.tasks.v1`. A task state can be marked `closed = true` in `[tasks] states` (by default `done` and `cancelled`); those tasks are left out unless `--all` is given. A profile that sets its own states without `closed` lists every task as open (#108).
- `bvault inbox list [--today <YYYY-MM-DD>] [--json]`: a read-only list of what still waits in the inbox folder, each package or loose note with its date, age in days, title, type and file count, oldest first. JSON schema `bubble-vault.inbox.v1` (#110).
- The plugin renders the `wiki-toc` block it writes, and the `vault-event-detail`, `vault-task-detail`, `vault-task-summary`, `vault-raw-summary`, `vault-template-summary` and `vault-inbox-summary` blocks, with the markup and classes of the separate `vault-wiki-toc` and `vault-raw-summary` plugins, which can be turned off. Folders, task states and the table-of-contents language come from the profile; task summaries count states marked `closed = true` as completed (#111).

## [2.3.1] - 2026-12-03

### Fixed

- Quoted frontmatter keys (`"type": note`, `'type': note`) count as present. Before, `event-frontmatter` added a second, unquoted key with its own value, and `schema-required` reported the field as missing (#103).

## [2.3.0] - 2026-12-03

### Added

- `[schema]` in the profile: the vault's frontmatter contract. `[schema.formats]` gives fields a format (`date`, `month`, `bool`, `wikilink`); `[[schema.rules]]` entries, matched by `folder` and `match`, list `required` fields, allowed `values` and `unique` fields. New rules `schema-required`, `schema-value` and `schema-unique` report what breaks it (report only, silent while `[schema]` is empty). A YAML null (`~`, `null`) counts as no value; a value folded over more lines is not checked against a format. The profile refuses unknown formats, keys that are no frontmatter key and rules that check nothing (#100).

## [2.2.0] - 2026-12-03

### Added

- `bvault task stage` works without a raw layer: with no `[layers] raw` the task becomes a dated event package in the project itself, `<project>/<YYYYMMDD>-<slug>/<YYYYMMDD>-<slug>.md`, with the event fields and the link to the staged file as its first bubble, so the new note passes the rules. `raw adopt` still needs a raw layer.
- Profile key `tasks.code_field` (default `code`): the frontmatter key of the project note that holds `{code}` for `tasks.id_pattern` and `layers.raw_id_pattern`. Older `bvault` versions reject a profile that sets it.
- Profile key `links.aliases` (`drop` | `keep`, default `drop`): with `keep`, `link-style` leaves the label of `[[slug|label]]` alone and reports only an unneeded folder path. Also in the plugin settings. Older `bvault` versions reject a profile that sets it.
- Rule `wiki-missing-child` (off by default, report only): a wiki without a link to the folder note of a direct, undated subfolder, so a sub-collection cannot fall out of reach. Older `bvault` versions ignore the setting.

### Fixed

- `folder-note-missing` no longer creates a note that other rules then report. An event package gets the event frontmatter (`type`, `category`, `created` and `event_date` from its name, the package folder as `source`, the event classes and `activity_contract`), its title and the navigation buttons; a dossier gets the wiki template with its Bases (an existing Base is kept). An event package whose name holds no valid date, or a folder that is neither, still gets only a title.
- `event-source` offers a fix for an event whose body is empty (a title and the navigation buttons only, such as a note created by an older `folder-note-missing`): `source` becomes its package folder. Other events stay report only. Core: `frontmatter::body`, `template::event_stub`.

## [2.1.0] - 2026-12-02

### Added

- `bvault find "<question>" [--scope <folder>] [--limit <n>] [--json]`: the notes whose words answer a question, best first, each with its path, line, heading and a quote as source (`bubble-vault.find.v1`). Local word search with common words of the profile's `locale` dropped and simple word forms and compounds joined (`gerepareerd` finds `reparatie`); no network, no embeddings, no index. An empty result is `no_evidence`, which does not mean the fact is absent. Questions about passwords, tokens or keys are refused, and a line that looks like a secret is never quoted. Core: `find::find`, `find::terms`.
- **Quick Bookmark** (`capture.bookmark`, a command, a sidebar button and a URI action with `url` and `title`) and `bvault capture bookmark <url> [--title <title>] [--into <folder>] [--json]`: keep an `http(s)` URL as an event package with `url` and `captured` in its frontmatter and the URL as its first bubble. Without a title the note is named after the host and path (query and fragment left out of the name, control characters and Markdown/HTML markup removed); no network is used. Other schemes (`file:`, `javascript:`, `data:`, …) are refused and user info (`user:password@`) is never stored. When a note in the target folder already has the same URL (default ports and a trailing `/` ignored; other folders are not searched), that note is returned (`existing: true` in the JSON) and nothing is written. Profile key `capture.bookmark_source` (default `Quick Bookmark`); older `bvault` versions reject a profile that sets it. Core: `bookmark`.
- Profile key `layout.finder` (`absolute` | `relative-check` | `off`, default `absolute`). With `relative-check`, the `shortcuts` rule compares only the folder inside the vault, so a vault synced between hosts with different vault folders keeps each host's Finder button instead of rewriting it back and forth; a wrong folder, a `..` segment or a path outside the vault is still reported and fixed with this host's vault folder. `off` writes and checks no Finder buttons. Older `bvault` versions reject a profile that sets this key.
- `bvault move`, `package` and `adopt` also update Markdown links to notes and attachments (`[x](a/b.md)`, `![x](<a b.png>)`, `%20`-encoded paths), keeping their form: relative to the note, from the vault root or by name. A note that moves gets its own relative links rewritten. External URLs and `#heading` links stay as they are. Core: `markdown_links`.
- `bvault check --changed-since <rev>`: check only the files git sees as changed or added since that revision, uncommitted and untracked ones included; it behaves like `--paths` with that list. Deleted files and folder findings are left out. Outside a git repository it is an error (exit 2).
- Rule `link-style` also reports Markdown links that point to no file or folder (one finding per note, no fix). Paths into hidden folders are not reported.
- Bubble provenance: `bvault bubble --at` takes a time with `Z` or an offset and converts it to the new profile key `[activity] timezone` (`""` = local time, `UTC`, `±HH:MM` or a POSIX TZ rule); the day header and footer time come from the same zone, also across midnight. `--at unknown` or a bare date writes `—` as the footer time instead of inventing one. `--invocation <id>` makes a repeat safe: the same id with the same content adds no second bubble, other content is refused. Core: `zone`, `activity::add_bubble_with`, `Provenance`. See `docs/design.md`. A profile that sets `activity.timezone` is refused by older `bvault` versions; set `engine` to keep them off such a vault.
- `bvault raw adopt` of a mail export (an `.eml` file with a `Message-ID`): the package holds the original byte for byte, its attachments and a manifest (`bubble-vault.mail-manifest.v1`, TOML) with the message id, the date with its offset, the subject and each file's name, size and SHA-256. The folder note gets those fields too. It can land in a dossier or in the inbox (id code from `mail.inbox_code`). The same message id with the same bytes changes nothing; with other bytes it is refused. Attachment names are made safe (path parts, control and bidi characters, `[ ] # ^ |`, trailing dots, Windows device names) and Markdown attachments are stored as `.md.txt`, so they never become notes; more than 1000 attachments is refused. `--plain` adopts an `.eml` as a plain file. New `[mail]` profile section: `manifest`, `attachments`, `inbox_code`, `message_id_field`, `date_field`, `subject_field`.
- Rule `mail-manifest` (report by default): `bvault check` validates each mail manifest (one that declares the mail schema, or whose folder note has the message id field) against the files in its package. The validator lives in the core (`mail::read_manifest`, `mail::validate`, `mail::is_mail_manifest`) for other tools. `bubble_vault_fs::digest_bytes` gives the size and SHA-256 of bytes in memory.
- `raw adopt --json` adds `unchanged` and `mail` for a mail export.

### Changed

- Other commands with `--at` (`capture`, `task`, `assign`, `raw`, `move`) and the WASM API also accept an offset and convert it to the profile's zone; they refuse `unknown`. The plugin now passes its local time with an offset. Existing footers are not rewritten.

## [2.0.0] - 2026-12-02

Breaking for scripts that call `bvault`: exit codes (2 for an error, 1 for findings from `check`), the `check --json` shape (`bubble-vault.check.v1`) and `move --note` on an event or task (owner route, `apply.v1` output) changed. See `docs/cli-json.md`.

### Added

- `crates/bubble-vault-fs`: the snapshot reader and the write-set applier as a public library (`snapshot`, `validate`, `apply`), so other Rust tools can use the engine without the CLI. `bvault` uses it itself.
- `bvault write-check` and `bvault apply`: check a write set (`bubble-vault.write-set.v1` JSON on stdin) against the rules, and apply it as one transaction that undoes every step when one fails. Staging happens in `.bubble-vault/staging-…`; leftovers older than an hour are removed by the next `apply`. See `docs/cli-json.md`.
- `bvault check --paths <path>…` and `--folder <dir>`: check part of the vault; other findings do not count.
- `bvault fix --stdin --path <note>`: clean a note's text from stdin with every fix that only changes that note, and print it (or `bubble-vault.note-fix.v1` JSON); nothing is written.
- Profile key `engine` (for example `">=1.1, <2"`): the engine versions a vault expects. Another version refuses the profile (exit 2) instead of checking with different rules. `bvault version --require <range>` does the same check for scripts.
- `scripts/release-bvault.sh`: builds the `bvault` binary for macOS arm64 as `dist/bvault-<version>-<target>` with a `.sha256` file to pin; `bvault version --json` now also prints the `commit`, `profile_version` and `schemas`. See `RELEASING.md`.
- `bvault move <folder> <target>`: move or rename a whole folder, with its folder note, and rewrite every link to it in the vault's notes; `bvault package <note>` turns a loose note into `<slug>/<slug>.md` the same way. Both run through the `apply` check and transaction (`--dry-run`, `--json`, `--allow-findings`). The planning lives in the core (`move_note::plan_folder_move`, `plan_package`, `links::plan_link_updates`) for the plugin to reuse.
- `bvault adopt plan|apply <plan>|recover`: rename an existing vault's folders to the profile's folders (`00-inbox` → `inbox`, `10 Dossiers` → `dossiers`) with links in the vault's notes rewritten; nested profile folders (`contacts/people`) adopt in one plan. `plan` prints the renames, link updates and conflicts as `bubble-vault.adopt-plan.v1` JSON and writes nothing; `apply` refuses when the vault changed since the plan and writes the renames together with `.bubble-vault/adopt-recovery.json` in one transaction; `recover` undoes it with that file. Planning lives in the core (`adopt::plan`, `fingerprint`, `inverse`).
- **Move note** on an event or task moves its package into another dossier or contact wiki, picked from a list of those wikis (without the current one) that starts with **+ New dossier…**, made like New wiki. Back, Finder, frontmatter links to the old wiki (such as `wiki_target`) and a task's automatic `category` follow, links elsewhere are updated, a taken name gets `-2`, `-3` …, and the note gets the bubble "Moved from [[old]] to [[new]]". Other notes keep the folder picker. Core: `move_note::plan_owner_move`, `plan_owner_move_links`, `owners`.
- **Assign to dossier** (`note.assign`, a command and a button under This note on an event or task) and `bvault assign <note> <owner> [--new]`: the same move into a dossier or contact wiki, with the wiki's task category and the bubble "Assigned to [[wiki]]" (nl: "Toegewezen aan"); `--new` makes the dossier first, like New wiki. The CLI writes like `package` (one transaction, refused on new findings).
- `bvault move`, `package` and `adopt` also update `.base` files (wikilinks, quoted paths and filters such as `file.inFolder("…")`) and `.canvas` files (wikilinks and card `file` fields). Files in ignored folders keep their links and are listed as a warning (`skipped_links` in the JSON); `--include-ignored` updates them too. `.obsidian` is never touched. Core: `links::plan_scope_updates`, fs: `link_scope`.
- Profile key `folders.templates`: a templates folder that every rule leaves alone. The profile is now validated on load (a templates folder inside the vault and apart from the other areas; layer names that are single, different folder names).
- Optional `[layers]` with `raw` and `wiki`: a raw and a wiki layer per topic, with two new rules (report by default): `raw-package` (a loose file in a raw folder, or a raw package without its folder note) and `wiki-raw-link` (a wiki note linking to a file inside a raw package instead of its package note). `profile check` shows both settings.
- `bvault task stage <file> --project <topic>`: put a file in a new raw package with a task folder note, a unique id from `[tasks] id_pattern` (default `{code}-T{nn}`, `code` from the topic's frontmatter) and its origin in `source`; checked like `apply` and written as one transaction. `bvault resolve <id>` finds the note with that id after it moved. Profile keys `tasks.id_pattern`, `layers.raw_id_pattern` and `layers.adopt_bubble`.
- `bvault raw adopt <file> --into <topic>`: take in a source as a raw package with `id` (from `[layers] raw_id_pattern`), `source` and `adopted`, the original unchanged; with `[layers] adopt_bubble = true` the topic note gets a bubble. A binary file from outside the vault is copied too (see below).
- **AI prompt** (`note.ai-prompt`, sidebar button on a wiki or an event) and `bvault prompt <note>`: copy or print a prompt that asks an agent to work the unprocessed events into the wiki, with absolute paths and links. An event counts as processed once it has `processed: YYYY-MM-DD`. The text comes from `[ai] wiki_prompt` and `event_prompt` (placeholders `{note}`, `{wiki}`, `{events}`, `{today}`), editable in Settings. Nothing is sent anywhere.
- `--json` for `fix`, `version`, `profile check`, `event path`, `bubble`, `capture`, `task` and `move`; with `--json` an error is printed as JSON too.
- Rule `internal-link-in-locations`: a wikilink in a `[!navigation|locations]` block is reported; the fix moves it into the note as a bare link under the relations heading. With this rule off, `link-style` checks the links in that block.
- Rule `loose-activity-text`: text in the Activity section outside a bubble is reported; the fix wraps it into bubbles stamped with the current time, as Note to Bubbles does.
- Rule `project-meta-format`: a `[!info|project-meta]` bar with bullets or several lines is reported; the fix puts its fields on one line, separated by ` · `.
- A new project wiki starts with a one-line `[!info|project-meta]` bar (template block `project-meta`), and `styles.css` shows that bar compact: no bullets, no list margins, as high as the other bars.
- Navigation rules `index-missing-child`, `index-dead-link` and `index-orphan` (off by default): a navigation page that does not list a direct subfolder or note (the fix adds a tile row), links to a note that does not exist (the fix removes dead tile rows), or a wiki no folder note links to.
- Profile section `[templates]`: the event classes, `activity_contract` and the categories of new notes. Every new event (Quick Note, Quick Task, **+ New event**, Task from selection) gets them, plus `event_date` and the Back and Finder buttons, from one template in the core, and passes every check.
- Wiki templates in the profile (`templates.wiki_cssclasses`, `[[templates.wiki]]`, one per category: dossier, project, person, organization). **+ New wiki** uses them: the new wiki has the same frontmatter, classes, buttons and blocks as an existing one, and passes every check.
- `event-frontmatter` also reports wiki classes such as `folder-note` on an event (a dated package, a task too) and the fix removes them; `loose-activity-text` also reports loose text above an event's Activity section, or in an event without one, and the fix moves it into bubbles. A task package made elsewhere (for example by a mail tool) becomes a full event note with Fix all, and keeps its own fields.
- Rule `wiki-frontmatter`: a wiki without `type` or the wiki classes is reported; the fix adds them from its template. A `type` that differs from the template of its category is reported.
- **+ New wiki** adds a tile `[[<folder>/<slug>/<slug>|Title]]` for the new wiki to the `[!navigation]` tile block of the navigation page of its folder (a new block under the buttons when there is none); the shortcuts stay as they are, and a page that already lists it is left alone. `index-missing-child` (off by default) reports the tiles that are still missing.
- Every wiki gets its own `<slug>-events.base` and `<slug>-taken.base`, embedded in the wiki and linked from its buttons. The blocks come from its template (`blocks`: events, tasks, locations, contents); persons and organizations have no locations block. **+ New wiki** creates the Bases with the note. Rules `wiki-bases-missing`, `wiki-locations-missing` and `wiki-toc-missing` report what a wiki lacks; the fixes add it and keep existing Bases and text.
- `event-frontmatter` also reports a missing `category`, `activity_contract`, event classes in `cssclasses` and, for tasks, `event_date`; the fix adds them and keeps every other field and class.
- **Task from selection** asks for the task name (the selection's first line is proposed; `--title` in the CLI) and makes a full task event: template frontmatter with `source_note`, Back and Finder buttons, the selection with its source in the first bubble and a status bubble after it. In the source the selection becomes a bare link `[[task]]` instead of getting a bubble; a selection that touches the frontmatter or a bubble footer, or runs into a second callout, is refused. A task in a wiki gets the wiki's `task_category` from the plugin, `bvault task from-note` and the `event-frontmatter` fix.
- Quick task adds a status bubble `Status: 🔴 to-do` (source `Task status`) right after the first bubble; Quick note has none. Quick note and Quick task made while a wiki (or an event in one) is open go in that wiki, with Back to it. `task_category` in a wiki template (default `dossier-task` for dossiers) sets the category of tasks there.
- `navigation-tile-style` reports CSS that styles one navigation tile on its own (or points at no note) and removes it after a backup; `layout.navigation_tile_icon` (default `folder`) names the one tile icon.
- The plugin renders every tile of a `[!navigation]` block the same way: the icon from `layout.navigation_tile_icon` in front of each tile and one tile style from `styles.css` (theme blue; shortcuts and locations blocks stay as they are).

- Write-set change `copy` (`from` an absolute path outside the vault, `to`, `size`, `sha256`): `bvault task stage` and `bvault raw adopt` now take binary files from outside the vault, such as a PDF, and copy them byte for byte. Size and SHA-256 are checked before anything is written and again after the copy, on the copy and on the original; any difference undoes the transaction.
- The `layers.adopt_bubble` bubble reads `Adopted [[package]]` (`Opgenomen: [[package]]` with `locale = "nl"`) and has the original path or `--source` URI as its source.
- Profile key `templates.project_meta` (default `["status", "start"]`, also in Settings): the frontmatter fields the `[!info|project-meta]` bar shows, as `**Label** value` separated by ` · `. A new project wiki gets its bar from its frontmatter, and the `project-meta-format` fix renders the bar from the frontmatter when every part of it is such a field (a missing field is left out). A bar with manual text is reported and left as it is.
- The default project template sets `start: {month}` (new placeholder `{month}`: the month of creation as `YYYY-MM`), so a new project shows Status and Start in its `[!info|project-meta]` bar. Existing projects are not changed.
- The `[!info|project-meta]` bar uses labels in the profile's language (nl: `client` → **Klant**, `project-code` → **Projectcode**, `owner` → **Eigenaar**, `end` → **Einde**; other fields keep their name as label), and the profile maps `templates.project_meta_labels` (field → label) and `templates.project_meta_values` (frontmatter value → shown value for every field of the bar, such as `active = "actief"`), edited in `profile.toml`; two fields with one label are refused on load. A bar with an older built-in label (another locale, or before a profile label) still gets a fix. A bar such as `**Status** actief` with `status: active` and that value map is in order; Fix renders labels and values this way, and the frontmatter stays the source.

### Changed

- `bvault move --note <event> --to <wiki>` on an event or task now takes the owner route of Move note in the plugin (`move_note::plan_owner_move`: Back, Finder, owner links, task category, a "Moved from" bubble) and writes like `bvault apply` (check, one transaction, `--allow-findings`, `bubble-vault.apply.v1`). A `--to` that is no dossier or contact wiki is refused; `--plain` keeps the plain folder move. Other notes move as before.
- `bvault write-check` and `apply`: a finding that moves along with a renamed file or folder no longer counts as new.
- **+ New wiki** from a folder that is no wiki area (for example `contacts` itself) puts the wiki in `folders.dossiers` instead of that folder.
- `bvault` exit codes: 0 clean, 1 findings (`check` now exits with 1 when it finds something), 2 error (was 1).
- `bvault check --json` prints a versioned object (`bubble-vault.check.v1`) with `checked`, `errors`, `warnings` and `findings` (now with `severity` and `target`) instead of a bare list. See `docs/cli-json.md`.
- Input dialogs: Enter saves and Shift+Enter starts a new line (Cmd/Ctrl+Enter still saves; Enter during IME composition does not). Enter confirms "Fix all".
- Sidebar: the **Fix** button is always clickable. A click checks the note afresh, applies every fix and moves loose text into bubbles, or says "Nothing to fix.". Loose text that Note to Bubbles can move shows as a check and counts in `Fix (n)`; "In order" appears only when that is done too.
- Sidebar: the checks of the open note fold away under **Details (n)** below the Fix button, one line each, with the Fix per check as an icon on hover. The folded or unfolded state stays between notes.
- Sidebar layout: Task is one row of four buttons (Status with the status as a chip, Plan and Deadline with their dates, Today); This note, Capture and Check are compact rows. Every action has its own icon (Plan `calendar-clock`, Today `sun`, Deadline `flag`, checks `file-search`, `folder-search`, `scan-search`), icons are neutral and the accent is kept for Fix and the status chip. "In order" is a status line with Fix beside it, tooltips name the command and its hotkey, and the profile line is a footer with the reload button.
- Checker view: a summary on top with the readable name and count of each rule (a click opens that group), groups folded by default with **Fix all (n)** after a confirmation, compact rows (note name, short folder, message on one line), grouping by rule or by folder and a filter on path or name. "Fixed automatically" is gone; after a fix a notice says how many were fixed.
- Task status, Plan, Today and Deadline can be set again to the value they already have, with an optional reason: a bubble records "Status stays …" or "Plan stays 2026-12-05", and an existing `updated` field is bumped. Before, the same status was an error.

## [1.1.0] - 2026-12-02

### Added

- Sidebar: the kind of the open note (navigation, wiki or event, from folder and name), a **Fix** button that applies every fix for that note at once, and a **Checks** list with a Fix per finding. The other actions sit under **More**.
- Rules `shortcuts` (Back and Finder buttons of folder notes) and `wiki-blocks` (blocks from `layout.wiki_blocks`), with the new profile section `[layout]`.
- **Add** in the sidebar and the command "Add to this note": a navigation page gets a new wiki in its folder (the inbox gets an event), a wiki gets a new event, an event gets a new bubble. New notes get their buttons and blocks at once; `[[layout.add]]` sets the frontmatter of a new wiki per folder.
- Rule `folder-out-of-place`: a dossier or contact directly in the contacts folder; the fix moves it to `people/`, `companies/` (from `contact_kind`) or the dossiers.
- Rules `event-frontmatter` (events need `type`, `created` and `event_date`; the fix fills them in from the name) and `event-source` (events need `source`). Quick Note now writes `event_date`.

### Changed

- `link-style` keeps aliases inside navigation callouts.
- Note to Bubbles also converts loose text inside the Activity section, below the last bubble.

### Fixed

- The checker panel no longer stays empty when it opens.

## [1.0.0] - 2026-12-02

### Added

- Settings tab (M5): every profile key, from author and language to folders, naming, Activity, task fields, capture and the mode of each rule. Changes are written into `.bubble-vault/profile.toml` and keep its comments and other keys; a reset button removes a key again; wrong values show an error and are not written. "Create with comments" writes the example profile.
- Tasks (M4): task status with a change bubble, Plan, Today and Deadline, Task from selection and Move note, in the plugin, the `obsidian://` bridge and the CLI (`bvault task …`, `bvault move`).
- Root `manifest.json`, `versions.json` and `RELEASING.md` for the Community plugins list.

- Checker (M3): the rules `folder-note-missing`, `readme-instead-of-folder-note`, `event-package-mismatch`, `name-case`, `stray-file-in-area-root`, `activity-not-last`, `bubble-malformed` and `link-style` next to `empty-folder`, each with a rule mode (`off`, `report`, `fix`) and stable finding ids.
- `bvault check --json` and `bvault fix <id> | --all`, with `--dry-run`, planned link updates behind `--with-links`, and checked renames, creates and folder deletes.
- Plugin checker view with the commands `check.note`, `check.folder` and `check.vault`: findings grouped by rule, a preview of planned fixes, Fix per finding and "Fix all automatic" after a confirmation. Empty folders go to the trash. The plugin now needs Obsidian 1.6.6.
- Obsidian plugin (`plugin/`): sidebar with Add Bubble, Note to Bubbles, Quick Note and Quick Task; commands with the action ids; text modals; `styles.css` for day headers, bubbles and the sidebar. The profile is read from `.bubble-vault/profile.toml` for every action.
- `crates/bubble-vault-wasm`: the core as WebAssembly, inlined into the plugin's `main.js`.
- Note to Bubbles in the core: loose paragraphs or a selection become bubbles, one per paragraph, a list stays one bubble.
- Route B: `obsidian://bubble-vault?do=<action>` and `bvault open <action>` (with `--print`). Edits on an open note keep the cursor and undo history.
- `bvault capture note|task`: Quick Note and Quick Task as a new inbox event package, with `--text` or `--stdin`, an atomic create that never overwrites, and a `[capture]` profile section (initial task state and source labels).
- Launcher examples in `examples/launchers/` (Raycast script commands and a generic shell script for Alfred, Shortcuts and hotkey tools), documented in `docs/launchers.md`.
- Design document (`docs/design.md`): concepts, profile, actions, the two launcher routes, rules, architecture and roadmap.
- Rust core: profile with versioned defaults, dates and localized day headers (`en`, `nl`), slugs, event package naming, Activity bubble rendering and insertion, the `empty-folder` rule, and the `WriteSet` change model.
- `bvault` CLI: `version`, `profile check`, `check`, `event path` and `bubble` with an atomic, drift-checked write.
- README with hero image, example profile, contributing and security guides.

### Changed

- Command, sidebar and modal names use sentence case ("Add bubble", "Note to bubbles", "Quick note", "Quick task").

[Unreleased]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.26.0...HEAD
[2.26.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.25.1...2.26.0
[2.25.1]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.25.0...2.25.1
[2.25.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.24.0...2.25.0
[2.24.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.23.0...2.24.0
[2.23.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.22.1...2.23.0
[2.22.1]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.22.0...2.22.1
[2.22.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.21.0...2.22.0
[2.21.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.20.2...2.21.0
[2.20.2]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.20.1...2.20.2
[2.20.1]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.20.0...2.20.1
[2.20.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.19.0...2.20.0
[2.19.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.18.0...2.19.0
[2.18.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.17.0...2.18.0
[2.17.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.16.0...2.17.0
[2.16.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.15.0...2.16.0
[2.15.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.14.0...2.15.0
[2.14.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.13.0...2.14.0
[2.13.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.12.0...2.13.0
[2.12.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.11.0...2.12.0
[2.11.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.10.0...2.11.0
[2.10.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.9.1...2.10.0
[2.9.1]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.9.0...2.9.1
[2.9.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.8.0...2.9.0
[2.8.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.7.1...2.8.0
[2.7.1]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.7.0...2.7.1
[2.7.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.6.2...2.7.0
[2.6.2]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.6.1...2.6.2
[2.6.1]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.6.0...2.6.1
[2.6.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.5.1...2.6.0
[2.5.1]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.5.0...2.5.1
[2.5.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.4.0...2.5.0
[2.4.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.3.1...2.4.0
[2.3.1]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.3.0...2.3.1
[2.3.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.2.0...2.3.0
[2.2.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.1.0...2.2.0
[2.1.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/2.0.0...2.1.0
[2.0.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/1.1.0...2.0.0
[1.1.0]: https://github.com/viggomeesters/obsidian-bubble-vault/compare/1.0.0...1.1.0
[1.0.0]: https://github.com/viggomeesters/obsidian-bubble-vault/releases/tag/1.0.0
