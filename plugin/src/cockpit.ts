// The task cockpit: every open task of the vault, or of one dossier, as tiles,
// sections and rows with buttons. It reads the metadata cache and writes only
// through the plugin's task actions, so each change goes through the core and
// is logged as a bubble, exactly like the commands and `bvault task`.
import {
	Component,
	ItemView,
	MarkdownRenderer,
	Menu,
	Modal,
	Notice,
	Setting,
	TFile,
	debounce,
	setIcon,
	setTooltip,
	type App,
	type ViewStateResult,
	type WorkspaceLeaf,
} from "obsidian";
import { core, type ProfileInfo, type Shift } from "./core.ts";
import {
	FOCUS,
	TODAY,
	VIEWS,
	type CockpitItem,
	type Focus,
	type DossierSort,
	type Roles,
	type View,
	addDays,
	briefOf,
	type Brief,
	byDate,
	byDossier,
	calendarDay,
	calendarDays,
	dossierRows,
	focusOf,
	groupBy,
	needsLook,
	planPassed,
	SORTS,
	sortDossiers,
} from "./cockpitlogic.ts";
import { vaultBase } from "./checker.ts";
import { pasteShots, type Shots } from "./shots.ts";
import { submitOnEnter } from "./keys.ts";
import { logError } from "./log.ts";
import { dayOf } from "./taskdates.ts";
import { noteTitle, shortDate, todayText } from "./taskviews.ts";
import type BubbleVaultPlugin from "./main.ts";

export const COCKPIT_VIEW = "bubble-vault-cockpit";

/** Closed tasks shown under Recently closed. */
const RECENT = 10;

type Area = "tasks" | "events" | "dossiers";
type Span = "week" | "month";

/** What the cockpit remembers across reloads. */
export interface CockpitState {
	area: Area;
	view: View;
	span: Span;
	/** The order of the dossiers in Tasks ▸ Dossier and in Events. */
	sort: DossierSort;
}

const AREAS: Area[] = ["tasks", "events", "dossiers"];

const AREA_ICON: Record<Area, string> = {
	tasks: "list-checks",
	events: "inbox",
	dossiers: "folder-open",
};

const VIEW_ICON: Record<View, string> = {
	today: "sun",
	focus: "target",
	status: "circle-dot",
	dossier: "folder",
	calendar: "calendar-days",
};

/** Calendar chips per month cell before "+n more". */
const MONTH_CHIPS = 3;

const TEXT = {
	en: {
		title: "Cockpit",
		areas: { tasks: "Tasks", events: "Events", dossiers: "Dossiers" } satisfies Record<Area, string>,
		areaHints: {
			tasks: "Open tasks",
			events: "Events not yet processed into their wiki",
			dossiers: "Dossiers with open tasks or unprocessed events",
		} satisfies Record<Area, string>,
		eventsEmpty: "Every event is processed into its wiki.",
		eventsHint: "Events not yet processed into their dossier's wiki.",
		sort: "Sort dossiers",
		sorts: {
			name: "Name A–Z",
			"name-desc": "Name Z–A",
			count: (items: string) => `Most ${items}`,
			"count-asc": (items: string) => `Fewest ${items}`,
			date: "Earliest date",
		} satisfies Record<DossierSort, string | ((items: string) => string)>,
		sortTasks: "tasks",
		sortEvents: "events",
		aiPrompt: "Copy the AI prompt to process these events",
		taskPrompt: "Copy the AI prompt to pick up this task; plan today when overdue or undated",
		taskPromptStart: "Copy the AI prompt and start this task; plan today when overdue or undated",
		taskPromptClosed: "Copy the AI prompt for this task",
		taskPromptCopied: "Prompt copied",
		taskPromptStarted: "Prompt copied, in progress",
		taskPromptToday: "Prompt copied, planned today",
		taskPromptReason: "Picked up with AI.",
		groupPrompt: "Copy the AI prompt to pick up all tasks of this group; plan today when overdue",
		groupPromptCopied: (n: number, moved: number) =>
			`Prompt copied (${n} ${n === 1 ? "task" : "tasks"})${moved ? `, ${moved} planned today` : ""}`,
		openWiki: "Open the wiki",
		changedAfter: "Changed after processing",
		newTask: "New task",
		focus: {
			overdue: "Overdue",
			today: "Today",
			week: "Next 7 days",
			waiting: "Waiting on",
			unplanned: "No plan date",
			later: "Later",
			backlog: "Backlog",
		} satisfies Record<Focus, string>,
		views: {
			today: "Today",
			focus: "Focus",
			status: "Status",
			dossier: "Dossier",
			calendar: "Calendar",
		} satisfies Record<View, string>,
		emptyToday: "Nothing overdue or planned for today.",
		week: "Week",
		month: "Month",
		previous: "Previous",
		following: "Next",
		goToday: "Back to today",
		noDate: "No date",
		noDateHint: "Drag a task onto a day to plan it.",
		moreOn: (n: number) => `+${n} more`,
		planFor: (day: string) => `Plan for ${day}`,
		late: "Overdue: its date has passed",
		dossiersEmpty: "No dossier has open tasks or unprocessed events.",
		showAll: "Show all dossiers",
		filter: "Filter dossiers…",
		tasksOf: "Open tasks / all tasks",
		eventsOf: "Unprocessed events / all events",
		newNote: "New note in this dossier",
		newTaskIn: "New task in this dossier",
		recent: "Recently closed",
		inbox: "Inbox",
		other: "Other status",
		empty: "No open tasks.",
		look: "Look again",
		done: "Done",
		reopen: "Reopen",
		start: "Start: in progress, plan today when undated",
		planToday: "Plan for today",
		planMenu: "Plan…",
		planDays: (n: number, workdays: boolean) =>
			`Plan +${n} ${workdays ? "workday" : "day"}${n === 1 ? "" : "s"}`,
		planWeekend: "Plan for the weekend",
		planWeek: "Plan +1 week",
		wait: "Wait: set to waiting and plan later",
		more: "More actions",
		menuStatus: "Status",
		menuMonday: "Plan for next Monday",
		menuPlan: "Pick a plan date…",
		menuClearPlan: "Clear plan date",
		menuDeadline: "Set a deadline…",
		menuAssign: "Assign to a dossier…",
		menuMove: "Move to another dossier…",
		menuDetails: "Show details",
		menuHideDetails: "Hide details",
		lastUpdate: "Last update",
		assignment: "Assignment",
		noDetails: "This note has no bubbles yet.",
		menuOpen: "Open in a new tab",
		plan: "Plan date",
		deadline: "Deadline",
		modalTitle: "New task",
		modalName: "Task",
		modalNameHint: "What needs doing?",
		modalDossier: "Dossier",
		modalDossierHint: "Empty: the inbox",
		modalPlan: "Plan date",
		modalCreate: "Create",
		modalCancel: "Cancel",
		reasonHint: "Why? Required. You can paste a screenshot here.",
		reasonImageFailed: "Bubble Vault: a screenshot could not be saved; nothing changed.",
		reasonSave: "Save",
		saved: (action: string, task: string) => `✓ ${action}: ${task}`,
		reasonRemove: "Remove screenshot",
		unknownDossier: (name: string) => `No dossier named "${name}".`,
		locale: "en-GB",
	},
} as const;

/** The cockpit is always in English, whatever the profile locale. */
type Text = (typeof TEXT)["en"];

/** A note's frontmatter says it is a task (`type: task`, any case), as the core reads it. */
function isTask(fm: unknown): boolean {
	if (!fm || typeof fm !== "object") return false;
	const type: unknown = (fm as Record<string, unknown>).type;
	return typeof type === "string" && type.trim().toLowerCase() === "task";
}

/**
 * An event package note: `YYYYMMDD-…/YYYYMMDD-….md`. A cheap first filter;
 * the core decides whether it is an event that waits to be processed.
 */
function isEventPackage(file: { path: string }): boolean {
	const parts = file.path.split("/");
	const name = parts.pop()?.replace(/\.md$/, "") ?? "";
	return /^\d{8}-/.test(name) && parts.pop() === name;
}

/** A date the reason popup also asks for. */
interface DateAsk {
	label: string;
	/** YYYY-MM-DD shown first. */
	current: string;
}

/** What the reason popup returns: the reason with screenshot embeds, and the date. */
interface Answer {
	reason: string;
	date: string;
}

/** An event that waits to be processed into its wiki. */
interface CockpitEvent {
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
interface CockpitTask extends CockpitItem {
	file: TFile;
	status: string;
	/** The owning wiki note, or null in the inbox. */
	owner: string | null;
	changed: number;
}

/** Run an action with its element marked busy. */
type Busy = (run: () => Promise<unknown>) => void;

/** An action that first asks why (and a date when `date` is set). */
type Why = (
	title: string,
	run: (reason: string, date: string) => Promise<unknown>,
	date?: DateAsk,
) => () => void;

/** Midnight UTC of a YYYY-MM-DD day, for formatting. */
function utc(day: string): Date {
	return new Date(`${day}T00:00:00Z`);
}

/** The same day `n` months on, clamped to the month's last day. */
function shiftMonth(day: string, n: number): string {
	const d = utc(`${day.slice(0, 7)}-01`);
	d.setUTCMonth(d.getUTCMonth() + n);
	const last = new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + 1, 0)).getUTCDate();
	d.setUTCDate(Math.min(Number(day.slice(8)), last));
	return d.toISOString().slice(0, 10);
}

/** "7 – 13 Dec 2026" for a week, "December 2026" for a month. */
function period(days: string[], anchor: string, span: "week" | "month", locale: string): string {
	if (span === "month")
		return new Intl.DateTimeFormat(locale, { month: "long", year: "numeric", timeZone: "UTC" }).format(utc(anchor));
	const f = new Intl.DateTimeFormat(locale, { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
	return `${f.format(utc(days[0] ?? anchor))} – ${f.format(utc(days.at(-1) ?? anchor))}`;
}

/** A task or event for the counts of the Dossiers area. */
interface TaskCount {
	path: string;
	closed: boolean;
}

interface EventCount {
	path: string;
	pending: boolean;
}

/** The state ids the buttons set; null when the profile has no such state. */
interface Targets {
	done: string | null;
	start: string | null;
	reopen: string | null;
	canWait: boolean;
}

/** A dossier a new task can go in. */
export interface Dossier {
	title: string;
	/** The wiki note. */
	path: string;
}

/** The cockpit in an element: the open tasks and the unprocessed events of the vault. */
class Cockpit {
	private view: View = "focus";
	private span: Span = "week";
	/** The order of the dossiers; by name, so a dossier keeps its place as tasks close. */
	private sort: DossierSort = "name";
	/** A day in the week or month the calendar shows; "" = today. */
	private anchor = "";
	/** Dossiers: every wiki instead of the active ones, and the filter text. */
	private all = false;
	private filter = "";
	/** Section keys the user folded, kept across renders. */
	private folded = new Set<string>(["later", "backlog", "recent"]);
	private readonly refresh = debounce(() => void this.render(), 250, true);
	private stopped = false;
	private area: Area = "tasks";
	/** The task paths of the last render, to skip changes that do not matter. */
	private shown = new Set<string>();
	/** The day of the last render, to redraw after midnight. */
	private day = "";
	/** The task rows the user opened for their details, by path. */
	private opened = new Set<string>();
	/** What the opened notes say, read for this render. */
	private briefs = new Map<string, Brief>();
	/** Owns what the last render drew from Markdown. */
	private drawn: Component | null = null;
	/** Counts renders, so a slow one does not finish over a newer one. */
	private runs = 0;

	constructor(
		private readonly plugin: BubbleVaultPlugin,
		private readonly root: HTMLElement,
		/** Called when the area, view, span or sort changes, so the leaf keeps it. */
		private readonly remember: () => void = () => {},
	) {}

	get app(): App {
		return this.plugin.app;
	}

	get state(): CockpitState {
		return { area: this.area, view: this.view, span: this.span, sort: this.sort };
	}

	set state(state: Partial<CockpitState>) {
		if (state.area && AREAS.includes(state.area)) this.area = state.area;
		if (state.view && VIEWS.includes(state.view)) this.view = state.view;
		if (state.span === "week" || state.span === "month") this.span = state.span;
		if (state.sort && SORTS.includes(state.sort)) this.sort = state.sort;
	}

	/** Change what is shown, remember it and draw again. */
	private go(change: () => void): void {
		change();
		this.remember();
		void this.render();
	}

	/** Render now and again after every change to a note. */
	start(register: (unhook: () => void) => void): void {
		const cache = this.app.metadataCache;
		const vault = this.app.vault;
		// Only a task, an event, or a note that was one at the last render, changes the cockpit.
		const changed = cache.on("changed", (file, _data, meta) => {
			if (this.shown.has(file.path) || isTask(meta.frontmatter) || isEventPackage(file))
				this.refresh();
		});
		const deleted = vault.on("delete", (file) => {
			this.opened.delete(file.path);
			if (this.shown.has(file.path) || isEventPackage(file)) this.refresh();
		});
		const renamed = vault.on("rename", (file, old) => {
			// A moved or renamed task keeps its row open.
			if (this.opened.delete(old)) this.opened.add(file.path);
			if (
				this.shown.has(old) ||
				(file instanceof TFile &&
					(isEventPackage(file) || isTask(cache.getFileCache(file)?.frontmatter)))
			)
				this.refresh();
		});
		const timer = window.setInterval(() => {
			if (this.day && this.day !== todayText()) this.refresh();
		}, 60_000);
		register(() => {
			cache.offref(changed);
			vault.offref(deleted);
			vault.offref(renamed);
			window.clearInterval(timer);
		});
		void this.render();
	}

	stop(): void {
		this.stopped = true;
		this.refresh.cancel();
		this.drawn?.unload();
		this.drawn = null;
	}

	async render(): Promise<void> {
		if (this.stopped) return;
		const profile = await this.plugin.profile();
		if (!profile || this.stopped) return;
		const info = profile.info;
		const text = TEXT.en;
		const { open, closed, all } = this.collect(profile.toml, info);
		const { pending, notes } = this.events(profile.toml, info);
		// Only the rows the user opened are read.
		const run = ++this.runs;
		const briefs = new Map<string, Brief>();
		if (this.opened.size && this.area === "tasks" && this.view !== "calendar") {
			await Promise.all(
				[...open, ...closed]
					.filter((t) => this.opened.has(t.file.path))
					.map(async (t) => {
						try {
							const note = await this.app.vault.cachedRead(t.file);
							briefs.set(t.file.path, briefOf(note, info.heading, info.messageCallout));
						} catch (error) {
							// A note that cannot be read shows no details: its row is closed.
							this.opened.delete(t.file.path);
							void logError("tasks.cockpit", error, t.file.path);
						}
					}),
			);
			if (this.stopped || run !== this.runs) return;
		}
		this.briefs = briefs;
		const today = todayText();
		this.day = today;
		this.shown = new Set([...open, ...closed, ...pending].map((t) => t.file.path));
		const roles: Roles = {
			waiting: info.waitingState,
			backlog: info.taskStates.find((s) => s.id === "backlog")?.id ?? "",
		};
		const targets = this.targets(info);
		// Only owners the Dossiers area lists as rows count for its pill.
		const wikis = new Set(this.plugin.wikis(profile.toml).map((w) => w.path));
		const active = new Set(
			[...open.map((t) => t.owner), ...pending.map((e) => e.owner)].filter(
				(o): o is string => !!o && wikis.has(o),
			),
		);

		// Keep the reader's place: a button press re-renders the whole cockpit.
		const scroller = this.root.closest(
			".view-content, .markdown-preview-view, .cm-scroller",
		);
		const top = scroller?.scrollTop ?? 0;
		// A redraw while typing in the dossier filter keeps the caret there.
		const typing = this.root.querySelector<HTMLInputElement>(".bv-ck-filter");
		const caret =
			typing && typing === typing.ownerDocument.activeElement ? typing.selectionStart : null;
		this.drawn?.unload();
		const drawn = new Component();
		drawn.load();
		this.drawn = drawn;
		const drawing: Promise<void>[] = [];
		this.root.empty();
		this.root.addClass("bv-cockpit");
		this.root.toggleClass("is-wide", this.area === "tasks" && this.view === "calendar");

		this.head(text, profile.toml);
		this.areas(text, { tasks: open.length, events: pending.length, dossiers: active.size });
		if (this.area === "events") {
			this.drawEvents(text, pending);
		} else if (this.area === "dossiers") {
			this.drawDossiers(text, profile.toml, all, notes);
		} else {
			this.views(text);
			if (this.view === "calendar") {
				this.drawCalendar(text, open, today, roles);
			} else {
				const shown =
					this.view === "today"
						? open.filter((t) => TODAY.includes(focusOf(t, today, roles)))
						: open;
				if (!shown.length)
					this.root.createDiv({
						cls: "bv-ck-empty",
						text: this.view === "today" ? text.emptyToday : text.empty,
					});
				for (const g of this.groups(shown, info, text, today, roles)) {
					const section = this.section(g.id, g.title, g.items.length, g.tone, true);
					this.groupPrompt(section.head, g.items, text);
					for (const t of g.items)
						this.row(section.body, t, text, today, roles, targets, drawing);
				}
				if (closed.length && this.view !== "today") {
					const section = this.section("recent", text.recent, closed.length, "closed", true);
					for (const t of closed)
						this.row(section.body, t, text, today, roles, targets, drawing);
				}
			}
		}
		if (caret !== null) {
			const filter = this.root.querySelector<HTMLInputElement>(".bv-ck-filter");
			filter?.focus();
			filter?.setSelectionRange(caret, caret);
		}
		if (scroller) scroller.scrollTop = top;
		// The details grow their rows once they are drawn: set the place again.
		if (scroller && drawing.length)
			void Promise.all(drawing).then(() => {
				if (!this.stopped && run === this.runs) scroller.scrollTop = top;
			});
	}

	/**
	 * The open tasks, the most recently changed closed ones, and every task
	 * that is not hidden (for the counts of the Dossiers area).
	 */
	private collect(
		toml: string,
		info: ProfileInfo,
	): { open: CockpitTask[]; closed: CockpitTask[]; all: TaskCount[] } {
		const notes: [TFile, Record<string, unknown>][] = [];
		for (const file of this.app.vault.getMarkdownFiles()) {
			const fm: unknown =
				this.app.metadataCache.getFileCache(file)?.frontmatter;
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
			void logError("tasks.cockpit", error);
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
			const state =
				states.find((s) => s.label === status || s.id === status) ?? null;
			const task: CockpitTask = {
				file,
				title: noteTitle(
					this.app.metadataCache.getFileCache(file),
					file.basename,
				),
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
		const recent = closed.slice(0, RECENT);
		const shown = [...open, ...recent];
		const owners = core.captureOwners(
			toml,
			shown.map((t) => t.file.path),
		);
		shown.forEach((t, i) => {
			t.owner = owners[i] ?? null;
			t.dossier = this.ownerTitle(t.owner);
		});
		return { open, closed: recent, all };
	}

	/**
	 * The events that wait to be processed, with an owning wiki; the inbox
	 * has its own round. An open task is left to the Tasks side; a closed one
	 * whose outcome is not in the wiki yet is listed.
	 */
	private events(
		toml: string,
		info: ProfileInfo,
	): { pending: CockpitEvent[]; notes: EventCount[] } {
		const closed = new Set(
			info.taskStates.filter((s) => s.closed).flatMap((s) => [s.id, s.label]),
		);
		const notes: [TFile, Record<string, unknown>][] = [];
		for (const file of this.app.vault.getMarkdownFiles()) {
			if (!isEventPackage(file)) continue;
			const fm: unknown = this.app.metadataCache.getFileCache(file)?.frontmatter;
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
			void logError("tasks.cockpit", error);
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
				title: noteTitle(this.app.metadataCache.getFileCache(file), file.basename),
				day:
					dayOf(fm.event_date) ||
					`${file.basename.slice(0, 4)}-${file.basename.slice(4, 6)}-${file.basename.slice(6, 8)}`,
				changed: status === "processed",
				owner,
				dossier: this.ownerTitle(owner),
			});
		});
		return {
			pending: out,
			notes: notes.map(([file], i) => ({ path: file.path, pending: pending[i] ?? false })),
		};
	}

	/** The areas as pills with an icon and a count, as in Marquee. */
	private areas(text: Text, counts: Record<Area, number>): void {
		const bar = this.root.createDiv({
			cls: "bv-ck-areas",
			attr: { role: "tablist", "aria-label": "Area" },
		});
		for (const area of AREAS) {
			const active = this.area === area;
			const b = bar.createEl("button", {
				cls: "bv-ck-area",
				attr: { role: "tab", "aria-selected": String(active), type: "button" },
			});
			b.toggleClass("is-active", active);
			setIcon(b.createSpan({ cls: "bv-ck-area-icon" }), AREA_ICON[area]);
			b.createSpan({ text: text.areas[area] });
			b.createSpan({ cls: "bv-ck-count", text: String(counts[area]) });
			setTooltip(b, text.areaHints[area]);
			b.addEventListener("click", () => this.go(() => (this.area = area)));
		}
	}

	/** The views of the Tasks area as a segmented switch. */
	private views(text: Text): void {
		const line = this.root.createDiv({ cls: "bv-ck-viewline" });
		const bar = line.createDiv({
			cls: "bv-ck-views",
			attr: { role: "group", "aria-label": "View" },
		});
		for (const view of VIEWS) {
			const active = this.view === view;
			const b = bar.createEl("button", {
				cls: "bv-ck-view",
				attr: { "aria-pressed": String(active), type: "button" },
			});
			b.toggleClass("is-active", active);
			setIcon(b.createSpan(), VIEW_ICON[view]);
			b.createSpan({ text: text.views[view] });
			b.addEventListener("click", () => this.go(() => (this.view = view)));
		}
		if (this.view === "dossier") this.sorter(line, text, text.sortTasks);
	}

	/** The menu that picks the order of the dossiers; `items` names what a dossier holds. */
	private sorter(parent: HTMLElement, text: Text, items: string): void {
		const label = parent.createEl("label", { cls: "bv-ck-sort" });
		setIcon(label.createSpan({ cls: "bv-ck-sort-icon" }), "arrow-up-down");
		const select = label.createEl("select", {
			cls: "dropdown",
			attr: { "aria-label": text.sort },
		});
		setTooltip(label, text.sort);
		for (const sort of SORTS) {
			const name = text.sorts[sort];
			select.createEl("option", {
				value: sort,
				text: typeof name === "string" ? name : name(items),
			});
		}
		select.value = this.sort;
		select.addEventListener("change", () => {
			const sort = SORTS.find((s) => s === select.value);
			if (!sort) return;
			this.sort = sort;
			this.remember();
			// The redraw makes a new menu: the keyboard stays on it.
			void this.render().then(() =>
				this.root.querySelector<HTMLSelectElement>(".bv-ck-sort select")?.focus(),
			);
		});
	}

	/** Unprocessed events per dossier in the chosen order, newest event first. */
	private drawEvents(text: Text, events: CockpitEvent[]): void {
		if (!events.length) {
			this.root.createDiv({ cls: "bv-ck-empty", text: text.eventsEmpty });
			return;
		}
		const line = this.root.createDiv({ cls: "bv-ck-viewline" });
		line.createDiv({ cls: "bv-ck-hint", text: text.eventsHint });
		this.sorter(line, text, text.sortEvents);
		const groups = new Map<string, CockpitEvent[]>();
		for (const e of events) groups.set(e.owner, [...(groups.get(e.owner) ?? []), e]);
		// Sorted on the title of the dossier; two dossiers may share one.
		const titled = [...groups.values()].map((items) => ({ key: items[0].dossier, items }));
		for (const { items } of sortDossiers(titled, this.sort, (e) => e.day)) {
			const owner = items[0].owner;
			const section = this.section(`events-${owner}`, items[0].dossier, items.length, null, true);
			const tools = section.head.createDiv({ cls: "bv-ck-section-tools" });
			const tool = (icon: string, label: string, run: () => void) => {
				const b = tools.createEl("button", { cls: "bv-ck-button clickable-icon" });
				setIcon(b, icon);
				setTooltip(b, label);
				b.setAttr("aria-label", label);
				b.addEventListener("click", (e) => {
					// The head folds the section; a tool must not.
					e.stopPropagation();
					run();
				});
				b.addEventListener("keydown", (e) => e.stopPropagation());
			};
			tool("file-text", text.openWiki, () => {
				const wiki = this.app.vault.getFileByPath(owner);
				if (wiki) void this.app.workspace.getLeaf("tab").openFile(wiki);
			});
			tool("sparkles", text.aiPrompt, () => void this.plugin.aiPrompt(owner));
			items.sort((a, b) => b.day.localeCompare(a.day) || a.title.localeCompare(b.title));
			for (const e of items) {
				const row = section.body.createDiv({ cls: "bv-ck-row" });
				const main = row.createDiv({ cls: "bv-ck-main" });
				const link = main.createEl("a", { cls: "bv-ck-task", text: e.title, href: "#" });
				link.addEventListener("click", (ev) => {
					ev.preventDefault();
					void this.app.workspace.getLeaf(ev.metaKey || ev.ctrlKey).openFile(e.file);
				});
				const meta = main.createDiv({ cls: "bv-ck-meta" });
				const date = meta.createSpan({ cls: "bv-ck-date" });
				setIcon(date.createSpan({ cls: "bv-ck-date-icon" }), "calendar");
				date.createSpan({ text: shortDate(e.day, text.locale) });
				if (e.changed) meta.createSpan({ cls: "bv-ck-flag", text: text.changedAfter });
			}
		}
	}

	/**
	 * Run an action on a task with `el` marked busy; `why` first asks the
	 * reason (and a date when asked), which goes into the bubble the core
	 * writes for the change, with any pasted screenshot.
	 */
	private runner(el: HTMLElement, task: CockpitTask, text: Text): { busy: Busy; why: Why } {
		const path = task.file.path;
		const busy: Busy = (run) => {
			el.addClass("is-busy");
			void run()
				.catch((error) => logError("tasks.cockpit", error, path))
				.finally(() => el.removeClass("is-busy"));
		};
		const why: Why = (title, run, date) => () =>
			busy(async () => {
				const answer = await this.ask(text, title, task, date ?? null);
				if (!answer) return;
				// The task actions return true once the note is written; a
				// failure shows its own notice.
				if ((await run(answer.reason, answer.date)) === true)
					new Notice(text.saved(title, task.title));
			});
		return { busy, why };
	}

	/** One row per dossier with its counts and buttons. */
	private drawDossiers(
		text: Text,
		toml: string,
		tasks: TaskCount[],
		events: EventCount[],
	): void {
		const owners = core.captureOwners(toml, [
			...tasks.map((t) => t.path),
			...events.map((e) => e.path),
		]);
		const rows = dossierRows(
			this.plugin.wikis(toml),
			tasks.map((t, i) => ({ owner: owners[i] ?? null, closed: t.closed })),
			events.map((e, i) => ({ owner: owners[tasks.length + i] ?? null, pending: e.pending })),
			this.all,
		);
		const bar = this.root.createDiv({ cls: "bv-ck-toolbar" });
		const filter = bar.createEl("input", {
			cls: "bv-ck-filter",
			attr: { type: "search", placeholder: text.filter, "aria-label": text.filter },
		});
		filter.value = this.filter;
		const toggle = bar.createEl("label", { cls: "bv-ck-toggle" });
		const box = toggle.createEl("input", { attr: { type: "checkbox" } });
		box.checked = this.all;
		toggle.createSpan({ text: text.showAll });
		box.addEventListener("change", () => {
			this.all = box.checked;
			void this.render();
		});
		if (!rows.length) {
			this.root.createDiv({ cls: "bv-ck-empty", text: text.dossiersEmpty });
			return;
		}
		const list = this.root.createDiv({ cls: "bv-ck-dossiers" });
		const drawn: [HTMLElement, string][] = [];
		for (const r of rows) {
			const row = list.createDiv({ cls: "bv-ck-row bv-ck-drow" });
			drawn.push([row, r.title.toLowerCase()]);
			const main = row.createDiv({ cls: "bv-ck-main" });
			const link = main.createEl("a", { cls: "bv-ck-task", text: r.title, href: "#" });
			link.addEventListener("click", (e) => {
				e.preventDefault();
				const wiki = this.app.vault.getFileByPath(r.path);
				if (wiki) void this.app.workspace.getLeaf(e.metaKey || e.ctrlKey).openFile(wiki);
			});
			const meta = main.createDiv({ cls: "bv-ck-meta" });
			const count = (
				icon: string,
				part: number,
				whole: number,
				hint: string,
				hot: boolean,
				go: () => void,
			) => {
				const b = meta.createEl("button", { cls: "bv-ck-stat" });
				b.toggleClass("is-hot", hot);
				setIcon(b.createSpan({ cls: "bv-ck-date-icon" }), icon);
				b.createSpan({ text: `${part}/${whole}` });
				setTooltip(b, hint);
				b.addEventListener("click", () => this.go(go));
			};
			count("list-checks", r.openTasks, r.tasks, text.tasksOf, false, () => {
				this.area = "tasks";
				this.view = "dossier";
			});
			count("inbox", r.pendingEvents, r.events, text.eventsOf, r.pendingEvents > 0, () => {
				this.area = "events";
			});
			const actions = row.createDiv({ cls: "bv-ck-actions" });
			const act = (icon: string, label: string, run: () => void) => {
				const b = actions.createEl("button", { cls: "bv-ck-button clickable-icon" });
				setIcon(b, icon);
				setTooltip(b, label);
				b.setAttr("aria-label", label);
				b.addEventListener("click", run);
			};
			act("square-check", text.newTaskIn, () =>
				new NewTaskModal(
					this.app,
					text,
					this.plugin.wikis(toml),
					(name, dossier, plan) => this.plugin.createTask(name, dossier, plan),
					{ title: r.title, path: r.path },
				).open(),
			);
			act("sticky-note", text.newNote, () => void this.plugin.capture(false, undefined, r.path));
			act("bot", text.aiPrompt, () => void this.plugin.aiPrompt(r.path));
		}
		const apply = () => {
			this.filter = filter.value;
			const want = filter.value.trim().toLowerCase();
			for (const [row, title] of drawn) row.toggleClass("is-filtered", !!want && !title.includes(want));
		};
		filter.addEventListener("input", apply);
		apply();
	}

	/** Open tasks on a week or month grid; drag one onto a day to plan it. */
	private drawCalendar(
		text: Text,
		open: CockpitTask[],
		today: string,
		roles: Roles,
	): void {
		const anchor = this.anchor || today;
		const days = calendarDays(anchor, this.span);
		const byPath = new Map(open.map((t) => [t.file.path, t]));
		const onDay = new Map<string, CockpitTask[]>();
		const undated: CockpitTask[] = [];
		for (const t of [...open].sort(byDate)) {
			const day = calendarDay(t, today);
			if (!day) undated.push(t);
			else onDay.set(day, [...(onDay.get(day) ?? []), t]);
		}

		// Toolbar: back, today, forward, the period, and week or month.
		const bar = this.root.createDiv({ cls: "bv-ck-toolbar" });
		const nav = (icon: string, label: string, to: string) => {
			const b = bar.createEl("button", { cls: "bv-ck-button clickable-icon" });
			setIcon(b, icon);
			setTooltip(b, label);
			b.setAttr("aria-label", label);
			b.addEventListener("click", () => {
				this.anchor = to;
				void this.render();
			});
		};
		const step = (n: number) =>
			this.span === "week" ? addDays(anchor, 7 * n) : shiftMonth(anchor, n);
		nav("chevron-left", text.previous, step(-1));
		const now = bar.createEl("button", { cls: "bv-ck-link", text: text.goToday });
		now.addEventListener("click", () => {
			this.anchor = "";
			void this.render();
		});
		nav("chevron-right", text.following, step(1));
		bar.createSpan({ cls: "bv-ck-period", text: period(days, anchor, this.span, text.locale) });
		const spans = bar.createDiv({ cls: "bv-ck-views bv-ck-spans" });
		for (const span of ["week", "month"] as const) {
			const b = spans.createEl("button", {
				cls: "bv-ck-view",
				text: span === "week" ? text.week : text.month,
				attr: { "aria-pressed": String(this.span === span), type: "button" },
			});
			b.toggleClass("is-active", this.span === span);
			b.addEventListener("click", () => this.go(() => (this.span = span)));
		}

		const chip = (parent: HTMLElement, task: CockpitTask, day: string) => {
			const el = parent.createDiv({ cls: "bv-ck-chip", attr: { draggable: "true" } });
			const focus = focusOf(task, today, roles);
			el.addClass(`bv-ck-tone-${focus}`);
			const late = !!day && day === today && [task.plan, task.deadline].some((d) => d && d < today);
			el.toggleClass("is-late", late);
			const isDeadline = !!task.deadline && (!task.plan || task.deadline < task.plan);
			if (isDeadline) setIcon(el.createSpan({ cls: "bv-ck-chip-icon" }), "flag");
			el.createSpan({ cls: "bv-ck-chip-title", text: task.title });
			setTooltip(
				el,
				[task.title, task.dossier || text.inbox, task.status, late ? text.late : ""]
					.filter(Boolean)
					.join(" · "),
			);
			el.addEventListener("click", (e) => {
				void this.app.workspace.getLeaf(e.metaKey || e.ctrlKey).openFile(task.file);
			});
			el.addEventListener("contextmenu", (e) => {
				e.preventDefault();
				const { why, busy } = this.runner(el, task, text);
				this.menu(e, task, text, why, busy, today, "all");
			});
			el.addEventListener("dragstart", (e) => {
				e.dataTransfer?.setData("text/plain", task.file.path);
				if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
				el.addClass("is-dragging");
			});
			el.addEventListener("dragend", () => el.removeClass("is-dragging"));
		};
		// A day takes a dropped task and asks why before planning it there.
		const target = (cell: HTMLElement, day: string) => {
			cell.addEventListener("dragover", (e) => {
				e.preventDefault();
				cell.addClass("is-over");
			});
			cell.addEventListener("dragleave", (e) => {
				// Moving over a chip inside the day is not leaving it.
				if (!cell.contains(e.relatedTarget as Node | null))
					cell.removeClass("is-over");
			});
			cell.addEventListener("drop", (e) => {
				e.preventDefault();
				cell.removeClass("is-over");
				const task = byPath.get(e.dataTransfer?.getData("text/plain") ?? "");
				if (!task || task.plan === day) return;
				const { why } = this.runner(cell, task, text);
				why(text.planFor(shortDate(day, text.locale)), (r) =>
					this.plugin.taskDate("plan", day, task.file.path, r),
				)();
			});
		};

		const grid = this.root.createDiv({ cls: `bv-ck-cal is-${this.span}` });
		const month = anchor.slice(0, 7);
		const weekday = new Intl.DateTimeFormat(text.locale, { weekday: "short", timeZone: "UTC" });
		if (this.span === "month")
			for (const day of days.slice(0, 7))
				grid.createDiv({ cls: "bv-ck-cal-weekday", text: weekday.format(utc(day)) });
		for (const day of days) {
			const cell = grid.createDiv({ cls: "bv-ck-cal-day" });
			cell.toggleClass("is-today", day === today);
			cell.toggleClass("is-past", day < today);
			cell.toggleClass("is-other", this.span === "month" && day.slice(0, 7) !== month);
			const head = cell.createDiv({ cls: "bv-ck-cal-head" });
			if (this.span === "week") head.createSpan({ cls: "bv-ck-cal-name", text: weekday.format(utc(day)) });
			head.createSpan({ cls: "bv-ck-cal-num", text: String(Number(day.slice(8))) });
			const items = onDay.get(day) ?? [];
			const limit = this.span === "month" && items.length > MONTH_CHIPS + 1 ? MONTH_CHIPS : items.length;
			for (const t of items.slice(0, limit)) chip(cell, t, day);
			if (items.length > limit) {
				const more = cell.createEl("button", {
					cls: "bv-ck-link bv-ck-cal-more",
					text: text.moreOn(items.length - limit),
				});
				more.addEventListener("click", () =>
					this.go(() => {
						this.anchor = day;
						this.span = "week";
					}),
				);
			}
			target(cell, day);
		}

		const tray = this.section("calendar-undated", text.noDate, undated.length, "unplanned", true);
		if (undated.length) {
			tray.body.addClass("bv-ck-tray");
			tray.body.createDiv({ cls: "bv-ck-hint", text: text.noDateHint });
			for (const t of undated) chip(tray.body, t, "");
		}
	}

	/**
	 * The AI button of a group: copy one prompt for all its tasks, for a main
	 * agent session that starts one per task. An open task whose plan date
	 * has passed is planned for today; the status stays, the agent sets a
	 * task in progress when it starts it.
	 */
	private groupPrompt(head: HTMLElement, tasks: CockpitTask[], text: Text): void {
		const tools = head.createDiv({ cls: "bv-ck-section-tools" });
		const b = tools.createEl("button", { cls: "bv-ck-button clickable-icon" });
		setIcon(b, "bot");
		setTooltip(b, text.groupPrompt);
		b.setAttr("aria-label", text.groupPrompt);
		// The head folds the section; its button must not.
		b.addEventListener("keydown", (e) => e.stopPropagation());
		b.addEventListener("click", (e) => {
			e.stopPropagation();
			if (this.planning) return;
			void (async () => {
				const profile = await this.plugin.profile();
				if (!profile) return;
				try {
					const prompt = core.tasksPrompt(
						profile.toml,
						vaultBase(this.app) ?? "",
						tasks.map((t) => [t.file.path, t.owner ?? ""]),
						todayText(),
					);
					await navigator.clipboard.writeText(prompt);
				} catch (error) {
					void logError("tasks.cockpit", error);
					return;
				}
				// One after the other: every write is its own checked write.
				let moved = 0;
				this.planning = true;
				for (const task of tasks) {
					if (task.closed) continue;
					try {
						// The row may be stale: decide on the plan date the note has now.
						const plan = dayOf(
							core.taskInfo(profile.toml, await this.app.vault.read(task.file)).plan,
						);
						if (
							planPassed(plan, todayText()) &&
							(await this.plugin.taskDate("today", undefined, task.file.path, ""))
						)
							moved++;
					} catch (error) {
						void logError("tasks.cockpit", error, task.file.path);
					}
				}
				this.planning = false;
				new Notice(text.groupPromptCopied(tasks.length, moved));
			})();
		});
	}

	/**
	 * Copy the task's AI prompt, with absolute paths, to the clipboard. With
	 * `start`, a task not yet in that state moves to it with a bubble that
	 * says AI picked it up. An open task whose plan date has passed or is
	 * empty is planned for today.
	 */
	private async copyTaskPrompt(
		task: CockpitTask,
		text: Text,
		start: string | null,
	): Promise<void> {
		const profile = await this.plugin.profile();
		if (!profile) return;
		try {
			const prompt = core.taskPrompt(
				profile.toml,
				vaultBase(this.app) ?? "",
				task.file.path,
				task.owner ?? "",
				todayText(),
			);
			await navigator.clipboard.writeText(prompt);
			const path = task.file.path;
			const done = start
				? await this.plugin.taskStatus(start, text.taskPromptReason, path)
				: false;
			// The row may be stale: decide on the plan date the note has now.
			const plan = dayOf(
				core.taskInfo(profile.toml, await this.app.vault.read(task.file)).plan,
			);
			const moved =
				!task.closed && (!start || done) && (!plan || plan < todayText())
					? await this.plugin.taskDate("today", undefined, path, "")
					: false;
			new Notice(
				done
					? text.saved(text.taskPromptStarted, task.title)
					: moved
						? text.saved(text.taskPromptToday, task.title)
						: text.taskPromptCopied,
			);
		} catch (error) {
			void logError("tasks.cockpit", error, task.file.path);
		}
	}

	/** Ask why (and a date when `date` is set); null when cancelled. */
	private ask(
		text: Text,
		title: string,
		task: CockpitTask,
		date: DateAsk | null,
	): Promise<Answer | null> {
		return new Promise((resolve) =>
			new ReasonModal(this.app, this.plugin, text, title, task, date, resolve).open(),
		);
	}

	private ownerTitle(owner: string | null): string {
		if (!owner) return "";
		const slug = owner.replace(/\.md$/, "").split("/").pop() ?? "";
		const file = this.app.vault.getFileByPath(owner);
		return file
			? noteTitle(this.app.metadataCache.getFileCache(file), slug)
			: slug;
	}

	private targets(info: ProfileInfo): Targets {
		const has = (id: string) => info.taskStates.some((s) => s.id === id);
		const firstClosed = info.taskStates.find((s) => s.closed)?.id ?? null;
		const firstOpen =
			info.taskStates.find((s) => !s.closed && s.id !== "backlog")?.id ?? null;
		return {
			done: has("done") ? "done" : firstClosed,
			start: has("in-progress") ? "in-progress" : null,
			reopen: has("todo") ? "todo" : firstOpen,
			canWait: has(info.waitingState),
		};
	}

	private head(text: Text, toml: string): void {
		const head = this.root.createDiv({ cls: "bv-ck-head" });
		const title = head.createDiv({ cls: "bv-ck-title" });
		setIcon(title.createSpan({ cls: "bv-ck-title-icon" }), "list-checks");
		title.createSpan({ text: text.title });
		const add = head.createEl("button", { cls: "bv-ck-new mod-cta" });
		setIcon(add.createSpan({ cls: "bv-ck-new-icon" }), "plus");
		add.createSpan({ text: text.newTask });
		add.addEventListener("click", () => {
			new NewTaskModal(
				this.app,
				text,
				this.plugin.wikis(toml),
				(name, dossier, plan) => this.plugin.createTask(name, dossier, plan),
			).open();
		});
	}

	private groups(
		open: CockpitTask[],
		info: ProfileInfo,
		text: Text,
		today: string,
		roles: Roles,
	): {
		id: string;
		title: string;
		tone: string | null;
		items: CockpitTask[];
	}[] {
		if (this.view === "status") {
			const states = info.taskStates.filter((s) => !s.closed);
			const order = [...states.map((s) => s.id), ""];
			return groupBy(open, (t) => t.state ?? "", order).map((g) => ({
				id: `status-${g.key}`,
				title: states.find((s) => s.id === g.key)?.label ?? text.other,
				tone: null,
				items: g.items,
			}));
		}
		if (this.view === "dossier") {
			return byDossier(open, this.sort).map((g) => ({
				id: `dossier-${g.key}`,
				title: g.key || text.inbox,
				tone: null,
				items: g.items,
			}));
		}
		return groupBy(open, (t) => focusOf(t, today, roles), [...FOCUS]).map(
			(g) => ({
				id: g.key,
				title: text.focus[g.key as Focus],
				tone: g.key,
				items: g.items,
			}),
		);
	}

	/** A foldable section; returns its head and body. */
	private section(
		id: string,
		title: string,
		count: number,
		tone: string | null,
		foldable: boolean,
	): { head: HTMLElement; body: HTMLElement } {
		const box = this.root.createDiv({ cls: "bv-ck-section" });
		if (tone) box.addClass(`bv-ck-tone-${tone}`);
		const head = box.createDiv({ cls: "bv-ck-section-head" });
		const folded = foldable && this.folded.has(id);
		if (foldable) {
			const chevron = head.createSpan({ cls: "bv-ck-chevron" });
			setIcon(chevron, folded ? "chevron-right" : "chevron-down");
			head.addClass("is-foldable");
			head.setAttr("role", "button");
			head.setAttr("tabindex", "0");
			head.setAttr("aria-expanded", String(!folded));
			const toggle = () => {
				if (this.folded.has(id)) this.folded.delete(id);
				else this.folded.add(id);
				void this.render();
			};
			head.addEventListener("click", toggle);
			head.addEventListener("keydown", (e) => {
				if (e.key === "Enter" || e.key === " ") {
					e.preventDefault();
					toggle();
				}
			});
		}
		head.createSpan({ cls: "bv-ck-section-title", text: title });
		head.createSpan({ cls: "bv-ck-count", text: String(count) });
		const body = box.createDiv({ cls: "bv-ck-rows" });
		body.toggleClass("is-folded", folded);
		return { head, body };
	}

	private row(
		parent: HTMLElement,
		task: CockpitTask,
		text: Text,
		today: string,
		roles: Roles,
		targets: Targets,
		/** Takes the drawing of the row's details, to wait for. */
		drawing: Promise<void>[],
	): void {
		const row = parent.createDiv({ cls: "bv-ck-row" });
		row.toggleClass("is-closed", task.closed);
		if (task.state) row.dataset.state = task.state;
		const path = task.file.path;
		const { busy, why } = this.runner(row, task, text);

		// The round check: done for an open task, reopen for a closed one.
		const check = row.createEl("button", { cls: "bv-ck-check" });
		const flip = task.closed ? targets.reopen : targets.done;
		setIcon(check, task.closed ? "check" : "circle");
		setTooltip(check, task.closed ? text.reopen : text.done);
		check.disabled = !flip;
		check.addEventListener(
			"click",
			why(task.closed ? text.reopen : text.done, (r) =>
				flip ? this.plugin.taskStatus(flip, r, path) : Promise.resolve(),
			),
		);

		const main = row.createDiv({ cls: "bv-ck-main" });
		const link = main.createEl("a", {
			cls: "bv-ck-task",
			text: task.title,
			href: "#",
		});
		link.addEventListener("click", (e) => {
			e.preventDefault();
			void this.app.workspace
				.getLeaf(e.metaKey || e.ctrlKey)
				.openFile(task.file);
		});
		const meta = main.createDiv({ cls: "bv-ck-meta" });
		if (this.view !== "dossier")
			meta.createSpan({ cls: "bv-ck-dossier", text: task.dossier || text.inbox });
		if (this.view !== "status")
			meta.createSpan({ cls: "bv-ck-status", text: task.status || "—" });
		if (task.plan) {
			const plan = meta.createSpan({ cls: "bv-ck-date" });
			setIcon(plan.createSpan({ cls: "bv-ck-date-icon" }), "calendar");
			plan.createSpan({ text: shortDate(task.plan, text.locale) });
			setTooltip(plan, text.plan);
			plan.toggleClass("is-late", !task.closed && task.plan < today);
			plan.toggleClass("is-today", !task.closed && task.plan === today);
		}
		if (task.deadline) {
			const due = meta.createSpan({ cls: "bv-ck-date" });
			setIcon(due.createSpan({ cls: "bv-ck-date-icon" }), "flag");
			due.createSpan({ text: shortDate(task.deadline, text.locale) });
			setTooltip(due, text.deadline);
			due.toggleClass("is-late", !task.closed && task.deadline < today);
			due.toggleClass("is-today", !task.closed && task.deadline === today);
		}
		if (!task.closed && task.state === roles.waiting && needsLook(task, today))
			meta.createSpan({ cls: "bv-ck-flag", text: text.look });
		// A click on the row itself, not on its title or a button, opens it.
		row.addEventListener("click", (e) => {
			if ((e.target as HTMLElement | null)?.closest("a, button, .bv-ck-detail")) return;
			// Selecting text in the details may end outside them: that is no click.
			if (row.win.getSelection()?.isCollapsed === false) return;
			this.toggleDetails(path);
		});
		const brief = this.briefs.get(path);
		if (brief && this.opened.has(path) && this.drawn) {
			row.addClass("is-open");
			const box = main.createDiv({ cls: "bv-ck-detail" });
			const part = (label: string, markdown: string) => {
				if (!markdown) return;
				box.createDiv({ cls: "bv-ck-detail-label", text: label });
				const body = box.createDiv({ cls: "bv-ck-detail-text markdown-rendered" });
				if (this.drawn)
					drawing.push(
						MarkdownRenderer.render(this.app, markdown, body, path, this.drawn).catch(
							(error) => void logError("tasks.cockpit", error, path),
						),
					);
			};
			part(text.lastUpdate, brief.last);
			part(text.assignment, [brief.sections, brief.first].filter(Boolean).join("\n\n"));
			if (!box.hasChildNodes()) box.createDiv({ cls: "bv-ck-detail-label", text: text.noDetails });
			box.addEventListener("click", (e) => {
				const link = (e.target as HTMLElement | null)?.closest("a.internal-link");
				const to = link?.getAttribute("data-href");
				if (!to) return;
				e.preventDefault();
				void this.app.workspace.openLinkText(to, path, e.metaKey || e.ctrlKey);
			});
		}

		const actions = row.createDiv({ cls: "bv-ck-actions" });
		const act = (icon: string, label: string, run: (reason: string) => Promise<unknown>) => {
			const b = actions.createEl("button", {
				cls: "bv-ck-button clickable-icon",
			});
			setIcon(b, icon);
			setTooltip(b, label);
			b.setAttr("aria-label", label);
			b.addEventListener("click", why(label, run));
		};
		if (!task.closed) {
			if (targets.start && task.state !== targets.start)
				act("play", text.start, (r) => this.startTask(task, targets.start ?? "", r));
			if (task.plan !== today)
				act("sun", text.planToday, (r) => this.plugin.taskShift("today", path, r));
			const plan = actions.createEl("button", {
				cls: "bv-ck-button clickable-icon",
			});
			setIcon(plan, "calendar");
			setTooltip(plan, text.planMenu);
			plan.setAttr("aria-label", text.planMenu);
			plan.addEventListener("click", (e) =>
				this.menu(e, task, text, why, busy, today, "plan"),
			);
			if (targets.canWait && task.state !== roles.waiting)
				act("hourglass", text.wait, (r) => this.plugin.taskWait(path, r));
		}
		// The AI button writes its own reason, so it asks none.
		// Only an open task not yet started moves to the start state.
		const start =
			targets.start && !task.closed && task.state !== targets.start
				? targets.start
				: null;
		const aiLabel = start
			? text.taskPromptStart
			: task.closed
				? text.taskPromptClosed
				: text.taskPrompt;
		const ai = actions.createEl("button", { cls: "bv-ck-button clickable-icon" });
		setIcon(ai, "bot");
		setTooltip(ai, aiLabel);
		ai.setAttr("aria-label", aiLabel);
		ai.addEventListener("click", () => {
			if (ai.hasClass("is-busy")) return;
			ai.addClass("is-busy");
			void this.copyTaskPrompt(task, text, start).finally(() =>
				ai.removeClass("is-busy"),
			);
		});
		const more = actions.createEl("button", {
			cls: "bv-ck-button clickable-icon",
		});
		setIcon(more, "more-horizontal");
		setTooltip(more, text.more);
		more.setAttr("aria-label", text.more);
		more.addEventListener("click", (e) =>
			this.menu(e, task, text, why, busy, today, "more"),
		);
	}

	/** Open or close the details of a task row. */
	/** A group button is planning its tasks; a redraw draws a new button. */
	private planning = false;

	private toggleDetails(path: string): void {
		if (!this.opened.delete(path)) this.opened.add(path);
		void this.render();
	}

	/**
	 * Set the start state, and plan the task for today when it has no plan
	 * date yet; true when the status was written.
	 */
	private async startTask(task: CockpitTask, state: string, reason: string): Promise<boolean> {
		const path = task.file.path;
		const done = await this.plugin.taskStatus(state, reason, path);
		if (done && !task.plan) await this.plugin.taskDate("today", undefined, path, "");
		return done;
	}

	/**
	 * The task menu: `plan` holds the plan and deadline items, `more` the
	 * status, assign or move and open items, `all` both (a right click).
	 */
	private menu(
		event: MouseEvent,
		task: CockpitTask,
		text: Text,
		why: Why,
		busy: Busy,
		today: string,
		part: "plan" | "more" | "all",
	): void {
		const path = task.file.path;
		const menu = new Menu();
		void this.plugin.profile().then((profile) => {
			if (!profile) return;
			const add = (
				section: string,
				title: string,
				icon: string,
				click: (evt: MouseEvent | KeyboardEvent) => void,
			) =>
				menu.addItem((item) =>
					item.setTitle(title).setIcon(icon).setSection(section).onClick(click),
				);
			if (part !== "plan")
				for (const s of profile.info.taskStates) {
					menu.addItem((item) =>
						item
							.setTitle(s.label)
							.setSection("status")
							.setChecked(s.id === task.state)
							.onClick(why(s.label, (r) => this.plugin.taskStatus(s.id, r, path))),
					);
				}
			if (part !== "more") {
				const shift = (label: string, icon: string, to: Shift) =>
					add("plan", label, icon, why(label, (r) => this.plugin.taskShift(to, path, r)));
				const workdays = profile.info.workdays;
				if (task.plan !== today) shift(text.planToday, "sun", "today");
				shift(text.planDays(1, workdays), "calendar-plus", "tomorrow");
				shift(text.planDays(3, workdays), "calendar-plus-2", "+3");
				shift(text.planWeekend, "sofa", "weekend");
				shift(text.menuMonday, "calendar-arrow-up", "next-monday");
				shift(text.planWeek, "calendar-range", "next-week");
				add(
					"plan",
					text.menuPlan,
					"calendar",
					why(text.menuPlan, (r, d) => this.plugin.taskDate("plan", d, path, r), {
						label: text.plan,
						current: task.plan || today,
					}),
				);
				if (task.plan)
					add(
						"plan",
						text.menuClearPlan,
						"calendar-x",
						why(text.menuClearPlan, (r) => this.plugin.taskDate("plan", "", path, r)),
					);
				add(
					"deadline",
					text.menuDeadline,
					"flag",
					why(text.menuDeadline, (r, d) => this.plugin.taskDate("deadline", d, path, r), {
						label: text.deadline,
						current: task.deadline,
					}),
				);
			}
			if (part !== "plan") {
				// An inbox task is assigned; one with a dossier moves to another.
				add("note", task.owner ? text.menuMove : text.menuAssign, "folder-input", () =>
					busy(() => this.plugin.toOwner(!task.owner, undefined, path)),
				);
				// A calendar chip has no row to open.
				if (part === "more")
					add(
						"note",
						this.opened.has(path) ? text.menuHideDetails : text.menuDetails,
						"chevrons-up-down",
						() => this.toggleDetails(path),
					);
				add(
					"note",
					text.menuOpen,
					"file-plus",
					() => void this.app.workspace.getLeaf("tab").openFile(task.file),
				);
			}
			menu.showAtMouseEvent(event);
		});
	}
}

/** The cockpit as a tab of its own. */
export class CockpitView extends ItemView {
	private cockpit: Cockpit | null = null;

	constructor(
		leaf: WorkspaceLeaf,
		private readonly plugin: BubbleVaultPlugin,
	) {
		super(leaf);
	}

	getViewType(): string {
		return COCKPIT_VIEW;
	}

	getDisplayText(): string {
		return "Cockpit";
	}

	getIcon(): string {
		return "list-checks";
	}

	/** Kept until the cockpit exists: setState may come before onOpen. */
	private pending: Partial<CockpitState> = {};

	getState(): Record<string, unknown> {
		return { ...super.getState(), ...(this.cockpit?.state ?? this.pending) };
	}

	async setState(state: unknown, result: ViewStateResult): Promise<void> {
		if (state && typeof state === "object") {
			const s = state as Partial<CockpitState>;
			if (this.cockpit) {
				this.cockpit.state = s;
				void this.cockpit.render();
			} else this.pending = s;
		}
		await super.setState(state, result);
	}

	async onOpen(): Promise<void> {
		this.contentEl.empty();
		const root = this.contentEl.createDiv();
		this.cockpit = new Cockpit(this.plugin, root, () => this.app.workspace.requestSaveLayout());
		this.cockpit.state = this.pending;
		this.cockpit.start((unhook) => this.register(unhook));
	}

	async onClose(): Promise<void> {
		this.cockpit?.stop();
	}
}

/** Title, dossier and an optional plan date. */
class NewTaskModal extends Modal {
	private name = "";
	private dossier = "";
	private plan = "";
	private first: HTMLInputElement | null = null;

	constructor(
		app: App,
		private readonly text: Text,
		private readonly dossiers: Dossier[],
		private readonly create: (
			name: string,
			dossier: string | null,
			plan: string,
		) => Promise<unknown>,
		/** The dossier filled in at the start; used as is unless the field changes. */
		private readonly preset: Dossier | null = null,
	) {
		super(app);
		this.dossier = preset?.title ?? "";
	}

	onOpen(): void {
		const text = this.text;
		this.titleEl.setText(text.modalTitle);
		this.modalEl.addClass("bv-modal", "bv-ck-modal");
				new Setting(this.contentEl).setName(text.modalName).addText((t) => {
			t.setPlaceholder(text.modalNameHint).onChange((v) => (this.name = v));
			this.first = t.inputEl;
			t.inputEl.addEventListener("keydown", (e) => {
				if (e.key === "Enter" && !e.isComposing) {
					e.preventDefault();
					void this.submit();
				}
			});
		});
		const list = this.contentEl.createEl("datalist", {
			attr: { id: "bv-ck-dossiers" },
		});
		for (const d of this.dossiers)
			list.createEl("option", { attr: { value: d.title } });
		new Setting(this.contentEl)
			.setName(text.modalDossier)
			.setDesc(text.modalDossierHint)
			.addText((t) => {
				t.inputEl.setAttr("list", "bv-ck-dossiers");
				t.setValue(this.dossier).onChange((v) => (this.dossier = v));
			});
		new Setting(this.contentEl).setName(text.modalPlan).addText((t) => {
			t.inputEl.type = "date";
			t.onChange((v) => (this.plan = v));
		});
		new Setting(this.contentEl)
			.addButton((b) =>
				b.setButtonText(text.modalCancel).onClick(() => this.close()),
			)
			.addButton((b) =>
				b
					.setButtonText(text.modalCreate)
					.setCta()
					.onClick(() => void this.submit()),
			);
		window.setTimeout(() => this.first?.focus(), 0);
	}

	private async submit(): Promise<void> {
		const name = this.name.trim();
		if (!name) return;
		let owner: string | null = null;
		const wanted = this.dossier.trim().toLowerCase();
		if (this.preset && this.dossier === this.preset.title) {
			owner = this.preset.path;
		} else if (wanted) {
			const match = this.dossiers.find(
				(d) =>
					d.title.toLowerCase() === wanted ||
					d.path.split("/").pop()?.replace(/\.md$/, "").toLowerCase() === wanted,
			);
			if (!match) {
				this.contentEl.querySelector(".bv-ck-modal-error")?.remove();
				this.contentEl.createDiv({
					cls: "bv-ck-modal-error",
					text: this.text.unknownDossier(this.dossier),
				});
				return;
			}
			owner = match.path;
		}
		this.close();
		await this.create(name, owner, this.plan);
	}

	onClose(): void {
		this.contentEl.empty();
	}
}

/**
 * The small popup every cockpit action opens: a required reason, pasted
 * screenshots (saved as attachments next to the task, embedded below the
 * reason) and, for a date action, the date.
 */
class ReasonModal extends Modal {
	private shots: Shots | null = null;
	private settled = false;

	constructor(
		app: App,
		private readonly plugin: BubbleVaultPlugin,
		private readonly text: Text,
		private readonly title: string,
		/** The task the action and the screenshots belong to. */
		private readonly task: CockpitTask,
		private readonly date: DateAsk | null,
		private readonly resolve: (answer: Answer | null) => void,
	) {
		super(app);
	}

	onOpen(): void {
		this.titleEl.setText(this.title);
		// Which task this is for: the popup covers the cockpit.
		const about = this.contentEl.createDiv({ cls: "bv-ck-reason-task" });
		about.createDiv({ cls: "bv-ck-reason-title", text: this.task.title });
		about.createDiv({
			cls: "bv-ck-reason-meta",
			text: [this.task.dossier || this.text.inbox, this.task.status].filter(Boolean).join(" · "),
		});
		this.modalEl.addClass("bv-modal", "bv-ck-reason");
		let day = this.date?.current ?? "";
		if (this.date) {
			new Setting(this.contentEl).setName(this.date.label).addText((t) => {
				t.inputEl.type = "date";
				t.setValue(day).onChange((v) => (day = v));
			});
		}
		const area = this.contentEl.createEl("textarea", {
			cls: "bv-input",
			attr: { placeholder: this.text.reasonHint, rows: "3" },
		});
		this.shots = pasteShots(area, this.contentEl, this.text.reasonRemove);
		const submit = () => void this.submit(area.value, day);
		area.addEventListener("keydown", submitOnEnter(submit));
		new Setting(this.contentEl)
			.addButton((b) => b.setButtonText(this.text.modalCancel).onClick(() => this.close()))
			.addButton((b) => b.setButtonText(this.text.reasonSave).setCta().onClick(submit));
		window.setTimeout(() => area.focus(), 0);
	}

	private async submit(typed: string, day: string): Promise<void> {
		const reason = typed.trim();
		if (!reason || (this.date && !day)) return;
		this.settled = true;
		const images = this.shots?.take() ?? [];
		this.close();
		let embeds: string[];
		try {
			embeds = await this.plugin.saveImages(images, this.task.file.path);
		} catch (error) {
			// Without its screenshot the reason would be incomplete: change nothing.
			void logError("tasks.cockpit", error, this.task.file.path);
			new Notice(this.text.reasonImageFailed);
			this.resolve(null);
			return;
		}
		this.resolve({ reason: [reason, ...embeds].join("\n\n"), date: day });
	}

	onClose(): void {
		this.shots?.discard();
		this.contentEl.empty();
		if (!this.settled) this.resolve(null);
	}
}
