// Grouping of the task cockpit, without Obsidian, so Node can test it.

/** The values of one task the cockpit groups on. */
export interface CockpitItem {
	/** State id from the profile, or null for a status the profile does not know. */
	state: string | null;
	closed: boolean;
	/** YYYY-MM-DD, or "". */
	plan: string;
	deadline: string;
	title: string;
	/** Owner title, "" for the inbox. */
	dossier: string;
}

/** The focus sections, in display order. */
export const FOCUS = [
	"overdue",
	"today",
	"week",
	"waiting",
	"unplanned",
	"later",
	"backlog",
] as const;
export type Focus = (typeof FOCUS)[number];

/** The views of the Tasks area, in display order. */
export const VIEWS = ["today", "focus", "status", "dossier", "calendar"] as const;
export type View = (typeof VIEWS)[number];

/** The focus sections the Today view shows. */
export const TODAY: readonly Focus[] = ["overdue", "today"];

/** The states the cockpit treats in their own way. */
export interface Roles {
	waiting: string;
	backlog: string;
}

/** The state ids the buttons set; null when the profile has no such state. */
export interface Targets {
	done: string | null;
	start: string | null;
	reopen: string | null;
	canWait: boolean;
}

/** The states Done, Start and Reopen set, from the profile's task states. */
export function targetsOf(
	states: { id: string; closed: boolean }[],
	waitingState: string,
): Targets {
	const has = (id: string) => states.some((s) => s.id === id);
	const firstClosed = states.find((s) => s.closed)?.id ?? null;
	const firstOpen = states.find((s) => !s.closed && s.id !== "backlog")?.id ?? null;
	return {
		done: has("done") ? "done" : firstClosed,
		start: has("in-progress") ? "in-progress" : null,
		reopen: has("todo") ? "todo" : firstOpen,
		canWait: has(waitingState),
	};
}

/** Which quick buttons a task gets, the same in the cockpit and the sidebar. */
export interface QuickActions {
	/** The state Start sets, and the AI button with it; null when it does not apply. */
	start: string | null;
	today: boolean;
	wait: boolean;
}

/**
 * A closed task gets none. Start is left out for a task already in that
 * state, Today for one planned today and Wait for one already waiting.
 */
export function quickActions(
	task: Pick<CockpitItem, "state" | "closed" | "plan">,
	today: string,
	targets: Targets,
	waiting: string,
): QuickActions {
	if (task.closed) return { start: null, today: false, wait: false };
	return {
		start: targets.start && task.state !== targets.start ? targets.start : null,
		today: task.plan !== today,
		wait: targets.canWait && task.state !== waiting,
	};
}

/** `day` plus `n` days, all YYYY-MM-DD. */
export function addDays(day: string, n: number): string {
	const d = new Date(`${day}T00:00:00Z`);
	d.setUTCDate(d.getUTCDate() + n);
	return d.toISOString().slice(0, 10);
}

/**
 * The focus section of an open task. Waiting and backlog tasks have their own
 * section; the others go by the earliest of their dates: overdue (before
 * today), today, the next seven days, later, or unplanned without a date.
 */
export function focusOf(item: CockpitItem, today: string, roles: Roles): Focus {
	if (item.state === roles.waiting) return "waiting";
	if (item.state === roles.backlog) return "backlog";
	const dates = [item.plan, item.deadline].filter(Boolean).sort();
	const first = dates[0];
	if (!first) return "unplanned";
	if (first < today) return "overdue";
	if (first === today) return "today";
	if (first <= addDays(today, 7)) return "week";
	return "later";
}

/** The task groups of the Triage area, in display order, after the inbox. */
export const TRIAGE = ["inbox", "status", "passed"] as const;
export type Triage = (typeof TRIAGE)[number];

/**
 * What a task needs sorted out, or null when nothing: a dossier (it is still
 * in the inbox, open or closed), a status the profile knows, or a new date
 * (its plan date or deadline has passed). A task with more than one goes to
 * the first, in that order. A closed task needs only its dossier.
 */
export function triageOf(item: CockpitItem, today: string): Triage | null {
	if (!item.dossier) return "inbox";
	if (item.closed) return null;
	if (item.state === null) return "status";
	if ([item.plan, item.deadline].some((d) => d !== "" && d < today)) return "passed";
	return null;
}

/** Whether a waiting task is due for another look: its date has come. */
export function needsLook(item: CockpitItem, today: string): boolean {
	return [item.plan, item.deadline].some((d) => d !== "" && d <= today);
}

/** Whether a plan date (YYYY-MM-DD, or "") lies before today. */
export function planPassed(plan: string, today: string): boolean {
	return plan !== "" && plan < today;
}

/** By plan date (none last), then deadline (none last), then title. */
export function byDate(a: CockpitItem, b: CockpitItem): number {
	const key = (d: string) => d || "9999";
	return (
		key(a.plan).localeCompare(key(b.plan)) ||
		key(a.deadline).localeCompare(key(b.deadline)) ||
		a.title.localeCompare(b.title)
	);
}

/** Items grouped by a key, in the order the keys are listed; empty groups left out. */
export function groupBy<T extends CockpitItem>(
	items: T[],
	keyOf: (item: T) => string,
	order: string[],
): { key: string; items: T[] }[] {
	const groups = new Map<string, T[]>(order.map((k) => [k, []]));
	for (const item of items) {
		const key = keyOf(item);
		const list = groups.get(key) ?? [];
		list.push(item);
		groups.set(key, list);
	}
	return [...groups.entries()]
		.filter(([, list]) => list.length > 0)
		.map(([key, list]) => ({ key, items: list.sort(byDate) }));
}

/** The ways a list of dossiers can be sorted, in the order the menu shows them. */
export const SORTS = ["name", "name-desc", "count", "count-asc", "date"] as const;
export type DossierSort = (typeof SORTS)[number];

/** By name, without regard to case, numbers by value ("Phase 2" before "Phase 10"). */
function byName(a: string, b: string): number {
	return (
		a.localeCompare(b, undefined, { sensitivity: "base", numeric: true }) || a.localeCompare(b)
	);
}

/**
 * Groups of dossiers in the chosen order: by name (A–Z or Z–A), by number of
 * items (most or fewest first) or by the earliest date `dateOf` gives for an
 * item (a group without a date last; without `dateOf`, by name). Equal groups
 * go by name; the inbox ("") is always last.
 */
export function sortDossiers<T>(
	groups: { key: string; items: T[] }[],
	sort: DossierSort,
	dateOf?: (item: T) => string,
): { key: string; items: T[] }[] {
	// Per group, not per key: two dossiers may share a title.
	const first = new Map<T[], string>();
	if (sort === "date" && dateOf)
		for (const g of groups)
			first.set(g.items, g.items.map(dateOf).filter(Boolean).sort()[0] ?? "9999");
	const order = (
		a: { key: string; items: T[] },
		b: { key: string; items: T[] },
	): number => {
		if (sort === "name-desc") return byName(b.key, a.key);
		if (sort === "count") return b.items.length - a.items.length;
		if (sort === "count-asc") return a.items.length - b.items.length;
		if (sort === "date")
			return (first.get(a.items) ?? "").localeCompare(first.get(b.items) ?? "");
		return 0;
	};
	return [...groups].sort(
		(a, b) =>
			Number(a.key === "") - Number(b.key === "") || order(a, b) || byName(a.key, b.key),
	);
}

/** The earliest of the plan date and the deadline of a task; "" without a date. */
export function firstDate(item: CockpitItem): string {
	return [item.plan, item.deadline].filter(Boolean).sort()[0] ?? "";
}

/** Dossier groups in the chosen order (by name unless told otherwise); the inbox ("") last. */
export function byDossier<T extends CockpitItem>(
	items: T[],
	sort: DossierSort = "name",
): { key: string; items: T[] }[] {
	return sortDossiers(groupBy(items, (i) => i.dossier, []), sort, firstDate);
}

/** The Monday on or before `day`. */
export function weekStart(day: string): string {
	const weekday = new Date(`${day}T00:00:00Z`).getUTCDay();
	return addDays(day, -((weekday + 6) % 7));
}

/**
 * The days a calendar shows around `anchor`: its week (Monday to Sunday), or
 * the whole weeks that cover its month.
 */
export function calendarDays(anchor: string, span: "week" | "month"): string[] {
	if (span === "week") {
		const first = weekStart(anchor);
		return Array.from({ length: 7 }, (_, i) => addDays(first, i));
	}
	const month = anchor.slice(0, 7);
	const first = weekStart(`${month}-01`);
	const days: string[] = [];
	for (let day = first; days.length < 42; day = addDays(day, 1)) {
		if (days.length % 7 === 0 && day.slice(0, 7) > month) break;
		days.push(day);
	}
	return days;
}

/**
 * The day an open task sits on in the calendar: the earliest of its plan date
 * and deadline, or today when that has passed; "" without a date.
 */
export function calendarDay(item: CockpitItem, today: string): string {
	const first = [item.plan, item.deadline].filter(Boolean).sort()[0] ?? "";
	return first && first < today ? today : first;
}

/** The counts of one dossier. */
export interface DossierRow {
	/** The wiki note. */
	path: string;
	title: string;
	openTasks: number;
	tasks: number;
	pendingEvents: number;
	events: number;
}

/**
 * One row per dossier: with `all` every wiki, else only those with an open
 * task or an unprocessed event. Most unprocessed events first, then most open
 * tasks, then by title.
 */
export function dossierRows(
	wikis: { path: string; title: string }[],
	tasks: { owner: string | null; closed: boolean }[],
	events: { owner: string | null; pending: boolean }[],
	all: boolean,
): DossierRow[] {
	const rows = new Map<string, DossierRow>(
		wikis.map((w) => [
			w.path,
			{ path: w.path, title: w.title, openTasks: 0, tasks: 0, pendingEvents: 0, events: 0 },
		]),
	);
	for (const t of tasks) {
		const row = t.owner ? rows.get(t.owner) : undefined;
		if (!row) continue;
		row.tasks++;
		if (!t.closed) row.openTasks++;
	}
	for (const e of events) {
		const row = e.owner ? rows.get(e.owner) : undefined;
		if (!row) continue;
		row.events++;
		if (e.pending) row.pendingEvents++;
	}
	return [...rows.values()]
		.filter((r) => all || r.openTasks > 0 || r.pendingEvents > 0)
		.sort(
			(a, b) =>
				b.pendingEvents - a.pendingEvents ||
				b.openTasks - a.openTasks ||
				a.title.localeCompare(b.title),
		);
}

/** What a task note says, in short. */
export interface Brief {
	/** The `##` sections above Activity that say something. */
	sections: string;
	/** The text of the first bubble, with its byline, without its callout. */
	first: string;
	/** The same of the last bubble; "" when the note has one bubble or none. */
	last: string;
}

/**
 * The assignment and the last update of a task note: the `##` sections
 * above Activity (`heading`), and the first and the last bubble (a
 * `callout` block) of Activity.
 */
export function briefOf(note: string, heading: string, callout: string): Brief {
	const lines = note.replace(/\r\n/g, "\n").split("\n");
	let i = 0;
	if (lines[0]?.trim() === "---") {
		const end = lines.findIndex((l, n) => n > 0 && l.trim() === "---");
		i = end < 0 ? lines.length : end + 1;
	}
	const above: string[] = [];
	const bubbles: string[][] = [];
	const opens = (line: string) =>
		line.startsWith(`> [!${callout}|`) || line.startsWith(`> [!${callout}]`);
	let where: "header" | "above" | "activity" | "bubble" = "header";
	// The fence that is open: a `##` line inside code is no heading.
	let fence = "";
	for (; i < lines.length; i++) {
		const line = lines[i] ?? "";
		if (where === "bubble") {
			// The bubble ends at its last line, or where the next callout starts.
			if (line.startsWith(">") && !line.startsWith("> [!")) {
				bubbles.at(-1)?.push(line.replace(/^> ?/, ""));
				continue;
			}
			where = "activity";
		}
		// A backtick fence has no backtick after it: that is inline code.
		const mark = /^ {0,3}(`{3,}(?=[^`]*$)|~{3,})/.exec(line)?.[1] ?? "";
		if (fence || mark) {
			if (!fence) fence = mark;
			else if (mark.startsWith(fence) && line.trim() === mark) fence = "";
			if (where === "above") above.push(line);
			continue;
		}
		const name = /^##[ \t]+(.*?)[ \t]*#*[ \t]*$/.exec(line)?.[1];
		if (name !== undefined) {
			// A section below Activity is no part of it.
			if (where === "activity") break;
			where = name === heading ? "activity" : "above";
			if (where === "activity") continue;
		}
		if (where === "above") above.push(line);
		else if (where === "activity" && opens(line)) {
			bubbles.push([]);
			where = "bubble";
		}
	}
	const sections = above.join("\n").trim();
	// Headings alone say nothing.
	const said = sections.split("\n").some((l) => l.trim() && !/^#{1,6}[ \t]/.test(l));
	const texts = bubbles.map((b) => b.join("\n").trim()).filter(Boolean);
	return {
		sections: said ? sections : "",
		first: texts[0] ?? "",
		last: texts.length > 1 ? (texts.at(-1) ?? "") : "",
	};
}

/** What a bubble in a task's Activity records, for the filters of the Log. */
export type LogKind = "status" | "dates" | "notes";

export const LOG_KINDS = ["status", "dates", "notes"] as const;

/** One bubble of a task's Activity. */
export interface LogEntry {
	/** The day of the day header above it, `YYYY-MM-DD`. */
	day: string;
	/** `HH:MM`, or "" when the bubble gives none. */
	time: string;
	author: string;
	source: string;
	/** The first line, e.g. `Status: To do → Done`. */
	head: string;
	/** The lines after the first, e.g. the reason, trimmed. */
	rest: string;
	kind: LogKind;
}

/**
 * Every bubble in the Activity (`heading`) of a note, in note order: its
 * day from the dated day header above it (any callout name, so an older
 * one still counts), its time, author and source
 * from its footer. A bubble the task commands wrote (source `statusSource`)
 * is a status change, or a date change when its first line starts with
 * `Plan` or `Deadline`; any other bubble is a note.
 */
export function logOf(
	note: string,
	heading: string,
	messageCallout: string,
	statusSource: string,
): LogEntry[] {
	const lines = note.replace(/\r\n/g, "\n").split("\n");
	let i = 0;
	if (lines[0]?.trim() === "---") {
		const end = lines.findIndex((l, n) => n > 0 && l.trim() === "---");
		i = end < 0 ? lines.length : end + 1;
	}
	const out: LogEntry[] = [];
	let inActivity = false;
	let fence = "";
	let date = "";
	let body: string[] | null = null;
	const close = () => {
		if (!body) return;
		const lines = body;
		body = null;
		// The footer is the last line in italics: `*14:05 · author · source*`.
		while (lines.length && !lines.at(-1)?.trim()) lines.pop();
		const foot = /^\*(.*)\*$/.exec(lines.at(-1)?.trim() ?? "")?.[1];
		// A footer has a time, an author and a source; a line in italics alone is text.
		const parts = foot?.split(" · ") ?? [];
		if (parts.length >= 3) lines.pop();
		// The first line that says something: no marker, no code fence.
		const text = lines.filter((l) => !l.trim().startsWith("%%invocation:"));
		const first = text.findIndex((l) => l.trim() && !/^(`{3,}|~{3,})/.test(l.trim()));
		const head = first < 0 ? "" : (text[first]?.trim() ?? "");
		const rest = first < 0 ? "" : text.slice(first + 1).join("\n").trim();
		const source = parts.length >= 3 ? parts.slice(2).join(" · ") : "";
		const kind: LogKind =
			source !== statusSource
				? "notes"
				: /^(Plan|Deadline)\b/.test(head)
					? "dates"
					: "status";
		if (!head || !date) return;
		out.push({
			day: date,
			time: parts.length >= 3 && /^\d{1,2}:\d{2}$/.test(parts[0] ?? "") ? (parts[0] ?? "") : "",
			author: parts.length >= 3 ? (parts[1] ?? "") : "",
			source,
			head,
			rest,
			kind,
		});
	};
	for (; i < lines.length; i++) {
		const line = lines[i] ?? "";
		const day = /^> \[![^|\]]+\|(\d{4}-\d{2}-\d{2})\]/.exec(line);
		const message =
			line.startsWith(`> [!${messageCallout}|`) || line.startsWith(`> [!${messageCallout}]`);
		if (body) {
			// Only the next bubble or day header ends a bubble; a `[!…]` line in its text does not.
			if (line.startsWith(">") && !message && !day) {
				body.push(line.replace(/^> ?/, ""));
				continue;
			}
			close();
		}
		const mark = /^ {0,3}(`{3,}(?=[^`]*$)|~{3,})/.exec(line)?.[1] ?? "";
		if (fence || mark) {
			if (!fence) fence = mark;
			else if (mark.startsWith(fence) && line.trim() === mark) fence = "";
			continue;
		}
		const name = /^##[ \t]+(.*?)[ \t]*#*[ \t]*$/.exec(line)?.[1];
		if (name !== undefined) {
			if (inActivity) break;
			inActivity = name === heading;
			continue;
		}
		if (!inActivity) continue;
		// A dated callout that is no bubble is a day header, also under an older callout name.
		if (message) body = [];
		else if (day) date = day[1] ?? "";
	}
	close();
	return out;
}


/** The day `n` days before `day` (`YYYY-MM-DD`), as `YYYY-MM-DD`. */
export function daysBefore(day: string, n: number): string {
	const [y, m, d] = day.split("-").map(Number);
	const at = new Date(Date.UTC(y ?? 1970, (m ?? 1) - 1, (d ?? 1) - n));
	return at.toISOString().slice(0, 10);
}
