# Cockpit view

The Cockpit is a view for the left sidebar that can take the place of the file explorer. It shows what needs attention, not every folder: whether anything waits in the inbox, which dossiers have open work, which events sit in a dossier and where each one lives. Open it with the command **Open cockpit** (`bubble-vault:cockpit.open`), or turn on **Open on startup** under Settings → Bubble Vault → Cockpit.

It is a view on Bubble Vault's own model and writes nothing. The tasks and events come from the same lists as the [task cockpit](actions.md#task-cockpit): the core's task filter (`task::hidden`), its unprocessed-events rule (`processed::pending`) and its owner of each note (`captureOwners`). The counts follow the vault: a change to a note, or a file created, renamed or deleted, draws the view again within a second.

## From top to bottom

1. **Header.** An empty container (`.bv-cockpit-header`) for the vault's CSS, for example a logo. The plugin draws nothing in it and hides it while it is empty.
2. **Search** (*Find event or dossier*). Finds events and dossiers by title (every word, without case or accents; a match on the path comes after the title matches), up to 30 hits. Each hit shows where the note lives: its folder, without the dossiers folder in front (`house/20261201-roof`). Enter opens the first hit, Escape clears the field, Ctrl or Cmd+click opens in a new tab.
3. **Inbox (n).** Every package folder and loose note directly under the profile's inbox folder, as `bvault inbox list` counts them (the inbox's own folder note and hidden names left out), oldest first. Chips per kind filter the list; a second click on a chip clears it. The kind is read from the note: a task note is a **task**; a mail export (`.eml`, `.msg`), a message id in the frontmatter or the word *mail* in the name, `type`, `category`, `source` or `tags` is a **mail**; an audio file or a word such as *opname*, *recording* or *transcript* is a **recording**; anything else is a **note**. **Process** opens the first item of the list as filtered.
4. **Dossiers (n).** The dossier wikis under the dossiers folder that have open work: open tasks, or events not yet processed into the wiki or changed since (the **new** badge), most work first. A row unfolds to the events of that dossier, newest first, each with its path; a task among them has a check icon and a new event an accent-coloured icon. The file button on a row opens the wiki. The dossiers without open work are folded into one line, *37 quiet dossiers*, that unfolds to the same rows.
5. **Tools.** Buttons that run a command of any plugin. Empty by default; the section shows only when a tool is set.

The labels follow the profile's `locale` (`en` or `nl`).

## Tools

Settings → Bubble Vault → Cockpit → **Tools** takes one button per line, as `command id | label`. A line without a label shows the command id; empty lines and lines starting with `#` are skipped. A command id is the plugin id and the command's own id joined by a colon; you find it in the plugin's documentation, or in Settings → Hotkeys by hovering a command in some themes. A button whose command does not exist (its plugin is off) says so in a notice.

```text
# Cockpit tools
bubble-vault:tasks.cockpit | Task cockpit
daily-notes | Today's note
app:open-settings | Settings
```

The tools only run commands; Bubble Vault bundles nothing of the other plugins. These two settings live in the plugin's own data (`data.json`), not in the profile.

## Styling

The view uses Obsidian's CSS variables only, so it follows the theme. A vault snippet can set its accent and fill the header:

```css
.bv-cockpit-view {
  --bv-cockpit-accent: #f37021;          /* the count, Process, new badges and new events */
  --bv-cockpit-accent-rgb: 243, 112, 33; /* the same colour for the tinted chips and badges */
}
.bv-cockpit-header {
  display: block;
  height: 48px;
  background: url("logo.svg") left center / contain no-repeat;
}
```

The classes, all stable:

| Class | What |
|---|---|
| `.bv-cockpit-view` | the view's content element; holds `--bv-cockpit-accent` and `--bv-cockpit-accent-rgb`; `.is-searching` while the search field has text |
| `.bv-cockpit-header` | the empty header container |
| `.bv-cockpit-search`, `.bv-cockpit-search-input`, `.bv-cockpit-search-icon` | the search field |
| `.bv-cockpit-hits`, `.bv-cockpit-hit` (`.is-event`, `.is-dossier`) | the search results |
| `.bv-cockpit-body` | the sections below the search; hidden while searching |
| `.bv-cockpit-section[data-section="inbox" \| "dossiers" \| "tools"]` | a section; `.bv-cockpit-section-head`, `.bv-cockpit-section-title`, `.bv-cockpit-count`, `.bv-cockpit-section-body` inside |
| `.bv-cockpit-process` | the Process button |
| `.bv-cockpit-chips`, `.bv-cockpit-chip[data-kind]` (`.is-active`), `.bv-cockpit-chip-count` | the inbox chips; `data-kind` is `mail`, `recording`, `note` or `task` |
| `.bv-cockpit-list`, `.bv-cockpit-item[data-kind]` (`.is-missing`) | the inbox items |
| `.bv-cockpit-dossiers`, `.bv-cockpit-dossier[data-path]` (`.is-open`, `.is-quiet`) | the dossier rows; `.bv-cockpit-dossier-head`, `.bv-cockpit-dossier-toggle`, `.bv-cockpit-open` inside |
| `.bv-cockpit-badges`, `.bv-cockpit-badge` (`.is-tasks`, `.is-new`) | the badges of a dossier |
| `.bv-cockpit-events`, `.bv-cockpit-event` (`.is-new`, `.is-task`) | the events of an unfolded dossier |
| `.bv-cockpit-quiet` (`.is-open`), `.bv-cockpit-quiet-toggle` | the folded quiet dossiers |
| `.bv-cockpit-tools`, `.bv-cockpit-tool[data-command]` | the tool buttons |
| `.bv-cockpit-icon`, `.bv-cockpit-words`, `.bv-cockpit-name`, `.bv-cockpit-path`, `.bv-cockpit-chevron`, `.bv-cockpit-empty`, `.bv-cockpit-more` | the parts of a row |

The view type is `bubble-vault-finder`, for a snippet that targets its leaf (`.workspace-leaf-content[data-type="bubble-vault-finder"]`).
