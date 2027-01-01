# bvault for scripts

`bvault` is meant to be called by other tools, for example an agent that writes notes. This page describes what such a tool can rely on. Every JSON object that `bvault` prints has a versioned `schema`; a new field may be added within a version, but a field is never renamed or removed without a new schema version.

## `bvault check`

```bash
bvault check --vault ~/Notes --json
bvault check --vault ~/Notes --folder dossiers/house --json
bvault check --vault ~/Notes --paths inbox dossiers/house/house.md --json
bvault check --vault ~/Notes --changed-since HEAD~1 --json
```

`--paths` takes one or more vault-relative paths (until the next flag), `--folder` one folder. Only findings whose path is one of them, or lies inside one, are reported and counted; a path that does not exist is an error. Without them the whole vault is checked.

`--changed-since <rev>` takes the files git sees as changed or added since that revision (`git diff <rev>` plus untracked files that are not ignored, so uncommitted and staged changes count) and checks them as `--paths` would. Paths are relative to the vault, which may be a folder inside the repository. A renamed file counts under its new name. File names are matched to the vault in any Unicode form (git on macOS prints composed names for files stored decomposed). Deleted files are left out; a link to one is reported by the usual rules only when the note that holds the link changed too. Folders are not in the list, so folder findings (such as an empty folder or a missing folder note) are not reported. With no changed files nothing is checked (`checked` is 0, exit 0). Outside a git work tree, with an unknown revision or together with `--paths` or `--folder` it is an error (exit 2).

```json
{
  "schema": "bubble-vault.check.v1",
  "checked": 4,
  "errors": 1,
  "warnings": 1,
  "findings": [
    {
      "id": "stray-file-in-area-root:inbox/loose.md",
      "severity": "warning",
      "rule": "stray-file-in-area-root",
      "path": "inbox/loose.md",
      "line": null,
      "message": "File sits directly in inbox/; give it its own package or folder.",
      "auto": false,
      "fix": [{ "op": "rename", "from": "inbox/loose.md", "to": "inbox/20261202-loose/20261202-loose.md" }],
      "target": "inbox/20261202-loose/20261202-loose.md"
    }
  ]
}
```

`checked` is the number of files and folders in scope. A finding's `id` is what `bvault fix <id>` takes. Its `severity` is `error` when the profile sets the rule to `fix`, and `warning` when it is set to `report`. `fix` is the write set that resolves it (`null` when it has to be resolved by hand); `auto` tells whether `fix --all` applies it. `target` is the path the fix writes, when it differs from `path`. [`fixtures/check.json`](fixtures/check.json) is the full output for a small vault; a test keeps it identical to what `bvault` prints.

Up to version 1.1.0, `check --json` printed a bare list of findings.

## Write sets

A write set is a list of planned changes, the same model the plugin and `bvault fix` use:

```json
{
  "schema": "bubble-vault.write-set.v1",
  "changes": [
    { "op": "create", "path": "dossiers/garden/garden.md", "content": "# Garden\n" },
    { "op": "replace", "path": "dossiers/house/house.md", "before": "# House\n", "after": "# Home\n" },
    { "op": "rename", "from": "dossiers/house", "to": "dossiers/home" },
    { "op": "delete-empty-folder", "path": "old" },
    { "op": "copy", "from": "/…/Downloads/plan.pdf", "to": "dossiers/home/raw/plan/plan.pdf", "size": 48213, "sha256": "…64 hex characters…" }
  ]
}
```

Paths are relative to the vault and use `/`, except the `from` of a `copy`, which is an absolute path outside the vault. Unknown fields and unknown `op` values are refused. The changes run in order, so a `replace` after a `rename` uses the new path.

- `create` refuses when the path exists.
- `replace` refuses when the file no longer holds `before`. A file that already holds `after` counts as done.
- `rename` refuses when `to` exists (a change of case only is allowed).
- `delete-empty-folder` refuses when the folder holds a note or attachment; system files such as `.DS_Store` do not count.
- `copy` copies any file, binary or text, from outside the vault to `to` without changing it. It refuses when `from` is not absolute or lies inside the vault, when `to` exists or is a note (`.md`; a note comes as `create` with its text), or when `from` does not have exactly `size` bytes and the lowercase hex SHA-256 `sha256` before anything is written. The staged copy, the file at `to` and the original are checked again during the transaction; a difference undoes every step. The original is only read. The plugin refuses a `copy`; only `bvault` applies it.

### `bvault write-check`

```bash
bvault write-check --vault ~/Notes --json < plan.json
```

Applies the write set to the vault in memory, runs every rule, and prints only the findings the write set would add. A finding that already exists, only moves to another line, or moves along with a file or folder the write set renames, is not new. Nothing is written.

```json
{
  "schema": "bubble-vault.write-check.v1",
  "ok": false,
  "changes": 1,
  "errors": 1,
  "warnings": 0,
  "findings": [
    {
      "id": "folder-note-missing:dossiers/garden",
      "severity": "error",
      "rule": "folder-note-missing",
      "path": "dossiers/garden",
      "line": null,
      "message": "Folder has no note; expected garden.md.",
      "auto": true,
      "fix": [
        { "op": "create", "path": "dossiers/garden/garden.md", "content": "---\ntype: collection\n…" },
        { "op": "create", "path": "dossiers/garden/garden-events.base", "content": "…" }
      ],
      "target": "dossiers/garden/garden.md"
    }
  ]
}
```

The findings have the same shape as in `check`.

### `bvault apply`

```bash
bvault apply --vault ~/Notes --json < plan.json
```

Runs the same check, then applies the write set as one transaction: every new content is first written to a staging folder in the profile folder (`.bubble-vault/staging-…`, on the same disk as the vault), then moved into place. When a step fails, every earlier step is undone and the error ends with `nothing written`. When the write set would add findings, `apply` writes nothing unless you pass `--allow-findings`. `--dry-run` checks without writing.

Two cases fall outside "nothing written". If a file appears in a folder that the write set deletes while `apply` runs, every change is in place but the error says so and keeps that file in the staging folder. And the transaction covers failing steps, not a crash or a killed process: then a staging folder with the earlier content may stay behind in `.bubble-vault/`. The next `apply` removes staging folders older than an hour, so recover anything you need from one before then.

```json
{
  "schema": "bubble-vault.apply.v1",
  "applied": true,
  "dry_run": false,
  "changes": [{ "op": "create", "path": "dossiers/garden/garden.md" }],
  "findings": [],
  "skipped_links": []
}
```

`changes` summarises each change without its content. `skipped_links` lists files in ignored folders whose links to a moved file were left as they are (see `move` below).

## `bvault move <folder> <target>` and `bvault package <note>`

```bash
bvault move dossiers/house dossiers/home --vault ~/Notes --dry-run --json
bvault package inbox/idea.md --vault ~/Notes --json
```

Both plan a write set (the renames plus the link updates they need) and then behave exactly like `bvault apply` on it: same check, same transaction, same `bubble-vault.apply.v1` output, same `--dry-run` and `--allow-findings`. `move` moves the folder into `<target>` when that is an existing folder, and otherwise renames it to `<target>`; when the folder's name changes, its folder note `<name>/<name>.md` is renamed along. `package` renames `<note>` to `<slug>/<slug>.md` in the same folder (with `naming.case = "any"` the name is kept as it is). Links are rewritten in every note the snapshot reads, in `.base` files (wikilinks, and quoted paths of moved files and folders, such as `file.inFolder("dossiers/house")` or `"dossiers/house/" + file.name`) and in `.canvas` files (wikilinks and the `file` of each card). A name at the vault root (no `/`) could be any value, so it is only rewritten inside `file.inFolder(…)` and as a canvas `file`. Strings with escapes (`\`) are left as they are. Files in ignored folders (`folders.ignore`, such as `archive`) are left as they are and listed under `skipped_links` (a field of `bubble-vault.apply.v1`, empty for other commands) and as `links left in …` lines; `--include-ignored` rewrites them too. `.obsidian` and other hidden folders are never touched. A profile folder, a folder holding a hidden folder, or a note that already has its own folder is refused (exit 2).

## `bvault assign <note> <owner>`

```bash
bvault assign inbox/20261201-roof/20261201-roof.md dossiers/house --vault ~/Notes --json
bvault assign inbox/20261201-roof/20261201-roof.md "Garden" --new --vault ~/Notes --dry-run --json
```

Moves an event or task package into the dossier or contact wiki folder `<owner>` and behaves like `package` on the result: same check, transaction and `bubble-vault.apply.v1` output. The note's own edit (Back, Finder, frontmatter links to the old wiki, the task category of the new wiki unless it was set by hand, and the bubble "Assigned to [[owner]]") is one `replace` at its old path, followed by the renames; a taken name gets `-2`, `-3` …. With `--new`, `<owner>` is the name of a new dossier: its files and its tile on the dossiers page come first in the write set. An `<owner>` with a `/` or `\` (such as `contacts/people/Ada Lovelace`) is instead a new wiki in that parent folder, made from its navigation page with that folder's wiki template: the last part is the title and its slug the folder (`contacts/people/ada-lovelace/ada-lovelace.md`). A path out of the vault, or one where the wiki would land elsewhere (a taken name gets no `-2` here, a folder that is no wiki area no dossier), is refused (exit 2). A note that is not an event or task, a folder that is not a wiki, or the wiki it is already in is refused (exit 2).

## `bvault wiki new <title> --in <folder>`

```bash
bvault wiki new "Ada Lovelace" --in contacts/people --vault ~/Notes --json
bvault wiki new "Garden" --in dossiers --vault ~/Notes --dry-run --json
```

Makes a wiki the way **+ New wiki** does from the navigation page of `<folder>` (`<folder>/<name>.md`): a dossier, or a person or organization contact card, from the profile's wiki template for that folder (`[[templates.wiki]]`), with a new random `{id}`, the Bases of the template's `blocks` and a tile on the navigation page. A taken name gets `-2`, `-3` …, with its own id. Output, check and transaction are those of `apply` (`bubble-vault.apply.v1`, `--dry-run`, `--allow-findings`, `--at`). A folder whose folder note is missing, the inbox, or a wiki instead of a navigation page is refused (exit 2); a nested folder such as `contacts/people` needs to be in `layout.navigation` to be a navigation page. Where + New wiki would put the wiki elsewhere (from a top-level folder that is no wiki area it goes to the dossiers folder), the CLI refuses and names the folder to use. `<folder>` is relative to the vault: `./` and doubled slashes are dropped, an absolute path or `..` is refused.

## `bvault move --note <event> --to <wiki>`

```bash
bvault move --note inbox/20261201-roof/20261201-roof.md --to dossiers/house --vault ~/Notes --json
```

On an event or task, `move --note` takes the same route as Move note in the plugin: like `assign`, with the bubble "Moved from [[old]] to [[new]]" (source `Move note`), and the same check, transaction and `bubble-vault.apply.v1` output (`--dry-run`, `--allow-findings`, `--include-ignored`, `--at`). `--to` is the wiki's folder or its note. A `--to` that is no dossier or contact wiki is refused (exit 2), unless `--plain` is given: that moves the package into the folder as it is, as every other note moves (`bubble-vault.result.v1`). `--plain` without `--note` is an error. An event is a dated package note (`<slug>/<slug>.md`), as in the plugin; a loose note always takes the plain move.

## `bvault processed <note> --target <wiki>[#Heading]`

```bash
bvault processed inbox/20261201-call/20261201-call.md --target dossiers/house#Roof --vault ~/Notes --json
```

Marks a source as processed into a wiki: `wiki_status: processed`, `wiki_processed_on` (`--on`, else the day of `--at`) and `wiki_target: "[[wiki]]"` or `"[[wiki#Heading]]"` on the source. The wiki itself is not changed: a wiki is the readable knowledge document and gets no Activity bubbles. `--target` is the wiki's folder or its note, optionally with `#Heading`; a target that is no existing dossier or contact wiki is refused (exit 2). It is safe to repeat: a field that already holds the value (quoted or not) is left alone, and a source that is already processed keeps its day unless `--on` is given. A repeat plans nothing (`nothing to do`). Another `--target` changes only `wiki_target`. A wiki as source is refused. Output, check and transaction are those of `apply` (`bubble-vault.apply.v1`, `--dry-run`, `--allow-findings`, `--expect-sha256` for the source).

## Source ids

`[identity] keys = ["mail_id", "url"]` in the profile names frontmatter fields that identify a note across the whole vault. An importer passes `--source-id <key>=<value>` to `capture note|task|bookmark`, `raw adopt` and `task stage`: when a note outside the ignored and hidden folders (and templates) already holds that value, the command writes nothing and prints that note with `existing: true` (`bubble-vault.result.v1`, or `bubble-vault.package.v1` with the package's `id` for `raw adopt` and `task stage`); otherwise the new note gets the field. Two notes with the same value refuse the command (exit 2), as does a key that is not in `[identity] keys`. `id` cannot be an identity key, and the new note never gets a value that differs from one its planner set (a cleaned-up `url`, say): that refuses the command. Only plain scalar values match (no lists or trailing comments). `bvault resolve --key <key>=<value>` prints the one note with that value (`bubble-vault.resolve.v1` with `key`, `value`, `path`); none or more than one is exit 2. To report notes that share a value, add a `[[schema.rules]]` without `folder` and `match`, with `unique = ["mail_id"]` (rule `schema-unique`, report only).

## `bvault adopt plan|apply|recover`

```bash
bvault adopt plan --vault ~/Notes > plan.json
bvault adopt apply plan.json --vault ~/Notes --dry-run --json
bvault adopt recover --vault ~/Notes --json
```

`adopt plan` compares the vault's folders with the profile's folders and always prints one object; it writes nothing:

```json
{
  "schema": "bubble-vault.adopt-plan.v1",
  "fingerprint": "5f0c…",
  "renames": [
    {"from": "00-inbox", "to": "inbox"},
    {"from": "inbox/00-inbox.md", "to": "inbox/inbox.md"}
  ],
  "links": ["HOME.md"],
  "conflicts": [
    {"path": "20-daily", "target": "daily", "reason": "daily exists too; merge them by hand"}
  ],
  "include_ignored": false,
  "skipped_links": ["archive/old-plan.md"],
  "write_set": {"schema": "bubble-vault.write-set.v1", "changes": ["…the renames, then the link updates…"]}
}
```

A folder matches a profile folder, or a folder a profile folder sits in (`contacts` for `contacts/people`), when it has the same parent after that parent's own rename and the same name apart from a leading number of one to three digits (`00-`, `10 `, `01. `; a year such as `2024-` is part of the name) and letter case. Folder notes are found in any letter case. It is renamed when it is the only match and the profile folder does not exist yet; its folder note is renamed along. Every other match is listed under `conflicts` and left as it is, as is a folder that holds a hidden folder. `links` lists the notes, `.base` and `.canvas` files whose links are rewritten, as for `move`; files in ignored folders are listed under `skipped_links` unless `adopt plan --include-ignored` is given, which `include_ignored` records so `adopt apply` rebuilds the same plan; `write_set` holds every change (renames first, then the link updates). `fingerprint` identifies the vault's paths and note texts; hidden files and folders do not count.

`adopt apply <plan>` refuses (exit 2, nothing written) when the vault's fingerprint differs from the plan's, when the plan no longer matches the profile, or when `.bubble-vault/adopt-recovery.json` is left from an earlier adopt. Otherwise it behaves like `bvault apply` on the plan's write set plus the creation of `.bubble-vault/adopt-recovery.json`, which holds the undo as a `bubble-vault.write-set.v1` document: same check (rules that now apply to the profile folders give new findings; pass `--allow-findings`), one transaction, the `bubble-vault.apply.v1` output.

`adopt recover` applies that undo in one transaction and renames the recovery file to `.bubble-vault/adopt-recovered-<n>.json`; nothing is deleted. It does not check findings, since it restores the old layout, but it refuses when a note it would restore was edited since. With `--json` it prints `bubble-vault.apply.v1` with an empty `findings`.

## Move journal and `bvault move recover`

```sh
bvault move recover --vault ~/Notes [--dry-run] --json
```

`move`, `package` and `assign` write their plan (a `bubble-vault.write-set.v1` document) to `.bubble-vault/move-recovery.json` before a plan of two or more changes is applied, and remove it when the transaction ends with everything or nothing in place (the disk decides, not the error). The file stays only when the vault is partly done: the process stopped halfway, or undoing a failed step failed too; the error then ends with `the move is partly done: run bvault move recover to undo it`. While it is there, `move`, `package` and `assign` refuse (exit 2) with a pointer to `move recover`.

`move recover` finds how far the stopped run got: one past the last change of the plan that is in place on disk (the transaction applies changes in order). Changes in that range whose old state is fully back (left by an undo that failed halfway) are skipped. It undoes the rest, last first, in one transaction: a rename goes back, an edit gets its old text back (refused when the note was edited since), and a created or copied file is moved to `.bubble-vault/move-recovered-<n>/<path>`, never deleted. Deleted empty folders are made again afterwards, parents first. Only then is the journal renamed to `.bubble-vault/move-recovered-<n>.json`, so a run that fails before that can be repeated. When the vault no longer fits the journal it refuses (exit 2, `the vault no longer matches …`) and writes nothing. With `--json` it prints `bubble-vault.apply.v1` with `journal_changes` (the plan's length), `undone` (how many changes it undid), `recreated_folders`, `journal_kept_as` and an empty `findings`.

A run that finished but crashed before removing the journal is undone completely by `move recover`; to keep its result, remove the journal instead. Folders the move made for its targets may stay behind empty after recover. Other writers (`apply`, `adopt apply`, `wiki new`, `task stage`, the Obsidian plugin) do not look at the journal; a note they change in between makes recover refuse.

## `bvault fix --stdin`

```bash
generate-note | bvault fix --stdin --path inbox/20261202-call/20261202-call.md --vault ~/Notes --json
```

Cleans one note's text before another tool saves it. The text on stdin is checked as if it were at `--path`, and every fix that only changes that note's text is applied in turn (for example `link-style`, `event-frontmatter` or `shortcuts`). Fixes that rename, create or delete are not applied. With `--vault` the rules see that vault and its profile, for links and folders; without it they use the default profile and an empty vault. Nothing is written to disk.

Without `--json` the cleaned text goes to stdout and the findings that are left to stderr. With `--json`:

```json
{
  "schema": "bubble-vault.note-fix.v1",
  "path": "inbox/20261202-call/20261202-call.md",
  "after": "…the cleaned note…",
  "applied": [],
  "remaining": []
}
```

`applied` and `remaining` hold findings in the same shape as in `check`. The exit code is 0 when nothing is left and 1 when findings remain.

## Other commands

With `--json` these print one object as well:

| Command | `schema` | Fields |
| --- | --- | --- |
| `fix <id>`, `fix --all` | `bubble-vault.fix.v1` | `dry_run`, `fixed` (`id`, `changes`), `skipped` (`id`, `error`) |
| `bubble`, `capture`, `task …` with `--note`, `move` with `--note` (not an event, or `--plain`) | `bubble-vault.result.v1` | `applied`, `dry_run`, `path` (the note), `changes` (full write set); a `bubble` repeated with the same `--invocation` gives `applied: false` and empty `changes` |
| `capture bookmark` | `bubble-vault.result.v1` | as above, plus `existing`: `true` when a note in the target folder already has the URL, with `--anywhere` (or when `url` is in `[identity] keys`) a note anywhere in the vault outside ignored folders and templates (two are exit 2), or anywhere in the vault has the `--source-id`; then `path` is that note, `applied` is `false` and `changes` is empty. `capture note|task` with `--source-id` add `existing` the same way |
| `capture note\|task` with `--into`, `--route` or `--placed-by` | `bubble-vault.result.v1` | as for `capture`, plus `owner` (the wiki folder it went to, `null` for the inbox), `routed` (`owner` is set), `reason` (why, one line), `matches` (the owner names found in the text: `owner`, `term`, `field` = `slug`, `title`, `name`, `alias` or `route_keyword`), `suggested` (for an inbox capture: the likeliest owner folder, or `null`). With `--source-id` and a note that already holds that source, the output is the plain `capture` result with `existing: true`, without these fields: nothing was placed |
| `task create` | `bubble-vault.result.v1` | as for `capture`, plus `refused` (`similar` when a task is probably the same and `--allow-similar` was not given, else `null`; then `applied` is `false`, `path` is `null`, `changes` is empty and the exit code is 1), `task` (`id`, `title`, `owner` (`null` for the inbox), `kind`, `priority`, `assignee`, `plan`, `deadline`, `done_when`, as given in the input; `null` when not given, also when `[schema]` fills in a default, and `id` also when refused), `duplicates` and `related` (at most four each, best first: `id`, `title`, `status`, `closed`, `owner`, `path`, `score` from 0 to 1; a match on a `search` word alone can have score 0). Problems with the input are one `bubble-vault.error.v1` whose `error` lists them all, one per line |
| `event path` | `bubble-vault.path.v1` | `path` |
| `task stage`, `raw adopt` | `bubble-vault.package.v1` | `id`, `path` (the package note), `file` (where the source is now), `source`, `applied`, `dry_run`, `changes` (`op` and paths), `findings` (new ones; any refuse the write without `--allow-findings`, exit 1). With `--source-id` and a note that already has it: `existing: true`, `applied: false`, that package's `id`, `path` and `source`, `file: null`, empty `changes`; a matching note without an `id` is no package and refuses the command (exit 2). The source note itself never counts as the existing note. For a mail export `raw adopt` adds `unchanged` (true when the same mail with the same bytes is already in the vault; nothing is written) and `mail` (`message_id`, `date`, `subject`, `manifest`, `attachments`) |
| `resolve <id>` | `bubble-vault.resolve.v1` | `id`, `path` |
| `resolve --key <key>=<value>` | `bubble-vault.resolve.v1` | `key`, `value`, `path` |
| `find <question>` | `bubble-vault.find.v1` | `query`, `scope` (`null` = whole vault), `status` (`found` or `no_evidence`), `hits` (`path`, `title`, `heading`, `line`, `quote`, `matched` (the question stems found), `score`), `note` (only with `no_evidence`) |
| `task list` | `bubble-vault.tasks.v1` | `today`, `scope` (`null` = whole vault), `tasks` (`path`, `title`, `state` (the profile state id, `null` when the status matches none), `status` (the raw value), `plan`, `deadline`, `closed`, `bucket`) |
| `inbox list` | `bubble-vault.inbox.v1` | `today`, `inbox` (the folder), `items` (`path`, `package`, `title`, `type`, `date`, `age`, `files`) |
| `log` | `bubble-vault.log.v1` | `total` (entries after `--action`), `unreadable` (lines that are not JSON objects), `entries` (the last `--lines`, oldest first: `at`, `action`, and when set `path`, `result`, `messages`, `error`, `stack`) |
| `prompt <note>` | `bubble-vault.prompt.v1` | `note`, `wiki`, `events` (the unprocessed events it covers), `prompt` (the text) |
| `backlog` | `bubble-vault.backlog.v1` | `total` (events in all rows), `owners` (most events first; without `--owner` only wikis with events: `owner` (the folder), `wiki`, `count`, `events` (`path`, `type`, `date` (`event_date`, else the date the file name starts with), `wiki_status`; `null` when not set)); per wiki the same events as `prompt <wiki>` |
| `profile check` | `bubble-vault.profile.v1` | `ok`, `source`, `version`, `locale`, `templates` (`""` = none), `layers` (`raw`, `wiki`; `""` = off) |
| `version` | `bubble-vault.version.v1` | `version`, `commit`, `profile_version`, `schemas` |

`bvault find "<question>" [--scope <folder>] [--limit <n>]` searches the notes outside ignored, hidden and templates folders by their words, locally: no network, no embeddings and no index. Common words of the profile's `locale` are dropped and the rest are cut to a simple stem, so `gerepareerd` finds `reparatie` and `repaired` finds `repair`; a note word that starts or ends with a question word of four letters or more counts too (`lekkage` finds `daklekkage`). Frontmatter is not searched. A note needs at least half of the question's words; hits are ranked by how many words they hold, then by where (the note's title and file name above headings above body lines; the folders above a note do not count). `matched` lists the question words found as stems (`repar`, not `gerepareerd`). `line` is counted from 1 and `quote` is that line without quote marks, so the source can be checked. An empty result has `status: "no_evidence"`: no note matched these words, which does not mean the fact is absent from the vault. Both `found` and `no_evidence` exit with 0; a question of only common words is an error (exit 2). A question about a password, token, key, access code, login or other secret is refused (exit 2); that refusal is a courtesy. The real guard is the quote: a line that names a secret or reads like `password: …` or `API_KEY=…` is never quoted. Another matching line is quoted instead, or `quote` is `[line withheld: looks like a secret]` with its `line`.

`bvault task list [--scope <folder>] [--all]` lists the notes with `type: task` outside ignored, hidden and templates folders (`folders.templates` and `<folders.system>/templates`), and writes nothing. Each open task gets one `bucket`: `overdue` when the deadline (`[tasks] deadline_field`) is before today, `today` when the deadline is today or the plan date (`[tasks] plan_field`) is today or earlier, `scheduled` when it has only later dates, and `unplanned` without either. A date that is not `YYYY-MM-DD` (such as `2026-12-01T09:00`) counts as absent but is still printed. Without `--json` each task is one line: bucket (or `closed`), path, title, status and its dates. A task whose status is a state with `closed = true` in `[tasks] states` (by default `done` and `cancelled`; a profile that lists its own states marks them itself, else every task counts as open) is left out, unless `--all` is given; then it comes last with `closed: true` and `bucket: null`. A status that matches no state counts as open. Open tasks are sorted by bucket, then by their earliest date (the deadline for `overdue`), then by path. `--today` sets the date to compare with.

`bvault inbox list` lists what still waits directly under `[folders] inbox`, and writes nothing. Each item is a package folder or a loose note; the inbox's own folder note and files that are not notes are left out. For a package `path` is its main note (`<name>/<name>.md`), or the folder when it has none, and `files` counts its other files, in subfolders too, leaving out hidden ones (a name starting with `.`). `title` is the first `# ` heading, else the name; `type` is the note's frontmatter `type`. `date` is `created` (its first ten characters), else a valid `YYYYMMDD` prefix of the name, else `null`; `age` is the days from `date` to today (negative for a later date). Items are sorted oldest first, undated last, then by path. Without `--json` each item is one line: date, age, path, title, `[type]` and `+N file(s)`. A profile with an empty inbox folder, or an inbox folder that does not exist, is an error. A note the check leaves unread (in an ignored folder, or a symlink) shows only its name and name date. `--today` sets the date to compare with.

`changes` in `fix` and `apply` list each change without its content (`op` and its paths). `task` and `move` without `--note`, and `open`, hand the action to Obsidian and print no JSON.

`bvault version --require <range>` exits with 2 when this `bvault` is not in the range, so a script can pin the engine before it relies on the schemas. A range is a comma-separated list of comparators (`>=`, `>`, `<=`, `<`, `=`), each with a version of one to three numbers: `>=1.1, <2`. A version without a comparator means `=`, and a shorter version covers every version it starts: `1.1` (or `=1.1`) is 1.1.0 up to 1.1.x, `<2` is below 2.0.0. The profile key `engine` takes the same range; an engine outside it refuses the profile.

When a command fails with `--json`, it prints `{"schema": "bubble-vault.error.v1", "error": "…"}` on stdout; the message is also on stderr. A refused `--expect-sha256` adds `"code": "changed_since_read"`.

### `--expect-sha256`

`bubble`, `apply`, `move`, `package`, `assign`, `processed` and `task status|plan|deadline|today --note` take `--expect-sha256 <sha256>` or `--expect-sha256 <path>=<sha256>` (repeatable; the hash is 64 hex characters, any case). Before anything is written, each named file must still have that SHA-256 (of its exact bytes); otherwise the command fails with exit 3, `code: "changed_since_read"` and nothing written, and the caller reads the file again. A missing file is refused the same way. A bare hash is the command's own note (`--note`, `<note>`, the folder note of `move <folder>`, and for `apply` the single `replace` of the write set; with more than one, name the path). The check uses the text the plan was made from (for `apply`: the file on disk), and when a file changes after that, before the write, the write set's drift check refuses it with the same exit 3 and `code`. Other commands refuse the flag (exit 2). This replaces a claim or lease: two writers of the same note collide on the hash.

`bubble-vault.apply.v1` and `bubble-vault.result.v1` carry `sha256`: an object from vault path to the SHA-256 of every file the command writes text to (and of the command's own note when it only moves it; `apply` has no own note), at its path after the write, ready for the next `--expect-sha256`. A dry run lists the hashes the write would give; a write refused because of findings lists none.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Done, and nothing to report. |
| 1 | Findings: `check` found some in scope, `fix --stdin` left some, `write-check` found new ones, or `apply` (or `move`, `package`, `adopt apply`) refused because of them. |
| 2 | Error: bad arguments, an invalid profile, or a read or write that failed. Nothing was written (see `apply` for the exceptions). |
| 3 | `changed_since_read`: a file named by `--expect-sha256` changed or is gone. Nothing was written. |
