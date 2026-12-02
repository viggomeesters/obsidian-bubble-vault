import { test } from "node:test";
import assert from "node:assert/strict";
import { applyEdit, minimalEdit, selectedLines, stamp } from "../src/diff.ts";

test("minimal edit keeps prefix and suffix", () => {
  const before = "# N\n\nText.\n";
  const after = "# N\n\nText.\n\n## Activity\n";
  const edit = minimalEdit(before, after);
  assert.deepEqual(edit, { from: 11, to: 11, text: "\n## Activity\n" });
  assert.equal(applyEdit(before, edit), after);
});

test("minimal edit round-trips removals and replacements", () => {
  const cases: [string, string][] = [
    ["abc", "abc"],
    ["", "x"],
    ["x", ""],
    ["one two three", "one 2 three"],
    ["aaaa", "aa"],
    ["a😀b", "a😁b"],
    ["😀", "😀😀"],
  ];
  for (const [before, after] of cases) {
    const edit = minimalEdit(before, after);
    assert.equal(applyEdit(before, edit), after, `${before} -> ${after}`);
    if (edit) {
      // Never cut a surrogate pair in half.
      assert.ok(!/^[\udc00-\udfff]/.test(before.slice(edit.from)), "from splits a pair");
      assert.ok(!/^[\udc00-\udfff]/.test(before.slice(edit.to)), "to splits a pair");
    }
  }
});

test("selection lines", () => {
  assert.equal(selectedLines({ line: 3, ch: 2 }, { line: 3, ch: 2 }), null);
  assert.deepEqual(selectedLines({ line: 2, ch: 0 }, { line: 5, ch: 0 }), [2, 4]);
  assert.deepEqual(selectedLines({ line: 2, ch: 1 }, { line: 2, ch: 4 }), [2, 2]);
});

test("stamp is local minutes with the offset", () => {
  const date = new Date(2026, 11, 2, 9, 5);
  const out = stamp(date);
  assert.match(out, /^2026-12-02T09:05[+-]\d{2}:\d{2}$/);
  const east = -date.getTimezoneOffset();
  const [h, m] = out.slice(17).split(":").map(Number);
  assert.equal((out[16] === "-" ? -1 : 1) * (h * 60 + m), east);
});
