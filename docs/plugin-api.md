# Plugin API

Other Obsidian plugins can write events that follow the vault's Bubble Vault profile, without rebuilding its format. The API lives on the plugin instance:

```ts
const api = app.plugins.getPlugin("bubble-vault")?.api;
if (api && api.version.split(".")[0] === "1") {
	const path = await api.createEvent({ date: "2026-12-13", title: "Headache day 2026-12-13", parent: "dossiers/health" });
	await api.addBubble({ note: path, text: "Took ibuprofen" });
}
```

`api` is set when Bubble Vault loads and `null` after it unloads. It works on desktop and mobile. Without Bubble Vault, `getPlugin` returns `null`: a caller keeps its own behaviour then.

## Stability

`api.version` is a [semantic version](https://semver.org/) of the API, separate from the plugin's version.

- Within one major version (`1.x.y`) nothing is removed or changed in a way that breaks a caller: a field keeps its name, type and meaning, and an accepted request stays accepted.
- A minor version adds things (a new optional field or method). Check for it with the version, or test that the method exists.
- A major version can break. It is announced in `CHANGELOG.md` one plugin release ahead.

Only what this page lists is the API. Other properties and methods of the plugin instance can change in any release.

## Writes

Every write goes the way Bubble Vault's own actions go:

- The core plans the note from the vault's profile (`.bubble-vault/profile.toml`): the event frontmatter, title, navigation buttons, owner block and Activity are those of Add and the captures, so `bvault check` finds nothing to fix.
- A new event never overwrites: a taken package name gets the next free suffix (`-2`, `-3`, …), and a file that appears in between makes the call fail with nothing written. A bubble is read and written in one step (`Vault.process`), so a change made in between is not lost.
- API calls run one after another.
- Each write is logged in `.bubble-vault/log.jsonl` (`api.create-event`, `api.add-bubble`, `api.create-wiki`), errors with their message.
- A refused request throws an `Error` with a message that says why; nothing is written then.

## Methods

### `version: string`

The API version, now `1.0.0`.

### `eventPath(request): Promise<string>`

The vault path of the note `createEvent` would create now for the same request, such as `dossiers/health/20261213-headache-day/20261213-headache-day.md`. It writes nothing.

### `createEvent(request): Promise<string>`

Creates the event package and returns the path of its note.

| Field | Type | |
|---|---|---|
| `date` | `"YYYY-MM-DD"` | Required. The event's day: `created`, `event_date` and the package name. |
| `title` | string | Required. The `# ` heading. |
| `parent` | string | The dossier or contact wiki the event goes in: its folder or its folder note. Empty or missing: the inbox (then the event has no dossier yet, and `bvault check` says so, as for every capture in the inbox). Anything else is refused. |
| `name` | string | The name after the date in the package name (`20261213-<name>`), made lowercase kebab-case; a name without letters or digits is refused. Missing: from the title. |
| `time` | `"HH:MM"` | Time of `captured` and of the first bubble on `date`, as a wall time in the profile's zone (`activity.timezone`, else local): the day stays `date`. Missing: the time now. |
| `frontmatter` | object | Properties to add: text, number, boolean or a list of those. They come after the event's own fields, in the object's order; `category` replaces the profile's. The event's own keys (`type`, `created`, `event_date`, `captured`, `source`, `cssclasses`, `activity_contract`) and the processing keys (`wiki_status`, `processed`, `wiki_processed_on`, `wiki_target`, `updated`) are refused, in any case. |
| `bubble` | string | The first Activity bubble. Missing: the event starts without an Activity. |
| `source` | string | `source` of the event and label of the first bubble. Missing: `Plugin API`. |
| `author` | string | Author of the first bubble. Missing: the profile's author. |
| `wiki` | boolean | `false`: the event needs no wiki processing. Default `true`. |

### `addBubble(request): Promise<void>`

Appends a bubble to the Activity of an event or a daily note (anything else is refused), as New bubble and `bvault bubble` do.

| Field | Type | |
|---|---|---|
| `note` | string | Required. Vault path of the note. |
| `text` | string | Required, not empty. |
| `at` | `"YYYY-MM-DDTHH:MM"` | A wall time in the profile's zone, or an instant with a UTC offset (`+01:00`) that is converted to it. Missing: now. |
| `author` | string | Missing: the profile's author. |
| `source` | string | Label on the bubble. Missing: `Plugin API`. |

### `createWiki(request): Promise<string>`

Creates a dossier wiki as New dossier does (its note, its Bases and a tile on the dossiers page) and returns the path of its folder note, such as `dossiers/headache-diary/headache-diary.md`. Use it once for a home for your events and keep the path; a second call makes a second wiki (`headache-diary-2`).

| Field | Type | |
|---|---|---|
| `title` | string | Required, not empty. The folder is the title in kebab-case. |

## Events that need no wiki processing

High-volume log events, such as the days of a diary, do not belong in a dossier's wiki one by one. `wiki: false` writes `wiki_status: "skip"` on the event. Such an event:

- is never an unprocessed event: not in the cockpit's Events, not in the AI prompt of its wiki (`bvault prompt`), and it counts as processed in the wiki's events Base (Bases made from this version on);
- stays an ordinary event otherwise: it is checked, listed and moved like any other.

To have one such event processed after all (a diary day with a written note, say), remove `wiki_status` from it, for example with `app.fileManager.processFrontMatter`.
