# Actions

Everything Bubble Vault does is an action. This page lists them, the Bases views and the code blocks the plugin renders. For the command line see [cli.md](cli.md).

This page describes `main`. Features not yet in a release are listed under `[Unreleased]` in the [changelog](../CHANGELOG.md).

## In the plugin

| Action | What it does |
| --- | --- |
| **Add bubble** | Appends a bubble to the Activity of the open note, with a day header when the day is new. In the sidebar, **New bubble** does this. |
| **Note to bubbles** | A command; in the sidebar, Fix does it as part of its round. Moves the loose paragraphs below the title and those typed inside the Activity section, or the selected ones, into bubbles. A list stays one bubble. Headings, callouts, code, tables, comments and embeds stay where they are; an image embed is loose content and moves with its paragraph. In a daily note (`YYYY-MM-DD.md` in the daily folder) without a selection, the text of every section above Activity becomes one bubble on the day of the note: it starts with the heading path in bold (`**Today · Meetings**`), takes the time its first line starts with (`14:00 Call`), and a heading that is left with nothing below it is removed; an empty heading that nothing moved from stays. Text above the first heading becomes a bubble per paragraph, without a label. A daily of a day still to come is written on today. A bubble without a time of its own gets the time of the run, also under an earlier day. |
| **Quick note / Quick task** | Creates a new event note in the inbox, whatever note is open, and opens it. A task shows its status as a bubble too. |
| **Task status** | Changes the status of a task and logs it as a bubble, with an optional reason. |
| **Plan / Today / Deadline** | Sets or clears the plan date (`work_date`) or deadline (`due`) of a task and logs it as a bubble (`Plan: 2026-12-05 → 2026-12-07`). |
| **Task from selection** | Asks for a task name (the selection's first line is proposed), makes a task note next to the note with the selection in its first bubble, and replaces the selection with a link to the task. |
| **New task** | On a wiki or event: asks what needs doing, makes a task note in the same dossier with a link back, and adds a bubble here that links to the task. |
| **Quick bookmark** | Keeps a URL as a note in the inbox. The same URL anywhere in the vault (ignored folders and templates left out) opens that note instead. |
| **Move note** | A command: moves the note, or its whole package folder, to another folder. Obsidian updates the links. On an event or task it does Assign to dossier; the sidebar has the dossier row for that. |
| **Assign to dossier** | On an event or task: the same move into a dossier or contact wiki (or a new dossier), sets the task category for that wiki, puts the `[!event-owner]` block with the wiki below the buttons and adds the bubble "Assigned to [[wiki]]". `bvault assign <note> <owner> [--new]` does it from the command line. |
| **Fix** | A click always runs a full round: it checks the note, applies every fix and shows what is left. The sidebar runs no check by itself, so before a click the button is neutral (`Fix`); loose text, read from the note itself, already shows as a red `Fix (1)`. After a click it is green ("In order") when the note has no checks and red while it has: `Fix (n)` or, when nothing can be fixed automatically, `n checks · see Details`. The result stays until the note changes or another note is opened. |
| **Check: This folder / Whole vault** | Makes a check report note in the inbox: totals, then per rule every note with its message. The checker panel stays under the commands `check.*`. |

### The sidebar

The sidebar has one layout for every kind of note, so nothing moves when you open another note. A part that does not apply stays in its place, dimmed; a click on it says why it does nothing.

- **Capture**: Note, Task and Bookmark, always at the top.
- **The note**: its kind and name, then its dossier. An event or task in a dossier names it (click to move it to another dossier); one without a dossier shows the warning *No dossier yet* (click to assign one). On a wiki the row says the note is the dossier. Below it: the Fix state next to the button for the next item (**New bubble**, **New event** or **New wiki**), and the AI button.
- **The AI button** says what it copies: **Close with AI** on an open task (the cockpit's prompt, aimed at closing it: the task is set in progress and planned for today; the arrow next to it copies the prompt that processes the task into its wiki), **Process with AI** on an event or a closed task, **Process events with AI** on a wiki.
- **This note**: **New task**, **Sub task** (Task from selection) and **To task** / **To note** (Convert).
- **Task**, on a task: the round check (done, or reopen), the status (a menu of the states), the plan date and the deadline, and **Start**, **Today**, **Plan** and **Wait**. They are the cockpit's buttons: each opens the popup that asks why (required), offers the same menus and writes the same bubble.
- **The footer**: the profile, **Check** for a report on this folder or the whole vault, and reload.

The commands keep their own behaviour: `task.today` and `task.wait` from the command palette or a hotkey write at once, without the popup.

## Action ids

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
| Wait | `task.wait` | Sets the waiting state and plans the task 3 days ahead (`tasks.waiting_days`; workdays with `tasks.workdays`) |
| Move note | `note.move` | Moves a package and updates links |
| Assign to dossier | `note.assign` | Moves an event or task into a dossier or contact wiki |
| AI prompt | `note.ai-prompt` | Copies a prompt: to process the unprocessed events of a wiki, or one event, into the wiki; on an open task, to pick the task up (it is set in progress and planned for today, as in the cockpit) |
| AI prompt for all dossiers | `vault.ai-prompt` (command and buttons, not the URI) | Copies one prompt to process the unprocessed events of every dossier: the full path of each wiki and how many events wait. Contacts are left out |
| Check | `check.note`, `check.folder`, `check.vault` | Runs the rules in the checker panel |
| Task cockpit | `tasks.cockpit` | Opens the task cockpit (tasks, unprocessed events and dossiers) in a tab, also the ribbon icon |
| Cockpit | `cockpit.open` | Opens the Cockpit view in the left sidebar: inbox, dossiers with open work, search and tools (see [cockpit.md](cockpit.md)) |
| Check report | `report.folder`, `report.vault` | Runs the rules on a folder (and below it) or the whole vault and keeps the findings as a note in the inbox |

## Task cockpit

One place to work from (command *Open task cockpit* or the ribbon icon), always in English, with five areas as pills: Triage, Tasks, Events and Dossiers show their counts (the items to sort out, open tasks, unprocessed events, active dossiers); Log has no count. The cockpit remembers its area, view, calendar span and the order of the dossiers.

- **Triage** (first): what to sort out before the work. **In the inbox** lists everything directly in the inbox, as the Cockpit's inbox counts it (mails, recordings and notes as well as tasks, done or cancelled ones too, newest first): a task shows as its task row, anything else with its kind, its date and buttons to assign it to a dossier and to copy its AI prompt. Then the tasks, open or closed, without a dossier outside the inbox, the open tasks whose status the profile does not know, and the open tasks whose plan date or deadline has passed (plan again or close); a task shows once, in the first group it fits. The groups have no AI button for the whole group: each item is sorted out on its own. The tab's count is the sum.
- **Tasks**: the open tasks of the vault, in five views. **Today** shows Overdue and Today only. **Focus** groups the tasks into Overdue (plan date or deadline before today), Today, Next 7 days, Waiting on, No plan date, Later and Backlog; **Status** groups them per profile state; **Dossier** per owning wiki, the inbox last, in the order picked in the sort menu at the top right: name A–Z (the default, so a dossier keeps its place while its tasks are closed), name Z–A, most tasks, fewest tasks, or earliest date (the dossier whose task has the earliest plan date or deadline first, those without a date last). **Calendar** shows a week (or, with the toggle, a month) with each open task on the earliest of its plan date and deadline; a task whose date has passed sits on today. Drag a task onto a day to plan it there; tasks without a date wait in a No date tray to be dragged. A right click on a task in the calendar opens the task menu. **Recently closed** lists the ten closed tasks whose notes changed last. The round check closes a task with the done state or reopens it; the calendar opens one menu to start or plan the task: Start on top for a task not yet started (sets in progress and, when the task has no plan date, plans it for today), then today, +1 day, +3 days, the weekend, next Monday, +1 week, a picked date, clear and the deadline; the hourglass is Wait; the status button (◉) sets any status and the folder button assigns an inbox task to a dossier or moves it to another, both on every row, closed tasks included; the robot copies the AI prompt for the task (`ai.task_prompt`: the task and its dossier as absolute paths, for an agent to pick it up on its own; the default prompt has one session close the task: read the whole note, work out what it asks and where it stands (the dossier and its other open tasks, a duplicate cancelled only after a yes), ask what is unclear in one survey round, log it all as a bubble (with a wikilink to each related open task of the dossier and how they belong together), propose how to go on and set the status itself (done, cancelled with the reason, waiting, or in progress with a plan date); an open task not yet in progress moves to in progress with the bubble "Picked up with AI.", without asking a reason, and an open task whose plan date has passed or is empty is planned for today); the robot in the head of a group copies one prompt for all tasks of that group (`ai.tasks_prompt`: each task with its dossier, for one main agent session that starts one session per task with the same instructions) and plans every open task of the group whose plan date has passed for today, leaving its status and tasks without a plan date as they are; the ⋯ menu shows or hides the details and opens the note in a new tab; moving a task to another dossier writes the bubble "Moved from … to …"; a right click on a calendar task shows both menus. A click on a task row, outside its title and buttons, opens the row and shows below the title its **last update** (the last bubble) and its **assignment** (the sections above Activity that say something, such as Context, and the first bubble), so the note need not be opened; a second click closes it, and the ⋯ menu has the same as Show details and Hide details. An opened row stays open until it is closed or the cockpit tab is. **New task** asks for the task, a dossier (empty: the inbox) and an optional plan date.
- **Events**: the events not yet processed into their dossier's wiki (`wiki_status` is not `processed`, or the note changed after `wiki_processed_on`; an event with `wiki_status: skip` needs no processing, see [Plugin API](plugin-api.md)), per dossier, in the order of the same sort menu (earliest date: the dossier with the oldest waiting event first). Each dossier has buttons to open its wiki and to copy the AI prompt that processes these events. Open tasks stay on the Tasks tab; a closed task whose outcome is not in the wiki yet is listed. Events in the inbox are left to the inbox round.
- **Dossiers**: a table, one row per dossier, with the columns *Open tasks* (open/all) and *New events* (unprocessed/all), each a button to that list, and the row's buttons; on a narrow pane the buttons are left out; by default only the dossiers with an open task or unprocessed event, busiest first, with *Show all dossiers* for every wiki and a filter field. Each row has buttons for a new task or note in that dossier and for copying the dossier's AI prompt, which processes its unprocessed events into the wiki. A click on a count opens its area. **Process all** copies one prompt for the unprocessed events of every dossier, whatever the filter shows.
- **Log**: what changed in the tasks, read from the bubbles in their Activity: the last 14 days by day, newest first, with *Show older* for 14 more; a bubble without a time comes after the timed ones of its day. A row shows the time, the task (a link), the change (the bubble's first line, such as `Status: To do → Done`), its reason or the rest of the bubble, the dossier and the author. The filters: *Status* (bubbles of the task commands with source `Task status`, other than dates), *Dates* (their `Plan` and `Deadline` bubbles) and *Notes* (every other bubble). Only notes changed since the first day shown are read, and only while the Log is open.

Every button first opens a small popup that asks why (required); a screenshot pasted there (⌘V) is saved as an attachment next to the task. The change, the reason and the screenshot embeds become one bubble on the task, written through the same core actions as the commands and `bvault task`. The cockpit leaves out tasks in hidden, ignored and templates folders, and those that `tasks.hide_paths` and `tasks.hide_fields` hide (see [profile.md](profile.md)); `bvault task list` leaves out the same tasks.

The text popups of Quick note, Quick task, New task, Add bubble, Add event and the optional reason of a status or date change take a pasted screenshot too. With an existing note it is embedded below the text in the same bubble; with a new note it becomes a bubble of its own in that note.

Vault files dropped on a note become one bubble that links to them: on an event or a daily anywhere, on a dossier anywhere in reading view and under Activity in the editor (elsewhere the editor inserts its own link). A dragged folder stands for its folder note, `folder/folder.md`; a folder without one is skipped with a notice. The drag is read from the app's drag manager, so it works from the file explorer and from any list that starts a file drag the same way.

## Task views in Bases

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
