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

/** The stat tiles; each filters the list to its tasks. */
export const TILES = [
	"today",
	"overdue",
	"waiting",
	"unplanned",
	"open",
] as const;
export type Tile = (typeof TILES)[number];

/** The states the cockpit treats in their own way. */
export interface Roles {
	waiting: string;
	backlog: string;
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

/** Whether a waiting task is due for another look: its date has come. */
export function needsLook(item: CockpitItem, today: string): boolean {
	return [item.plan, item.deadline].some((d) => d !== "" && d <= today);
}

/** Whether an open task belongs to a tile. */
export function inTile(
	item: CockpitItem,
	tile: Tile,
	today: string,
	roles: Roles,
): boolean {
	const focus = focusOf(item, today, roles);
	switch (tile) {
		case "today":
			return focus === "today";
		case "overdue":
			return focus === "overdue";
		case "waiting":
			return focus === "waiting";
		case "unplanned":
			return focus === "unplanned";
		case "open":
			return true;
	}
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

/** Dossier groups: largest first, then by name; the inbox ("") last. */
export function byDossier<T extends CockpitItem>(
	items: T[],
): { key: string; items: T[] }[] {
	const groups = groupBy(items, (i) => i.dossier, []);
	return groups.sort(
		(a, b) =>
			Number(a.key === "") - Number(b.key === "") ||
			b.items.length - a.items.length ||
			a.key.localeCompare(b.key),
	);
}
