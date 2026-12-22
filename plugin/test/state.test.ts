// The Fix button in the sidebar: its state, and that it is never disabled.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import type { Finding } from "../src/core.ts";
import { checkReport, fixState, folderOf, groupFindings, isFolderNote, PeerCache, shortFolder, splitPath } from "../src/state.ts";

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
	assert.deepEqual(fixState([], 0), { count: 0, label: "In order", icon: "check", inOrder: true, checked: true });
	assert.equal(fixState([], 3).label, "Fix (1)");
	assert.equal(fixState([finding(true), finding(false)], 2).label, "Fix (2)");
	const reportOnly = fixState([finding(false)], 0);
	assert.equal(reportOnly.inOrder, false);
	assert.equal(reportOnly.count, 0);
	assert.equal(reportOnly.label, "1 check · see Details");
	assert.equal(fixState([finding(false), finding(false)], 0).label, "2 checks · see Details");
});

test("an unchecked note is neutral, never in order", () => {
	assert.deepEqual(fixState(null, 0), { count: 0, label: "Fix", icon: "wand-sparkles", inOrder: false, checked: false });
	// Loose text is read from the note itself, so it counts without a check.
	assert.equal(fixState(null, 2).label, "Fix (1)");
});

test("the sidebar checks a note only after a click, never while drawing", () => {
	const source = readFileSync(new URL("../src/main.ts", import.meta.url), "utf8");
	const render = source.slice(source.indexOf("\tasync render(): Promise<void> {", source.indexOf("class NotePanel")));
	const body = render.slice(0, render.indexOf("\n\t}\n"));
	assert.ok(body.length > 1000);
	assert.doesNotMatch(body, /findings\(/);
	// In the panel, `check` is the one place that runs it, and only the
	// click handlers (Fix and "Fix this one", in the sidebar's form and the
	// cockpit's compact form) call that.
	const start = source.indexOf("class NotePanel");
	const panel = source.slice(start, source.indexOf("\nclass ", start + 1));
	assert.equal(panel.split("findings(").length - 1, 1);
	assert.equal(panel.split("this.check(").length - 1, 4);
	const compact = panel.slice(panel.indexOf("\tprivate drawCompact("));
	assert.ok(compact.length > 1000);
	assert.doesNotMatch(compact, /findings\(/);
	const onload = panel.slice(panel.indexOf("\tonload()"), panel.indexOf("\tprivate generation"));
	assert.ok(onload.length > 100);
	assert.doesNotMatch(onload, /check\(|findings\(/);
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

test("checkReport groups findings per rule and links notes", () => {
	const f = (rule: string, path: string, message: string, fix: boolean): Finding => ({
		id: `${rule}:${path}`,
		rule,
		path,
		line: null,
		message,
		auto: false,
		fix: fix ? [] : null,
	});
	const text = checkReport(
		"dossiers/house",
		[
			f("a", "dossiers/house/x/x.md", "first\nline", true),
			f("b", "dossiers/house/y.png", "loose file", false),
			f("a", "dossiers/house/z.md", "second", false),
		],
		(rule) => rule.toUpperCase(),
	);
	assert.equal(
		text,
		[
			"Check report dossiers/house",
			"",
			"3 findings in 3 notes; 1 can be fixed with Fix.",
			"",
			"## A (2)",
			"",
			"- [[x]]: `first line`",
			"- [[z]]: `second`",
			"",
			"## B (1)",
			"",
			"- `dossiers/house/y.png`: `loose file`",
		].join("\n"),
	);
	assert.equal(checkReport("whole vault", [], (r) => r), "Check report whole vault\n\nNo findings.");
});

test("checkReport keeps links and backticks in messages as code", () => {
	const f: Finding = { ...finding(false), path: "a|b.md", message: "Back should be [[t|l]] not `x`" };
	assert.match(checkReport("v", [f], (r) => r), /\n- `a\|b\.md`: `` Back should be \[\[t\|l\]\] not `x` ``$/);
});

test("folder notes are the wikis a scoped check reads too", () => {
	assert.equal(isFolderNote("dossiers/app/app.md"), true);
	assert.equal(isFolderNote("dossiers/dossiers.md"), true);
	assert.equal(isFolderNote("dossiers/app/20261201-x.md"), false);
	assert.equal(isFolderNote("app.md"), false);
	assert.equal(isFolderNote("dossiers/app/app.base"), false);
	assert.equal(isFolderNote("dossiers/app/app"), false);
	// Event packages are no wikis.
	assert.equal(isFolderNote("dossiers/app/20261201-x/20261201-x.md"), false);
	assert.equal(isFolderNote("dossiers/20261201-x/sub/sub.md"), false);
});

test("peer texts are read and reduced once per mtime", async () => {
	let reads = 0;
	const cache = new PeerCache((t) => t.toUpperCase());
	const read = async () => {
		reads++;
		return "wiki";
	};
	assert.equal(await cache.get("a/a.md", 1, read), "WIKI");
	assert.equal(await cache.get("a/a.md", 1, read), "WIKI");
	assert.equal(reads, 1);
	await cache.get("a/a.md", 2, read);
	assert.equal(reads, 2);
	await cache.get("b/b.md", 1, read);
	cache.keep(new Set(["b/b.md"]));
	assert.equal(cache.size, 1);
});
