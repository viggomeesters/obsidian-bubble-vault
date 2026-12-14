import { test } from "node:test";
import assert from "node:assert/strict";
import {
	type CockpitItem,
	addDays,
	byDossier,
	focusOf,
	groupBy,
	calendarDay,
	calendarDays,
	contextOf,
	dossierRows,
	weekStart,
	needsLook,
} from "../src/cockpitlogic.ts";

const roles = { waiting: "waiting", backlog: "backlog" };
const today = "2026-12-12";
const item = (over: Partial<CockpitItem>): CockpitItem => ({
	state: "todo",
	closed: false,
	plan: "",
	deadline: "",
	title: "T",
	dossier: "",
	...over,
});

test("addDays crosses months and years", () => {
	assert.equal(addDays("2026-12-30", 3), "2027-01-02");
	assert.equal(addDays("2026-12-12", 7), "2026-12-19");
});

test("focusOf sorts open tasks by their earliest date", () => {
	assert.equal(focusOf(item({ plan: "2026-12-11" }), today, roles), "overdue");
	assert.equal(
		focusOf(item({ plan: "2026-12-20", deadline: "2026-12-01" }), today, roles),
		"overdue",
	);
	assert.equal(focusOf(item({ plan: today }), today, roles), "today");
	assert.equal(focusOf(item({ deadline: today }), today, roles), "today");
	assert.equal(focusOf(item({ plan: "2026-12-19" }), today, roles), "week");
	assert.equal(focusOf(item({ plan: "2026-12-20" }), today, roles), "later");
	assert.equal(focusOf(item({}), today, roles), "unplanned");
});

test("waiting and backlog keep their own section whatever their dates", () => {
	assert.equal(
		focusOf(item({ state: "waiting", plan: "2026-12-01" }), today, roles),
		"waiting",
	);
	assert.equal(focusOf(item({ state: "backlog" }), today, roles), "backlog");
});

test("a waiting task needs another look once its date has come", () => {
	assert.equal(needsLook(item({ plan: today }), today), true);
	assert.equal(needsLook(item({ deadline: "2026-12-01" }), today), true);
	assert.equal(needsLook(item({ plan: "2026-12-13" }), today), false);
	assert.equal(needsLook(item({}), today), false);
});

test("groupBy keeps the given order, drops empty groups and sorts by date", () => {
	const groups = groupBy(
		[
			item({ title: "b", state: "todo" }),
			item({ title: "a", state: "todo", plan: "2026-12-20" }),
			item({ title: "c", state: "mystery" }),
		],
		(i) => i.state ?? "",
		["in-progress", "todo"],
	);
	assert.deepEqual(
		groups.map((g) => [g.key, g.items.map((i) => i.title)]),
		[
			["todo", ["a", "b"]],
			["mystery", ["c"]],
		],
	);
});

test("byDossier puts the largest dossier first and the inbox last", () => {
	const groups = byDossier([
		item({ dossier: "" }),
		item({ dossier: "" }),
		item({ dossier: "" }),
		item({ dossier: "House" }),
		item({ dossier: "Garden" }),
		item({ dossier: "Garden" }),
	]);
	assert.deepEqual(
		groups.map((g) => [g.key, g.items.length]),
		[
			["Garden", 2],
			["House", 1],
			["", 3],
		],
	);
});

test("weekStart goes back to Monday", () => {
	assert.equal(weekStart("2026-12-13"), "2026-12-07"); // Sunday
	assert.equal(weekStart("2026-12-14"), "2026-12-14"); // Monday
	assert.equal(weekStart("2027-01-01"), "2026-12-28");
});

test("calendarDays gives a week, or the whole weeks of a month", () => {
	assert.deepEqual(calendarDays("2026-12-13", "week"), [
		"2026-12-07", "2026-12-08", "2026-12-09", "2026-12-10",
		"2026-12-11", "2026-12-12", "2026-12-13",
	]);
	const month = calendarDays("2026-12-13", "month");
	assert.equal(month.length, 35);
	assert.equal(month[0], "2026-11-30");
	assert.equal(month.at(-1), "2027-01-03");
	// February 2027 starts on a Monday and fills exactly four weeks.
	assert.equal(calendarDays("2027-02-10", "month").length, 28);
});

test("calendarDay puts a task on its earliest date, or today when that passed", () => {
	assert.equal(calendarDay(item({ plan: "2026-12-20", deadline: "2026-12-15" }), today), "2026-12-15");
	assert.equal(calendarDay(item({ plan: "2026-12-01" }), today), today);
	assert.equal(calendarDay(item({}), today), "");
});

test("dossierRows counts per wiki, shows the active ones, busiest first", () => {
	const wikis = [
		{ path: "a/a.md", title: "Alpha" },
		{ path: "b/b.md", title: "Beta" },
		{ path: "c/c.md", title: "Gamma" },
	];
	const tasks = [
		{ owner: "a/a.md", closed: false },
		{ owner: "a/a.md", closed: true },
		{ owner: "b/b.md", closed: false },
		{ owner: null, closed: false },
	];
	const events = [
		{ owner: "b/b.md", pending: true },
		{ owner: "b/b.md", pending: false },
		{ owner: "c/c.md", pending: false },
	];
	const active = dossierRows(wikis, tasks, events, false);
	assert.deepEqual(
		active.map((r) => [r.title, r.openTasks, r.tasks, r.pendingEvents, r.events]),
		[
			["Beta", 1, 1, 1, 2],
			["Alpha", 1, 2, 0, 0],
		],
	);
	assert.equal(dossierRows(wikis, tasks, events, true).length, 3);
});

test("contextOf keeps the sections of a task note and drops its header", () => {
	const bubbles = "> [!activity-day|2026-12-04] Friday 4 December 2026\n\n> [!activity-message|human] Alex\n> Call them\n>\n> *09:30 · Alex · Launcher*";
	const head = "---\ntype: task\nstatus: todo\n---\n\n# Call\n\n> [!event-owner]\n> **[[acme]]**\n\n";
	assert.equal(contextOf(`${head}## Activity\n\n${bubbles}\n`, "Activity"), bubbles);
	assert.equal(
		contextOf(`${head}## Context\n\nWhy.\n\n## Activity\n\n${bubbles}\n`, "Activity"),
		`## Context\n\nWhy.\n\n${bubbles}`,
	);
	// Another name for the Activity heading, CRLF line endings.
	assert.equal(contextOf("# T\r\n\r\n## Log\r\n\r\nDone.\r\n", "Log"), "Done.");
});

test("contextOf is empty without content and ignores headings in code", () => {
	assert.equal(contextOf("---\ntype: task\n---\n\n# T\n\nLoose text.\n", "Activity"), "");
	assert.equal(contextOf("# T\n\n## Context\n\n## Activity\n", "Activity"), "");
	assert.equal(contextOf("---\ntype: task\n", "Activity"), "");
	assert.equal(
		contextOf("# T\n\n```\n## Activity\n```\n\n## Context\n\n~~~\n## Activity\n~~~\n", "Activity"),
		"## Context\n\n~~~\n## Activity\n~~~",
	);
	// Inline code at the start of a line opens no fence.
	assert.equal(
		contextOf("# T\n\n## Context\n\n``` a ``` b\n\n## Activity\n\nBubble.\n", "Activity"),
		"## Context\n\n``` a ``` b\n\nBubble.",
	);
});
