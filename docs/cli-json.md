# bvault for scripts

`bvault` is meant to be called by other tools, for example an agent that writes notes. This page describes what such a tool can rely on. Every JSON object that `bvault` prints has a versioned `schema`; a new field may be added within a version, but a field is never renamed or removed without a new schema version.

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

Applies the write set to the vault in memory, runs every rule, and prints only the findings the write set would add. A finding that already exists, or only moves to another line, is not new. Nothing is written.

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

A finding's `severity` is `error` when the profile sets its rule to `fix`, and `warning` when it is set to `report`. `fix` is the write set that resolves it (empty when there is none), and `target` is the path that fix writes, when it differs from `path`.

### `bvault apply`

```bash
bvault apply --vault ~/Notes --json < plan.json
```

Runs the same check, then applies the write set as one transaction: every new content is first written to a staging folder in the vault, then moved into place. When a step fails, every earlier step is undone and the error ends with `nothing written`. When the write set would add findings, `apply` writes nothing unless you pass `--allow-findings`. `--dry-run` checks without writing.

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

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Done, and nothing new to report. |
| 1 | Findings: `write-check` found new ones, or `apply` refused because of them. |
