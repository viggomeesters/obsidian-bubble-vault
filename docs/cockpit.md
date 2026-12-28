# Cockpit view

The Cockpit is a view for the left sidebar that can take the place of the file explorer, and of the Bubble Vault sidebar: the open note's panel is part of it. It shows what needs attention, not every folder: whether anything waits in the inbox, which dossiers have open work, which events sit in a dossier and where each one lives. Open it with the command **Open cockpit** (`bubble-vault:cockpit.open`), or turn on **Open on startup** under Settings → Bubble Vault → Cockpit.

It is a view on Bubble Vault's own model and writes nothing. The tasks and events come from the same lists as the [task cockpit](actions.md#task-cockpit): the core's task filter (`task::hidden`), its unprocessed-events rule (`processed::pending`) and its owner of each note (`captureOwners`). The counts follow the vault: a change to a note's title or properties, or a file created, renamed or deleted, draws the view again about a second later. Text typed in a note does not, and a Cockpit out of view (behind another tab, or in a collapsed sidebar) waits until it shows.

## From top to bottom

1. **Search** (*Find event or dossier*). Finds events and dossiers by title (every word, without case or accents; a match on the path comes after the title matches), up to 30 hits. Each hit shows where the note lives: its folder, without the dossiers folder in front (`house/20261201-roof`). Enter opens the first hit, Escape clears the field, Ctrl or Cmd+click opens in a new tab. While the field has text, only the hits show.
2. **Capture.** *Note*, *Task* and *Bookmark*: a quick capture into the vault, one click each.
3. **Header.** An empty container (`.bv-cockpit-header`) for the vault's CSS, for example a logo. The plugin draws nothing in it and hides it while it is empty. The view is a flex column, so a snippet can move it up with `order: -1`.
4. **The open note.** The heading shows its title and kind; a click on it folds the panel, and the cockpit remembers that. Below it the note's checks, each changed by a click on its value:
   - **Status** and **Plan**, for a task: its status and its plan date (and deadline, when set), each opening its menu; the plan menu has Start on top. Plan is marked when an open task has no date or one that has passed. *Done* closes the task, *Reopen* opens it again.
   - **Dossier**: the dossier of an event or task; a click moves it. *Choose a dossier* while it is still in the inbox. A wiki is its own dossier.
   - **Format**: whether the note follows the Bubble Vault format. *Check and fix* until that has run once for the note, then *In order* (a click checks again), *n to fix* with a **Fix** button, or *n to look at*; **Details** lists the checks, each with its own fix.

   Then the actions. The main one is the AI prompt: **Process with AI**, or **Pick up with AI** for an open task. Next to it the next item to add (*Bubble*, *Event* or *Wiki*), and ⋯ with the others by name: New task, Task from selection, Convert to task or note, and for an open task also Wait and the prompt that processes it into the wiki. Only the actions that apply to the note show. The separate sidebar (*Open sidebar*) keeps the large buttons, for who wants it on the right.
5. **Tools.** The tools of the settings as tiles, an icon over its label, each running a command of any plugin; the command's name shows as tooltip. A command without an icon takes the one its plugin shows elsewhere: on its ribbon button, else on a view it has open. Failing that, the tile shows the first letter of its label (give it an icon as the third part, see below). A tool whose command does not exist (its plugin is off, or the id is wrong) shows a warning icon, dimmed. Without tools the row is hidden.
6. **Inbox (n).** Every package folder and loose note directly under the profile's inbox folder, as `bvault inbox list` counts them (the inbox's own folder note and hidden names left out), newest first: by `created`, else the date in the name, undated last. Chips per kind filter the list; a second click on a chip clears it. The kind is read from the note: a task note is a **task**; a mail export (`.eml`, `.msg`), a message id in the frontmatter or the word *mail* in the name, `type`, `category`, `source` or `tags` is a **mail**; an audio file or a word such as *opname*, *recording* or *transcript* is a **recording**; anything else is a **note**. **Process** opens the first item of the list as filtered, so the newest, and lights it up in the list.
7. **Dossiers (n).** **Process** in the heading copies one AI prompt that processes the unprocessed events of every dossier (as *Process all* in the task cockpit); the button says *Working…* and then *Copied*. The dossier wikis under the dossiers folder that have open work, most work first. Each row shows its open tasks (a check-list badge) and its events not yet processed into the wiki or changed since (a filled badge in the accent colour), with the full text as tooltip, and a thin bar under the row for its open work against the busiest dossier. A row unfolds to the events of that dossier, newest first, each with its path; a task among them has a check icon and a new event an accent-coloured icon. The file button on a row opens the wiki. The dossiers without open work are folded into one line, *37 quiet dossiers*, that unfolds to the same rows.

8. **Profile line.** At the very bottom: the profile in use, a check of the folder or the whole vault (each writes a report note in the inbox) and Reload.

The labels of the inbox and dossiers follow the profile's `locale` (`en` or `nl`).

## Tools

Settings → Bubble Vault → Cockpit → **Tools** takes one button per line, as `command id | label | icon`. **Add command** picks a command by name, as in the command palette, and adds its line. The label is the text on the tile (without one, the command id), so keep it to a word; the icon is a [Lucide](https://lucide.dev) name, and without one the command's or its plugin's own icon is used. Empty lines and lines starting with `#` are skipped. A command id is the plugin id and the command's own id joined by a colon. A click on a tool whose command does not exist, or that cannot run now (for example an editor command with no note open), says so in a notice.

A command that opens a view in the same sidebar (such as the Recent files list) shows that view instead of the Cockpit, as it does from the command palette; leave such a command out, or move the other view to the other sidebar.

```text
# Cockpit tools
bubble-vault:tasks.cockpit | Task cockpit
daily-notes | Today's note | calendar-days
app:open-settings | Settings | settings
```

The tools only run commands; Bubble Vault bundles nothing of the other plugins. These two settings live in the plugin's own data (`data.json`), not in the profile.

## Styling

The view uses Obsidian's CSS variables only, so it follows the theme. A vault snippet can set its accent and fill the header:

```css
.bv-cockpit-view {
  --bv-cockpit-accent: #f37021; /* counts, Process, tinted chips and badges, new events */
}
.bv-cockpit-header {
  display: block;
  height: 48px;
  background: url("logo.svg") left center / contain no-repeat;
}
```

Pick an accent that the theme's `--text-on-accent` reads well on: the new badges put that text colour on the accent.

The classes, all stable:

| Class | What |
|---|---|
| `.bv-cockpit-view` | the view's content element; holds `--bv-cockpit-accent`; `.is-searching` while the search field has text |
| `.bv-cockpit-header` | the empty header container |
| `.bv-cockpit-search`, `.bv-cockpit-search-input`, `.bv-cockpit-search-icon` | the search field |
| `.bv-cockpit-hits`, `.bv-cockpit-hit` (`.is-event`, `.is-dossier`) | the search results |
| `.bv-cockpit-body` | the sections below the search; hidden while searching |
| `.bv-cockpit-section[data-section="inbox" \| "dossiers"]` | a section; `.bv-cockpit-section-head`, `.bv-cockpit-section-title`, `.bv-cockpit-count`, `.bv-cockpit-section-body` inside |
| `.bv-cockpit-process` (`.is-pressed`, `.is-busy`, `.is-copied`) | the Process buttons, at the inbox and at the dossiers; busy and copied are for the one at the dossiers |
| `.bv-cockpit-chips`, `.bv-cockpit-chip[data-kind]` (`.is-active`), `.bv-cockpit-chip-count` | the inbox chips; `data-kind` is `mail`, `recording`, `note` or `task` |
| `.bv-cockpit-list`, `.bv-cockpit-item[data-kind]` (`.is-missing`, `.is-picked`) | the inbox items; `.is-picked` is the one *Process* opened |
| `.bv-cockpit-dossiers`, `.bv-cockpit-dossier[data-path]` (`.is-open`, `.is-quiet`) | the dossier rows; `.bv-cockpit-dossier-head`, `.bv-cockpit-dossier-toggle`, `.bv-cockpit-open` inside |
| `.bv-cockpit-badges`, `.bv-cockpit-badge` (`.is-tasks`, `.is-new`), `.bv-cockpit-badge-icon`, `.bv-cockpit-badge-count` | the badges of a dossier |
| `.bv-cockpit-work` | the bar under a busy dossier; its width comes from `--bv-cockpit-work` (0 to 1) |
| `.bv-cockpit-note` (`.is-open`), `.bv-cockpit-note-toggle`, `.bv-cockpit-note-head`, `.bv-cockpit-note-title`, `.bv-cockpit-note-kind`, `.bv-cockpit-note-body` | the folding panel of the open note and its heading; the body also carries `.bv-sidebar` and `.bv-np` |
| `.bv-np-line` (`.is-ok`, `.is-problem`), `.bv-np-mark`, `.bv-np-label`, `.bv-np-value` | a check of the open note: its mark, name and value |
| `.bv-np-change` (`.is-asking`, `.is-late`, `.is-today`), `.bv-np-caret` | a value that a click changes, and the arrow of one that opens a choice |
| `.bv-np-actions`, `.bv-np-main`, `.bv-np-button`, `.bv-np-more`, `.bv-np-icon`, `.bv-np-text` | the actions: the main one, the other buttons with text, ⋯, and the parts of a button |
| `.bv-np-summary` | the Details line |
| `.bv-cockpit-footer` | the profile line at the bottom; also carries the sidebar's `.bv-status` |
| `.bv-cockpit-events`, `.bv-cockpit-event` (`.is-new`, `.is-task`) | the events of an unfolded dossier |
| `.bv-cockpit-quiet` (`.is-open`), `.bv-cockpit-quiet-toggle` | the folded quiet dossiers |
| `.bv-cockpit-capture-bar`, `.bv-cockpit-capture` | the capture buttons under the search |
| `.bv-cockpit-tools`, `.bv-cockpit-tool[data-command]` (`.is-missing`), `.bv-cockpit-tool-icon`, `.bv-cockpit-tool-label`, `.bv-cockpit-tool-letter` | the tiles under the open note, their icon and label, and the letter of a command without an icon |
| `.bv-cockpit-icon`, `.bv-cockpit-words`, `.bv-cockpit-name`, `.bv-cockpit-path`, `.bv-cockpit-chevron`, `.bv-cockpit-empty`, `.bv-cockpit-more` | the parts of a row |

The view type is `bubble-vault-finder`, for a snippet that targets its leaf (`.workspace-leaf-content[data-type="bubble-vault-finder"]`).
