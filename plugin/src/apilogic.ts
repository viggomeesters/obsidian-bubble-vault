// The plugin API's requests (docs/plugin-api.md), checked and turned into
// what the core takes. No Obsidian here, so Node tests it.

/** The API version: semver. A minor version adds, a major version breaks. */
export const API_VERSION = "1.0.0";

/** A frontmatter value a caller may write. */
export type FrontmatterValue = string | number | boolean | (string | number | boolean)[];

/** A new event. */
export interface EventRequest {
	/** The event's day, `YYYY-MM-DD`. */
	date: string;
	/** The event's title (its `# ` heading). */
	title: string;
	/** The dossier or contact wiki it goes in (its folder or folder note); empty or missing: the inbox. */
	parent?: string;
	/** The name after the date in the package name (`20261213-<name>`); missing: from the title. */
	name?: string;
	/** Time of day `HH:MM` for `captured` and the first bubble; missing: now. */
	time?: string;
	/** Properties to add, in this order; the event's own keys and the processing keys (`type`, `created`, `event_date`, `captured`, `source`, `cssclasses`, `activity_contract`, `wiki_status`, `processed`, `wiki_processed_on`, `wiki_target`, `updated`, in any case) are refused. */
	frontmatter?: Record<string, FrontmatterValue>;
	/** The first Activity bubble; missing: the event starts without one. */
	bubble?: string;
	/** `source` of the event and label of the first bubble; missing: "Plugin API". */
	source?: string;
	/** Author of the first bubble; missing: the profile's author. */
	author?: string;
	/** `false`: the event needs no wiki processing (`wiki_status: skip`), so it stays out of the unprocessed lists and the AI prompt. Default `true`. */
	wiki?: boolean;
}

/** A new bubble on an existing event or daily note. */
export interface BubbleRequest {
	/** Vault path of the note. */
	note: string;
	text: string;
	/** `YYYY-MM-DDTHH:MM` (optionally with a UTC offset); missing: now. */
	at?: string;
	/** Missing: the profile's author. */
	author?: string;
	/** Label on the bubble; missing: "Plugin API". */
	source?: string;
}

/** A new dossier wiki. */
export interface WikiRequest {
	/** The wiki's title; its folder is the title in kebab-case. */
	title: string;
}

/** The API on the plugin instance: `app.plugins.getPlugin("bubble-vault")?.api`. */
export interface BubbleVaultApi {
	readonly version: string;
	/** The note path `createEvent` would use now for this request. */
	eventPath(request: EventRequest): Promise<string>;
	/** Create the event package; returns the new note's path. Never overwrites. */
	createEvent(request: EventRequest): Promise<string>;
	/** Append a bubble to the Activity of `note`. */
	addBubble(request: BubbleRequest): Promise<void>;
	/** Create a dossier wiki as New dossier does; returns its folder note's path. */
	createWiki(request: WikiRequest): Promise<string>;
}

export const API_SOURCE = "Plugin API";

const DATE = /^\d{4}-\d{2}-\d{2}$/;
const TIME = /^([01]\d|2[0-3]):[0-5]\d$/;
const AT = /^\d{4}-\d{2}-\d{2}T([01]\d|2[0-3]):[0-5]\d([+-]\d{2}:\d{2})?$/;

function text(value: unknown, field: string, required: boolean): string | undefined {
	if (value === undefined || value === null) {
		if (required) throw new Error(`Bubble Vault API: ${field} is required`);
		return undefined;
	}
	if (typeof value !== "string") throw new Error(`Bubble Vault API: ${field} must be text`);
	return value;
}


/**
 * The JSON request for the core's `planEvent`, from a caller's request.
 * `now` is the local stamp (`YYYY-MM-DDTHH:MM+01:00`); `base` the vault folder.
 */
export function eventJson(request: EventRequest, now: string, base?: string): string {
	if (typeof request !== "object" || request === null)
		throw new Error("Bubble Vault API: a request object is needed");
	const date = text(request.date, "date", true) ?? "";
	if (!DATE.test(date)) throw new Error("Bubble Vault API: date must be YYYY-MM-DD");
	const time = text(request.time, "time", false) ?? now.slice(11, 16);
	if (!TIME.test(time)) throw new Error("Bubble Vault API: time must be HH:MM");
	const wiki = request.wiki ?? true;
	if (typeof wiki !== "boolean") throw new Error("Bubble Vault API: wiki must be true or false");
	const frontmatter = request.frontmatter ?? {};
	if (typeof frontmatter !== "object" || Array.isArray(frontmatter))
		throw new Error("Bubble Vault API: frontmatter must be an object");
	return JSON.stringify({
		title: text(request.title, "title", true),
		parent: text(request.parent, "parent", false) ?? "",
		name: text(request.name, "name", false),
		// A wall time without offset: the core keeps it as written, so the day stays `date`.
		at: `${date}T${time}`,
		source: text(request.source, "source", false) ?? API_SOURCE,
		author: text(request.author, "author", false),
		base,
		// Pairs keep the caller's order.
		frontmatter: Object.entries(frontmatter),
		bubble: text(request.bubble, "bubble", false),
		wiki,
	});
}

/** The checked bubble request: `at` filled with `now` when missing. */
export function bubbleArgs(
	request: BubbleRequest,
	now: string,
): { note: string; text: string; at: string; author: string; source: string } {
	if (typeof request !== "object" || request === null)
		throw new Error("Bubble Vault API: a request object is needed");
	const note = text(request.note, "note", true) ?? "";
	const body = text(request.text, "text", true) ?? "";
	if (!body.trim()) throw new Error("Bubble Vault API: text is empty");
	const at = text(request.at, "at", false) ?? now;
	if (!AT.test(at)) throw new Error("Bubble Vault API: at must be YYYY-MM-DDTHH:MM");
	return {
		note,
		text: body,
		at,
		author: text(request.author, "author", false) ?? "",
		source: text(request.source, "source", false) ?? API_SOURCE,
	};
}

/** The checked title of a new wiki. */
export function wikiTitle(request: WikiRequest): string {
	if (typeof request !== "object" || request === null)
		throw new Error("Bubble Vault API: a request object is needed");
	const title = text(request.title, "title", true) ?? "";
	if (!title.trim()) throw new Error("Bubble Vault API: title is empty");
	return title.trim();
}
