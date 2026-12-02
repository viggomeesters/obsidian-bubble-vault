# bvault for scripts

`bvault` is meant to be called by other tools, for example an agent that writes notes. This page describes what such a tool can rely on. Every JSON object that `bvault` prints has a versioned `schema`; a new field may be added within a version, but a field is never renamed or removed without a new schema version.

## `bvault check`

```bash
bvault check --vault ~/Notes --json
bvault check --vault ~/Notes --folder dossiers/house --json
bvault check --vault ~/Notes --paths inbox dossiers/house/house.md --json
```

`--paths` takes one or more vault-relative paths (until the next flag), `--folder` one folder. Only findings whose path is one of them, or lies inside one, are reported and counted; a path that does not exist is an error. Without them the whole vault is checked.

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
    { "op": "delete-empty-folder", "path": "old" }
  ]
}
```

Paths are relative to the vault and use `/`. Unknown fields and unknown `op` values are refused. The changes run in order, so a `replace` after a `rename` uses the new path.

- `create` refuses when the path exists.
- `replace` refuses when the file no longer holds `before`. A file that already holds `after` counts as done.
- `rename` refuses when `to` exists (a change of case only is allowed).
- `delete-empty-folder` refuses when the folder holds a note or attachment; system files such as `.DS_Store` do not count.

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
      "fix": [{ "op": "create", "path": "dossiers/garden/garden.md", "content": "# Garden\n" }],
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
  "findings": []
}
```

`changes` summarises each change without its content.

## `bvault move <folder> <target>` and `bvault package <note>`

```bash
bvault move dossiers/house dossiers/home --vault ~/Notes --dry-run --json
bvault package inbox/idea.md --vault ~/Notes --json
```

Both plan a write set (the renames plus the link updates they need) and then behave exactly like `bvault apply` on it: same check, same transaction, same `bubble-vault.apply.v1` output, same `--dry-run` and `--allow-findings`. `move` moves the folder into `<target>` when that is an existing folder, and otherwise renames it to `<target>`; when the folder's name changes, its folder note `<name>/<name>.md` is renamed along. `package` renames `<note>` to `<slug>/<slug>.md` in the same folder (with `naming.case = "any"` the name is kept as it is). A profile folder, a folder holding a hidden folder, or a note that already has its own folder is refused (exit 2).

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
| `bubble`, `capture`, `task …` with `--note`, `move` with `--note` | `bubble-vault.result.v1` | `applied`, `dry_run`, `path` (the note), `changes` (full write set) |
| `event path` | `bubble-vault.path.v1` | `path` |
| `profile check` | `bubble-vault.profile.v1` | `ok`, `source`, `version`, `locale` |
| `version` | `bubble-vault.version.v1` | `version`, `commit`, `profile_version`, `schemas` |

`changes` in `fix` and `apply` list each change without its content (`op` and its paths). `task` and `move` without `--note`, and `open`, hand the action to Obsidian and print no JSON.

`bvault version --require <range>` exits with 2 when this `bvault` is not in the range, so a script can pin the engine before it relies on the schemas. A range is a comma-separated list of comparators (`>=`, `>`, `<=`, `<`, `=`), each with a version of one to three numbers: `>=1.1, <2`. A version without a comparator means `=`, and a shorter version covers every version it starts: `1.1` (or `=1.1`) is 1.1.0 up to 1.1.x, `<2` is below 2.0.0. The profile key `engine` takes the same range; an engine outside it refuses the profile.

When a command fails with `--json`, it prints `{"schema": "bubble-vault.error.v1", "error": "…"}` on stdout; the message is also on stderr.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Done, and nothing to report. |
| 1 | Findings: `check` found some in scope, `fix --stdin` left some, `write-check` found new ones, or `apply` refused because of them. |
| 2 | Error: bad arguments, an invalid profile, or a read or write that failed. Nothing was written (see `apply` for the exceptions). |
