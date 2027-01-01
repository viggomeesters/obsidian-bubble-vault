# The `bvault` CLI

`bvault` does from a terminal, launcher or script what the plugin does in Obsidian. Install it as described in [install.md](install.md).

This page describes `main`. Features not yet in a release are listed under `[Unreleased]` in the [changelog](../CHANGELOG.md).

```bash
cargo build --release
./target/release/bvault check --vault ~/Notes
./target/release/bvault fix --all --dry-run --vault ~/Notes
./target/release/bvault event path --date 2026-12-02 --title "Call with supplier" --parent dossiers/new-office
./target/release/bvault bubble --vault ~/Notes --note dossiers/new-office/new-office.md --text "Keys at reception."
./target/release/bvault capture note --vault ~/Notes --text "Call supplier about delivery"
echo "Renew passport" | ./target/release/bvault capture task --vault ~/Notes --stdin
```

`check` lists every finding with its id and exits with 1 when there are any (0 when clean, 2 on an error); `--paths <path>…` or `--folder <dir>` limit it to part of the vault, `--changed-since <rev>` to the files changed in git since that revision, and `--json` prints a versioned JSON report for scripts; `[auto]` marks the fixes that `fix --all` applies, `[fix]` the ones you apply one at a time with `bvault fix <id>`. `fix --all` applies the `[auto]` fixes; `fix --all --rule <rule>` applies the fixes of one rule whatever its mode, and `--paths` or `--folder` keep it to part of the vault, so a large cleanup can run in rounds. A rename that changes links in other notes needs `--with-links`.

`capture` makes a new event package in the inbox, with the first line as title and the full text as the first bubble, and prints the new note's path. It never overwrites: a taken name gets `-2`, `-3` and so on. `--into <folder>` puts the note straight in a dossier or contact wiki instead; `--route auto` puts it in the one owner the text names by slug, title, `name`, `aliases` or `route_keywords` (whole words, case and accents ignored; a one-word name needs three letters, URLs, mail addresses and inline code in the text do not count, and a wiki with `route: false` is only suggested) and otherwise keeps it in the inbox with `suggested_owner` and `route_reason`; `--placed-by <name>` records who placed it, with an Activity bubble. See [design.md](design.md). Ready-made launcher scripts for Raycast, Alfred, Shortcuts and plain shells are in [launchers.md](launchers.md).

`bvault move <folder> <target>` moves a whole folder into `<target>` when that is a folder, and otherwise renames it to `<target>`; a folder note is renamed along with its folder. `bvault package <note>` turns a loose note into `<slug>/<slug>.md`. Both rewrite every link to the moved files in the vault's notes, `.base` files (wikilinks, paths and filters such as `file.inFolder("…")`) and `.canvas` files (the `file` of each card), leave the rest of each note (its `id` included) as it is, and write like `bvault apply`: one transaction, refused when it would add findings unless you pass `--allow-findings`. `--dry-run` and `--json` work as for `apply`. Files in ignored folders (such as `archive`) keep their links and are listed as a warning; `--include-ignored` updates them too (also for `bvault move --note` and `bvault adopt plan`). `.obsidian` is never touched. While `move`, `package` and `assign` write, their plan sits in `.bubble-vault/move-recovery.json`; if a run stops halfway, `bvault move recover --vault <dir>` undoes the part that was applied (new files go aside, nothing is deleted).

To bring an existing vault in line with the profile, `bvault adopt plan --vault <dir> > plan.json` lists, as JSON, the folders it would rename to the profile's folders (`00-inbox` → `inbox`), the notes whose links change, and the conflicts it leaves alone (for example when both `20-daily` and `daily` exist). Nothing is written. `bvault adopt apply plan.json --vault <dir>` applies that plan in one transaction, only while the vault is unchanged since the plan, and keeps the undo in `.bubble-vault/adopt-recovery.json`; `bvault adopt recover --vault <dir>` undoes it.

Tools that write notes themselves can let `bvault` check and apply their changes: `bvault write-check` lists the findings a write set would add, and `bvault apply` writes it as one transaction that is undone completely when a step fails. `bvault fix --stdin --path <note>` cleans a note's text before it is saved. The JSON formats are in [cli-json.md](cli-json.md).

The plugin keeps an action log in `.bubble-vault/log.jsonl`: one JSON line per applied change set, Fix result (what was done, skipped and left to fix by hand) and error with its stack, moved to `log.1.jsonl` past about 1 MB. It holds paths and messages, never note text. `bvault log --vault <dir> [--lines <n>] [--action <name>] [--json]` prints the latest entries, so you (or an agent) can read what went wrong without the developer console.

Both write atomically and never outside the vault, also not through a symbolic link. `bubble` also refuses when the note changed while it was planning. Add `--dry-run` to print the result instead. Without `--at` they read the local clock on macOS and Linux; on Windows, pass `--at` for now.

## A complete task in one command

`bvault task create` is for agents and scripts: it takes a whole task on stdin, gives it the next id, looks for tasks that are much alike and writes the note in one step. `capture task` stays the quick way to drop a thought in the inbox.

```bash
bvault task create --vault ~/Notes --author Claude <<'TASK'
title: Have the cargo bike serviced before the holiday
dossier: bikes
kind: action
priority: normal
assignee: Alex
search: bike repair, brakes
request: the brakes squeal again,
  can you put that on the list?
plan: 2030-01-07
deadline: 2030-02-01
deadline reason: the holiday starts on 2 February
depends on: T-12
done when: the brakes are quiet and the invoice is in the dossier

**Why:** the shop needs two weeks in spring.

- [ ] make an appointment
- [ ] take the bike there
TASK
```

The input is `field: value` lines, a blank line and an optional description in Markdown. An indented line goes on with the field above it; `request` and `done when` keep their line breaks. `source` takes a link or description of where the task comes from. `dossier` is a folder name, a path or `inbox`; dates also take `today`, `+N` and the other words of `task plan`. The Dutch field names (`titel`, `soort`, `prioriteit`, `uitvoerder`, `zoek`, `vraag`, `bron`, `klaar als`, `plandatum`, `uiterlijk`, `deadline reden`, `hangt af van`) work too. `bvault task create --help` lists them all.

- **Who said what:** `request` holds the user's literal words and is written in the name of the profile's `author`. Everything else is in the name of `--author`, which is required.
- **Required fields, ids and keys** come from `[tasks.create]` in the profile and allowed values from `[schema]`; see [profile.md](profile.md). Without them only a title is needed and the task gets no id.
- **All problems at once:** missing fields, wrong values, an unknown dossier or dependency are listed together (exit 2) and nothing is written.
- **Similar tasks first:** the title is compared with every task outside ignored folders, closed and cancelled ones included, and the `search` words with the open ones. When a task is probably the same, nothing is written (exit 1): update that task, or repeat with `--allow-similar`. Related tasks are only shown.

It prints the path, the similar tasks (or that there are none) and a small table with the number, title, priority, date and "done when"; `--json` gives the same as data. `--dry-run` does everything except writing. Creates on one machine wait for each other, so each gets its own number; two machines that sync the vault can still pick the same one.

`--author <name>` on this and the other task commands (with `--note`) says who writes: the profile's `author` is a person, any other name an agent, and the bubble shows it. `capture task --placed-by <agent>` writes the text in the agent's name as well; add `--author <you>` when the text is literally yours.

## Launchers and the open note

Launchers reach the open note through the CLI, which opens the link in the background:

```bash
bvault open bubble.add --vault ~/Notes --text "Keys at reception."
bvault open note.to-bubbles --vault ~/Notes --note dossiers/new-office/new-office.md
bvault open capture.task --vault ~/Notes --print   # only print the obsidian:// link
bvault task status done --vault ~/Notes --reason "Sent"   # the open note
bvault task deadline --vault ~/Notes --note inbox/20261202-roof/20261202-roof.md --date 2026-12-09
bvault task wait --vault ~/Notes --note inbox/20261202-roof/20261202-roof.md --reason "Asked the roofer"
bvault task plan --vault ~/Notes --note inbox/20261202-roof/20261202-roof.md --date next-monday
bvault task from-note --vault ~/Notes --note dossiers/house/house.md --lines 12-14 --title "Book the roofer"
bvault move --vault ~/Notes --note inbox/20261202-roof/20261202-roof.md --to dossiers/house
bvault task stage inbox/offer.pdf --vault ~/Notes --project dossiers/house --json
bvault raw adopt ~/Downloads/export.csv --vault ~/Notes --into dossiers/house --source https://example.com/export
bvault resolve HOUSE-T08 --vault ~/Notes
bvault prompt dossiers/house/house.md --vault ~/Notes
bvault backlog --vault ~/Notes --json
```

With `--note` the task commands and `move` edit the file directly, also when Obsidian is closed; `move` then updates the links itself. On an event or task, `move --note … --to <wiki>` goes into that dossier or contact wiki like Move note in the plugin (Back, Finder, owner links, task category and a "Moved from" bubble) and writes like `bvault apply`; a `--to` that is no such wiki is refused unless you pass `--plain`, which moves the package into that folder as it is (`--plain` only goes with `--note`). An event here is a dated package note (`<folder>/<slug>/<slug>.md`), as in the plugin; a loose note moves as it is. Without it they act on the note open in Obsidian.

The link is `obsidian://bubble-vault?vault=<name>&do=<action>&file=<path>&text=<text>`. Any app on your computer can open such a link, so the plugin only accepts the [action ids](actions.md#action-ids) and the checks. None of them deletes anything: they add bubbles, set task fields, create notes or move a note inside the vault.
