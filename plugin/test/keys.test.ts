// Enter saves an input dialog, Shift+Enter makes a new line.
import { test } from "node:test";
import assert from "node:assert/strict";
import { type KeyPress, submitOnEnter } from "../src/keys.ts";

function press(key: string, extra: Partial<KeyPress> = {}): KeyPress & { prevented: boolean } {
	const event = {
		key,
		shiftKey: false,
		isComposing: false,
		prevented: false,
		preventDefault() {
			event.prevented = true;
		},
		...extra,
	};
	return event;
}

test("Enter submits, Shift+Enter and IME composition do not", () => {
	let submitted = 0;
	const handler = submitOnEnter(() => submitted++);

	const enter = press("Enter");
	handler(enter);
	assert.equal(submitted, 1);
	assert.ok(enter.prevented);

	const shift = press("Enter", { shiftKey: true });
	handler(shift);
	assert.equal(submitted, 1);
	assert.ok(!shift.prevented, "Shift+Enter keeps its new line");

	handler(press("Enter", { isComposing: true }));
	assert.equal(submitted, 1);

	handler(press("a"));
	assert.equal(submitted, 1);
});
