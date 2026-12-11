// What the summary and detail code blocks show, without Obsidian: the
// render code in blocks.ts turns these values into the same markup the
// former vault-raw-summary and vault-wiki-toc plugins wrote.
import type { ProfileInfo } from "./core.ts";

export type Frontmatter = Record<string, unknown>;

/** One metric: the state it counts, its label and its colour tone. */
export type Metric = [state: string, label: string, tone?: string];

/** One card: label, count, tone and an optional breakdown of label and count. */
export type Card = [
	label: string,
	count: number,
	tone?: string,
	breakdown?: [string, number][],
];

export const SOURCE_METRICS: Metric[] = [
	["processed", "Processed", "processed"],
	["unprocessed", "Unprocessed", "unprocessed"],
	["issues", "Issues", "issues"],
];
export const TEMPLATE_METRICS: Metric[] = [
	["agent", "Agenttaken", "open"],
	["folder", "Foldernotes", "processed"],
	["other", "Overige", "unprocessed"],
];
export const INBOX_METRICS: Metric[] = [
	["task", "Taakpakketten", "open"],
	["other", "Overige pakketten", "unprocessed"],
];

/** A frontmatter scalar as text; a list, object or nothing is "". */
function scalar(value: unknown): string {
	// A list keeps the text String(list) gave before: its scalar items joined by commas.
	if (Array.isArray(value)) return value.map(scalar).join(",");
	return typeof value === "string" || typeof value === "number" || typeof value === "boolean"
		? String(value)
		: "";
}

/** The date part of a frontmatter value, or "". */
export function day(value: unknown): string {
	if (value instanceof Date) return value.toISOString().slice(0, 10);
	return scalar(value).slice(0, 10);
}

const conflict = (name: string): boolean => name.includes(".sync-conflict-");

/** Whether a source is processed into its wiki: null when it says nothing. */
export function wikiState(
	note: Frontmatter,
): "processed" | "unprocessed" | null {
	if (note.wiki_status === "pending") return "unprocessed";
	if (note.wiki_status !== "processed") return null;
	const updated = note.updated;
	const processedOn = note.wiki_processed_on;
	return updated && processedOn && day(updated) > day(processedOn)
		? "unprocessed"
		: "processed";
}

/** The state of one note below a `raw/` folder. */
export function sourceState(name: string, note: Frontmatter): string | null {
	if (conflict(name) || name.startsWith("README")) return null;
	if (note.layout_issue != null && note.layout_issue !== "") return "issues";
	if (note.type === "collection" || note.category === "index") return null;
	return wikiState(note);
}

export function templateState(name: string): string | null {
	if (conflict(name)) return null;
	if (name.startsWith("agent-")) return "agent";
	if (name.startsWith("folder-note-")) return "folder";
	return "other";
}

/** Inbox packages only: `<inbox>/<name>/<name>.md`. */
export function inboxState(
	name: string,
	note: Frontmatter,
	parent: string,
	inbox: string,
): string | null {
	if (parent !== `${inbox}/${name}` || conflict(name)) return null;
	return note.type === "task" ? "task" : "other";
}

/** `🔴 to-do` reads as `🔴 To do`. */
export function stateLabel(label: string): string {
	return label.replace(/-/g, " ").replace(/\p{L}/u, (c) => c.toUpperCase());
}

/** Task metrics in profile order; the state key is the profile label. */
export function taskMetrics(info: ProfileInfo): Metric[] {
	return info.taskStates.map((s) => [
		s.label,
		stateLabel(s.label),
		s.closed ? "completed" : "open",
	]);
}

/** The status of a task note, or null. An open task that another system
 * tracks (`external_work_items`) is counted there, not here. */
export function taskState(
	name: string,
	note: Frontmatter,
	info: ProfileInfo,
): string | null {
	if (conflict(name) || note.type !== "task") return null;
	const status = note[info.taskField];
	if (typeof status !== "string") return null;
	const closed = info.taskStates.some((s) => s.label === status && s.closed);
	const external = note.external_work_items;
	if (!closed && Array.isArray(external) && external.length > 0) return null;
	return status;
}

export function count(
	metrics: Metric[],
	states: (string | null)[],
): Map<string, number> {
	const counts = new Map(metrics.map(([state]) => [state, 0]));
	for (const state of states) {
		if (state !== null && counts.has(state))
			counts.set(state, (counts.get(state) ?? 0) + 1);
	}
	return counts;
}

function details(metrics: Metric[], counts: Map<string, number>): Card[] {
	return metrics.map(([state, label, tone]) => [
		label,
		counts.get(state) ?? 0,
		tone,
	]);
}

const total = (counts: Map<string, number>): number =>
	[...counts.values()].reduce((a, b) => a + b, 0);

/** A total card followed by one card per metric. */
export function totalCards(
	totalLabel: string,
	metrics: Metric[],
	counts: Map<string, number>,
): Card[] {
	return [[totalLabel, total(counts)], ...details(metrics, counts)];
}

/** Total, Open and Completed, with a breakdown per state. */
export function taskCards(
	info: ProfileInfo,
	counts: Map<string, number>,
): Card[] {
	const breakdown = (closed: boolean): [string, number][] =>
		info.taskStates
			.filter((s) => s.closed === closed)
			.map((s) => [stateLabel(s.label), counts.get(s.label) ?? 0]);
	const open = breakdown(false);
	const completed = breakdown(true);
	const sum = (rows: [string, number][]): number =>
		rows.reduce((a, [, n]) => a + n, 0);
	return [
		["Total", total(counts), "total"],
		["Open", sum(open), "open", open],
		["Completed", sum(completed), "completed", completed],
	];
}

/** The rows of a `vault-event-detail` (event) or `vault-task-detail` block. */
export function detailRows(
	note: Frontmatter | undefined,
	basename: string,
	event: boolean,
	info: ProfileInfo,
): [label: string, value: string, tone?: string][] {
	const rows: [string, string, string?][] = [];
	if (!event && note?.type !== "task") return rows;
	const state = event ? wikiState(note ?? {}) : null;
	if (event) {
		const metric = SOURCE_METRICS.find(([key]) => key === state);
		rows.push(["Wiki status", metric?.[1] ?? "Unknown", metric?.[2]]);
	}
	if (note?.type === "task") {
		const fallback = event ? "—" : "";
		const status = note[info.taskField];
		rows.push(
			[
				event ? "Task status" : "Status",
				scalar(status) || fallback,
			],
			["Action date", day(note[info.planField]) || fallback],
		);
	} else if (event) {
		const date = day(note?.event_date);
		const created = day(note?.created);
		const packageDate = basename.match(/^(\d{4})(\d{2})(\d{2})-/);
		if (date) rows.push(["Event date", date]);
		else if (created) rows.push(["Created", created]);
		else if (packageDate)
			rows.push(["Package date", packageDate.slice(1).join("-")]);
		const processedOn = day(note?.wiki_processed_on);
		if (state === "processed" && processedOn)
			rows.push(["Processed on", processedOn]);
	}
	return rows.filter(([, value]) => value);
}

/** The folder note of a folder: `a/b` → `a/b/b.md`. */
export function folderNote(folder: string): string {
	const dir = folder.replace(/^\/+|\/+$/g, "");
	return `${dir}/${dir.split("/").pop()}.md`;
}

/** The index note that a `vault-template-summary` block belongs in. */
export function templateIndex(info: ProfileInfo): string {
	return folderNote(info.templates || `${info.system}/templates`);
}

/** Whether a `wiki-toc` block in this note shows a table of contents. */
export function tocApplies(
	path: string,
	basename: string,
	parentName: string | undefined,
	note: Frontmatter | undefined,
): boolean {
	const classes = Array.isArray(note?.cssclasses)
		? (note.cssclasses as unknown[])
		: [];
	const wiki = note?.layer === "wiki";
	const direct =
		basename === parentName && wiki && classes.includes("vault-wiki-direct");
	const guide =
		parentName === "wiki" && wiki && classes.includes("vault-wiki-overview");
	return direct || guide || path.endsWith("/wiki/wiki.md");
}

/** A table of contents needs at least this many H2 headings. */
export const TOC_MIN_HEADINGS = 4;

export function tocTitle(info: ProfileInfo): string {
	return info.locale === "nl" ? "Inhoudsopgave" : "Contents";
}
