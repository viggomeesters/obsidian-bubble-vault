// What the task cockpit and the cockpit view read from the vault: tasks,
// events and their owning wikis, from the metadata cache and the core. Reads
// only; both views draw from the same lists.
import { TFile, type App } from "obsidian";
import { core, type ProfileInfo } from "./core.ts";
import { logError } from "./log.ts";
import { dayOf } from "./taskdates.ts";
import { noteTitle } from "./taskviews.ts";
import type { TaskRef } from "./taskactions.ts";

/** A note's frontmatter says it is a task (`type: task`, any case), as the core reads it. */
export function isTask(fm: unknown): boolean {
	if (!fm || typeof fm !== "object") return false;
	const type: unknown = (fm as Record<string, unknown>).type;
	return typeof type === "string" && type.trim().toLowerCase() === "task";
}

/**
 * An event package note: `YYYYMMDD-…/YYYYMMDD-….md`. A cheap first filter;
 * the core decides whether it is an event that waits to be processed.
 */
export function isEventPackage(file: { path: string }): boolean {
	const parts = file.path.split("/");
	const name = parts.pop()?.replace(/\.md$/, "") ?? "";
	return /^\d{8}-/.test(name) && parts.pop() === name;
}

/** An event that waits to be processed into its wiki. */
export interface CockpitEvent {
	file: TFile;
	title: string;
	/** YYYY-MM-DD from `event_date` or the name. */
	day: string;
	/** Processed once, changed since. */
	changed: boolean;
	/** The owning wiki note. */
	owner: string;
	dossier: string;
}

/** One task as the cockpit shows it. */
export interface CockpitTask extends TaskRef {
	changed: number;
}

/** A task or event for the counts per dossier. */
export interface TaskCount {
	path: string;
	closed: boolean;
}

export interface EventCount {
	path: string;
	pending: boolean;
}

/** The title of a wiki note, or the slug of its folder when it is gone. */
export function ownerTitle(app: App, owner: string | null): string {
	if (!owner) return "";
	const slug = owner.replace(/\.md$/, "").split("/").pop() ?? "";
	const file = app.vault.getFileByPath(owner);
	return file ? noteTitle(app.metadataCache.getFileCache(file), slug) : slug;
}

/** The YYYY-MM-DD day of an event: `event_date`, else its name. */
export function eventDay(file: TFile, fm: Record<string, unknown>): string {
	return (
		dayOf(fm.event_date) ||
		`${file.basename.slice(0, 4)}-${file.basename.slice(4, 6)}-${file.basename.slice(6, 8)}`
	);
}

/**
 * Every task that is not hidden: the open ones, and the closed ones with the
 * most recently changed first. Owners are not set; the caller asks the core
 * for the ones it shows.
 */
export function gatherTasks(
	app: App,
	toml: string,
	info: ProfileInfo,
	scope: string,
): { open: CockpitTask[]; closed: CockpitTask[]; all: TaskCount[] } {
	const notes: [TFile, Record<string, unknown>][] = [];
	for (const file of app.vault.getMarkdownFiles()) {
		const fm: unknown = app.metadataCache.getFileCache(file)?.frontmatter;
		if (!isTask(fm)) continue;
		notes.push([file, fm as Record<string, unknown>]);
	}
	let hidden: boolean[];
	try {
		hidden = core.taskHidden(
			toml,
			notes.map(([f, fm]) => [f.path, fm]),
		);
	} catch (error) {
		// One bad value must not hide the cockpit; the log keeps the cause.
		void logError(scope, error);
		hidden = notes.map(() => false);
	}
	const states = info.taskStates;
	const open: CockpitTask[] = [];
	const closed: CockpitTask[] = [];
	const all: TaskCount[] = [];
	notes.forEach(([file, fm], i) => {
		if (hidden[i]) return;
		const raw = fm[info.taskField];
		const status = typeof raw === "string" ? raw.trim() : "";
		const state = states.find((s) => s.label === status || s.id === status) ?? null;
		const task: CockpitTask = {
			file,
			title: noteTitle(app.metadataCache.getFileCache(file), file.basename),
			status,
			state: state?.id ?? null,
			closed: state?.closed ?? false,
			plan: dayOf(fm[info.planField]),
			deadline: dayOf(fm[info.deadlineField]),
			owner: null,
			dossier: "",
			changed: file.stat.mtime,
		};
		(task.closed ? closed : open).push(task);
		all.push({ path: file.path, closed: task.closed });
	});
	closed.sort((a, b) => b.changed - a.changed);
	return { open, closed, all };
}

/**
 * The event packages and whether each waits to be processed (`notes`), and
 * the waiting ones that have an owning wiki (`pending`); the inbox has its
 * own round. An open task is left to the Tasks side; a closed one whose
 * outcome is not in the wiki yet counts as an event.
 */
export function gatherEvents(
	app: App,
	toml: string,
	info: ProfileInfo,
	scope: string,
): { pending: CockpitEvent[]; notes: EventCount[] } {
	const closed = new Set(info.taskStates.filter((s) => s.closed).flatMap((s) => [s.id, s.label]));
	const notes: [TFile, Record<string, unknown>][] = [];
	for (const file of app.vault.getMarkdownFiles()) {
		if (!isEventPackage(file)) continue;
		const fm: unknown = app.metadataCache.getFileCache(file)?.frontmatter;
		if (isTask(fm)) {
			const status: unknown = (fm as Record<string, unknown>)[info.taskField];
			if (!(typeof status === "string" && closed.has(status.trim()))) continue;
		}
		notes.push([file, fm && typeof fm === "object" ? (fm as Record<string, unknown>) : {}]);
	}
	let pending: boolean[];
	try {
		pending = core.pendingEvents(
			toml,
			notes.map(([f, fm]) => [f.path, fm]),
		);
	} catch (error) {
		void logError(scope, error);
		return { pending: [], notes: [] };
	}
	const waiting = notes.filter((_, i) => pending[i]);
	const owners = core.captureOwners(
		toml,
		waiting.map(([f]) => f.path),
	);
	const out: CockpitEvent[] = [];
	waiting.forEach(([file, fm], i) => {
		const owner = owners[i];
		if (!owner) return;
		const status = typeof fm.wiki_status === "string" ? fm.wiki_status.trim() : "";
		out.push({
			file,
			title: noteTitle(app.metadataCache.getFileCache(file), file.basename),
			day: eventDay(file, fm),
			changed: status === "processed",
			owner,
			dossier: ownerTitle(app, owner),
		});
	});
	return {
		pending: out,
		notes: notes.map(([file], i) => ({ path: file.path, pending: pending[i] ?? false })),
	};
}
