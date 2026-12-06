// The settings tab: every profile key, written straight into
// .bubble-vault/profile.toml. The file keeps its comments and other keys.
import {
	type App,
	Notice,
	PluginSettingTab,
	Setting,
	debounce,
	type Plugin,
} from "obsidian";
import { core, type ProfileSettings, type SettingValue } from "./core.ts";

export const PROFILE_DIR = ".bubble-vault";
export const PROFILE_PATH = `${PROFILE_DIR}/profile.toml`;

interface TextKey {
	key: string;
	name: string;
	desc: string;
}

export const RULES: Record<string, [string, string]> = {
	"empty-folder": ["Empty folders", "Folders with no notes or attachments."],
	"folder-note-missing": [
		"Missing folder notes",
		"A dossier without <dir>/<dir>.md.",
	],
	"readme-instead-of-folder-note": [
		"README or index as folder note",
		"README.md or index.md where <dir>.md belongs.",
	],
	"event-package-mismatch": [
		"Event package mismatch",
		"A package folder and its note with different names.",
	],
	"name-case": ["Wrong name case", "Names that break the naming case."],
	"activity-not-last": [
		"Activity not last",
		"A section after the Activity heading.",
	],
	"stray-file-in-area-root": [
		"Loose files in a root folder",
		"Files directly in the inbox, dossiers or contacts folder.",
	],
	"folder-out-of-place": [
		"Folders in the wrong place",
		"A dossier or contact directly in the contacts folder instead of its group or the dossiers.",
	],
	"bubble-malformed": [
		"Malformed bubbles",
		"Bubbles without footer, days out of order.",
	],
	"link-style": ["Link style", "Aliased or path-qualified wikilinks, and Markdown links that point to nothing."],
	shortcuts: ["Navigation buttons", "Back and Finder buttons of folder notes."],
	"wiki-blocks": ["Wiki blocks", "Blocks from layout.wiki_blocks in every wiki."],
	"event-frontmatter": ["Event frontmatter", "Events have type, category, dates, activity_contract and the event classes, and no wiki classes."],
	"event-source": ["Event source", "Events say where they came from in source."],
	"event-owner": ["Event owner", "Events show their wiki or inbox and status under the buttons, linked to the wiki they are in."],
	"event-legacy": ["Old event format", "Removes the parts of the old capture format: an empty detail block, a context that repeats the title, bare-date day headers, a text block that repeats the bubble and unused capture keys."],
	"event-unassigned": ["Event without dossier", "Events and tasks in the inbox or outside a wiki are incomplete until Assign to dossier."],
	"wiki-frontmatter": ["Wiki frontmatter", "Wikis have the type and classes of their wiki template."],
	"wiki-bases-missing": ["Wiki Bases", "Wikis have their own events and tasks Base, embedded and linked."],
	"wiki-locations-missing": ["Wiki locations", "Wikis whose template has locations show a locations block."],
	"wiki-toc-missing": ["Wiki contents", "Wikis whose template has a contents list show it."],
	"wiki-base-views": ["Wiki Base views", "Embeds and buttons name views their own Base has; with bases_from the Bases match the reference wiki's."],
	"wiki-project-meta-missing": ["Wiki project bar", "The project-meta bar shows every project_meta field the frontmatter holds."],
	"internal-link-in-locations": ["Internal links in locations", "The locations block holds Finder, GitHub and website links only."],
	"event-sections": ["Event sections", "A ## section above Activity in an event that activity.event_sections does not list; the fix turns it into a bubble on the note's date."],
	"loose-activity-text": ["Loose text in Activity", "Text in the Activity section outside a bubble (in an event also above it); the fix wraps it into bubbles."],
	"project-meta-format": ["Project data bar", "The project-meta bar shows the frontmatter fields on one line, without bullets; the fix fills it from the frontmatter."],
	"index-missing-child": ["Index: missing children", "A navigation page lists every direct subfolder and note (off by default)."],
	"index-dead-link": ["Index: dead links", "A navigation page links to a note that does not exist (off by default)."],
	"index-orphan": ["Index: orphans", "A wiki or navigation page no folder note links to (off by default)."],
	"wiki-missing-child": ["Wiki: missing subfolders", "A wiki links to the folder note of every direct, undated subfolder (off by default)."],
	"navigation-tile-style": ["Navigation tile style", "Tiles styled one by one in a CSS snippet, or dead tile CSS"],
	"raw-package": ["Raw packages", "Each file in a raw layer sits in its own package with a folder note."],
	"wiki-raw-link": ["Wiki links to raw", "Wiki notes link to a raw package's note, not to its files."],
	"mail-manifest": ["Mail manifests", "A mail package's manifest matches its files: size and SHA-256 of the mail and each attachment (checked by bvault check)."],
	"schema-required": ["Schema: required fields", "Notes a [[schema.rules]] entry matches have its required fields."],
	"schema-value": ["Schema: values and formats", "Fields hold a value from the rule's values and the format in [schema.formats]."],
	"schema-unique": ["Schema: unique fields", "No two notes a rule matches share a value of its unique fields."],
};

export class BubbleVaultSettingTab extends PluginSettingTab {
	/** Writes run one after the other, so a fast change never loses another. */
	private queue: Promise<void> = Promise.resolve();
	/** Cancels a text field's pending save, so a reset is not undone. */
	private pending = new Map<string, () => void>();

	constructor(app: App, plugin: Plugin) {
		super(app, plugin);
	}

	private async read(): Promise<{ text: string; exists: boolean }> {
		const adapter = this.app.vault.adapter;
		const exists = await adapter.exists(PROFILE_PATH);
		return { text: exists ? await adapter.read(PROFILE_PATH) : "", exists };
	}

	/** Change one key; `null` resets it to the default. */
	private write(
		key: string,
		value: SettingValue | null,
		redraw = false,
		error?: HTMLElement,
	): Promise<void> {
		this.queue = this.queue.then(async () => {
			try {
				const { text } = await this.read();
				const next = core.profileSet(text, key, value);
				if (next !== text) {
					const adapter = this.app.vault.adapter;
					if (!(await adapter.exists(PROFILE_DIR)))
						await adapter.mkdir(PROFILE_DIR);
					await adapter.write(PROFILE_PATH, next);
				}
				error?.setText("");
			} catch (e) {
				const message = e instanceof Error ? e.message : String(e);
				if (error) error.setText(message);
				else new Notice(`Bubble Vault: ${message}`);
			}
			if (redraw) await this.render();
		});
		return this.queue;
	}

	display(): void {
		void this.render();
	}

	private async render(): Promise<void> {
		const { text, exists } = await this.read();
		const el = this.containerEl;
		el.empty();

		let settings: ProfileSettings;
		try {
			settings = core.profileSettings(text);
		} catch (error) {
			const message = error instanceof Error ? error.message : String(error);
			new Setting(el)
				.setName("The profile file has an error")
				.setDesc(
					`${message} Fix ${PROFILE_PATH} in a text editor; these settings return once it loads.`,
				);
			return;
		}

		const profile = new Setting(el)
			.setName("Profile file")
			.setDesc(
				exists
					? `${PROFILE_PATH} holds your changes. Task states are edited in that file.`
					: `No ${PROFILE_PATH} yet, so the defaults apply. A change below creates it.`,
			);
		if (!exists)
			profile.addButton((b) =>
				b
					.setButtonText("Create with comments")
					.setTooltip(
						"Write the example profile, with every key and its default",
					)
					.onClick(async () => {
						const adapter = this.app.vault.adapter;
						if (!(await adapter.exists(PROFILE_DIR)))
							await adapter.mkdir(PROFILE_DIR);
						if (!(await adapter.exists(PROFILE_PATH)))
							await adapter.write(PROFILE_PATH, core.exampleProfile());
						await this.render();
					}),
			);

		const { values, defaults } = settings;
		const reset = (s: Setting, key: string) => {
			if (JSON.stringify(values[key]) !== JSON.stringify(defaults[key]))
				s.addExtraButton((b) =>
					b
						.setIcon("rotate-ccw")
						.setTooltip("Reset to default")
						.onClick(() => {
							this.pending.get(key)?.();
							void this.write(key, null, true);
						}),
				);
		};
		const text_ = (parent: HTMLElement, { key, name, desc }: TextKey) => {
			const s = new Setting(parent).setName(name).setDesc(desc);
			const error = s.descEl.createDiv({ cls: "bubble-vault-setting-error" });
			const save = debounce(
				(v: string) => void this.write(key, v, false, error),
				800,
				true,
			);
			this.pending.set(key, () => save.cancel());
			s.addText((t) =>
				t
					.setPlaceholder(String(defaults[key]) || "none")
					.setValue(String(values[key]))
					.onChange((v) => {
						if (v.trim()) save(v);
						else save.cancel();
					}),
			);
			reset(s, key);
		};
		const dropdown = (
			parent: HTMLElement,
			key: string,
			name: string,
			desc: string,
			options: Record<string, string>,
		) => {
			const s = new Setting(parent).setName(name).setDesc(desc);
			s.addDropdown((d) =>
				d
					.addOptions(options)
					.setValue(String(values[key]))
					.onChange((v) => void this.write(key, v, true)),
			);
			reset(s, key);
		};
		const toggle = (
			parent: HTMLElement,
			key: string,
			name: string,
			desc: string,
		) => {
			const s = new Setting(parent).setName(name).setDesc(desc);
			s.addToggle((t) =>
				t
					.setValue(values[key] === true)
					.onChange((v) => void this.write(key, v, true)),
			);
			reset(s, key);
		};

		text_(el, {
			key: "author",
			name: "Author",
			desc: "Name on the bubbles you write.",
		});
		dropdown(el, "locale", "Language", "Language of the day headers.", {
			en: "English",
			nl: "Nederlands",
		});

		new Setting(el).setName("Folders").setHeading();
		for (const [key, name, desc] of [
			[
				"folders.inbox",
				"Inbox",
				"Where Quick note and Quick task create their notes.",
			],
			[
				"folders.dossiers",
				"Dossiers",
				"Projects and ongoing topics, one folder each.",
			],
			["folders.daily", "Daily notes", "Your daily notes."],
			["folders.contacts", "Contacts", "People and organizations."],
			[
				"folders.system",
				"System",
				"Templates, scripts and other vault plumbing.",
			],
		] as const)
			text_(el, { key, name, desc });
		text_(el, {
			key: "folders.templates",
			name: "Templates",
			desc: "Left out of every rule. Clear it with reset.",
		});
		{
			const key = "folders.ignore";
			const s = new Setting(el)
				.setName("Ignored folders")
				.setDesc("Never checked and never written. One folder per line.");
			const error = s.descEl.createDiv({ cls: "bubble-vault-setting-error" });
			const save = debounce(
				(v: string) =>
					void this.write(
						key,
						v.split("\n").filter((l) => l.trim()),
						false,
						error,
					),
				800,
				true,
			);
			this.pending.set(key, () => save.cancel());
			s.addTextArea((t) =>
				t
					.setValue((values[key] as string[]).join("\n"))
					.onChange((v) => save(v)),
			);
			reset(s, key);
		}

		new Setting(el).setName("Naming").setHeading();
		dropdown(
			el,
			"naming.case",
			"Name case",
			"How file and folder names are written.",
			{
				kebab: "kebab-case",
				any: "Any",
			},
		);
		dropdown(
			el,
			"links.aliases",
			"Link labels",
			"What the link check does with [[note|label]].",
			{
				drop: "Drop: bare [[note]]",
				keep: "Keep",
			},
		);
		toggle(
			el,
			"naming.event_package",
			"Event packages",
			"A dated note lives in a folder of the same name: YYYYMMDD-slug/YYYYMMDD-slug.md.",
		);
		toggle(
			el,
			"naming.folder_notes",
			"Folder notes",
			"A folder's note is <dir>/<dir>.md, not README.md or index.md.",
		);

		new Setting(el).setName("Activity").setHeading();
		text_(el, {
			key: "activity.heading",
			name: "Heading",
			desc: "The section that holds the bubbles.",
		});
		text_(el, {
			key: "activity.day_callout",
			name: "Day callout",
			desc: "Callout type of a day header.",
		});
		text_(el, {
			key: "activity.message_callout",
			name: "Bubble callout",
			desc: "Callout type of one bubble.",
		});

		new Setting(el).setName("Tasks").setHeading();
		text_(el, {
			key: "tasks.field",
			name: "Status field",
			desc: "Frontmatter key of the task state.",
		});
		text_(el, {
			key: "tasks.plan_field",
			name: "Plan date field",
			desc: "Frontmatter key set by Plan and Today.",
		});
		text_(el, {
			key: "tasks.deadline_field",
			name: "Deadline field",
			desc: "Frontmatter key set by Deadline.",
		});
		text_(el, {
			key: "tasks.id_pattern",
			name: "Task id pattern",
			desc: "Id of a task made with bvault task stage. {code} is the project's code, {nn} a counter.",
		});
		text_(el, {
			key: "tasks.code_field",
			name: "Project code field",
			desc: "Frontmatter key of the project or topic note that holds {code} (task and raw ids).",
		});

		new Setting(el).setName("Capture").setHeading();
		dropdown(
			el,
			"capture.task_state",
			"New task state",
			"The state a Quick task starts in.",
			Object.fromEntries(settings.states.map((s) => [s, s])),
		);
		text_(el, {
			key: "capture.note_source",
			name: "Quick note source",
			desc: "Source label on the first bubble of a Quick note.",
		});
		text_(el, {
			key: "capture.task_source",
			name: "Quick task source",
			desc: "Source label on the first bubble of a Quick task.",
		});
		text_(el, {
			key: "capture.bookmark_source",
			name: "Quick bookmark source",
			desc: "Source label on the first bubble of a Quick bookmark.",
		});

		new Setting(el)
			.setName("Layers")
			.setDesc(
				"A raw and a wiki folder per topic. Each source gets its own raw package; wiki notes link to that package. Reset a folder to turn its layer off.",
			)
			.setHeading();
		text_(el, {
			key: "layers.raw",
			name: "Raw folder",
			desc: "Folder name of the raw layer, e.g. raw.",
		});
		text_(el, {
			key: "layers.wiki",
			name: "Wiki folder",
			desc: "Folder name of the wiki layer, e.g. wiki.",
		});
		text_(el, {
			key: "layers.raw_id_pattern",
			name: "Raw id pattern",
			desc: "Id of a source adopted with bvault raw adopt. {code} is the topic's code, {nn} a counter.",
		});
		toggle(
			el,
			"layers.adopt_bubble",
			"Adopt bubble",
			"Adopting a source adds a bubble to the topic note.",
		);

		new Setting(el).setName("Templates").setHeading();
		{
			const key = "templates.project_meta";
			const s = new Setting(el)
				.setName("Project data bar")
				.setDesc(
					"Frontmatter fields the project-meta bar shows, in order. One field per line.",
				);
			const error = s.descEl.createDiv({ cls: "bubble-vault-setting-error" });
			const save = debounce(
				(v: string) =>
					void this.write(
						key,
						v.split("\n").filter((l) => l.trim()),
						false,
						error,
					),
				800,
				true,
			);
			this.pending.set(key, () => save.cancel());
			s.addTextArea((t) =>
				t
					.setValue((values[key] as string[]).join("\n"))
					.onChange((v) => save(v)),
			);
			reset(s, key);
		}

		new Setting(el)
			.setName("AI prompt")
			.setDesc(
				"Text copied by AI prompt. Placeholders: {note}, {wiki}, {events}, {today}. Nothing is sent anywhere.",
			)
			.setHeading();
		for (const [key, name, desc] of [
			["ai.wiki_prompt", "Wiki prompt", "Copied on a wiki: process its unprocessed events."],
			["ai.event_prompt", "Event prompt", "Copied on an event: process this event into its wiki."],
		] as const) {
			const s = new Setting(el).setName(name).setDesc(desc);
			const error = s.descEl.createDiv({ cls: "bubble-vault-setting-error" });
			const save = debounce((v: string) => void this.write(key, v, false, error), 800, true);
			this.pending.set(key, () => save.cancel());
			s.addTextArea((t) => {
				t.setValue(values[key] as string).onChange((v) => save(v));
				t.inputEl.rows = 6;
			});
			reset(s, key);
		}

		new Setting(el)
			.setName("Rules")
			.setDesc(
				"Off skips a rule, Report lists it in the checker, Fix also offers the quick fix.",
			)
			.setHeading();
		for (const id of settings.rules) {
			const [name, desc] = RULES[id] ?? [id, ""];
			dropdown(el, `rules.${id}`, name, desc, {
				off: "Off",
				report: "Report",
				fix: "Fix",
			});
		}
	}
}
