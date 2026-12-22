<p align="center">
  <img src="assets/hero.png" alt="Bubble Vault. Every topic in one place, with a running log you add to in a second. A note with an Activity timeline of message bubbles, next to the sidebar with the note's dossier and actions" width="100%">
</p>

<p align="center">
  An Obsidian plugin that keeps your vault tidy: one folder per topic, one note per event, and a timeline of short messages at the end of every note.
</p>

<p align="center">
  <a href="https://community.obsidian.md/plugins/bubble-vault"><strong>Get it in the Obsidian community directory</strong></a> · <a href="https://github.com/viggomeesters/obsidian-bubble-vault/releases/latest">Download the latest release</a> · <a href="docs/install.md">Install guide</a>
</p>

<p align="center">
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-a78bfa"></a>
  <a href="CHANGELOG.md"><img alt="Latest release" src="https://img.shields.io/github/v/release/viggomeesters/obsidian-bubble-vault?label=version&color=60a5fa"></a>
</p>

## See it

![A call with a supplier as its own note: the call is logged as a message, filed under the New office topic, with a follow-up message about the task it led to. The Bubble Vault sidebar is on the right.](docs/images/event-sidebar.png)

**Log what happened, where it belongs.** A phone call becomes its own note, filed under its topic, with the call itself and every follow-up as short dated messages.

![The New office topic with a timeline of two messages: the signed lease and the supplier quotes](docs/images/dossier-wiki.png)

**See the story of a topic at a glance.** The topic note keeps its own timeline: what was decided, and when.

![A task waiting on the landlord: its history shows to-do, in progress, then waiting with the reason, and the sidebar shows its status, plan date and deadline with the buttons Start, Today, Plan and Wait](docs/images/task-waiting.png)

**Tasks remember why they are stuck.** Change a status or a date and the task logs it, with the reason, so you never wonder what you were waiting for.

## Who it is for

You keep notes in Obsidian and they slowly drift: things land in the wrong folder, and the story of what happened is spread over daily notes, chat logs and task apps. Bubble Vault gives every ongoing topic one home and every note a running log.

- **One place per topic.** A project, a house move, a client: each is a folder with one main note. Calls, meetings and tasks sit next to it.
- **Add a line in a second.** Type a quick note from Obsidian, or from any app with a [launcher hotkey](docs/launchers.md); it lands in your inbox, ready to file under its topic with one click.
- **A vault that stays tidy.** Bubble Vault spots empty folders, misplaced notes and broken links, shows you what it would change, and fixes it only when you say so.

Your folder names, language, task states and how strict the checks are come from one settings file, so it fits the vault you already have.

## Get started

1. In Obsidian, open Settings → Community plugins, turn on community plugins if they are off, and choose **Browse**.
2. Search for **Bubble Vault** and choose **Install**, then **Enable**.
3. Open the sidebar with its ribbon icon and click **Note** to make your first quick note; add to its timeline with **New bubble**.

Bubble Vault is in Obsidian's [community directory](https://community.obsidian.md/plugins/bubble-vault), so updates arrive through Obsidian. Installing by hand from a release, building from source and the command-line tool are covered in the [install guide](docs/install.md).

## Under the hood

A small Rust core holds every rule and action. It runs as WebAssembly inside the plugin and as the `bvault` command-line tool, so Obsidian, launchers and scripts all make exactly the same changes. The core never writes by itself: it proposes a set of changes that the plugin or CLI applies in one step, and refuses when the file changed in the meantime.

- [How it works](docs/how-it-works.md): dossiers, events, Activity bubbles and the architecture
- [Actions](docs/actions.md): every sidebar action and command, the Bases views and code blocks
- [Cockpit view](docs/cockpit.md): a left-sidebar view instead of the file explorer, with the inbox, the dossiers with open work, search and tool buttons for other plugins' commands
- [Profile](docs/profile.md): the settings file, its schema rules and the settings tab
- [Rules](docs/rules.md): every check and its quick fix
- [Plugin API](docs/plugin-api.md): create events and add bubbles from another plugin
- [CLI](docs/cli.md) and [launchers](docs/launchers.md): `bvault` for terminals, launchers and scripts; [JSON formats](docs/cli-json.md)
- [Design](docs/design.md) and [screenshots](docs/screenshots.md): the full design and how the images above are made

## Status

The plugin is in Obsidian's [Community plugins list](https://community.obsidian.md/plugins/bubble-vault), and each version is also a [release on GitHub](https://github.com/viggomeesters/obsidian-bubble-vault/releases/latest). See the [roadmap](docs/roadmap.md) and the [changelog](CHANGELOG.md).

## Privacy

No network access, no telemetry, no background scanning. Checks run when you ask; a check, a summary block and the task views list the files in your vault to do their job. The clipboard is read only when you paste into a note and written only by AI prompt. Fixes are previewed and only written when you apply them. The plugin reads one kind of file outside your vault: on desktop, when the text of a bubble you add or paste in Obsidian is only the path of an image file (for example `~/Desktop/shot.png`), it copies that image into the vault's attachment folder. A `bubble.add` link from another app never reads a file.

## Contributing

Issues and ideas are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first. Security issues go through [SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE)
