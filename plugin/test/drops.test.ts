import { test } from "node:test";
import assert from "node:assert/strict";
import { dropLinks } from "../src/drops.ts";

const files = new Set(["events/20260101-call/20260101-call.md", "notes/a.md", "notes/b.pdf"]);
const exists = (path: string): boolean => files.has(path);

test("a dropped file links to itself", () => {
	assert.deepEqual(dropLinks([{ path: "notes/a.md", folder: false }], "x.md", exists), {
		paths: ["notes/a.md"],
		missing: [],
	});
});

test("a dropped folder links to its folder note", () => {
	assert.deepEqual(dropLinks([{ path: "events/20260101-call", folder: true }], "x.md", exists), {
		paths: ["events/20260101-call/20260101-call.md"],
		missing: [],
	});
});

test("a folder without a folder note is reported, and the rest still links", () => {
	assert.deepEqual(
		dropLinks(
			[
				{ path: "notes", folder: true },
				{ path: "/", folder: true },
				{ path: "notes/b.pdf", folder: false },
			],
			"x.md",
			exists,
		),
		{ paths: ["notes/b.pdf"], missing: ["notes", "/"] },
	);
});

test("each file links once and the note itself is left out", () => {
	assert.deepEqual(
		dropLinks(
			[
				{ path: "events/20260101-call", folder: true },
				{ path: "events/20260101-call/20260101-call.md", folder: false },
				{ path: "notes/a.md", folder: false },
			],
			"notes/a.md",
			exists,
		),
		{ paths: ["events/20260101-call/20260101-call.md"], missing: [] },
	);
});
