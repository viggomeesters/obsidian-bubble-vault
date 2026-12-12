# Actions

Everything Bubble Vault does is an action. This page lists them, the Bases views and the code blocks the plugin renders. For the command line see [cli.md](cli.md).

This page describes `main`. Features not yet in a release are listed under `[Unreleased]` in the [changelog](../CHANGELOG.md).

## In the plugin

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
| Wait | `task.wait` | Sets the waiting state and plans the task 3 workdays ahead (`tasks.waiting_workdays`) |
| Move note | `note.move` | Moves a package and updates links |
| Assign to dossier | `note.assign` | Moves an event or task into a dossier or contact wiki |
| AI prompt | `note.ai-prompt` | Copies a prompt to process the unprocessed events of a wiki, or one event, into the wiki |
| Check | `check.note`, `check.folder`, `check.vault` | Runs the rules in the checker panel |
| Task cockpit | `tasks.cockpit` | Opens the task cockpit in a tab (also the ribbon icon) |
| Check report | `report.folder`, `report.vault` | Runs the rules on a folder (and below it) or the whole vault and keeps the findings as a note in the inbox |

## Task cockpit

The task cockpit (always in English) shows the open tasks of the whole vault (command or ribbon icon *Task cockpit*), or of one dossier as a code block in its wiki:

````markdown
```bubble-tasks
```
````

The block shows the tasks of the dossier or contact wiki the note belongs to (its folder and below), and New task puts a task there; `scope: vault` in the block shows the whole vault. Place it outside a callout: a summary callout squeezes it into a narrow column.

- **Tiles**: Today, Overdue, Waiting, No date and Open. Click one to see only its tasks; click again for all.
- **Focus** groups the open tasks into Overdue (plan date or deadline before today), Today, Next 7 days, Waiting on, No plan date, Later and Backlog. **Status** groups them per profile state; **Dossier** (vault-wide only) per owning wiki, the inbox last. **Recently closed** lists the ten closed tasks whose notes changed last. A dossier without tasks shows one line with the New task button.
- **Row buttons**: the round check closes the task with the done state (it asks for an optional reason) or reopens a closed one; Start sets in progress, the arrow plans the next workday, the hourglass is Wait. The ⋯ menu sets any status, plans today, next Monday or a picked date, clears the plan date, sets a deadline, assigns an inbox task to a dossier and opens the note.
- **New task** asks for the task, a dossier (vault-wide; empty means the inbox) and an optional plan date. In a dossier's block the task goes in that dossier. No bubble is added to the wiki.

Every button writes through the same core actions as the commands and `bvault task`, so each change is logged as a bubble on the task. The cockpit leaves out tasks in hidden, ignored and templates folders, and those that `tasks.hide_paths` and `tasks.hide_fields` hide (see [profile.md](profile.md)); `bvault task list` leaves out the same tasks.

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
