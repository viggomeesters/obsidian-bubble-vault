// The settings tab: every profile key, written straight into
// .bubble-vault/profile.toml. The file keeps its comments and other keys.
import {
	type App,
	FuzzySuggestModal,
	Notice,
	PluginSettingTab,
	Setting,
	type SettingDefinition,
	type SettingDefinitionItem,
	type TextAreaComponent,
	debounce,
	type Plugin,
	requireApiVersion,
} from "obsidian";
import { core, type ProfileSettings, type SettingValue } from "./core.ts";
import type { FinderSettings } from "./finderlogic.ts";

/** A command as the command palette lists it; `app.commands` is not in the public API. */
interface PaletteCommand {
	id: string;
	name: string;
}

interface AppCommands {
	commands?: { listCommands?(): PaletteCommand[] };
}

/** Pick any command by name, as in the command palette. */
class CommandPicker extends FuzzySuggestModal<PaletteCommand> {
	constructor(
		app: App,
		private readonly picked: (c: PaletteCommand) => void,
	) {
		super(app);
		this.setPlaceholder("Command for a Cockpit tool button");
	}

	getItems(): PaletteCommand[] {
		return (this.app as unknown as AppCommands).commands?.listCommands?.() ?? [];
	}

	getItemText(c: PaletteCommand): string {
		return c.name;
	}

	onChooseItem(c: PaletteCommand): void {
		this.picked(c);
	}
}

/** What the Cockpit settings need of the plugin. */
interface FinderHost extends Plugin {
	finder: FinderSettings;
	saveFinder(): Promise<void>;
	/** Reads the profile; a changed one redraws the open cockpits. */
	profile(quiet?: boolean): Promise<unknown>;
}

const COCKPIT_HEADING = "Cockpit";
const STARTUP_DESC = "Open the Cockpit view in the left sidebar when Obsidian starts.";
const TOOLS_DESC =
	"Tiles in the Cockpit, below the open note, that run a command of any plugin. One per line: command id | label | icon (label and icon optional; the icon is a Lucide name, else the command's or its plugin's own). Add command picks one by name.";
const COCKPIT_DESC =
	"The Cockpit view (command Open cockpit) shows tool buttons, search, the open note's panel, the inbox and the dossiers with open work. These settings are kept by the plugin, not in the profile.";

export const PROFILE_DIR = ".bubble-vault";
export const PROFILE_PATH = `${PROFILE_DIR}/profile.toml`;
// Obsidian draws a tab from getSettingDefinitions() from 1.13.0 on. The guards below
// spell the version as a string literal: the community review only recognises a
// literal as a guard.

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
	"navigation-content": ["Navigation page content", "A navigation page (home, area roots) holds only navigation: no Activity, bubbles or text."],
	"navigation-tile-style": ["Navigation tile style", "Tiles styled one by one in a CSS snippet, or dead tile CSS"],
	"raw-package": ["Raw packages", "Each file in a raw layer sits in its own package with a folder note."],
	"wiki-raw-link": ["Wiki links to raw", "Wiki notes link to a raw package's note, not to its files."],
	"mail-manifest": ["Mail manifests", "A mail package's manifest matches its files: size and SHA-256 of the mail and each attachment (checked by bvault check)."],
	"schema-required": ["Schema: required fields", "Notes a [[schema.rules]] entry matches have its required fields."],
	"schema-value": ["Schema: values and formats", "Fields hold a value from the rule's values and the format in [schema.formats]."],
	"schema-unique": ["Schema: unique fields", "No two notes a rule matches share a value of its unique fields."],
};

/** One profile key in the tab, rendered the same on every Obsidian version. */
type Control =
	| { kind: "text"; key: string; name: string; desc: string }
	/** A list, one item per line. */
	| { kind: "lines"; key: string; name: string; desc: string }
	| { kind: "area"; key: string; name: string; desc: string; rows: number }
	| {
			kind: "dropdown";
			key: string;
			name: string;
			desc: string;
			options: Record<string, string>;
	  }
	| { kind: "toggle"; key: string; name: string; desc: string };

interface Section {
	heading?: string;
	desc?: string;
	controls: Control[];
}

/** Every key of the tab, in order. Rules and task states come from the profile. */
function sections(settings: ProfileSettings): Section[] {
	const text = (key: string, name: string, desc: string): Control => ({
		kind: "text",
		key,
		name,
		desc,
	});
	const toggle = (key: string, name: string, desc: string): Control => ({
		kind: "toggle",
		key,
		name,
		desc,
	});
	return [
		{
			controls: [
				text("author", "Author", "Name on the bubbles you write."),
				{
					kind: "dropdown",
					key: "locale",
					name: "Language",
					desc: "Language of the day headers.",
					options: { en: "English", nl: "Nederlands" },
				},
			],
		},
		{
			heading: "Folders",
			controls: [
				text("folders.inbox", "Inbox", "Where Quick note and Quick task create their notes."),
				text("folders.dossiers", "Dossiers", "Projects and ongoing topics, one folder each."),
				text("folders.daily", "Daily notes", "Your daily notes."),
				text("folders.contacts", "Contacts", "People and organizations."),
				text("folders.system", "System", "Templates, scripts and other vault plumbing."),
				text("folders.templates", "Templates", "Left out of every rule. Clear it with reset."),
				{
					kind: "lines",
					key: "folders.ignore",
					name: "Ignored folders",
					desc: "Never checked and never written. One folder per line.",
				},
			],
		},
		{
			heading: "Naming",
			controls: [
				{
					kind: "dropdown",
					key: "naming.case",
					name: "Name case",
					desc: "How file and folder names are written.",
					options: { kebab: "kebab-case", any: "Any" },
				},
				{
					kind: "dropdown",
					key: "links.aliases",
					name: "Link labels",
					desc: "What the link check does with [[note|label]].",
					options: { drop: "Drop: bare [[note]]", keep: "Keep" },
				},
				toggle(
					"naming.event_package",
					"Event packages",
					"A dated note lives in a folder of the same name: YYYYMMDD-slug/YYYYMMDD-slug.md.",
				),
				toggle(
					"naming.folder_notes",
					"Folder notes",
					"A folder's note is <dir>/<dir>.md, not README.md or index.md.",
				),
			],
		},
		{
			heading: "Activity",
			controls: [
				text("activity.heading", "Heading", "The section that holds the bubbles."),
				text("activity.day_callout", "Day callout", "Callout type of a day header."),
				text("activity.message_callout", "Bubble callout", "Callout type of one bubble."),
			],
		},
		{
			heading: "Tasks",
			controls: [
				text("tasks.field", "Status field", "Frontmatter key of the task state."),
				text("tasks.plan_field", "Plan date field", "Frontmatter key set by Plan and Today."),
				text("tasks.deadline_field", "Deadline field", "Frontmatter key set by Deadline."),
				text(
					"tasks.id_pattern",
					"Task id pattern",
					"Id of a task made with bvault task stage. {code} is the project's code, {nn} a counter.",
				),
				text(
					"tasks.code_field",
					"Project code field",
					"Frontmatter key of the project or topic note that holds {code} (task and raw ids).",
				),
				{
					kind: "lines",
					key: "tasks.hide_paths",
					name: "Hidden task folders",
					desc: "The task cockpit and bvault task list leave out tasks in these folders. One folder per line.",
				},
				{
					kind: "lines",
					key: "tasks.hide_fields",
					name: "Hidden task values",
					desc: "Leave out tasks with this frontmatter: key (any value) or key=value. One per line.",
				},
			],
		},
		{
			heading: "Capture",
			controls: [
				{
					kind: "dropdown",
					key: "capture.task_state",
					name: "New task state",
					desc: "The state a Quick task starts in.",
					options: Object.fromEntries(settings.states.map((s) => [s, s])),
				},
				text("capture.note_source", "Quick note source", "Source label on the first bubble of a Quick note."),
				text("capture.task_source", "Quick task source", "Source label on the first bubble of a Quick task."),
				text(
					"capture.bookmark_source",
					"Quick bookmark source",
					"Source label on the first bubble of a Quick bookmark.",
				),
			],
		},
		{
			heading: "Layers",
			desc: "A raw and a wiki folder per topic. Each source gets its own raw package; wiki notes link to that package. Reset a folder to turn its layer off.",
			controls: [
				text("layers.raw", "Raw folder", "Folder name of the raw layer, e.g. raw."),
				text("layers.wiki", "Wiki folder", "Folder name of the wiki layer, e.g. wiki."),
				text(
					"layers.raw_id_pattern",
					"Raw id pattern",
					"Id of a source adopted with bvault raw adopt. {code} is the topic's code, {nn} a counter.",
				),
				toggle("layers.adopt_bubble", "Adopt bubble", "Adopting a source adds a bubble to the topic note."),
			],
		},
		{
			heading: "Templates",
			controls: [
				{
					kind: "lines",
					key: "templates.project_meta",
					name: "Project data bar",
					desc: "Frontmatter fields the project-meta bar shows, in order. One field per line.",
				},
			],
		},
		{
			heading: "AI prompt",
			desc: "Text copied by AI prompt and the AI buttons of the cockpits. Placeholders: {note}, {wiki}, {events}, {tasks}, {wikis}, {today}. Nothing is sent anywhere.",
			controls: [
				{
					kind: "area",
					key: "ai.wiki_prompt",
					name: "Wiki prompt",
					desc: "Copied on a wiki: process its unprocessed events.",
					rows: 6,
				},
				{
					kind: "area",
					key: "ai.event_prompt",
					name: "Event prompt",
					desc: "Copied on an event: process this event into its wiki.",
					rows: 6,
				},
				{
					kind: "area",
					key: "ai.task_prompt",
					name: "Task prompt",
					desc: "Copied by the AI button of a task in the cockpit: an agent picks the task up. {wiki} is its dossier.",
					rows: 6,
				},
				{
					kind: "area",
					key: "ai.tasks_prompt",
					name: "Task group prompt",
					desc: "Copied by the AI button of a group in the task cockpit: one agent session picks up all its open tasks. {tasks} lists each task with its dossier.",
					rows: 6,
				},
				{
					kind: "area",
					key: "ai.wikis_prompt",
					name: "All dossiers prompt",
					desc: "Copied by Process at the dossiers in both cockpits: process the unprocessed events of every dossier. {wikis} lists each dossier's wiki with its number of events.",
					rows: 6,
				},
			],
		},
		{
			heading: "Rules",
			desc: "Off skips a rule, Report lists it in the checker, Fix also offers the quick fix.",
			controls: settings.rules.map((id) => {
				const [name, desc] = RULES[id] ?? [id, ""];
				return {
					kind: "dropdown",
					key: `rules.${id}`,
					name,
					desc,
					options: { off: "Off", report: "Report", fix: "Fix" },
				};
			}),
		},
	];
}

/** The profile as the tab last read it. */
interface Loaded {
	text: string;
	exists: boolean;
	settings: ProfileSettings | null;
	error: string;
}

function load(text: string, exists: boolean): Loaded {
	try {
		return { text, exists, settings: core.profileSettings(text), error: "" };
	} catch (e) {
		const error = e instanceof Error ? e.message : String(e);
		return { text, exists, settings: null, error };
	}
}

/**
 * Obsidian 1.13 and later render the tab from getSettingDefinitions(), which
 * also puts every setting in the settings search; older versions call display().
 * Both build each row with the same code.
 */
export class BubbleVaultSettingTab extends PluginSettingTab {
	/** Writes run one after the other, so a fast change never loses another. */
	private queue: Promise<void> = Promise.resolve();
	/** Cancels a text field's pending save, so a reset is not undone. */
	private pending = new Map<string, () => void>();
	/** The rows are built synchronously from this copy of the profile. */
	private loaded: Loaded | null = null;

	constructor(
		app: App,
		private readonly host: FinderHost,
	) {
		super(app, host);
	}

	/** Open the cockpit on startup. */
	private startupRow(s: Setting): void {
		s.setName("Open on startup")
			.setDesc(STARTUP_DESC)
			.addToggle((t) =>
				t.setValue(this.host.finder.openOnStartup).onChange(async (v) => {
					this.host.finder.openOnStartup = v;
					await this.host.saveFinder();
				}),
			);
	}

	/** The tool buttons: one `command-id | Label | icon` per line, and a picker that adds one. */
	private toolsRow(s: Setting): void {
		const save = debounce(() => void this.host.saveFinder(), 600, true);
		let area: TextAreaComponent | null = null;
		s.setName("Tools")
			.setDesc(TOOLS_DESC)
			.addTextArea((t) => {
				area = t;
				t.setPlaceholder("app:open-settings | Settings | settings")
					.setValue(this.host.finder.tools)
					.onChange((v) => {
						this.host.finder.tools = v;
						save();
					});
				t.inputEl.rows = 4;
			})
			.addButton((b) =>
				b.setButtonText("Add command").onClick(() =>
					new CommandPicker(this.app, (c) => {
						const before = this.host.finder.tools.trimEnd();
						this.host.finder.tools = `${before ? `${before}\n` : ""}${c.id} | ${c.name.replace(/\|/g, "/")}`;
						area?.setValue(this.host.finder.tools);
						save.cancel();
						void this.host.saveFinder();
					}).open(),
				),
			);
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
					// Reading it tells the open cockpits.
					await this.host.profile(true);
				}
				error?.setText("");
			} catch (e) {
				const message = e instanceof Error ? e.message : String(e);
				if (error) error.setText(message);
				else new Notice(`Bubble Vault: ${message}`);
			}
			if (redraw) await this.redraw();
		});
		return this.queue;
	}

	/**
	 * Read the file again and draw the tab when it differs from the copy the
	 * rows were built from (a typed value saved since then counts too).
	 */
	private async refresh(force = false): Promise<void> {
		let read: { text: string; exists: boolean };
		try {
			read = await this.read();
		} catch {
			return;
		}
		const { text, exists } = read;
		const was = this.loaded;
		if (!force && was && was.text === text && was.exists === exists) return;
		this.loaded = load(text, exists);
		if (requireApiVersion("1.13.0")) this.update();
	}

	private async redraw(): Promise<void> {
		if (requireApiVersion("1.13.0")) await this.refresh(true);
		else await this.render();
	}

	getSettingDefinitions(): SettingDefinitionItem[] {
		// The profile sits in a hidden folder without vault events: every time
		// the tab is drawn, read it again and redraw when it changed.
		const loaded = (this.loaded ??= load("", false));
		const items: SettingDefinitionItem[] = [
			{
				name: "Profile file",
				searchable: false,
				render: (s) => {
					void this.refresh();
					this.profileRow(s, loaded);
				},
			},
		];
		const cockpit: SettingDefinitionItem = {
			type: "group",
			heading: COCKPIT_HEADING,
			items: [
				{
					name: COCKPIT_HEADING,
					searchable: false,
					render: (s) => {
						s.setName("").setDesc(COCKPIT_DESC);
					},
				},
				{
					name: "Open on startup",
					desc: STARTUP_DESC,
					aliases: ["cockpit"],
					render: (s) => this.startupRow(s),
				},
				{
					name: "Tools",
					desc: TOOLS_DESC,
					aliases: ["cockpit", "command"],
					render: (s) => this.toolsRow(s),
				},
			],
		};
		const settings = loaded.settings;
		if (!settings) return [...items, cockpit];
		for (const section of sections(settings)) {
			const rows: SettingDefinition[] = section.controls.map((c) => ({
				name: c.name,
				desc: c.desc,
				aliases: [c.key],
				render: (s) => this.control(s, c, settings),
			}));
			const { heading, desc } = section;
			if (heading && desc)
				rows.unshift({
					name: heading,
					searchable: false,
					render: (s) => {
						s.setName("").setDesc(desc);
					},
				});
			if (heading) items.push({ type: "group", heading, items: rows });
			else items.push(...rows);
		}
		items.push(cockpit);
		return items;
	}

	/** Before Obsidian 1.13 only. */
	display(): void {
		void this.render();
	}

	private async render(): Promise<void> {
		const { text, exists } = await this.read();
		const loaded = load(text, exists);
		const el = this.containerEl;
		el.empty();
		this.profileRow(new Setting(el), loaded);
		const settings = loaded.settings;
		if (settings)
			for (const section of sections(settings)) {
				if (section.heading) {
					const heading = new Setting(el).setName(section.heading).setHeading();
					if (section.desc) heading.setDesc(section.desc);
				}
				for (const c of section.controls) this.control(new Setting(el), c, settings);
			}
		new Setting(el).setName(COCKPIT_HEADING).setDesc(COCKPIT_DESC).setHeading();
		this.startupRow(new Setting(el));
		this.toolsRow(new Setting(el));
	}

	/** Where the profile lives, or why it cannot be read. */
	private profileRow(s: Setting, { exists, error }: Loaded): void {
		if (error) {
			s.setName("The profile file has an error").setDesc(
				`${error} Fix ${PROFILE_PATH} in a text editor; these settings return once it loads.`,
			);
			return;
		}
		s.setName("Profile file").setDesc(
			exists
				? `${PROFILE_PATH} holds your changes. Task states are edited in that file.`
				: `No ${PROFILE_PATH} yet, so the defaults apply. A change below creates it.`,
		);
		if (!exists)
			s.addButton((b) =>
				b
					.setButtonText("Create with comments")
					.setTooltip("Write the example profile, with every key and its default")
					.onClick(async () => {
						const adapter = this.app.vault.adapter;
						if (!(await adapter.exists(PROFILE_DIR)))
							await adapter.mkdir(PROFILE_DIR);
						if (!(await adapter.exists(PROFILE_PATH)))
							await adapter.write(PROFILE_PATH, core.exampleProfile());
						await this.host.profile(true);
						await this.redraw();
					}),
			);
	}

	/** One row: its control, an error line for typed values and a reset button. */
	private control(s: Setting, c: Control, { values, defaults }: ProfileSettings): void {
		const { key } = c;
		s.setName(c.name).setDesc(c.desc);
		const typed = () => {
			const error = s.descEl.createDiv({ cls: "bubble-vault-setting-error" });
			const save = debounce(
				(v: SettingValue) => void this.write(key, v, false, error),
				800,
				true,
			);
			this.pending.set(key, () => save.cancel());
			return save;
		};
		switch (c.kind) {
			case "text": {
				const save = typed();
				s.addText((t) =>
					t
						.setPlaceholder(String(defaults[key]) || "none")
						.setValue(String(values[key]))
						.onChange((v) => {
							if (v.trim()) save(v);
							else save.cancel();
						}),
				);
				break;
			}
			case "lines": {
				const save = typed();
				s.addTextArea((t) =>
					t
						.setValue((values[key] as string[]).join("\n"))
						.onChange((v) => save(v.split("\n").filter((l) => l.trim()))),
				);
				break;
			}
			case "area": {
				const save = typed();
				s.addTextArea((t) => {
					t.setValue(values[key] as string).onChange((v) => save(v));
					t.inputEl.rows = c.rows;
				});
				break;
			}
			case "dropdown":
				s.addDropdown((d) =>
					d
						.addOptions(c.options)
						.setValue(String(values[key]))
						.onChange((v) => void this.write(key, v, true)),
				);
				break;
			case "toggle":
				s.addToggle((t) =>
					t
						.setValue(values[key] === true)
						.onChange((v) => void this.write(key, v, true)),
				);
				break;
		}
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
	}
}
