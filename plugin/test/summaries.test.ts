// The code block values on synthetic notes, with the profile from the real core.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as wasm from "../src/wasm-gen/core.js";
import type { ProfileInfo } from "../src/core.ts";
import {
	INBOX_METRICS,
	SOURCE_METRICS,
	count,
	day,
	detailRows,
	folderNote,
	inboxState,
	sourceState,
	stateLabel,
	taskCards,
	taskMetrics,
	taskState,
	templateIndex,
	templateState,
	tocApplies,
	tocTitle,
	totalCards,
} from "../src/summaries.ts";

wasm.initSync({
	module: readFileSync(
		new URL("../src/wasm-gen/core_bg.wasm", import.meta.url),
	),
});
const profile = (toml = ""): ProfileInfo =>
	JSON.parse(wasm.loadProfile(toml)) as ProfileInfo;

test("sources: processed, stale, pending, issues and skipped notes", () => {
	const states = [
		sourceState("20260101-a", {
			wiki_status: "processed",
			wiki_processed_on: "2026-01-02",
			updated: "2026-01-01",
		}),
		sourceState("20260101-b", {
			wiki_status: "processed",
			wiki_processed_on: "2026-01-02",
			updated: "2026-01-05",
		}),
		sourceState("20260101-c", { wiki_status: "pending" }),
		sourceState("20260101-d", {
			wiki_status: "processed",
			layout_issue: "naam",
		}),
		sourceState("raw", { type: "collection", wiki_status: "pending" }),
		sourceState("README", { wiki_status: "pending" }),
		sourceState("x.sync-conflict-1", { wiki_status: "pending" }),
		sourceState("20260101-e", {}),
	];
	assert.deepEqual(states, [
		"processed",
		"unprocessed",
		"unprocessed",
		"issues",
		null,
		null,
		null,
		null,
	]);
	assert.deepEqual(
		totalCards("Total events", SOURCE_METRICS, count(SOURCE_METRICS, states)),
		[
			["Total events", 4],
			["Processed", 1, "processed"],
			["Unprocessed", 2, "unprocessed"],
			["Issues", 1, "issues"],
		],
	);
});

test("tasks follow the profile's states and closed flags", () => {
	const info = profile();
	assert.equal(stateLabel("🔴 to-do"), "🔴 To do");
	assert.equal(stateLabel("🟠 in progress"), "🟠 In progress");
	const notes = [
		["a", { type: "task", status: "🔴 to-do" }],
		["b", { type: "task", status: "🔴 to-do", external_work_items: ["ADO-1"] }],
		["c", { type: "task", status: "🟢 done", external_work_items: ["ADO-2"] }],
		["d", { type: "task", status: "⚫ cancelled" }],
		["e", { type: "note", status: "🔴 to-do" }],
		["f.sync-conflict-1", { type: "task", status: "🔴 to-do" }],
	] as const;
	const states = notes.map(([name, note]) => taskState(name, note, info));
	assert.deepEqual(states, [
		"🔴 to-do",
		null,
		"🟢 done",
		"⚫ cancelled",
		null,
		null,
	]);
	assert.deepEqual(taskCards(info, count(taskMetrics(info), states)), [
		["Total", 3, "total"],
		[
			"Open",
			1,
			"open",
			[
				["🟣 Backlog", 0],
				["🔴 To do", 1],
				["🟠 In progress", 0],
				["🔵 Waiting", 0],
			],
		],
		[
			"Completed",
			2,
			"completed",
			[
				["🟢 Done", 1],
				["⚫ Cancelled", 1],
			],
		],
	]);

	const custom = profile(
		'[tasks]\nfield = "fase"\nstates = [{ id = "open", label = "open" }, { id = "klaar", label = "klaar", closed = true }]\n',
	);
	const s = taskState("a", { type: "task", fase: "klaar" }, custom);
	assert.deepEqual(taskCards(custom, count(taskMetrics(custom), [s])), [
		["Total", 1, "total"],
		["Open", 0, "open", [["Open", 0]]],
		["Completed", 1, "completed", [["Klaar", 1]]],
	]);
});

test("event and task details", () => {
	const info = profile();
	assert.deepEqual(
		detailRows(
			{
				wiki_status: "processed",
				wiki_processed_on: "2026-02-03",
				event_date: "2026-02-01",
			},
			"x",
			true,
			info,
		),
		[
			["Wiki status", "Processed", "processed"],
			["Event date", "2026-02-01"],
			["Processed on", "2026-02-03"],
		],
	);
	assert.deepEqual(detailRows({}, "20260304-slug", true, info), [
		["Wiki status", "Unknown", undefined],
		["Package date", "2026-03-04"],
	]);
	assert.deepEqual(
		detailRows({ type: "task", status: "🔵 waiting" }, "x", true, info),
		[
			["Wiki status", "Unknown", undefined],
			["Task status", "🔵 waiting"],
			["Action date", "—"],
		],
	);
	assert.deepEqual(
		detailRows(
			{ type: "task", status: "🔵 waiting", work_date: new Date("2026-05-06") },
			"x",
			false,
			info,
		),
		[
			["Status", "🔵 waiting"],
			["Action date", "2026-05-06"],
		],
	);
	assert.deepEqual(detailRows({ type: "note" }, "x", false, info), []);
	// An object shows the fallback, not "[object Object]"; a list reads as its items.
	assert.deepEqual(
		detailRows({ type: "task", status: { a: 1 }, work_date: [{ a: 1 }] }, "x", true, info),
		[
			["Wiki status", "Unknown", undefined],
			["Task status", "—"],
			["Action date", "—"],
		],
	);
	assert.equal(day(["2026-01-01"]), "2026-01-01");
});

test("template and inbox indexes come from the profile folders", () => {
	assert.equal(folderNote("system/templates"), "system/templates/templates.md");
	assert.equal(templateIndex(profile()), "system/templates/templates.md");
	assert.equal(
		templateIndex(profile('[folders]\nsystem = "99-system"\n')),
		"99-system/templates/templates.md",
	);
	assert.equal(
		templateIndex(profile('[folders]\ntemplates = "90-templates"\n')),
		"90-templates/90-templates.md",
	);
	assert.equal(
		folderNote(profile('[folders]\ninbox = "00-inbox"\n').inbox),
		"00-inbox/00-inbox.md",
	);
	assert.deepEqual(
		["agent-x", "folder-note-y", "z", "a.sync-conflict-1"].map(templateState),
		["agent", "folder", "other", null],
	);
	const states = [
		inboxState("20260101-a", { type: "task" }, "in/20260101-a", "in"),
		inboxState("20260101-b", {}, "in/20260101-b", "in"),
		inboxState("bijlage", {}, "in/20260101-b", "in"),
	];
	assert.deepEqual(states, ["task", "other", null]);
	assert.deepEqual(
		totalCards("Binnengekomen", INBOX_METRICS, count(INBOX_METRICS, states))[0],
		["Binnengekomen", 2],
	);
});

test("wiki-toc applies to wiki folder notes and guides only", () => {
	const direct = { layer: "wiki", cssclasses: ["vault-wiki-direct"] };
	assert.equal(
		tocApplies("dossiers/garden/garden.md", "garden", "garden", direct),
		true,
	);
	assert.equal(
		tocApplies("dossiers/garden/other.md", "other", "garden", direct),
		false,
	);
	assert.equal(
		tocApplies("dossiers/garden/garden.md", "garden", "garden", {
			cssclasses: ["vault-wiki-direct"],
		}),
		false,
	);
	assert.equal(
		tocApplies("dossiers/g/wiki/gids.md", "gids", "wiki", {
			layer: "wiki",
			cssclasses: ["vault-wiki-overview"],
		}),
		true,
	);
	assert.equal(
		tocApplies("dossiers/g/wiki/wiki.md", "wiki", "wiki", undefined),
		true,
	);
	assert.equal(tocTitle(profile('locale = "nl"')), "Inhoudsopgave");
	assert.equal(tocTitle(profile()), "Contents");
});
