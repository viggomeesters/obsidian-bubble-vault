/** One replacement that turns `before` into `after`: offsets are in `before`. */
export interface Edit {
  from: number;
  to: number;
  text: string;
}

const isHigh = (code: number) => code >= 0xd800 && code <= 0xdbff;
const isLow = (code: number) => code >= 0xdc00 && code <= 0xdfff;

/**
 * The smallest single edit from `before` to `after`: the common prefix and
 * suffix stay untouched, so the cursor and undo history around them survive.
 * Never splits a surrogate pair.
 */
export function minimalEdit(before: string, after: string): Edit | null {
  if (before === after) return null;
  const max = Math.min(before.length, after.length);
  let start = 0;
  while (start < max && before.charCodeAt(start) === after.charCodeAt(start)) start++;
  if (start > 0 && isHigh(before.charCodeAt(start - 1))) start--;

  let endBefore = before.length;
  let endAfter = after.length;
  while (
    endBefore > start &&
    endAfter > start &&
    before.charCodeAt(endBefore - 1) === after.charCodeAt(endAfter - 1)
  ) {
    endBefore--;
    endAfter--;
  }
  if (endBefore < before.length && isLow(before.charCodeAt(endBefore))) {
    endBefore++;
    endAfter++;
  }
  return { from: start, to: endBefore, text: after.slice(start, endAfter) };
}

/** Apply an edit to a string; the inverse check for tests and fallbacks. */
export function applyEdit(text: string, edit: Edit | null): string {
  return edit ? text.slice(0, edit.from) + edit.text + text.slice(edit.to) : text;
}

/**
 * Local time with its UTC offset, `YYYY-MM-DDTHH:MM±HH:MM`. The core keeps
 * it as written for the local default and converts it when the profile sets
 * `activity.timezone`, so the plugin and the CLI stamp alike.
 */
export function stamp(date: Date): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  const east = -date.getTimezoneOffset();
  const sign = east < 0 ? "-" : "+";
  const abs = Math.abs(east);
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(
    date.getHours(),
  )}:${pad(date.getMinutes())}${sign}${pad(Math.floor(abs / 60))}:${pad(abs % 60)}`;
}

/**
 * Zero-based line range of a selection, or null for "no selection".
 * A selection that ends at the start of a line does not include that line.
 */
export function selectedLines(
  from: { line: number; ch: number },
  to: { line: number; ch: number },
): [number, number] | null {
  if (from.line === to.line && from.ch === to.ch) return null;
  const last = to.ch === 0 && to.line > from.line ? to.line - 1 : to.line;
  return [from.line, last];
}
