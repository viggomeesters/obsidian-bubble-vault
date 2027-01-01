# Rules

The checker runs these rules on a note, a folder or the whole vault. Each can be `off`, `report` or `fix` in the [profile](profile.md).

This page describes `main`. Features not yet in a release are listed under `[Unreleased]` in the [changelog](../CHANGELOG.md).

| Rule | Finds | Quick fix |
| --- | --- | --- |
| `empty-folder` | folders with no notes or attachments | delete the folder |
| `folder-note-missing` | a dossier or event package without `<dir>/<dir>.md` | create the wiki or event note |
| `readme-instead-of-folder-note` | `README.md` or `index.md` as folder note | rename to `<dir>.md` |
| `event-package-mismatch` | `20261202-foo/20261201-bar.md` | rename the note |
| `name-case` | names that break the naming case | rename |
| `activity-not-last` | a section after `## Activity` | move it above Activity; in an event, turn its sections into bubbles; report only when neither is safe |
| `stray-file-in-area-root` | loose files in an area root | offer "move to inbox" |
| `folder-out-of-place` | a dossier or contact directly in the contacts folder | move it to `people/`, `companies/` or the dossiers |
| `bubble-malformed` | bubbles without footer, days out of order | rewrite; a line inside a bubble that lost its `> ` gets it back when the footer follows without a blank line |
| `link-style` | aliased (unless `links.aliases = "keep"`) or path-qualified wikilinks (navigation buttons keep their labels); Markdown links that point to nothing | rewrite (broken Markdown links: report only) |
| `shortcuts` | a folder note without the Back and Finder buttons, or with a wrong Back or Finder button (`layout.finder`: `absolute`, `relative-check` for a vault synced between hosts, or `off`); an area root (a folder note directly under the vault root) needs a Back button only when the home note (`layout.home`) exists | rewrite the button callout |
| `wiki-blocks` | a wiki without the blocks in `layout.wiki_blocks` | insert them after the buttons |
| `event-frontmatter` | an event without `type`, `category`, `created`, `event_date`, `activity_contract` or the event classes in `cssclasses` (`[templates]`), or with a wiki class such as `folder-note` | add what is missing and drop the wiki classes; other fields stay |
| `event-source` | an event without `source` | empty event: its package folder; otherwise the source in the first bubble footer (such as `Note to Bubbles`) |
| `event-owner` | an event without an `[!event-owner]` block at the top, or whose block links another note than the wiki or inbox it is in | add the block under the buttons: the wiki or inbox the event is in and the status embed (`templates.event_status`, else `vault-event-status.base#Wiki status` when the vault has that Base); a stale link is pointed at that owner |
| `event-unassigned` | an event or task in the inbox, straight under an area root or at the vault root: it belongs to no dossier or contact wiki | none: Assign to dossier picks the owner |
| `event-legacy` | an event with parts of the old capture format: an empty `vault-event-detail` block next to the status embed, an `[!event-context]` that only repeats the title, a day header with the bare date, a `text` block that repeats the bubble's first line, or the keys `task-id`, `capture-id`, `capture` (and `name` when it repeats the title). Also the traces of an older vault tool: the keys `legacy_source_anchors`, `request_sha256`, `uitvoerder` (not in a task when `[tasks.create]` names it as a field) and `history`; a `source_path` into the vault that no longer exists (with `source_observed_sha256`; not when the note names `source_vault` or `source_archive`); `<!-- viggobsidian:… -->` comment lines in bubbles; a `[Vorige versie](_source-assets/….md.txt)` line (the file stays); and `### Bijdrage` blocks above Activity, or any other `###` block there whose first line is such a byline (`### Status · 🟠 in progress · 26 Oct 2026` with `` `12:26 · Codex · vault-task` ``). Dated packages in the system folder are checked too, and other notes inside an event package lose their dead keys, comments and previous-version links (their `source_path` stays). | removes or rewrites those parts; the day header gets the long date in the profile's language; each such block becomes a bubble in Activity with the time, author and source of its byline, dated from that line, the heading's own date, the nearest dated heading above it, or `created`; another heading opens the bubble in bold, without its date |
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
| `navigation-content` | an Activity section or other content on a navigation page: the home note (`layout.home`), an area-root folder note or a `layout.navigation` folder note; a page with `layer: wiki` keeps its text | each bubble moves verbatim, with its day header, into its own event package in the inbox (date, time and source from its day header and footer) and the section leaves the page; text outside dated bubbles and other content: report only |
| `navigation-tile-style` | a CSS rule in an active snippet that styles one navigation tile (`a[data-href…]` under `.vault-dashboard`/`.vault-navigation`), on the page with the tile; rules for notes that no longer exist on the snippet | back up the snippet and remove only those rules |
| `raw-package` | with `[layers] raw`: a loose file in a raw folder, or a raw package without its folder note | move the file into its own package; create the folder note |
| `wiki-raw-link` | with `[layers]`: a wiki-layer note linking to a file inside a raw package | link to the package note |
| `schema-required` | with `[schema]`: a note a `[[schema.rules]]` entry matches (by `folder` and `match`) without one of its `required` fields, or with it empty | report only |
| `schema-value` | with `[schema]`: a value outside the rule's `values` (each list item checked), or a value that breaks its format in `[schema.formats]` (`date`, `month`, `bool`, `wikilink`; checked in every note) | report only |
| `schema-unique` | with `[schema]`: two notes a rule matches with the same value of a field in its `unique` list; the later path is reported | report only |

Each rule can be set to `off`, `report` or `fix` in the profile.
