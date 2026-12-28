// The generated WebAssembly bindings, run by Node against the real core.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as wasm from "../src/wasm-gen/core.js";
import { isFolderNote } from "../src/state.ts";

wasm.initSync({ module: readFileSync(new URL("../src/wasm-gen/core_bg.wasm", import.meta.url)) });

test("profile defaults and errors", () => {
  const info = JSON.parse(wasm.loadProfile(""));
  assert.equal(info.heading, "Activity");
  assert.equal(info.inbox, "inbox");
  assert.equal(info.navigationTileIcon, "folder");
  assert.equal(info.locale, "en");
  assert.equal(info.system, "system");
  assert.equal(info.templates, "");
  assert.deepEqual(
    info.taskStates.filter((s: { closed: boolean }) => s.closed).map((s: { id: string }) => s.id),
    ["done", "cancelled"],
  );
  assert.throws(() => wasm.loadProfile("nope = 1"), /profile\.toml/);
  assert.deepEqual(info.referenceFiles, []);
  const ref = JSON.parse(
    wasm.loadProfile(
      '[[templates.wiki]]\ncategory = "work"\ntype = "project"\nfrontmatter = ""\nblocks = ["events", "tasks"]\nbases_from = "dossiers/ref"\n',
    ),
  );
  assert.deepEqual(ref.referenceFiles, [
    "dossiers/ref/ref-events.base",
    "dossiers/ref/ref-taken.base",
    "dossiers/ref/ref.md",
  ]);
});

test("add bubble", () => {
  const out = wasm.addBubble('author = "Alex"', "# N\n", "2026-12-02T14:05", "Hi.", "Add Bubble", false);
  assert.match(out, /> \[!activity-message\|human\] Alex\n> Hi\.\n>\n> \*14:05 · Alex · Add Bubble\*\n$/);
  assert.throws(() => wasm.addBubble("", "# N\n", "bad", "Hi.", "Add Bubble", false), /invalid date/);
});

test("bubble time follows the profile's zone", () => {
  // The local default keeps the plugin's own wall clock.
  const local = wasm.addBubble("", "# N\n", "2026-12-02T14:05+01:00", "Hi.", "Add Bubble", false);
  assert.match(local, /\*14:05 · Me · Add Bubble\*\n$/);
  // A profile zone converts it, day header included.
  const utc = '[activity]\ntimezone = "UTC"\n';
  const out = wasm.addBubble(utc, "# N\n", "2027-01-01T00:30+01:00", "Hi.", "Add Bubble", false);
  assert.match(out, /\[!activity-day\|2026-12-31\]/);
  assert.match(out, /\*23:30 · Me · Add Bubble\*\n$/);
  assert.throws(() => wasm.addBubble("", "# N\n", "unknown", "Hi.", "Add Bubble", false), /time of day/);
  assert.throws(() => wasm.loadProfile('[activity]\ntimezone = "Region/City"\n'), /POSIX/);
});

test("note to bubbles, whole note and selection", () => {
  const note = "# N\n\nOne.\n\nTwo.\n";
  const all = JSON.parse(wasm.noteToBubbles("", "n.md", note, "2026-12-02T14:05", "Note to Bubbles", -1, -1));
  assert.equal(all.count, 2);
  const one = JSON.parse(wasm.noteToBubbles("", "n.md", note, "2026-12-02T14:05", "Note to Bubbles", 4, 4));
  assert.equal(one.count, 1);
  assert.ok(one.note.startsWith("# N\n\nOne.\n\n## Activity"));
  assert.throws(() => wasm.noteToBubbles("", "n.md", "# N\n", "2026-12-02T14:05", "x", -1, -1), /no loose paragraph/);
  assert.equal(wasm.looseCount("", "n.md", note, "2026-12-02T14:05", "Note to Bubbles"), 2);
  assert.equal(wasm.looseCount("", "n.md", "# N\n", "2026-12-02T14:05", "Note to Bubbles"), 0);
  // Another heading after Activity: Note to Bubbles cannot run, which is
  // an error rather than "nothing to move".
  assert.throws(() => wasm.looseCount("", "n.md", "# N\n\nText.\n\n## Activity\n\n## After\n", "2026-12-02T14:05", "Note to Bubbles"), /Activity|heading/i);
});

test("plan capture avoids taken folders", () => {
  const plan = JSON.parse(
    wasm.planCapture("", true, "Call the bank", "2026-12-02T14:05", ["inbox/20261202-call-the-bank"], "/v"),
  );
  assert.equal(plan.path, "inbox/20261202-call-the-bank-2/20261202-call-the-bank-2.md");
  assert.match(plan.content, /status: "🔴 to-do"/);
  assert.match(plan.content, /cssclasses: \[vault-navigation, .*vault-event-compact\]\n/);
  assert.match(plan.content, /> - \[Finder\]\(file:\/\/\/v\/inbox\/20261202-call-the-bank-2\)\n/);
  assert.match(plan.content, /> Status: 🔴 to-do\n>\n> \*14:05 · Me · Task status\*\n$/);
  // From a wiki: the capture goes in that wiki.
  assert.equal(wasm.captureOwner("", "dossiers/house/house.md"), "dossiers/house/house.md");
  assert.equal(wasm.captureOwner("", "dossiers/dossiers.md"), undefined);
  const owned = JSON.parse(
    wasm.planCapture("", true, "Call", "2026-12-02T14:05", [], "/v", "dossiers/house/house.md", "dossier"),
  );
  assert.equal(owned.path, "dossiers/house/20261202-call/20261202-call.md");
  assert.match(owned.content, /category: "dossier-task"\n/);
});

test("plan bookmark names the note after the URL and finds the same URL", () => {
  const url = "https://www.example.com/caf%C3%A9?x=1#top";
  const plan = JSON.parse(
    wasm.planBookmark("", url, "", "2026-12-02T14:05", [], "/v", [], []),
  );
  assert.equal(plan.existing, false);
  assert.equal(plan.path, "inbox/20261202-example-com-cafe/20261202-example-com-cafe.md");
  assert.match(plan.content, /\nurl: "https:\/\/www\.example\.com\/caf%C3%A9\?x=1#top"\n/);
  assert.match(plan.content, /\*14:05 · Me · Quick Bookmark\*\n$/);
  const again = JSON.parse(
    wasm.planBookmark("", url, "", "2026-12-02T14:05", [], "/v", [plan.path], [plan.content]),
  );
  assert.deepEqual(again, { path: plan.path, existing: true });
  // The same URL in a dossier counts too; a template does not.
  const filed = "dossiers/house/20261202-example-com-cafe/20261202-example-com-cafe.md";
  const elsewhere = JSON.parse(
    wasm.planBookmark("", url, "", "2026-12-02T14:05", [], "/v", [filed], [plan.content]),
  );
  assert.deepEqual(elsewhere, { path: filed, existing: true });
  const template = JSON.parse(
    wasm.planBookmark(
      '[folders]\ntemplates = "templates"\n',
      url,
      "",
      "2026-12-02T14:05",
      [],
      "/v",
      ["templates/bookmark.md"],
      [plan.content],
    ),
  );
  assert.equal(template.existing, false);
  assert.throws(() => wasm.planBookmark("", "not a url", "", "2026-12-02T14:05", [], "/v", [], []));
});

test("check finds rule violations with planned fixes", () => {
  const snapshot = {
    entries: [
      { path: "inbox", kind: "folder" },
      { path: "inbox/loose.md", kind: "file" },
      { path: "empty", kind: "folder" },
    ],
    notes: { "inbox/loose.md": "t\n" },
    today: "2026-12-02",
  };
  const findings = JSON.parse(wasm.check("", JSON.stringify(snapshot)));
  const ids = findings.map((f: { id: string }) => f.id);
  assert.deepEqual(ids, ["empty-folder:empty", "stray-file-in-area-root:inbox/loose.md"]);
  assert.equal(findings[0].auto, true);
  assert.deepEqual(findings[1].fix, [
    { op: "rename", from: "inbox/loose.md", to: "inbox/20261202-loose/20261202-loose.md" },
  ]);
  assert.throws(() => wasm.check("", "{}"), /snapshot/);
});

test("task status, dates, from note and move", () => {
  const task = '---\ntype: task\nstatus: "🔴 to-do"\n---\n\n# Roof\n';
  const info = JSON.parse(wasm.taskInfo("", task));
  assert.equal(info.isTask, true);
  assert.equal(info.state, "todo");
  const done = wasm.taskStatus("", task, "done", "", "2026-12-02T10:00");
  assert.match(done, /status: "🟢 done"\n/);
  assert.match(done, /> Status: 🔴 to-do → 🟢 done\n/);
  assert.throws(() => wasm.taskStatus("", task, "nope", "", "2026-12-02T10:00"), /nope/);
  const again = wasm.taskStatus("", done, "done", "Checked", "2026-12-02T11:00");
  assert.match(again, /> Status stays 🟢 done\n>\n> Checked\n/);
  const at = "2026-12-02T10:00";
  const planned = wasm.taskDate("", task, "plan", "2026-12-03", "", at);
  assert.match(planned, /work_date: 2026-12-03\n---/);
  assert.match(planned, /> Plan: 2026-12-03\n/);
  const cleared = wasm.taskDate("", planned, "plan", "", "", at);
  assert.doesNotMatch(cleared, /plan_date|work_date|^plan:/m);
  assert.match(cleared, /> Plan cleared \(was 2026-12-03\)\n/);
  const kept = wasm.taskDate("", planned, "plan", "2026-12-03", "Still on", at);
  assert.match(kept, /> Plan stays 2026-12-03\n>\n> Still on\n/);
  assert.throws(() => wasm.taskDate("", "# N\n", "deadline", "2026-12-03", "", at));

  const source = "# Call\n\n- [ ] Send the quote\n";
  const made = JSON.parse(
    wasm.taskFromNote("", "inbox/20261201-call/20261201-call.md", source, 2, 2, "2026-12-02T11:00",
      ["inbox/20261201-call/20261201-call.md"], ["inbox/20261202-quote"], undefined, "Quote"),
  );
  assert.equal(made.path, "inbox/20261202-quote-2/20261202-quote-2.md");
  assert.equal(made.before, source);
  assert.equal(made.after, "# Call\n\n- [[20261202-quote-2]]\n");
  assert.equal(wasm.taskTitle(source, 2, 2), "Send the quote");

  const typed = JSON.parse(
    wasm.newTask("", "inbox/20261201-call/20261201-call.md", source, "Send the invoice", "2026-12-02T11:00",
      ["inbox/20261201-call/20261201-call.md"], [], undefined, undefined),
  );
  assert.equal(typed.path, "inbox/20261202-send-the-invoice/20261202-send-the-invoice.md");
  assert.match(typed.content, /source_note: "\[\[20261201-call\]\]"/);
  assert.equal(typed.before, source);
  assert.match(typed.after, /> \[\[20261202-send-the-invoice\]\]\n/);
  assert.throws(() => wasm.newTask("", "inbox/20261201-call/20261201-call.md", source, " ", "2026-12-02T11:00", [], []));

  const moved = JSON.parse(
    wasm.planMove("", "inbox/20261201-call/20261201-call.md", "dossiers",
      ["inbox", "inbox/20261201-call", "inbox/20261201-call/20261201-call.md", "dossiers"]),
  );
  assert.deepEqual(moved, { from: "inbox/20261201-call", to: "dossiers/20261201-call" });
});

test("an event moves to another wiki with bare links", () => {
  const event = "dossiers/house/20261201-call/20261201-call.md";
  const paths = [
    "dossiers", "dossiers/dossiers.md", "dossiers/house", "dossiers/house/house.md",
    "dossiers/garden", "dossiers/garden/garden.md", "dossiers/house/20261201-call", event,
  ];
  const owners = JSON.parse(wasm.noteOwners("", event, paths));
  assert.deepEqual(owners, { owner: "dossiers/house", owners: ["dossiers/garden"], dossiers: "dossiers/dossiers.md" });
  const text = '---\nwiki_target: "[[house]]"\n---\n\n# Call\n';
  const changes = JSON.parse(
    wasm.planOwnerMove("", event, text, "dossiers/garden", false, "2026-12-02T14:05", paths, undefined,
      "---\ncategory: dossier\n---\n", "---\ncategory: dossier\n---\n"),
  ) as { op: string; path?: string; after?: string; from?: string; to?: string }[];
  assert.equal(changes[0].path, event);
  assert.match(changes[0].after ?? "", /wiki_target: "\[\[garden\]\]"/);
  assert.match(changes[0].after ?? "", /Moved from \[\[house\]\] to \[\[garden\]\]/);
  assert.deepEqual(changes[1], { op: "rename", from: "dossiers/house/20261201-call", to: "dossiers/garden/20261201-call" });
});

test("profile settings read and write one key", () => {
  const s = JSON.parse(wasm.profileSettings(""));
  assert.equal(s.values["folders.inbox"], "inbox");
  assert.equal(s.values["rules.empty-folder"], "fix");
  assert.equal(s.rules.length, 39);
  assert.equal(s.values["folders.templates"], "");
  assert.equal(s.values["tasks.id_pattern"], "{code}-T{nn}");
  assert.equal(s.values["layers.adopt_bubble"], false);
  assert.deepEqual(s.values["templates.project_meta"], ["status", "start"]);
  assert.throws(() => wasm.profileSet("", "templates.project_meta", JSON.stringify(["a b"])), /templates\.project_meta/);
  assert.throws(() => wasm.profileSet("", "tasks.id_pattern", JSON.stringify("T")), /tasks\.id_pattern/);
  assert.equal(wasm.profileSet("", "layers.raw", JSON.stringify("raw")), '[layers]\nraw = "raw"\n');
  assert.throws(() => wasm.profileSet("", "layers.raw", JSON.stringify("a/b")), /layers\.raw/);
  assert.ok(s.states.includes("todo"));
  assert.equal(wasm.profileSet("", "author", JSON.stringify("Me")), "");
  const out = wasm.profileSet("", "naming.folder_notes", "false");
  assert.equal(out, "[naming]\nfolder_notes = false\n");
  assert.equal(wasm.profileSet(out, "naming.folder_notes", "null"), "[naming]\n");
  assert.equal(
    wasm.profileSet("", "folders.ignore", JSON.stringify(["archive", "old"])),
    '[folders]\nignore = ["archive", "old"]\n',
  );
  assert.throws(() => wasm.profileSet("", "folders.inbox", JSON.stringify("../x")), /folders\.inbox/);
  assert.throws(() => wasm.profileSet("", "nope", JSON.stringify("x")), /not a setting/);
  assert.match(wasm.exampleProfile(), /^# Bubble Vault profile/);
});

test("noteKind reads folder and name", () => {
  assert.equal(wasm.noteKind("", "dossiers/dossiers.md"), "navigation");
  assert.equal(wasm.noteKind("", "dossiers/x/x.md"), "wiki");
  assert.equal(wasm.noteKind("", "dossiers/x/20261202-a/20261202-a.md"), "event");
  assert.equal(wasm.noteKind("", "dossiers/x/note.md"), "");
  // A folder note inside an event package belongs to that event, no wiki (#152).
  assert.equal(wasm.noteKind("", "dossiers/x/20261202-a/kitchen/kitchen.md"), "");
  // The batch the Cockpit uses says the same.
  const paths = [
    "dossiers/dossiers.md",
    "dossiers/x/x.md",
    "dossiers/x/20261202-a/20261202-a.md",
    "dossiers/x/note.md",
    "dossiers/x/20261202-a/kitchen/kitchen.md",
  ];
  assert.deepEqual(Array.from(wasm.areWikis("", JSON.stringify(paths))), [0, 1, 0, 0, 0]);
});

test("planAdd picks the next item by note kind", () => {
  assert.equal(wasm.addTarget("", "dossiers/dossiers.md"), "wiki");
  assert.equal(wasm.addTarget("", "inbox/inbox.md"), "event");
  assert.equal(wasm.addTarget("", "dossiers/x/x.md"), "event");
  assert.equal(wasm.addTarget("", "dossiers/x/20261202-a/20261202-a.md"), "bubble");
  const wiki = JSON.parse(
    wasm.planAdd("", "dossiers/dossiers.md", "Garden", "2026-12-02T14:05", "id-1", ["dossiers/garden"]),
  );
  assert.equal(wiki.path, "dossiers/garden-2/garden-2.md");
  assert.deepEqual(
    wiki.changes.map((c: { path: string }) => c.path),
    [
      "dossiers/garden-2/garden-2.md",
      "dossiers/garden-2/garden-2-events.base",
      "dossiers/garden-2/garden-2-taken.base",
    ],
  );
  assert.deepEqual(wiki.tile, { page: "dossiers/dossiers.md", title: "Garden" });
  const tile = JSON.parse(wasm.addTile("dossiers/dossiers.md", "# Dossiers\n", wiki.path, "Garden"));
  assert.equal(tile.after, "# Dossiers\n\n> [!navigation]\n> - [[dossiers/garden-2/garden-2|Garden]]\n");
});

test("check fixes a wrong Back button with the vault's Finder link", () => {
  const note = "# X\n\n> [!navigation|shortcuts]\n> - [[dossiers]]\n";
  const found = JSON.parse(wasm.check("", JSON.stringify({
    entries: [{ path: "dossiers/x/x.md", kind: "file" }],
    notes: { "dossiers/x/x.md": note },
    today: "2026-12-02",
    base: "/v",
  }))) as { rule: string; fix?: { op: string; after?: string }[] }[];
  // The wiki rules report its missing frontmatter and blocks too.
  const shortcuts = found.filter((f) => f.rule === "shortcuts");
  assert.equal(shortcuts.length, 1);
  const change = shortcuts[0].fix?.[0];
  assert.ok(change?.op === "replace");
  assert.equal(
    change.after,
    "# X\n\n> [!navigation|shortcuts]\n> - [[dossiers/dossiers|Back]]\n> - [Finder](file:///v/dossiers/x)\n",
  );
});

test("prompt lists the unprocessed events of a wiki", () => {
  const snapshot = {
    entries: [
      { path: "dossiers", kind: "folder" },
      { path: "dossiers/house", kind: "folder" },
      { path: "dossiers/house/house.md", kind: "file" },
      { path: "dossiers/house/20261201-offer/20261201-offer.md", kind: "file" },
      { path: "dossiers/house/20261130-old/20261130-old.md", kind: "file" },
    ],
    notes: {
      "dossiers/house/20261201-offer/20261201-offer.md": "# Offer\n",
      "dossiers/house/20261130-old/20261130-old.md": "---\nwiki_status: processed\nwiki_processed_on: 2026-12-01\n---\n",
    },
    today: "2026-12-02",
    base: "/vault",
  };
  const out = JSON.parse(wasm.prompt("", JSON.stringify(snapshot), "dossiers/house/house.md"));
  assert.deepEqual(out.events, ["dossiers/house/20261201-offer/20261201-offer.md"]);
  assert.match(out.text, /- \/vault\/dossiers\/house\/20261201-offer\/20261201-offer\.md \(\[\[20261201-offer\]\]\)/);
  assert.match(out.text, /wiki_processed_on: 2026-12-02/);
  assert.throws(
    () => wasm.prompt("", JSON.stringify(snapshot), "dossiers/house/20261130-old/20261130-old.md"),
    /no unprocessed events/,
  );
  assert.throws(() => wasm.prompt("", JSON.stringify(snapshot), "dossiers/dossiers.md"), /not a wiki or an event/);
  const s = JSON.parse(wasm.profileSettings(""));
  assert.match(s.values["ai.event_prompt"], /\{note\}/);
  assert.throws(() => wasm.profileSet("", "ai.wiki_prompt", JSON.stringify("{it}")), /ai\.wiki_prompt/);
});

test("image embeds make one bubble", () => {
  const body = "![[20261204-121000-a.png]]\n\n![[20261204-121000-b.png]]";
  const out = wasm.addBubble("", "# N\n", "2026-12-04T12:10+01:00", body, "Add Bubble", false);
  assert.match(out, /^> ?!\[\[20261204-121000-a\.png\]\]$/m);
  assert.match(out, /^> ?!\[\[20261204-121000-b\.png\]\]$/m);
  assert.equal(out.match(/· Add Bubble/g)?.length, 1);
});

test("a check on one wiki with reduced peers finds the same as on the vault", () => {
  const profile =
    'locale = "nl"\n[templates]\nproject_meta = ["project-month", "program"]\n[templates.project_meta_labels]\nproject-month = "Startmaand"\nprogram = "Programma"\n';
  const app = "dossiers/app/app.md";
  const notes: Record<string, string> = {
    [app]:
      "---\ntype: project\nproject-month: 2026-10\nprogram: Communications\n---\n# App\n> [!navigation|shortcuts]\n> - [[dossiers/dossiers|Back]]\n\n> [!info|project-meta] Startmaand\n> oktober 2026\n",
    // The other wiki's bars leave `program` out of the house design; its
    // broken link and missing blocks must not leak into the note's check.
    "dossiers/web/web.md":
      "---\ntype: project\nproject-month: 2026-09\n---\n# Web\n[[gone]]\n> [!info|project-meta] Startmaand\n> september 2026\n\n## Body\nlong text\n",
    "dossiers/web/20261201-x/20261201-x.md": "# X\n",
    "dossiers/dossiers.md": "# Dossiers\n",
  };
  const run = (picked: Record<string, string>, peers?: Record<string, string>) =>
    (JSON.parse(wasm.check(profile, JSON.stringify({
      entries: Object.keys(notes).map((path) => ({ path, kind: "file" })),
      notes: picked,
      today: "2026-12-02",
      peers,
    }))) as { id: string; path: string; message: string }[]);
  const mine = (found: { id: string; path: string; message: string }[]) =>
    found.filter((f) => f.path === app).map((f) => `${f.id} ${f.message}`).sort();
  const vault = mine(run(notes));
  const peers = Object.fromEntries(
    Object.entries(notes)
      .filter(([p]) => p !== app && isFolderNote(p))
      .map(([p, t]) => [p, wasm.peerText(t)]),
  );
  assert.deepEqual(Object.keys(peers).sort(), ["dossiers/dossiers.md", "dossiers/web/web.md"]);
  assert.equal(
    peers["dossiers/web/web.md"],
    "> [!info|project-meta] Startmaand\n> september 2026\n",
  );
  const scoped = run({ [app]: notes[app] }, peers);
  assert.deepEqual(mine(scoped), vault);
  assert.ok(scoped.every((f) => f.path === app || !f.path.startsWith("dossiers/web")));
  assert.ok(!vault.some((f) => f.startsWith("wiki-project-meta-missing")), vault.join("\n"));
  // The note alone sees no peers and reports `program`.
  assert.ok(mine(run({ [app]: notes[app] })).some((f) => f.startsWith("wiki-project-meta-missing")));
});

test("wait, shift and review", () => {
  const info = JSON.parse(wasm.loadProfile(""));
  assert.equal(info.waitingState, "waiting");
  assert.equal(info.waitingDays, 3);
  assert.equal(info.workdays, false);
  const task = '---\ntype: task\nstatus: "🔴 to-do"\n---\n\n# Call back\n';
  // Friday 4 December 2026 + 3 days = Monday 7 December.
  const waiting = wasm.taskWait("", task, "2026-12-04", "", "2026-12-04T10:00");
  assert.match(waiting, /status: .*waiting/);
  assert.match(waiting, /work_date: 2026-12-07/);
  assert.throws(() => wasm.taskWait("", "# Not a task\n", "2026-12-04", "", "2026-12-04T10:00"));
  assert.equal(wasm.taskShift("", "next-workday", "2026-12-04"), "2026-12-07");
  assert.equal(wasm.taskShift("", "next-monday", "2026-12-07"), "2026-12-14");
  assert.equal(wasm.taskShift("", "tomorrow", "2026-12-04"), "2026-12-05");
  assert.equal(wasm.taskShift("", "+3", "2026-12-04"), "2026-12-07");
  assert.equal(wasm.taskShift("", "weekend", "2026-12-04"), "2026-12-05");
  assert.equal(wasm.taskShift("", "next-week", "2026-12-04"), "2026-12-11");
  assert.equal(wasm.taskShift("", "today", "2026-12-07"), "2026-12-07");
  assert.equal(wasm.taskShift("", "wait", "2026-12-04"), "2026-12-07");
  assert.throws(() => wasm.taskShift("", "someday", "2026-12-07"), /someday/);
  assert.equal(wasm.taskReview("", true, "2026-12-07"), "incomplete");
  assert.equal(wasm.taskReview("2026-12-07", false, "2026-12-07"), "incomplete");
  assert.equal(wasm.taskReview("2026-12-04", true, "2026-12-07"), "overdue");
  assert.equal(wasm.taskReview("'2026-12-07'", true, "2026-12-07"), "today");
  assert.equal(wasm.taskReview("2026-12-08", true, "2026-12-07"), "");
  assert.equal(wasm.taskReview("soon", true, "2026-12-07"), "incomplete");
});

test("fix guard refuses a fix that leaves an unfixable finding", () => {
  const ok =
    "# N\n\n## Activity\n\n> [!activity-day|2026-12-02] Wednesday 2 December 2026\n\n> [!activity-message|human] Alex\n> Hi.\n>\n> *14:05 · Alex · Add Bubble*\n";
  const snapshot = JSON.stringify({
    entries: [{ path: "n.md", kind: "file" }],
    notes: { "n.md": ok },
    today: "2026-12-02",
  });
  const footer = (to: string) =>
    JSON.stringify([
      { op: "replace", path: "n.md", before: ok, after: ok.replace("*14:05 · Alex · Add Bubble*", to) },
    ]);
  assert.match(wasm.fixGuard("", snapshot, footer("*Bob · X*")) ?? "", /bubble-malformed:n\.md.*nothing changed/);
  assert.equal(wasm.fixGuard("", snapshot, footer("*14:06 · Alex · Add Bubble*")), undefined);
  assert.throws(() => wasm.fixGuard("", snapshot, "[{}]"), /changes/);
});

test("fix guard plans the link updates of a rename", () => {
  const snapshot = (entries: { path: string; kind: string }[]) =>
    JSON.stringify({
      entries,
      notes: { "l.md": "# L\n\nSee [[a/n]].\n", "a/n.md": "# N\n" },
      today: "2026-12-02",
    });
  const files = [
    { path: "a", kind: "folder" },
    { path: "a/n.md", kind: "file" },
    { path: "l.md", kind: "file" },
  ];
  const rename = JSON.stringify([{ op: "rename", from: "a", to: "b" }]);
  assert.equal(wasm.fixGuard("", snapshot(files), rename), undefined);
  const hidden = [...files, { path: "a/.h", kind: "folder" }];
  assert.match(wasm.fixGuard("", snapshot(hidden), rename) ?? "", /a holds the hidden folder a\/\.h/);
});

test("taskHidden applies the profile's folders and hide rules to frontmatter", () => {
  const toml = [
    "[folders]",
    'templates = "system/templates"',
    "[tasks]",
    'hide_paths = ["old"]',
    'hide_fields = ["owner=ai", "linked"]',
  ].join("\n");
  const notes: [string, Record<string, unknown>][] = [
    ["dossiers/a/t/t.md", { type: "task" }],
    ["dossiers/a/t2/t2.md", { type: "task", owner: "ai" }],
    ["dossiers/a/t3/t3.md", { type: "task", linked: ["X-1"] }],
    ["dossiers/a/t4/t4.md", { type: "task", linked: [] }],
    ["dossiers/a/.original/t.md", { type: "task" }],
    ["system/templates/task.md", { type: "task" }],
    ["old/t.md", { type: "task" }],
  ];
  assert.deepEqual(Array.from(wasm.taskHidden(toml, JSON.stringify(notes))), [0, 1, 1, 0, 1, 1, 1]);
});

test("captureOwners matches captureOwner for a batch", () => {
  const paths = ["dossiers/house/20261201-x/20261201-x.md", "inbox/20261201-y/20261201-y.md"];
  assert.deepEqual(JSON.parse(wasm.captureOwners("", JSON.stringify(paths))), [
    wasm.captureOwner("", paths[0]) ?? null,
    null,
  ]);
});

test("pendingEvents lists events not yet processed, or changed since", () => {
  const notes: [string, Record<string, unknown>][] = [
    ["dossiers/house/20261201-a/20261201-a.md", { wiki_status: "pending" }],
    ["dossiers/house/20261202-b/20261202-b.md", { wiki_status: "processed", wiki_processed_on: "2026-12-03" }],
    ["dossiers/house/20261203-c/20261203-c.md", { wiki_status: "processed", wiki_processed_on: "2026-12-03", updated: "2026-12-05" }],
    ["dossiers/house/house.md", {}],
  ];
  assert.deepEqual(Array.from(wasm.pendingEvents("", JSON.stringify(notes))), [1, 0, 1, 0]);
});
