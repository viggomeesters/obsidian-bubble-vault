// What the sidebar shows for the open note. Pure, so tests can run it.
import type { Finding } from "./core.ts";

export interface FixState {
	/** Fixes a click would apply: fixable checks, plus one for loose text. */
	count: number;
	label: string;
	icon: string;
	/** True when nothing is left to do. */
	inOrder: boolean;
}

/**
 * The state of the Fix button. It never decides whether the button can be
 * clicked: a click always runs a full round.
 */
export function fixState(checks: Finding[], loose: number): FixState {
	const count = checks.filter((f) => f.fix).length + (loose > 0 ? 1 : 0);
	if (count > 0) return { count, label: `Fix (${count})`, icon: "wand-sparkles", inOrder: false };
	if (checks.length === 0) return { count, label: "In order", icon: "check", inOrder: true };
	return { count, label: "Fix · see Checks", icon: "info", inOrder: false };
}

/** The check line for loose text that Note to Bubbles can move. */
export function looseMessage(loose: number): string {
	return `${loose} loose ${loose === 1 ? "paragraph" : "paragraphs"} can become bubbles`;
}
