import { test } from "node:test";
import assert from "node:assert/strict";
import { dayOf, monthGrid } from "../src/taskdates.ts";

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
