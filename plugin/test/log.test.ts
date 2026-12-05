import { test } from "node:test";
import assert from "node:assert/strict";
import { LOG_MAX, LOG_OLD, LOG_PATH, type LogAdapter, log, logError, logLine, startLog } from "../src/log.ts";

function memory(): LogAdapter & { files: Map<string, string> } {
	const files = new Map<string, string>();
	return {
		files,
		exists: async (p) => files.has(p) || [...files.keys()].some((k) => k.startsWith(`${p}/`)),
		stat: async (p) => (files.has(p) ? { size: files.get(p)!.length } : null),
		append: async (p, d) => void files.set(p, (files.get(p) ?? "") + d),
		write: async (p, d) => void files.set(p, d),
		remove: async (p) => void files.delete(p),
		rename: async (a, b) => {
			files.set(b, files.get(a)!);
			files.delete(a);
		},
		mkdir: async () => {},
	};
}

test("a log line has the time first and leaves empty fields out", () => {
	const line = logLine({ action: "fix-note", path: "a.md", messages: [], error: undefined }, new Date("2026-12-05T10:00:00Z"));
	assert.equal(line, '{"at":"2026-12-05T10:00:00.000Z","action":"fix-note","path":"a.md"}\n');
});

test("entries append in order and errors keep their stack", async () => {
	const fs = memory();
	startLog(fs);
	void log({ action: "one" });
	await logError("two", new Error("boom"), "b.md");
	const lines = fs.files.get(LOG_PATH)!.trim().split("\n").map((l) => JSON.parse(l));
	assert.deepEqual(lines.map((l) => l.action), ["one", "two"]);
	assert.equal(lines[1].error, "boom");
	assert.equal(lines[1].path, "b.md");
	assert.match(lines[1].stack, /boom/);
	startLog(null);
});

test("a full log moves to log.1.jsonl", async () => {
	const fs = memory();
	fs.files.set(LOG_PATH, "x".repeat(LOG_MAX));
	fs.files.set(LOG_OLD, "old");
	startLog(fs);
	await log({ action: "next" });
	assert.equal(fs.files.get(LOG_OLD)!.length, LOG_MAX);
	assert.match(fs.files.get(LOG_PATH)!, /"action":"next"/);
	startLog(null);
});

test("without a vault nothing is written", async () => {
	startLog(null);
	await log({ action: "none" });
});
