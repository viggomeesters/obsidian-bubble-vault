// The cockpit view's choices, without Obsidian, so Node can test them:
// the kind of an inbox item, the order of the dossiers, title search,
// short paths and the tool buttons from the settings.

/** The kinds the inbox chips filter on, in display order. */
export const INBOX_KINDS = ["mail", "recording", "note", "task"] as const;
export type InboxKind = (typeof INBOX_KINDS)[number];

const MAIL_FILE = /\.(eml|msg)$/i;
const AUDIO_FILE = /\.(m4a|mp3|wav|ogg|oga|opus|webm|aac|flac|amr)$/i;
const MAIL_WORD = /(^|[^\p{L}\p{N}])e?-?mail([^\p{L}\p{N}]|$)/iu;
const RECORDING_WORD =
	/(^|[^\p{L}\p{N}])(opname|recording|voice|audio|transcript|transcriptie|dictaat|dictation|voicememo)([^\p{L}\p{N}]|$)/iu;

/** The frontmatter values that say what a note is, as one text. */
function described(fm: Record<string, unknown>): string {
	const parts: string[] = [];
	for (const key of ["type", "category", "source", "tags", "kind"]) {
		const v = fm[key];
		if (typeof v === "string") parts.push(v);
		else if (Array.isArray(v)) parts.push(...v.filter((x): x is string => typeof x === "string"));
	}
	return parts.join(" ");
}

/**
 * The kind of an inbox item, from its name (`name`, the package or note
 * name), its frontmatter and the other files in its package: a task note
 * is a task; a mail export, a message id or "mail" in the name or the
 * describing fields is a mail; an audio file or a word like "opname" or
 * "recording" is a recording; anything else is a note.
 */
export function inboxKind(
	name: string,
	fm: Record<string, unknown>,
	files: string[],
): InboxKind {
	const type = typeof fm.type === "string" ? fm.type.trim().toLowerCase() : "";
	if (type === "task") return "task";
	const text = `${name} ${described(fm)}`;
	if (
		files.some((f) => MAIL_FILE.test(f)) ||
		Object.keys(fm).some((k) => /message[-_]?id/i.test(k)) ||
		MAIL_WORD.test(text)
	)
		return "mail";
	if (files.some((f) => AUDIO_FILE.test(f)) || RECORDING_WORD.test(text)) return "recording";
	return "note";
}

/** One dossier with its open work. */
export interface DossierWork {
	path: string;
	title: string;
	openTasks: number;
	/** Events not yet processed into the wiki, or changed since. */
	newEvents: number;
}

/**
 * The dossiers with open work, most work first (then most new events, then
 * by title), and the quiet ones by title.
 */
export function splitDossiers<T extends DossierWork>(rows: T[]): { busy: T[]; quiet: T[] } {
	const byTitle = (a: T, b: T) => a.title.localeCompare(b.title) || a.path.localeCompare(b.path);
	const busy = rows
		.filter((r) => r.openTasks + r.newEvents > 0)
		.sort(
			(a, b) =>
				b.openTasks + b.newEvents - (a.openTasks + a.newEvents) ||
				b.newEvents - a.newEvents ||
				byTitle(a, b),
		);
	const quiet = rows.filter((r) => r.openTasks + r.newEvents === 0).sort(byTitle);
	return { busy, quiet };
}

/** Lower case without accents, so `Café` finds `cafe`. */
export function fold(text: string): string {
	return text.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase();
}

/** Every word of `query` occurs in one of `texts`; an empty query matches nothing. */
export function matches(query: string, ...texts: string[]): boolean {
	const words = fold(query).split(/\s+/).filter(Boolean);
	if (!words.length) return false;
	const hay = fold(texts.join(" "));
	return words.every((w) => hay.includes(w));
}

/** A search hit: an event or a dossier. */
export interface Findable {
	kind: "event" | "dossier";
	title: string;
	/** The note's vault path. */
	path: string;
	/** Sorts newer events first; "" for a dossier. */
	day: string;
}

/**
 * The items whose title (or, failing that, path) holds every word of the
 * query: titles that start with the query first, dossiers before events,
 * then newer events, at most `limit`. Also returns how many matched.
 */
export function search<T extends Findable>(
	query: string,
	items: T[],
	limit: number,
): { hits: T[]; total: number } {
	const q = fold(query.trim());
	if (!q) return { hits: [], total: 0 };
	const inTitle = items.filter((i) => matches(q, i.title));
	const titled = new Set(inTitle);
	const inPath = items.filter((i) => !titled.has(i) && matches(q, i.path));
	const rank = (i: T) => (fold(i.title).startsWith(q) ? 0 : 1);
	const order = (a: T, b: T) =>
		rank(a) - rank(b) ||
		(a.kind === b.kind ? 0 : a.kind === "dossier" ? -1 : 1) ||
		b.day.localeCompare(a.day) ||
		a.title.localeCompare(b.title);
	const all = [...inTitle.sort(order), ...inPath.sort(order)];
	return { hits: all.slice(0, limit), total: all.length };
}

/**
 * Where a note lives, short: its folder, without the dossiers folder in
 * front (`dossiers/house/20261201-roof/20261201-roof.md` with root
 * `dossiers` is `house/20261201-roof`). A note outside the root keeps its
 * whole folder; a note at the vault root is "/".
 */
export function shortPath(path: string, root: string): string {
	const folder = path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "";
	if (!folder) return "/";
	const prefix = root ? `${root.replace(/\/+$/, "")}/` : "";
	return prefix && folder.startsWith(prefix) ? folder.slice(prefix.length) : folder;
}

/** A tool button: a command of any plugin and the text on the button. */
export interface Tool {
	command: string;
	label: string;
	/** A Lucide icon name; "" for the command's or its plugin's own icon. */
	icon: string;
}

/**
 * The tool buttons from the settings text: one per line, `command-id |
 * Label | icon`. Label and icon may be left out: the label is then the
 * command id, the icon the command's or its plugin's own. Empty lines and lines starting
 * with `#` are skipped.
 */
export function parseTools(text: string): Tool[] {
	const out: Tool[] = [];
	for (const raw of text.split(/\r?\n/)) {
		const line = raw.trim();
		if (!line || line.startsWith("#")) continue;
		const [command = "", label = "", icon = ""] = line.split("|").map((p) => p.trim());
		if (!command) continue;
		out.push({ command, label: label || command, icon });
	}
	return out;
}

/**
 * The icons the plugin of `command` shows elsewhere, best first: its ribbon
 * buttons (id `plugin-id:title`), then its open views (a type that is the
 * plugin id, or starts with it). For a command without an icon of its own.
 */
export function pluginIcons(
	command: string,
	ribbon: { id: string; icon: string }[],
	views: { type: string; icon: string }[],
): string[] {
	const plugin = command.split(":")[0] ?? "";
	return [
		...ribbon.filter((r) => r.id.startsWith(`${plugin}:`)),
		...views.filter((v) => v.type === plugin || v.type.startsWith(`${plugin}-`)),
	].map((i) => i.icon);
}

/** What the cockpit view keeps in the plugin's data. */
export interface FinderSettings {
	/** Open the cockpit in the left sidebar when Obsidian starts. */
	openOnStartup: boolean;
	/** The tool buttons, as `parseTools` reads them. */
	tools: string;
	/** The open note's panel at the top of the cockpit is folded. */
	noteFolded: boolean;
}

export const FINDER_DEFAULTS: FinderSettings = { openOnStartup: false, tools: "", noteFolded: false };

/** The saved settings over the defaults; values of the wrong type are ignored. */
export function finderSettings(data: unknown): FinderSettings {
	const saved =
		data && typeof data === "object" ? (data as Record<string, unknown>).cockpit : undefined;
	const s = saved && typeof saved === "object" ? (saved as Record<string, unknown>) : {};
	return {
		openOnStartup:
			typeof s.openOnStartup === "boolean" ? s.openOnStartup : FINDER_DEFAULTS.openOnStartup,
		tools: typeof s.tools === "string" ? s.tools : FINDER_DEFAULTS.tools,
		noteFolded: typeof s.noteFolded === "boolean" ? s.noteFolded : FINDER_DEFAULTS.noteFolded,
	};
}
