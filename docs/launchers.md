# Launchers

Quick Note and Quick Task have to work while you are in another app. They use **Route A**: the launcher runs `bvault capture`, which writes the new note straight to disk. Obsidian can be in the background or closed; it picks the file up through its own file watcher.

Every example reads two environment variables:

| Variable | Meaning | Default |
| --- | --- | --- |
| `BVAULT_VAULT` | your vault folder | `~/Notes` |
| `BVAULT_BIN` | the `bvault` binary | `bvault` on your `PATH` |

Install the binary first:

```bash
cargo install --path crates/bvault
```

## What a capture does

```bash
bvault capture note --vault ~/Notes --text "Call supplier
Delivery moves to Friday."
```

prints `inbox/20261202-call-supplier/20261202-call-supplier.md` and writes:

```markdown
---
type: note
created: 2026-12-02
captured: "2026-12-02T14:05"
source: "Quick Note"
---

# Call supplier

## Activity

> [!activity-day|2026-12-02] Wednesday 2 December 2026

> [!activity-message|human] Alex
> Call supplier
> Delivery moves to Friday.
>
> *14:05 · Alex · Quick Note*
```

A task also gets the status field from the profile (`status: "🔴 to-do"` by default). The inbox folder, the status field, the initial state and the source labels all come from the profile; see [`examples/profile.toml`](../examples/profile.toml).

The title is the first non-blank line, at most 100 characters. A taken name gets `-2`, `-3` and so on; an existing note is never overwritten. Text that starts with `--` goes through `--text=<value>` or `--stdin`.

## Bookmarks

```bash
bvault capture bookmark "https://example.com/guide?lang=en" --vault ~/Notes
```

prints `inbox/20261202-example-com-guide/20261202-example-com-guide.md`: an event note with `url: "https://example.com/guide?lang=en"` in its frontmatter and the URL as its first bubble (source `Quick Bookmark`). `--title` names the note instead of the host and path, and `--into <folder>` puts it in a dossier or other folder of the vault. Capturing a URL that a note in that folder already has prints that note and writes nothing; with `--json` the result says `"existing": true`. Only that folder is searched, not the rest of the vault. Only `http://` and `https://` URLs are taken, and user info such as `user:password@` is dropped before the URL is stored. No page is fetched.

## Raycast

Copy [`raycast-quick-note.sh`](../examples/launchers/raycast-quick-note.sh) and [`raycast-quick-task.sh`](../examples/launchers/raycast-quick-task.sh) into a Raycast script-commands folder, set `BVAULT_VAULT` at the top or in your shell profile, and give each a hotkey. Both run silently and show the saved path.

## Alfred

Make a workflow with a **Keyword** input ("qn", argument required) connected to a **Run Script** action (`/bin/sh`, input **with input as argv**):

```sh
BVAULT_VAULT="$HOME/Notes" /path/to/quick-capture.sh note "$1"
```

Use argv rather than `{query}`: Alfred pastes `{query}` into the script text, so quotes, backticks or `$(…)` in your note would be run as shell code.

Use a second keyword with `task` for Quick Task.

## macOS Shortcuts

Add **Ask for Input** (text) followed by **Run Shell Script** with *Pass input* set to *to stdin*:

```sh
BVAULT_VAULT="$HOME/Notes" /path/to/quick-capture.sh note
```

Give the shortcut a keyboard shortcut in its details. Multi-line input is kept as is.

## Any other tool

[`quick-capture.sh`](../examples/launchers/quick-capture.sh) works with anything that can run a shell command, such as a hotkey daemon or a terminal alias:

```sh
quick-capture.sh note "Keys at reception"
echo "Renew passport" | quick-capture.sh task
quick-capture.sh note "Idea" --open      # also show it in Obsidian (macOS)
```

Several text arguments are joined with spaces, so an unquoted `quick-capture.sh note Keys at reception` keeps all three words.

`--open` hands the new note to Obsidian with `open -g obsidian://open?…`, so Obsidian shows it without stealing focus.

## Times from another source

A launcher that forwards a message from elsewhere (a mail, a chat export) can pass the source's own time with `--at`, with `Z` or an offset; the bubble shows it in the profile's `[activity] timezone`. Without a known time, pass `--at unknown` or just the date, and the footer shows `—`. Add `--invocation <id>` with a stable id from the source when the launcher may run twice:

```sh
bvault bubble --vault "$VAULT" --note inbox/log.md --text "Delivery confirmed" \
  --at 2026-12-02T08:15Z --invocation mail-4711 --source Mail
```

## Windows

`bvault` builds on Windows, but it cannot read the local clock there yet. Pass the time yourself, for example from PowerShell:

```powershell
bvault capture note --vault $HOME\Notes --at (Get-Date -Format "yyyy-MM-ddTHH:mm") --text "Keys at reception"
```
