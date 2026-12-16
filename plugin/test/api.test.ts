// The plugin API's requests and the core call behind createEvent.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as wasm from "../src/wasm-gen/core.js";
import { API_VERSION, bubbleArgs, eventJson } from "../src/apilogic.ts";

wasm.initSync({ module: readFileSync(new URL("../src/wasm-gen/core_bg.wasm", import.meta.url)) });

const NOW = "2026-12-16T09:15+01:00";

test("the API version is semver", () => {
	assert.match(API_VERSION, /^\d+\.\d+\.\d+$/);
});

test("an event request gets the day, the time and defaults", () => {
	const r = JSON.parse(eventJson({ date: "2026-12-13", title: "Day", parent: "dossiers/health" }, NOW, "/v"));
	assert.equal(r.at, "2026-12-13T09:15");
	assert.equal(r.source, "Plugin API");
	assert.equal(r.wiki, true);
	assert.equal(r.base, "/v");
	const t = JSON.parse(eventJson({ date: "2026-12-13", title: "Day", time: "07:05", wiki: false }, NOW));
	assert.equal(t.at, "2026-12-13T07:05");
	assert.deepEqual(JSON.parse(eventJson({ date: "2026-12-13", title: "x", frontmatter: { z: 1, a: 2 } }, NOW)).frontmatter, [["z", 1], ["a", 2]]);
	assert.equal(t.wiki, false);
	assert.equal(t.parent, "");
});

test("bad event requests are refused", () => {
	assert.throws(() => eventJson({ date: "13-12-2026", title: "x" }, NOW), /date/);
	assert.throws(() => eventJson({ date: "2026-12-13", title: "x", time: "25:00" }, NOW), /time/);
	assert.throws(() => eventJson({ date: "2026-12-13" } as never, NOW), /title is required/);
	assert.throws(() => eventJson({ date: "2026-12-13", title: "x", frontmatter: [] as never }, NOW), /object/);
});

test("a bubble request fills the time and keeps an offset", () => {
	assert.deepEqual(bubbleArgs({ note: "a.md", text: "Hi" }, NOW), {
		note: "a.md",
		text: "Hi",
		at: NOW,
		author: "",
		source: "Plugin API",
	});
	assert.equal(bubbleArgs({ note: "a.md", text: "Hi", at: "2026-12-13T14:00" }, NOW).at, "2026-12-13T14:00");
	assert.throws(() => bubbleArgs({ note: "a.md", text: " " }, NOW), /empty/);
	assert.throws(() => bubbleArgs({ note: "a.md", text: "x", at: "today" }, NOW), /at must/);
});

test("planEvent makes the event a caller asked for", () => {
	const request = eventJson(
		{
			date: "2026-12-13",
			title: "Headache day 2026-12-13",
			name: "headache-day",
			parent: "dossiers/health/health.md",
			frontmatter: { category: "headache-day", pain: 3, triggers: ["sleep"] },
			source: "Headache Diary",
			wiki: false,
		},
		NOW,
	);
	const plan = JSON.parse(wasm.planEvent("", request, ["dossiers/health"], ["dossiers/health/health.md"]));
	assert.equal(plan.path, "dossiers/health/20261213-headache-day/20261213-headache-day.md");
	assert.match(plan.content, /wiki_status: "skip"\n/);
	assert.match(plan.content, /pain: 3\n/);
	assert.match(plan.content, /triggers: \["sleep"\]\n/);
	// Not pending for the cockpit, read from the planned note itself.
	const fm = Object.fromEntries(
		plan.content.split("---")[1].trim().split("\n").map((l: string) => [l.slice(0, l.indexOf(":")), l.slice(l.indexOf(":") + 1).trim()]),
	);
	assert.equal(fm.wiki_status, '"skip"');
	assert.deepEqual(Array.from(wasm.pendingEvents("", JSON.stringify([[plan.path, fm]]))), [0]);
	// A taken package gets the next name; nothing is overwritten.
	const next = JSON.parse(
		wasm.planEvent("", request, ["dossiers/health", "dossiers/health/20261213-headache-day"], []),
	);
	assert.equal(next.path, "dossiers/health/20261213-headache-day-2/20261213-headache-day-2.md");
	assert.throws(
		() => wasm.planEvent("", eventJson({ date: "2026-12-13", title: "x", frontmatter: { type: "task" } }, NOW), [], []),
		/type/,
	);
	assert.throws(() => wasm.planEvent("", eventJson({ date: "2026-12-13", title: "x", parent: "nowhere/x" }, NOW), [], []), /no dossier/);
});

test("addBubbleBy writes the author and source", () => {
	const note = "---\ntype: note\n---\n\n# Day\n";
	const out = wasm.addBubbleBy("", note, "2026-12-13T10:00+01:00", "Took a pill", "Headache Diary", "Sam");
	assert.match(out, /> Took a pill\n>\n> \*10:00 · Sam · Headache Diary\*/);
});

test("a wiki request needs a title", async () => {
	const { wikiTitle } = await import("../src/apilogic.ts");
	assert.equal(wikiTitle({ title: " Headache diary " }), "Headache diary");
	assert.throws(() => wikiTitle({ title: " " }), /empty/);
	assert.throws(() => wikiTitle({} as never), /title is required/);
});

test("the day stays the day in another profile time zone", () => {
	const toml = '[activity]\ntimezone = "UTC"\n';
	for (const [date, time] of [["2026-07-01", "23:30"], ["2026-12-16", "00:30"]]) {
		const plan = JSON.parse(wasm.planEvent(toml, eventJson({ date, title: "Day", name: "day", time }, NOW), [], []));
		assert.equal(plan.path, `inbox/${date.replace(/-/g, "")}-day/${date.replace(/-/g, "")}-day.md`);
		assert.match(plan.content, new RegExp(`captured: "${date}T${time}"`));
	}
});

test("frontmatter keeps the caller's order and an empty author is the profile's", () => {
	const plan = JSON.parse(
		wasm.planEvent("", eventJson({ date: "2026-12-13", title: "x", frontmatter: { zeta: 1, alpha: 2 }, bubble: "Hi", author: "" }, NOW), [], []),
	);
	assert.ok(plan.content.indexOf("zeta: 1") < plan.content.indexOf("alpha: 2"), plan.content);
	assert.match(plan.content, /· Me · Plugin API\*/);
});
