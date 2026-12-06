import { test } from "node:test";
import assert from "node:assert/strict";
import type { Change, Finding } from "../src/core.ts";
import { allowanceOf, confirmKey, fingerprint, planRound, progressOf, totalOf } from "../src/rounds.ts";

const edit = (path: string, after = "b"): Change => ({ op: "replace", path, before: "a", after });
const finding = (id: string, fix: Change[] | null): Finding => ({
	id,
	rule: "bubble-malformed",
	path: id.split(":")[1],
	line: Number(id.split(":")[2] ?? 0) || null,
	message: "",
	auto: false,
	fix,
});

test("a finding stays confirmed when its line shifts", () => {
	assert.equal(
		confirmKey(finding("bubble-malformed:a.md:4", null)),
		confirmKey(finding("bubble-malformed:a.md:9", null)),
	);
});

test("a round applies one fix per note, and a move alone", () => {
	const a1 = finding("bubble-malformed:a.md:4", [edit("a.md")]);
	const a2 = finding("bubble-malformed:a.md:9", [edit("a.md", "c")]);
	const b = finding("bubble-malformed:b.md:2", [edit("b.md")]);
	const move: Change = { op: "rename", from: "c.md", to: "d.md" };
	const m = finding("bubble-malformed:c.md:1", [move]);
	const all = allowanceOf([a1, a2, b, m]);
	assert.deepEqual(planRound([a1, a2, m, b], new Set(), all).map((f) => f.id), [a1.id, b.id]);
	assert.deepEqual(planRound([m, a1, b], new Set(), all).map((f) => f.id), [m.id]);
});

test("a fix tried before is left out until its plan changes", () => {
	const a = finding("bubble-malformed:a.md:4", [edit("a.md")]);
	const seen = new Set([fingerprint(a.id, a.fix ?? [])]);
	const all = allowanceOf([a]);
	assert.deepEqual(planRound([a], seen, all), []);
	const changed = finding(a.id, [edit("a.md", "c")]);
	assert.deepEqual(planRound([changed], seen, all).map((f) => f.id), [a.id]);
});

test("each rule and note tries only as many fixes as it had at confirmation", () => {
	const a = finding("bubble-malformed:a.md:4", [edit("a.md")]);
	const unfixable = finding("bubble-malformed:b.md:2", null);
	const all = allowanceOf([a, unfixable]);
	assert.equal(all.get(confirmKey(a)), 1);
	assert.equal(all.has(confirmKey(unfixable)), false);
	// b.md had no fix when confirmed, so a fix that shows up later is left alone.
	const later = finding("bubble-malformed:b.md:2", [edit("b.md")]);
	assert.deepEqual(planRound([a, later], new Set(), all).map((f) => f.id), [a.id]);
	// A fix that keeps coming back with a new plan stops once the allowance is spent.
	all.set(confirmKey(a), 0);
	assert.deepEqual(planRound([finding(a.id, [edit("a.md", "z")])], new Set(), all), []);
});

test("progress counts tried fixes against the confirmed total", () => {
	const a = finding("bubble-malformed:a.md:4", [edit("a.md")]);
	const b = finding("bubble-malformed:a.md:9", [edit("a.md")]);
	const c = finding("bubble-malformed:b.md:1", null);
	assert.equal(totalOf(allowanceOf([a, b, c])), 2);
	assert.deepEqual(progressOf(1, 4), { percent: 25, label: "1 / 4" });
	assert.deepEqual(progressOf(5, 4), { percent: 100, label: "5 / 5" });
	assert.deepEqual(progressOf(0, 0), { percent: 100, label: "0 / 0" });
});
