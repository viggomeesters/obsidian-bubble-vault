// What the task cockpit and the cockpit view read from the vault: tasks,
// events and their owning wikis, from the metadata cache and the core. Reads
// only; both views draw from the same lists.
import { TFile, TFolder, type App } from "obsidian";
import { type InboxKind, inboxKind } from "./finderlogic.ts";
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
	// Runs for every note of the vault on each redraw, so without splitting the path.
	const { path } = file;
	const at = path.lastIndexOf("/");
	if (at < 0) return false;
	const name = path.slice(at + 1).replace(/\.md$/, "");
	if (!/^\d{8}-/.test(name)) return false;
	return path.slice(path.lastIndexOf("/", at - 1) + 1, at) === name;
}

/** A folder note (`x/x.md`), so perhaps a wiki or an event: its title shows in the lists. */
export function isFolderNote(path: string): boolean {
	const [name = "", parent] = path.split("/").reverse();
	return parent !== undefined && name === `${parent}.md`;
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
 * The event packages with their frontmatter and whether each waits to be
 * processed. An open task is left to the Tasks side; a closed one whose
 * outcome is not in the wiki yet counts as an event.
 */
function packages(
	app: App,
	toml: string,
	info: ProfileInfo,
	scope: string,
): { file: TFile; fm: Record<string, unknown>; pending: boolean }[] {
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
		return [];
	}
	return notes.map(([file, fm], i) => ({ file, fm, pending: pending[i] ?? false }));
}

/** The paths of the events that wait to be processed. */
export function pendingPaths(app: App, toml: string, info: ProfileInfo, scope: string): Set<string> {
	return new Set(
		packages(app, toml, info, scope)
			.filter((n) => n.pending)
			.map((n) => n.file.path),
	);
}

/**
 * The event packages and whether each waits to be processed (`notes`), and
 * the waiting ones that have an owning wiki (`pending`); the inbox has its
 * own round.
 */
export function gatherEvents(
	app: App,
	toml: string,
	info: ProfileInfo,
	scope: string,
): { pending: CockpitEvent[]; notes: EventCount[] } {
	const notes = packages(app, toml, info, scope);
	const waiting = notes.filter((n) => n.pending);
	const owners = core.captureOwners(
		toml,
		waiting.map((n) => n.file.path),
	);
	const out: CockpitEvent[] = [];
	waiting.forEach(({ file, fm }, i) => {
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
		notes: notes.map((n) => ({ path: n.file.path, pending: n.pending })),
	};
}

/** One item directly in the inbox. */
export interface InboxItem {
	title: string;
	/** The note to open, or null for a package without its folder note. */
	file: TFile | null;
	folder: TFolder | null;
	kind: InboxKind;
	/** YYYY-MM-DD for the order, "" when undated. */
	date: string;
	/** The package folder or note path, for the order. */
	path: string;
}

/**
 * The inbox the way `bvault inbox list` reads it (core `inbox::list`): every
 * package folder and loose note directly under the inbox folder, without the
 * inbox's own folder note and hidden names.
 */
export function inboxItems(app: App, inbox: string): InboxItem[] {
	const folder = app.vault.getFolderByPath(inbox);
	if (!folder) return [];
	const own = `${folder.path}/${folder.name}.md`;
	const out: InboxItem[] = [];
	for (const child of folder.children) {
		if (child.name.startsWith(".")) continue;
		if (child instanceof TFolder) {
			const main = app.vault.getFileByPath(`${child.path}/${child.name}.md`);
			const files: string[] = [];
			const walk = (f: TFolder) => {
				for (const c of f.children) {
					if (c.name.startsWith(".")) continue;
					if (c instanceof TFolder) walk(c);
					else files.push(c.name);
				}
			};
			walk(child);
			const fm = frontmatter(app, main);
			out.push({
				title: main ? noteTitle(app.metadataCache.getFileCache(main), child.name) : child.name,
				file: main ?? firstNote(child),
				folder: child,
				kind: inboxKind(child.name, fm, files),
				date: itemDate(child.name, fm),
				path: child.path,
			});
		} else if (child instanceof TFile && child.extension === "md" && child.path !== own) {
			out.push({
				title: noteTitle(app.metadataCache.getFileCache(child), child.basename),
				file: child,
				folder: null,
				kind: inboxKind(child.basename, frontmatter(app, child), []),
				date: itemDate(child.basename, frontmatter(app, child)),
				path: child.path,
			});
		}
	}
	// Newest first, like the events: `created`, else the date in the name; undated last.
	return out.sort(
		(a, b) =>
			Number(!a.date) - Number(!b.date) ||
			b.date.localeCompare(a.date) ||
			b.path.localeCompare(a.path),
	);
}

/** `created`, else the YYYYMMDD prefix of the name, as YYYY-MM-DD; "" when neither. */
function itemDate(name: string, fm: Record<string, unknown>): string {
	const created = dayOf(fm.created);
	if (created) return created;
	const m = /^(\d{4})(\d{2})(\d{2})/.exec(name);
	return m ? `${m[1]}-${m[2]}-${m[3]}` : "";
}

function firstNote(folder: TFolder): TFile | null {
	for (const c of folder.children) if (c instanceof TFile && c.extension === "md") return c;
	return null;
}

/** A note's frontmatter from the metadata cache; {} for none. */
export function frontmatter(app: App, file: TFile | null): Record<string, unknown> {
	const fm: unknown = file ? app.metadataCache.getFileCache(file)?.frontmatter : null;
	return fm && typeof fm === "object" ? (fm as Record<string, unknown>) : {};
}
