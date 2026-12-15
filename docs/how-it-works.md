# How Bubble Vault works

One profile drives two front ends, the Obsidian plugin and the `bvault` CLI, which share one Rust core.

## The building blocks

Bubble Vault is a way of keeping an Obsidian vault tidy and alive, packaged as one plugin plus a small command-line tool:

- **Dossiers.** Every ongoing topic is a folder with a wiki note of the same name (`dossiers/new-office/new-office.md`). No `README.md`, no `index.md`, no loose files.
- **Event notes.** Anything that happens on a date gets its own package, `20261202-call-with-supplier/20261202-call-with-supplier.md`, next to the dossier it belongs to.
- **Daily notes.** `daily/2026-12-02.md` is a timeline too: add bubbles to it, or write under headings and let Fix turn each section into a bubble.
- **Activity bubbles.** Every note ends with an `## Activity` section: a dated timeline of short messages, written by you, by a launcher hotkey or by an assistant.
- **Vault rules.** Empty folders, missing folder notes, mismatched event packages and other drift are found and, where it is safe, fixed with one click.

All of this is driven by one **profile** file, so your folder names, language, task states and rule strictness are yours to choose.

```markdown
## Activity

> [!activity-day|2026-12-02] Wednesday 2 December 2026

> [!activity-message|human] Alex
> Delivery moves to Friday.
> Keys at reception.
>
> *09:12 · Alex · Quick Note*
```

## Architecture

```text
            ┌──────────────── profile.toml ────────────────┐
            ▼                                              ▼
  Obsidian plugin (TypeScript)                    bvault CLI (Rust)
  sidebar · commands · checker view               launchers · scripts · agents
            │                                              │
            └──────────►  bubble-vault-core (Rust)  ◄──────┘
                          compiled to WASM for the plugin
                          snapshot in → findings / planned writes out
```

The core never touches the disk. It reads a snapshot and returns a **write set**: `Create`, `Replace { before, after }`, `Rename` or `DeleteEmptyFolder`. The plugin or the CLI applies it, and refuses when the file changed in the meantime. That makes every action previewable, safe to retry and identical in Obsidian and on the command line.

### Two routes for launchers

Quick capture has to work while you are in another app. The CLI therefore routes actions two ways:

| Route | Actions | How |
| --- | --- | --- |
| **A — headless** | Quick note, Quick task, checks, anything with `--note <path>` | Writes the file directly and atomically. Obsidian may be in the background or closed. |
| **B — active note** | Add bubble, Note to bubbles, task actions on the open note | Hands the action to the plugin through `obsidian://bubble-vault?do=…`, opened in the background, so the cursor and undo history stay intact. |

Any launcher that can run a shell command (Raycast, Alfred, Shortcuts, a hotkey daemon) can drive Bubble Vault.
