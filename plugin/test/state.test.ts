// The Fix button in the sidebar: its state, and that it is never disabled.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import type { Finding } from "../src/core.ts";
import { fixState } from "../src/state.ts";

function finding(fix: boolean): Finding {
	return {
		id: "x",
		rule: "name-case",
		path: "a.md",
		line: null,
		message: "m",
		auto: false,
		fix: fix ? [{ op: "rename", from: "a.md", to: "b.md" }] : null,
	};
}

test("fix state counts fixable checks and loose text", () => {
	assert.deepEqual(fixState([], 0), { count: 0, label: "In order", icon: "check", inOrder: true });
	assert.equal(fixState([], 3).label, "Fix (1)");
	assert.equal(fixState([finding(true), finding(false)], 2).label, "Fix (2)");
	const reportOnly = fixState([finding(false)], 0);
	assert.equal(reportOnly.inOrder, false);
	assert.equal(reportOnly.count, 0);
});

test("the sidebar never disables a button", () => {
	const source = readFileSync(new URL("../src/main.ts", import.meta.url), "utf8");
	assert.doesNotMatch(source, /\.disabled\s*=/);
	assert.doesNotMatch(source, /setDisabled\(/);
});
