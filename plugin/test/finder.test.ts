import { test } from "node:test";
import assert from "node:assert/strict";
import {
	finderSettings,
	inboxKind,
	matches,
	parseTools,
	pluginIcons,
	search,
	shortPath,
	splitDossiers,
} from "../src/finderlogic.ts";

test("inboxKind: a task note is a task, whatever its name", () => {
	assert.equal(inboxKind("20261222-mail-about-x", { type: "Task" }, []), "task");
});

test("inboxKind: mail from a mail export, a message id or the word mail", () => {
	assert.equal(inboxKind("20261222-offer", {}, ["offer.eml"]), "mail");
	assert.equal(inboxKind("20261222-offer", { mail_message_id: "<a@b>" }, []), "mail");
	assert.equal(inboxKind("20261222-mail-from-bank", {}, []), "mail");
	assert.equal(inboxKind("20261222-x", { source: "E-mail" }, []), "mail");
	// A word that only holds "mail" is no mail.
	assert.equal(inboxKind("20261222-mailbox-repair", {}, []), "note");
});

test("inboxKind: recording from an audio file or a word", () => {
	assert.equal(inboxKind("20261222-call", {}, ["call.m4a"]), "recording");
	assert.equal(inboxKind("20261222-opname-overleg", {}, []), "recording");
	assert.equal(inboxKind("20261222-x", { tags: ["recording"] }, []), "recording");
	assert.equal(inboxKind("20261222-idea", { source: "Quick Note" }, []), "note");
});

test("splitDossiers: most work first, quiet ones by title", () => {
	const row = (title: string, openTasks: number, newEvents: number) => ({
		path: `d/${title}/${title}.md`,
		title,
		openTasks,
		newEvents,
	});
	const { busy, quiet } = splitDossiers([
		row("b", 1, 0),
		row("z", 0, 0),
		row("a", 2, 3),
		row("c", 0, 1),
		row("y", 0, 0),
	]);
	assert.deepEqual(
		busy.map((r) => r.title),
		["a", "c", "b"],
	);
	assert.deepEqual(
		quiet.map((r) => r.title),
		["y", "z"],
	);
});

test("matches: every word, without case or accents; empty matches nothing", () => {
	assert.ok(matches("cafe roof", "Café", "New roof"));
	assert.ok(!matches("cafe garden", "Café roof"));
	assert.ok(!matches("  ", "anything"));
});

test("search: title starts first, dossiers before events, newer events first, path last", () => {
	const items = [
		{ kind: "event" as const, title: "Roof repair", path: "dossiers/house/20261101-roof/20261101-roof.md", day: "2026-11-01" },
		{ kind: "event" as const, title: "New roof quote", path: "dossiers/house/20261201-q/20261201-q.md", day: "2026-12-01" },
		{ kind: "dossier" as const, title: "Roofing", path: "dossiers/roofing/roofing.md", day: "" },
		{ kind: "event" as const, title: "Gutter", path: "dossiers/roof-old/20260101-g/20260101-g.md", day: "2026-01-01" },
		{ kind: "event" as const, title: "Garden", path: "dossiers/house/20260101-x/20260101-x.md", day: "2026-01-01" },
	];
	const { hits, total } = search("roof", items, 3);
	assert.equal(total, 4);
	assert.deepEqual(
		hits.map((h) => h.title),
		["Roofing", "Roof repair", "New roof quote"],
	);
	assert.deepEqual(search("", items, 3), { hits: [], total: 0 });
});

test("shortPath: the folder, without the dossiers root", () => {
	assert.equal(shortPath("dossiers/house/20261201-roof/20261201-roof.md", "dossiers"), "house/20261201-roof");
	assert.equal(shortPath("inbox/20261201-x/20261201-x.md", "dossiers"), "inbox/20261201-x");
	assert.equal(shortPath("note.md", "dossiers"), "/");
	assert.equal(shortPath("dossiersx/a/a.md", "dossiers"), "dossiersx/a");
});

test("parseTools: id | label | icon per line, comments and blanks skipped", () => {
	assert.deepEqual(
		parseTools("# tools\n\ntask-cockpit:open | Task cockpit | list-checks\n  app:open-settings  \n | no id\nx:y | Y\n"),
		[
			{ command: "task-cockpit:open", label: "Task cockpit", icon: "list-checks" },
			{ command: "app:open-settings", label: "app:open-settings", icon: "" },
			{ command: "x:y", label: "Y", icon: "" },
		],
	);
});

test("pluginIcons: the plugin's ribbon icon, then its open view, never another plugin's", () => {
	const ribbon = [{ id: "money-extra:Open", icon: "x" }, { id: "money:Open", icon: "wallet" }];
	const views = [{ type: "money-dashboard", icon: "coins" }, { type: "moneybox", icon: "y" }, { type: "recent", icon: "clock" }];
	assert.deepEqual(pluginIcons("money:open", ribbon, views), ["wallet", "coins"]);
	assert.deepEqual(pluginIcons("recent:show", ribbon, views), ["clock"]);
	assert.deepEqual(pluginIcons("other:show", ribbon, views), []);
});

test("finderSettings: defaults, and values of the wrong type are ignored", () => {
	assert.deepEqual(finderSettings(null), { openOnStartup: false, tools: "", noteFolded: false });
	assert.deepEqual(finderSettings({ cockpit: { openOnStartup: true, tools: 3 } }), {
		openOnStartup: true,
		tools: "",
		noteFolded: false,
	});
});
