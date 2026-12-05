// The action log: one JSON line per action, Fix result or error in
// `.bubble-vault/log.jsonl`, so `bvault log` (or an agent) can read what
// happened. Only paths, ids and messages; never note text.

export const LOG_PATH = ".bubble-vault/log.jsonl";
export const LOG_OLD = ".bubble-vault/log.1.jsonl";
/** Past this size the log moves to `log.1.jsonl` and a new one starts. */
export const LOG_MAX = 1_000_000;

export interface LogEntry {
	action: string;
	path?: string;
	result?: string;
	messages?: string[];
	error?: string;
	stack?: string;
}

/** The part of Obsidian's DataAdapter the log needs. */
export interface LogAdapter {
	exists(path: string): Promise<boolean>;
	stat(path: string): Promise<{ size: number } | null>;
	append(path: string, data: string): Promise<void>;
	write(path: string, data: string): Promise<void>;
	remove(path: string): Promise<void>;
	rename(from: string, to: string): Promise<void>;
	mkdir(path: string): Promise<void>;
}

/** One log line: the time first, empty fields left out, a closing newline. */
export function logLine(entry: LogEntry, at: Date): string {
	const line: Record<string, unknown> = { at: at.toISOString() };
	for (const [key, value] of Object.entries(entry)) {
		if (value === undefined || (Array.isArray(value) && value.length === 0))
			continue;
		line[key] = value;
	}
	return `${JSON.stringify(line)}\n`;
}

/** The log fields of an error: its message and, when there is one, the stack. */
export function errorFields(error: unknown): Pick<LogEntry, "error" | "stack"> {
	if (error instanceof Error)
		return { error: error.message, stack: error.stack };
	return { error: String(error) };
}

let adapter: LogAdapter | null = null;
let queue: Promise<void> = Promise.resolve();

/** Start logging to the vault of this adapter; `null` stops it. */
export function startLog(next: LogAdapter | null): void {
	adapter = next;
}

/**
 * Append an entry. Writes run one after another; a failing write is reported
 * in the console and never reaches the action that logged.
 */
export function log(entry: LogEntry): Promise<void> {
	const target = adapter;
	if (!target) return queue;
	const line = logLine(entry, new Date());
	queue = queue
		.then(() => write(target, line))
		.catch((error) => {
			console.error("Bubble Vault: could not write the log", error);
		});
	return queue;
}

/** Log an error of an action, with its stack. */
export function logError(
	action: string,
	error: unknown,
	path?: string,
): Promise<void> {
	return log({ action, path, ...errorFields(error) });
}

async function write(target: LogAdapter, line: string): Promise<void> {
	const dir = LOG_PATH.slice(0, LOG_PATH.lastIndexOf("/"));
	if (!(await target.exists(dir))) await target.mkdir(dir);
	if (!(await target.exists(LOG_PATH))) {
		await target.write(LOG_PATH, line);
		return;
	}
	const size = (await target.stat(LOG_PATH))?.size ?? 0;
	if (size + new TextEncoder().encode(line).length > LOG_MAX) {
		if (await target.exists(LOG_OLD)) await target.remove(LOG_OLD);
		await target.rename(LOG_PATH, LOG_OLD);
		await target.write(LOG_PATH, line);
		return;
	}
	await target.append(LOG_PATH, line);
}
