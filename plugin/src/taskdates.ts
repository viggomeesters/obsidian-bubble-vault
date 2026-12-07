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

/**
 * Plain text of a one-line Markdown title: wikilinks and links become their
 * label, emphasis and code markers are dropped.
 */
export function plainTitle(text: string): string {
	return text
		.replace(/\[\[([^\]|]*)\|([^\]]*)\]\]/g, "$2")
		.replace(/\[\[([^\]]*)\]\]/g, (_, target: string) =>
			(target.split("#")[0] ?? target).split("/").pop() ?? target,
		)
		.replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
		.replace(/(\*\*|__|~~|==|`)/g, "")
		.replace(/(^|\W)[*_]([^*_]+)[*_](?=\W|$)/g, "$1$2")
		.replace(/\s+/g, " ")
		.trim();
}
