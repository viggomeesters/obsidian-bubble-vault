// What the sidebar shows for the open note. Pure, so tests can run it.
import type { Finding } from "./core.ts";

export interface FixState {
	/** Fixes a click would apply: fixable checks, plus one for loose text. */
	count: number;
	label: string;
	icon: string;
	/** True when nothing is left to do: the sidebar shows it green. */
	inOrder: boolean;
	/** False while the note has not been checked: the sidebar stays neutral. */
	checked: boolean;
}

/**
 * The state of the Fix button. `checks` is what the last click on Fix left
 * for this note, or null when the note has not been checked: the sidebar
 * runs no check by itself. Red with a label while the note has checks,
 * green ("In order") after a check without any, neutral ("Fix") before a
 * check. It never decides whether the button can be clicked: a click
 * always runs a full round.
 */
export function fixState(checks: Finding[] | null, loose: number): FixState {
	const checked = checks !== null;
	const list = checks ?? [];
	const count = list.filter((f) => f.fix).length + (loose > 0 ? 1 : 0);
	if (count > 0)
		return { count, label: `Fix (${count})`, icon: "wand-sparkles", inOrder: false, checked };
	if (!checked) return { count, label: "Fix", icon: "wand-sparkles", inOrder: false, checked };
	if (list.length === 0) return { count, label: "In order", icon: "check", inOrder: true, checked };
	// Nothing a click can fix: say how many checks need a hand instead.
	const n = list.length;
	return {
		count,
		label: `${n} ${n === 1 ? "check" : "checks"} · see Details`,
		icon: "triangle-alert",
		inOrder: false,
		checked,
	};
}

/** The check line for loose text that Note to Bubbles can move. */
export function looseMessage(loose: number): string {
	return `${loose} loose ${loose === 1 ? "paragraph" : "paragraphs"} can become bubbles`;
}

// ---- Checker view ------------------------------------------------------------

export type GroupBy = "rule" | "folder";

export interface Group {
	key: string;
	name: string;
	findings: Finding[];
}

/** The folder a finding belongs to: a package note counts as its parent's. */
export function folderOf(path: string): string {
	const parts = path.split("/");
	const file = parts.pop() ?? "";
	const stem = file.replace(/\.md$/, "");
	if (parts.length > 0 && parts[parts.length - 1] === stem && file !== stem) parts.pop();
	return parts.join("/");
}

/**
 * True for a folder note (`a/b/b.md`) outside an event package
 * (`20261201-x/`): a wiki. A check on a note or folder
 * reads every folder note too, so rules that compare a wiki with the other
 * wikis (the house design of project bars, the category of a template
 * folder) find the same as on the whole vault.
 */
export function isFolderNote(path: string): boolean {
	const parts = path.split("/");
	const file = parts.pop() ?? "";
	return (
		parts.length > 0 &&
		file.endsWith(".md") &&
		file.slice(0, -3) === parts[parts.length - 1] &&
		!parts.some((part) => /^\d{8}-./.test(part))
	);
}

/** The note (or folder) name and the folder it sits in, for compact rows. */
export function splitPath(path: string): { name: string; folder: string } {
	const slash = path.lastIndexOf("/");
	const file = slash < 0 ? path : path.slice(slash + 1);
	return {
		name: file.replace(/\.md$/, ""),
		folder: slash < 0 ? "" : path.slice(0, slash),
	};
}

/** A long folder path cut at the front: "…/books/20260115-x". */
export function shortFolder(folder: string, max = 40): string {
	if (folder.length <= max) return folder;
	const parts = folder.split("/");
	let out = parts.pop() ?? "";
	while (parts.length > 0 && out.length + parts[parts.length - 1].length + 3 <= max)
		out = `${parts.pop()}/${out}`;
	return `…/${out}`;
}

/**
 * Findings that match the filter (path or note name, any case), grouped by
 * rule or folder. Groups keep the order in which they first appear.
 */
export function groupFindings(
	list: Finding[],
	by: GroupBy,
	filter: string,
	ruleName: (rule: string) => string,
): Group[] {
	const needle = filter.trim().toLowerCase();
	const groups = new Map<string, Group>();
	for (const f of list) {
		if (needle && !f.path.toLowerCase().includes(needle)) continue;
		const key = by === "rule" ? f.rule : folderOf(f.path);
		const name = by === "rule" ? ruleName(f.rule) : key || "Vault root";
		const group = groups.get(key) ?? { key, name, findings: [] };
		group.findings.push(f);
		groups.set(key, group);
	}
	return [...groups.values()];
}

/** At most this many lines per rule in a check report. */
export const REPORT_LIMIT = 200;

/**
 * A check report as plain Markdown: the first line is the title, then the
 * totals and one section per rule with a line per finding. Notes are
 * wikilinks; other paths stay code.
 */
export function checkReport(
	scope: string,
	list: Finding[],
	ruleName: (rule: string) => string,
): string {
	const lines = [`Check report ${scope}`, ""];
	if (list.length === 0) {
		lines.push("No findings.");
		return lines.join("\n");
	}
	const notes = new Set(list.map((f) => f.path)).size;
	const fixable = list.filter((f) => f.fix).length;
	lines.push(
		`${list.length} ${list.length === 1 ? "finding" : "findings"} in ${notes} ${notes === 1 ? "note" : "notes"}; ${fixable} can be fixed with Fix.`,
	);
	for (const group of groupFindings(list, "rule", "", ruleName)) {
		lines.push("", `## ${group.name} (${group.findings.length})`, "");
		for (const f of group.findings.slice(0, REPORT_LIMIT)) {
			const name = (f.path.split("/").pop() ?? f.path).replace(/\.md$/, "");
			const linkable = f.path.endsWith(".md") && !/[|#^[\]`]/.test(f.path);
			const where = linkable ? `[[${name}]]` : code(f.path);
			// Code, so links in a message stay text and the report adds no checks.
			lines.push(`- ${where}: ${code(f.message.replace(/\s+/g, " ").trim())}`);
		}
		const rest = group.findings.length - REPORT_LIMIT;
		if (rest > 0) lines.push(`- … and ${rest} more`);
	}
	return lines.join("\n");
}

/** Inline code that survives backticks in `text`. */
function code(text: string): string {
	const ticks = text.includes("`") ? "``" : "`";
	return `${ticks}${ticks === "``" ? ` ${text} ` : text}${ticks}`;
}

/**
 * Reduced peer texts by path, kept while a file's mtime stays the same, so
 * repeated side-panel renders read and reduce each wiki once.
 */
export class PeerCache {
	private readonly entries = new Map<string, { mtime: number; text: string }>();
	private readonly reduce: (text: string) => string;

	constructor(reduce: (text: string) => string) {
		this.reduce = reduce;
	}

	/** The reduced text of `path`; `read` runs only when the mtime changed. */
	async get(path: string, mtime: number, read: () => Promise<string>): Promise<string> {
		const hit = this.entries.get(path);
		if (hit && hit.mtime === mtime) return hit.text;
		const text = this.reduce(await read());
		this.entries.set(path, { mtime, text });
		return text;
	}

	/** Forget paths that are no longer wikis in the vault. */
	keep(paths: Set<string>): void {
		for (const path of this.entries.keys()) if (!paths.has(path)) this.entries.delete(path);
	}

	get size(): number {
		return this.entries.size;
	}
}
