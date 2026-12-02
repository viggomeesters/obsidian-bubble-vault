// What the sidebar shows for the open note. Pure, so tests can run it.
import type { Finding } from "./core.ts";

export interface FixState {
	/** Fixes a click would apply: fixable checks, plus one for loose text. */
	count: number;
	label: string;
	icon: string;
	/** True when nothing is left to do. */
	inOrder: boolean;
}

/**
 * The state of the Fix button. It never decides whether the button can be
 * clicked: a click always runs a full round.
 */
export function fixState(checks: Finding[], loose: number): FixState {
	const count = checks.filter((f) => f.fix).length + (loose > 0 ? 1 : 0);
	if (count > 0) return { count, label: `Fix (${count})`, icon: "wand-sparkles", inOrder: false };
	if (checks.length === 0) return { count, label: "In order", icon: "check", inOrder: true };
	return { count, label: "Fix · see Checks", icon: "info", inOrder: false };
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
