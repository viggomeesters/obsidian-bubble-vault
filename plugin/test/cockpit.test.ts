import { test } from "node:test";
import assert from "node:assert/strict";
import {
	type CockpitItem,
	addDays,
	briefOf,
	daysBefore,
	logOf,
	byDossier,
	focusOf,
	groupBy,
	calendarDay,
	calendarDays,
	dossierRows,
	weekStart,
	needsLook,
	planPassed,
	quickActions,
	targetsOf,
	sortDossiers,
	triageOf,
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

test("triageOf names what a task needs sorted out first", () => {
	const filed = (over: Partial<CockpitItem>) => item({ dossier: "House", ...over });
	// In order: a dossier, a known status, no date before today.
	assert.equal(triageOf(filed({}), today), null);
	assert.equal(triageOf(filed({ plan: today, deadline: "2026-12-20" }), today), null);
	assert.equal(triageOf(filed({ deadline: today }), today), null);
	// Each on its own.
	assert.equal(triageOf(item({}), today), "inbox");
	assert.equal(triageOf(filed({ state: null }), today), "status");
	assert.equal(triageOf(filed({ plan: "2026-12-11" }), today), "passed");
	assert.equal(triageOf(filed({ plan: "2026-12-20", deadline: "2026-12-01" }), today), "passed");
	// A closed task needs only its dossier.
	assert.equal(triageOf(item({ closed: true, state: "done" }), today), "inbox");
	assert.equal(triageOf(filed({ closed: true, state: "done", plan: "2026-12-01" }), today), null);
	// More than one: the dossier first, then the status.
	assert.equal(triageOf(item({ state: null, plan: "2026-12-01" }), today), "inbox");
	assert.equal(triageOf(filed({ state: null, plan: "2026-12-01" }), today), "status");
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

test("a plan date has passed only when it lies before today", () => {
	assert.equal(planPassed("2026-12-11", today), true);
	assert.equal(planPassed(today, today), false);
	assert.equal(planPassed("2026-12-13", today), false);
	assert.equal(planPassed("", today), false);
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

test("byDossier sorts by name unless told otherwise, the inbox last", () => {
	const items = [
		item({ dossier: "" }),
		item({ dossier: "" }),
		item({ dossier: "" }),
		item({ dossier: "House", plan: "2026-12-20" }),
		item({ dossier: "garden", plan: "2026-12-14" }),
		item({ dossier: "garden", deadline: "2026-12-30" }),
		item({ dossier: "Attic" }),
		item({ dossier: "Attic" }),
	];
	const keys = (sort?: Parameters<typeof byDossier>[1]) =>
		byDossier(items, sort).map((g) => g.key);
	assert.deepEqual(keys(), ["Attic", "garden", "House", ""]);
	assert.deepEqual(keys("name"), ["Attic", "garden", "House", ""]);
	assert.deepEqual(keys("name-desc"), ["House", "garden", "Attic", ""]);
	// Equal counts go by name.
	assert.deepEqual(keys("count"), ["Attic", "garden", "House", ""]);
	assert.deepEqual(keys("count-asc"), ["House", "Attic", "garden", ""]);
	// A dossier without a date comes after those with one.
	assert.deepEqual(keys("date"), ["garden", "House", "Attic", ""]);
});

test("byDossier by name stays in place when a dossier loses a task", () => {
	const before = [
		item({ dossier: "Beta" }),
		item({ dossier: "Beta" }),
		item({ dossier: "Alpha" }),
		item({ dossier: "Alpha" }),
		item({ dossier: "Alpha" }),
	];
	const after = before.slice(0, 3);
	const keys = (list: CockpitItem[]) => byDossier(list).map((g) => g.key);
	assert.deepEqual(keys(before), ["Alpha", "Beta"]);
	assert.deepEqual(keys(after), ["Alpha", "Beta"]);
});

test("sortDossiers orders any groups, by name when there are no dates", () => {
	const groups = [
		{ key: "Phase 10", items: [1] },
		{ key: "Phase 2", items: [1, 2] },
		{ key: "", items: [1, 2, 3] },
	];
	const keys = (sort: Parameters<typeof sortDossiers>[1]) =>
		sortDossiers(groups, sort).map((g) => g.key);
	assert.deepEqual(keys("name"), ["Phase 2", "Phase 10", ""]);
	assert.deepEqual(keys("count-asc"), ["Phase 10", "Phase 2", ""]);
	assert.deepEqual(keys("date"), ["Phase 2", "Phase 10", ""]);
	// The list handed in keeps its order.
	assert.deepEqual(groups.map((g) => g.key), ["Phase 10", "Phase 2", ""]);
});

test("sortDossiers by date keeps two dossiers with one title apart", () => {
	const groups = [
		{ key: "Notes", items: ["2026-12-01"] },
		{ key: "Other", items: ["2026-06-01"] },
		{ key: "Notes", items: ["2026-01-01"] },
	];
	assert.deepEqual(
		sortDossiers(groups, "date", (d) => d).map((g) => g.items[0]),
		["2026-01-01", "2026-06-01", "2026-12-01"],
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

const of = (note: string) => briefOf(note, "Activity", "activity-message");
const none = { sections: "", first: "", last: "" };
const day = "> [!activity-day|2026-12-04] Friday 4 December 2026";
const first = "> [!activity-message|human] Alex\n> Call them\n>\n> From [[call]]\n>\n> *09:30 · Alex · Launcher*";
const second = "> [!activity-message|agent] Bot\n> Status: todo\n>\n> *09:31 · Bot · Launcher*";
const third = "> [!activity-message|human] Alex\n> Called, waiting.\n>\n> *10:00 · Alex · Cockpit*";
const head = "---\ntype: task\nstatus: todo\n---\n\n# Call\n\n> [!event-owner]\n> **[[acme]]**\n\n";
const said = "Call them\n\nFrom [[call]]\n\n*09:30 · Alex · Launcher*";
const waiting = "Called, waiting.\n\n*10:00 · Alex · Cockpit*";

test("briefOf gives the first and the last bubble, without their callouts", () => {
	assert.deepEqual(
		of(`${head}## Activity\n\n${day}\n\n${first}\n\n${second}\n\n${day}\n\n${third}\n`),
		{ sections: "", first: said, last: waiting },
	);
	// One bubble is the assignment, not also the last update.
	assert.deepEqual(of(`${head}## Activity\n\n${day}\n\n${first}\n`), { ...none, first: said });
	// A callout whose name only starts like the bubble's is none; a bubble
	// right below another does not join it.
	assert.deepEqual(briefOf(`# T\n\n## Activity\n\n${day}\n\n${first}\n${second}\n`, "Activity", "activity"), none);
	assert.deepEqual(
		of(`# T\n\n## Activity\n\n> [!activity-message-x] N\n> No.\n\n${first}\n${third}\n`),
		{ sections: "", first: said, last: waiting },
	);
	// CRLF line endings, another heading and callout name, a bare callout.
	assert.deepEqual(briefOf("# T\r\n\r\n## Log\r\n\r\n> [!msg] A\r\n> Do it.\r\n", "Log", "msg"), {
		...none,
		first: "Do it.",
	});
});

test("briefOf keeps the sections above Activity that say something", () => {
	assert.deepEqual(of(`${head}## Context\n\nWhy.\n\n## Activity\n\n${day}\n\n${first}\n`), {
		sections: "## Context\n\nWhy.",
		first: said,
		last: "",
	});
	// An empty section says nothing; a section below Activity is left out.
	assert.deepEqual(of(`${head}## Context\n\n## Activity\n\n${first}\n\n## Later\n\n${third}\n`), {
		...none,
		first: said,
	});
	assert.deepEqual(of("# T\n\n## Context\n\nWhy.\n"), { ...none, sections: "## Context\n\nWhy." });
});

test("briefOf is empty without content and ignores headings in code", () => {
	assert.deepEqual(of("---\ntype: task\n---\n\n# T\n\nLoose text.\n"), none);
	assert.deepEqual(of("# T\n\n## Context\n\n## Activity\n"), none);
	assert.deepEqual(of("---\ntype: task\n"), none);
	assert.deepEqual(of(`# T\n\n## Activity\n\n${day}\n`), none);
	assert.deepEqual(of("# T\n\n```\n## Activity\n```\n\n## Context\n\n~~~\n## Activity\n~~~\n"), {
		...none,
		sections: "## Context\n\n~~~\n## Activity\n~~~",
	});
	// Inline code at the start of a line opens no fence.
	assert.deepEqual(of(`# T\n\n## Context\n\n\`\`\` a \`\`\` b\n\n## Activity\n\n${first}\n`), {
		sections: "## Context\n\n``` a ``` b",
		first: said,
		last: "",
	});
});

const states = [
	{ id: "backlog", closed: false },
	{ id: "todo", closed: false },
	{ id: "in-progress", closed: false },
	{ id: "waiting", closed: false },
	{ id: "done", closed: true },
];

test("targetsOf: the states Done, Start and Reopen set", () => {
	assert.deepEqual(targetsOf(states, "waiting"), {
		done: "done",
		start: "in-progress",
		reopen: "todo",
		canWait: true,
	});
	// A profile with other ids: the first closed and the first open state.
	assert.deepEqual(
		targetsOf(
			[
				{ id: "open", closed: false },
				{ id: "closed", closed: true },
			],
			"waiting",
		),
		{ done: "closed", start: null, reopen: "open", canWait: false },
	);
});

test("quickActions: the same buttons in the cockpit and the sidebar", () => {
	const targets = targetsOf(states, "waiting");
	const of = (over: Partial<CockpitItem>) =>
		quickActions(item(over), today, targets, "waiting");
	assert.deepEqual(of({}), { start: "in-progress", today: true, wait: true });
	// Already there: no Start for a started task, no Today for one planned
	// today, no Wait for a waiting one.
	assert.deepEqual(of({ state: "in-progress" }), { start: null, today: true, wait: true });
	assert.deepEqual(of({ plan: today }), { start: "in-progress", today: false, wait: true });
	assert.deepEqual(of({ state: "waiting" }), { start: "in-progress", today: true, wait: false });
	// A closed task gets none.
	assert.deepEqual(of({ state: "done", closed: true }), { start: null, today: false, wait: false });
	// A profile without those states: no Start and no Wait.
	assert.deepEqual(
		quickActions(item({}), today, targetsOf([{ id: "todo", closed: false }], "waiting"), "waiting"),
		{ start: null, today: true, wait: false },
	);
});

const LOG_NOTE = `---
type: task
status: Done
---

# Fix the gate

## Context

> [!activity-message|human] Not a bubble
> outside Activity

## Activity

> [!activity-day|2026-12-20] Sunday 20 December 2026

> [!activity-message|human] Alex
> Status: To do → In progress
>
> *09:15 · Alex · Task status*

> [!activity-message|assistant] Claude
> Called the supplier.
> Delivery on Friday.
>
> %%invocation: run-1%%
> *14:05 · Claude · Add Bubble*

> [!activity-day|2026-12-21] Monday 21 December 2026

> [!activity-message|human] Alex
> Plan: 2026-12-20 → 2026-12-22
>
> Waiting for parts
>
> *— · Alex · Task status*

> [!activity-message|human] Alex
> Status: In progress → Done
>
> Fixed
>
> *16:40 · Alex · Task status*
`;

test("logOf reads every bubble of Activity with its day, time and kind", () => {
	const log = logOf(LOG_NOTE, "Activity", "activity-message", "Task status");
	assert.deepEqual(
		log.map((e) => [e.day, e.time, e.author, e.kind, e.head, e.rest]),
		[
			["2026-12-20", "09:15", "Alex", "status", "Status: To do → In progress", ""],
			["2026-12-20", "14:05", "Claude", "notes", "Called the supplier.", "Delivery on Friday."],
			["2026-12-21", "", "Alex", "dates", "Plan: 2026-12-20 → 2026-12-22", "Waiting for parts"],
			["2026-12-21", "16:40", "Alex", "status", "Status: In progress → Done", "Fixed"],
		],
	);
});

test("logOf finds nothing without Activity, and stops at a section below it", () => {
	assert.deepEqual(logOf("# Plain\n\nText\n", "Activity", "activity-message", "Task status"), []);
	const below = `${LOG_NOTE}\n## Notes\n\n> [!activity-message|human] Alex\n> late\n>\n> *10:00 · Alex · Add Bubble*\n`;
	assert.equal(logOf(below, "Activity", "activity-message", "Task status").length, 4);
});

test("daysBefore counts back across months and years", () => {
	assert.equal(daysBefore("2026-12-22", 13), "2026-12-09");
	assert.equal(daysBefore("2027-01-03", 5), "2026-12-29");
	assert.equal(daysBefore("2026-03-01", 1), "2026-02-28");
});

test("logOf keeps a [!…] line, an italic line and a fence inside a bubble's text", () => {
	const note = [
		"## Activity",
		"",
		"> [!day-old|2026-12-19] Saturday",
		"",
		"> [!activity-message]Alex",
		"> Status: A → B",
		">",
		"> [!note] look",
		">",
		"> *14:00 · Alex · Task status*",
		"",
		"> [!activity-message|human] Alex",
		"> ```",
		"> code",
		"> ```",
		"> *just italic*",
		"",
		"> [!activity-message|human] Alex",
		"> Deadline: 2026-12-30",
		">",
		"> *— · Alex · Task status*",
	].join("\r\n");
	const log = logOf(note, "Activity", "activity-message", "Task status");
	assert.deepEqual(
		log.map((e) => [e.day, e.time, e.author, e.kind, e.head, e.rest]),
		[
			["2026-12-19", "14:00", "Alex", "status", "Status: A → B", "[!note] look"],
			["2026-12-19", "", "", "notes", "code", "```\n*just italic*"],
			["2026-12-19", "", "Alex", "dates", "Deadline: 2026-12-30", ""],
		],
	);
});
