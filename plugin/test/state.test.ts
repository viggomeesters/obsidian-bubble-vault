// The Fix button in the sidebar: its state, and that it is never disabled.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import type { Finding } from "../src/core.ts";
import { fixState, folderOf, groupFindings, shortFolder, splitPath } from "../src/state.ts";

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

test("checker groups by rule or folder, with a filter", () => {
	const f = (rule: string, path: string): Finding => ({ ...finding(true), rule, path });
	const list = [
		f("link-style", "dossiers/books/20260115-a/20260115-a.md"),
		f("name-case", "dossiers/books/Notes.md"),
		f("link-style", "inbox/x.md"),
	];
	const byRule = groupFindings(list, "rule", "", (r) => r.toUpperCase());
	assert.deepEqual(
		byRule.map((g) => [g.name, g.findings.length]),
		[["LINK-STYLE", 2], ["NAME-CASE", 1]],
	);
	const byFolder = groupFindings(list, "folder", "", (r) => r);
	assert.deepEqual(
		byFolder.map((g) => [g.name, g.findings.length]),
		[["dossiers/books", 2], ["inbox", 1]],
	);
	assert.equal(groupFindings(list, "rule", "BOOKS", (r) => r).length, 2);
	assert.equal(groupFindings(list, "rule", "inbox", (r) => r)[0].findings.length, 1);
});

test("paths are shown as name and short folder", () => {
	assert.deepEqual(splitPath("a/b/c.md"), { name: "c", folder: "a/b" });
	assert.deepEqual(splitPath("c.md"), { name: "c", folder: "" });
	assert.equal(folderOf("a/pkg/pkg.md"), "a");
	assert.equal(folderOf("a/pkg"), "a");
	assert.equal(shortFolder("short"), "short");
	const cut = shortFolder("dossiers/experiences/content/books/20260115-long-name", 30);
	assert.ok(cut.startsWith("…/") && cut.endsWith("20260115-long-name"), cut);
	assert.ok(cut.length <= 32, cut);
});
