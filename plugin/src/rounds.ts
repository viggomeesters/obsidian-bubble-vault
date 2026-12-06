// Fix all works in rounds: one rules run per round, then every fix that
// cannot clash with another fix of the same round.
import type { Change, Finding } from "./core.ts";

/** A finding with its planned fix. */
export type Fixable = Finding & { fix: Change[] };

/** A finding by rule and note: fixes shift lines, so the line is left out. */
export function confirmKey(f: Pick<Finding, "rule" | "path">): string {
	return `${f.rule}\u0000${f.path}`;
}

/** The paths a change writes or moves. */
export function changedPaths(change: Change): string[] {
	switch (change.op) {
		case "rename":
		case "copy":
			return [change.from, change.to];
		default:
			return [change.path];
	}
}

/** A short hash of a finding and its planned fix (cyrb53). */
export function fingerprint(id: string, changes: Change[]): string {
	const text = `${id}\u0000${JSON.stringify(changes)}`;
	let h1 = 0xdeadbeef;
	let h2 = 0x41c6ce57;
	for (let i = 0; i < text.length; i++) {
		const ch = text.charCodeAt(i);
		h1 = Math.imul(h1 ^ ch, 2654435761);
		h2 = Math.imul(h2 ^ ch, 1597334677);
	}
	h1 = Math.imul(h1 ^ (h1 >>> 16), 2246822507) ^ Math.imul(h2 ^ (h2 >>> 13), 3266489909);
	h2 = Math.imul(h2 ^ (h2 >>> 16), 2246822507) ^ Math.imul(h1 ^ (h1 >>> 13), 3266489909);
	return `${(h2 >>> 0).toString(36)}${(h1 >>> 0).toString(36)}`;
}

/** How many fixes each rule and note may still try: one per finding that had a fix when Fix all was confirmed. */
export function allowanceOf(confirmed: Finding[]): Map<string, number> {
	const allowance = new Map<string, number>();
	for (const f of confirmed) {
		if (!f.fix) continue;
		const key = confirmKey(f);
		allowance.set(key, (allowance.get(key) ?? 0) + 1);
	}
	return allowance;
}

/**
 * The fixes to apply this round, in order: fixes that only edit notes no
 * earlier fix of the round touches, or one fix that creates, renames or
 * moves, alone. Fixes in `seen` (failed, or already applied and back
 * unchanged) and fixes whose rule and note have no allowance left are left
 * out.
 */
export function planRound(
	candidates: Finding[],
	seen: Set<string>,
	allowance: Map<string, number>,
): Fixable[] {
	const touched = new Set<string>();
	const used = new Map<string, number>();
	const batch: Fixable[] = [];
	for (const f of candidates) {
		if (!f.fix || seen.has(fingerprint(f.id, f.fix))) continue;
		const key = confirmKey(f);
		if ((used.get(key) ?? 0) >= (allowance.get(key) ?? 0)) continue;
		const alone = f.fix.some((c) => c.op !== "replace");
		const paths = f.fix.flatMap(changedPaths);
		if (alone) {
			if (batch.length === 0) return [{ ...f, fix: f.fix }];
			continue;
		}
		if (paths.some((p) => touched.has(p))) continue;
		for (const p of paths) touched.add(p);
		used.set(key, (used.get(key) ?? 0) + 1);
		batch.push({ ...f, fix: f.fix });
	}
	return batch;
}

/** What the Fix all progress shows: tried fixes out of the confirmed total, which grows when more are tried. */
export function progressOf(tried: number, total: number): { percent: number; label: string } {
	const of = Math.max(total, tried);
	const percent = of === 0 ? 100 : Math.round((tried / of) * 100);
	return { percent, label: `${tried} / ${of}` };
}

/** The number of fixes Fix all may try in total. */
export function totalOf(allowance: Map<string, number>): number {
	let total = 0;
	for (const n of allowance.values()) total += n;
	return total;
}
