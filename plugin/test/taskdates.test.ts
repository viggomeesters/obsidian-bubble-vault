import { test } from "node:test";
import assert from "node:assert/strict";
import { dayOf, monthGrid, plainTitle } from "../src/taskdates.ts";

test("dayOf reads a date from a frontmatter value", () => {
	assert.equal(dayOf("2026-12-07"), "2026-12-07");
	assert.equal(dayOf("'2026-12-07'"), "2026-12-07");
	assert.equal(dayOf("2026-12-07T09:30"), "2026-12-07");
	assert.equal(dayOf("2026-12-07 09:30"), "2026-12-07");
	assert.equal(dayOf("someday"), "");
	assert.equal(dayOf(""), "");
	assert.equal(dayOf(null), "");
	assert.equal(dayOf(20261207), "");
});

test("monthGrid starts on Monday and covers whole weeks", () => {
	// December 2026 starts on a Tuesday and ends on a Thursday.
	const days = monthGrid(2026, 11);
	assert.equal(days.length, 35);
	assert.deepEqual(days[0], { day: "2026-11-30", inMonth: false });
	assert.deepEqual(days[1], { day: "2026-12-01", inMonth: true });
	assert.deepEqual(days[31], { day: "2026-12-31", inMonth: true });
	assert.deepEqual(days[34], { day: "2027-01-03", inMonth: false });
	// February 2027 starts on a Monday: four whole weeks.
	assert.equal(monthGrid(2027, 1).length, 28);
	assert.equal(monthGrid(2027, 1)[0]?.day, "2027-02-01");
});

test("plainTitle drops Markdown from a title", () => {
	assert.equal(plainTitle("Call [[people/ann|Ann]] about **budget**"), "Call Ann about budget");
	assert.equal(plainTitle("Check [[dossiers/x/x#Part]]"), "Check x");
	assert.equal(plainTitle("Read [the spec](https://example.com) `v2`"), "Read the spec v2");
	assert.equal(plainTitle("an *important* task_name"), "an important task_name");
	assert.equal(plainTitle("plain"), "plain");
	assert.equal(plainTitle("a == b"), "a == b");
	assert.equal(plainTitle("snake__case_name"), "snake__case_name");
	assert.equal(plainTitle("2 * 3 * 4"), "2 * 3 * 4");
	assert.equal(plainTitle("café_x_ y"), "café_x_ y");
	assert.equal(plainTitle("![[img.png]] caption"), "img.png caption");
	assert.equal(plainTitle("See [[#Heading]]"), "See Heading");
	assert.equal(plainTitle("__bold__ ==hi== ~~old~~ ***both***"), "bold hi old both");
	assert.equal(plainTitle("[x](https://e.org/A_(b)) 🚀"), "x 🚀");
	// Without a lookbehind (iOS before 16.4): a rejected start does not hide a pair after it.
	assert.equal(plainTitle("x*a *b* c"), "x*a b c");
	assert.equal(plainTitle("a_b_ _c_"), "a_b_ c");
	assert.equal(plainTitle("_a_,_b_"), "a,b");
	assert.equal(plainTitle("𝒜_x_ y"), "𝒜_x_ y");
});
