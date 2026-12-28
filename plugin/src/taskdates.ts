// Date helpers of the task views, without Obsidian, so Node can test them.

/** `YYYY-MM-DD` of a frontmatter value, or "" when it holds no date. */
export function dayOf(value: unknown): string {
	const text =
		typeof value === "string"
			? value.trim().replace(/^(['"])(.*)\1$/, "$2")
			: "";
	return /^\d{4}-\d{2}-\d{2}(?:$|[ T])/.test(text) ? text.slice(0, 10) : "";
}

/** The days of the month grid: whole weeks from Monday, `month` 0-based. */
export function monthGrid(
	year: number,
	month: number,
): { day: string; inMonth: boolean }[] {
	const first = new Date(Date.UTC(year, month, 1));
	const lead = (first.getUTCDay() + 6) % 7;
	const start = Date.UTC(year, month, 1 - lead);
	const last = new Date(Date.UTC(year, month + 1, 0)).getUTCDate();
	const weeks = Math.ceil((lead + last) / 7);
	const days: { day: string; inMonth: boolean }[] = [];
	for (let i = 0; i < weeks * 7; i++) {
		const d = new Date(start + i * 86_400_000);
		days.push({
			day: d.toISOString().slice(0, 10),
			inMonth: d.getUTCMonth() === month,
		});
	}
	return days;
}

/** Single emphasis pairs: `*x*`, `_x_` and `__x__`, as one sticky match. */
const SINGLE = /(__|\*|_)(\S(?:.*?\S)??)\1(?![\p{L}\p{N}_])/uy;
const WORD = /[\p{L}\p{N}_]/u;

/**
 * Drops single emphasis markers unless the opening one follows a letter, digit
 * or underscore (snake_case). A scan in place of a lookbehind, which iOS before
 * 16.4 cannot run: like the regex engine, a rejected start moves on by one.
 */
function dropSingleEmphasis(text: string): string {
	let out = "";
	let i = 0;
	while (i < text.length) {
		const before = Array.from(text.slice(Math.max(0, i - 2), i)).pop() ?? "";
		SINGLE.lastIndex = i;
		const match = WORD.test(before) ? null : SINGLE.exec(text);
		if (match) {
			out += match[2];
			i += match[0].length;
		} else {
			out += text.charAt(i);
			i += 1;
		}
	}
	return out;
}

/**
 * Plain text of a one-line Markdown title: wikilinks, embeds and links become
 * their label (a wikilink without alias shows only its note name), paired
 * emphasis and code markers are dropped. Unpaired markers stay as they are.
 */
export function plainTitle(text: string): string {
	// Most titles carry no markup; the lists read thousands of them per redraw.
	if (!/[[`*_~=]/.test(text)) return text.replace(/\s+/g, " ").trim();
	const paired = text
		.replace(/!?\[\[([^\]|]*)\|([^\]]*)\]\]/g, "$2")
		.replace(/!?\[\[([^\]]*)\]\]/g, (_, target: string) => {
			const [path = "", heading = ""] = target.split("#");
			return path.split("/").pop() || heading;
		})
		.replace(/!?\[([^\]]*)\]\((?:[^()]|\([^)]*\))*\)/g, "$1")
		.replace(/`([^`]+)`/g, "$1")
		.replace(/(\*\*\*|\*\*|~~|==)(\S(?:.*?\S)??)\1/g, "$2");
	return dropSingleEmphasis(paired)
		.replace(/\s+/g, " ")
		.trim();
}
