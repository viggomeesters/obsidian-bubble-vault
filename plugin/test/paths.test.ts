import { test } from "node:test";
import assert from "node:assert/strict";
import { linkingNotes, safeSnippetName, writableHidden } from "../src/paths.ts";

test("snippet names stay inside the snippets folder", () => {
	assert.ok(safeSnippetName("tiles"));
	assert.ok(safeSnippetName("my tiles.v2"));
	for (const bad of ["", "../x", "a/b", "a\\b", "..", "x..y"])
		assert.ok(!safeSnippetName(bad), bad);
});

test("fixes write only snippet files in the config folder", () => {
	assert.ok(writableHidden(".obsidian/snippets/tiles.css", ".obsidian"));
	assert.ok(writableHidden(".obsidian/snippets/tiles.20260101.css.bak", ".obsidian"));
	for (const bad of [
		".obsidian/appearance.json",
		".obsidian/snippets/../app.json",
		".obsidian/snippets/sub/x.css",
		".obsidian/snippets/",
		".other/snippets/x.css",
		"notes/.hidden/x.md",
	])
		assert.ok(!writableHidden(bad, ".obsidian"), bad);
});

test("a rename brings the notes that link to the files it moves", () => {
	const resolved = {
		"a.md": { "x/one.md": 1 },
		"b.md": { "x2/one.md": 1 },
		"c.md": { "note.md": 2, "other.md": 1 },
		"d.md": {},
	};
	assert.deepEqual(linkingNotes(resolved, ["x", "note.md"]), ["a.md", "c.md"]);
	assert.deepEqual(linkingNotes(resolved, []), []);
});
