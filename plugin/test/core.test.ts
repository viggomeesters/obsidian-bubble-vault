// The generated WebAssembly bindings, run by Node against the real core.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as wasm from "../src/wasm-gen/core.js";

wasm.initSync({ module: readFileSync(new URL("../src/wasm-gen/core_bg.wasm", import.meta.url)) });

test("profile defaults and errors", () => {
  const info = JSON.parse(wasm.loadProfile(""));
  assert.equal(info.heading, "Activity");
  assert.equal(info.inbox, "inbox");
  assert.throws(() => wasm.loadProfile("nope = 1"), /profile\.toml/);
});

test("add bubble", () => {
  const out = wasm.addBubble('author = "Alex"', "# N\n", "2026-12-02T14:05", "Hi.", "Add Bubble", false);
  assert.match(out, /> \[!activity-message\|human\] Alex\n> Hi\.\n>\n> \*14:05 · Alex · Add Bubble\*\n$/);
  assert.throws(() => wasm.addBubble("", "# N\n", "bad", "Hi.", "Add Bubble", false), /invalid date/);
});

test("note to bubbles, whole note and selection", () => {
  const note = "# N\n\nOne.\n\nTwo.\n";
  const all = JSON.parse(wasm.noteToBubbles("", note, "2026-12-02T14:05", "Note to Bubbles", -1, -1));
  assert.equal(all.count, 2);
  const one = JSON.parse(wasm.noteToBubbles("", note, "2026-12-02T14:05", "Note to Bubbles", 4, 4));
  assert.equal(one.count, 1);
  assert.ok(one.note.startsWith("# N\n\nOne.\n\n## Activity"));
  assert.throws(() => wasm.noteToBubbles("", "# N\n", "2026-12-02T14:05", "x", -1, -1), /no loose paragraph/);
});

test("plan capture avoids taken folders", () => {
  const plan = JSON.parse(
    wasm.planCapture("", true, "Call the bank", "2026-12-02T14:05", ["inbox/20261202-call-the-bank"]),
  );
  assert.equal(plan.path, "inbox/20261202-call-the-bank-2/20261202-call-the-bank-2.md");
  assert.match(plan.content, /status: "🔴 to-do"/);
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
