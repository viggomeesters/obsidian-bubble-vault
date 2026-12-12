import { test } from "node:test";
import assert from "node:assert/strict";
import {
	type CockpitItem,
	addDays,
	byDossier,
	focusOf,
	groupBy,
	inTile,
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

test("tiles count the matching focus sections; open counts all", () => {
	const items = [
		item({ plan: today }),
		item({ plan: "2026-12-01" }),
		item({ state: "waiting" }),
		item({}),
		item({ state: "backlog" }),
	];
	const count = (tile: Parameters<typeof inTile>[1]) =>
		items.filter((i) => inTile(i, tile, today, roles)).length;
	assert.deepEqual(
		["today", "overdue", "waiting", "unplanned", "open"].map((t) =>
			count(t as never),
		),
		[1, 1, 1, 1, 5],
	);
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
