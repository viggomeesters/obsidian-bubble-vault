// The task cockpit: every open task of the vault, or of one dossier, as tiles,
// sections and rows with buttons. It reads the metadata cache and writes only
// through the plugin's task actions, so each change goes through the core and
// is logged as a bubble, exactly like the commands and `bvault task`.
import {
	ItemView,
	Menu,
	Modal,
	Notice,
	Setting,
	TFile,
	debounce,
	setIcon,
	setTooltip,
	type App,
	type WorkspaceLeaf,
} from "obsidian";
import { core, type ProfileInfo } from "./core.ts";
import {
	FOCUS,
	TILES,
	type CockpitItem,
	type Focus,
	type Roles,
	type Tile,
	byDossier,
	focusOf,
	groupBy,
	inTile,
	needsLook,
} from "./cockpitlogic.ts";
import { type ClipboardImage, clipboardImages } from "./images.ts";
import { submitOnEnter } from "./keys.ts";
import { logError } from "./log.ts";
import { dayOf } from "./taskdates.ts";
import { noteTitle, shortDate, todayText } from "./taskviews.ts";
import type BubbleVaultPlugin from "./main.ts";

export const COCKPIT_VIEW = "bubble-vault-cockpit";

/** Closed tasks shown under Recently closed. */
const RECENT = 10;

type Mode = "focus" | "status" | "dossier";
type Area = "tasks" | "events";

const TEXT = {
	en: {
		title: "Cockpit",
		areas: { tasks: "Tasks", events: "Events" } satisfies Record<Area, string>,
		eventsEmpty: "Every event is processed into its wiki.",
		eventsHint: "Events not yet processed into their dossier's wiki.",
		aiPrompt: "Copy the AI prompt to process these events",
		openWiki: "Open the wiki",
		changedAfter: "Changed after processing",
		newTask: "New task",
		tiles: {
			today: "Today",
			overdue: "Overdue",
			waiting: "Waiting",
			unplanned: "No date",
			open: "Open",
		} satisfies Record<Tile, string>,
		focus: {
			overdue: "Overdue",
			today: "Today",
			week: "Next 7 days",
			waiting: "Waiting on",
			unplanned: "No plan date",
			later: "Later",
			backlog: "Backlog",
		} satisfies Record<Focus, string>,
		modes: {
			focus: "Focus",
			status: "Status",
			dossier: "Dossier",
		} satisfies Record<Mode, string>,
		recent: "Recently closed",
		inbox: "Inbox",
		other: "Other status",
		clear: "Show all",
		empty: "No open tasks.",
		emptyTile: "No tasks here.",
		look: "Look again",
		done: "Done",
		reopen: "Reopen",
		start: "Start: in progress",
		next: "Plan for the next workday",
		wait: "Wait: set to waiting and plan later",
		more: "More actions",
		menuStatus: "Status",
		menuToday: "Plan for today",
		menuMonday: "Plan for next Monday",
		menuPlan: "Pick a plan date…",
		menuClearPlan: "Clear plan date",
		menuDeadline: "Set a deadline…",
		menuAssign: "Assign to a dossier…",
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
	private mode: Mode = "focus";
	private tile: Tile | null = null;
	/** Section keys the user folded, kept across renders. */
	private folded = new Set<string>(["later", "backlog", "recent"]);
	private readonly refresh = debounce(() => void this.render(), 250, true);
	private stopped = false;
	private area: Area = "tasks";
	/** The task paths of the last render, to skip changes that do not matter. */
	private shown = new Set<string>();
	/** The day of the last render, to redraw after midnight. */
	private day = "";

	constructor(
		private readonly plugin: BubbleVaultPlugin,
		private readonly root: HTMLElement,
	) {}

	get app(): App {
		return this.plugin.app;
	}

	/** Render now and again after every change to a note. */
	start(register: (unhook: () => void) => void): void {
		const cache = this.app.metadataCache;
		const vault = this.app.vault;
		// Only a task, or a note that was one at the last render, changes the cockpit.
		const changed = cache.on("changed", (file, _data, meta) => {
			if (this.shown.has(file.path) || isTask(meta.frontmatter) || isEventPackage(file))
				this.refresh();
		});
		const deleted = vault.on("delete", (file) => {
			if (this.shown.has(file.path)) this.refresh();
		});
		const renamed = vault.on("rename", (file, old) => {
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
	}

	async render(): Promise<void> {
		if (this.stopped) return;
		const profile = await this.plugin.profile();
		if (!profile || this.stopped) return;
		const info = profile.info;
		const text = TEXT.en;
		const { open, closed } = this.collect(profile.toml, info);
		const events = this.events(profile.toml, info);
		const today = todayText();
		this.day = today;
		this.shown = new Set([...open, ...closed, ...events].map((t) => t.file.path));
		const roles: Roles = {
			waiting: info.waitingState,
			backlog: info.taskStates.find((s) => s.id === "backlog")?.id ?? "",
		};
		const targets = this.targets(info);

		// Keep the reader's place: a button press re-renders the whole cockpit.
		const scroller = this.root.closest(
			".view-content, .markdown-preview-view, .cm-scroller",
		);
		const top = scroller?.scrollTop ?? 0;
		this.root.empty();
		this.root.addClass("bv-cockpit");

		this.head(text, profile.toml);
		this.areas(text, open.length, events.length);
		if (this.area === "events") {
			this.drawEvents(text, events);
			if (scroller) scroller.scrollTop = top;
			return;
		}
		this.tiles(text, open, today, roles);
		if (this.tile) {
			const items = open.filter(
				(t) => this.tile && inTile(t, this.tile, today, roles),
			);
			const section = this.section(
				`tile-${this.tile}`,
				text.tiles[this.tile],
				items.length,
				null,
				false,
			);
			const clear = section.head.createEl("button", {
				cls: "bv-ck-link",
				text: text.clear,
			});
			clear.addEventListener("click", (e) => {
				e.preventDefault();
				this.tile = null;
				void this.render();
			});
			if (!items.length)
				section.body.createDiv({ cls: "bv-ck-empty", text: text.emptyTile });
			for (const t of groupBy(items, () => "", [""]).flatMap((g) => g.items))
				this.row(section.body, t, text, today, roles, targets);
		} else {
			this.modes(text);
			if (!open.length)
				this.root.createDiv({ cls: "bv-ck-empty", text: text.empty });
			const groups = this.groups(open, info, text, today, roles);
			for (const g of groups) {
				const section = this.section(
					g.id,
					g.title,
					g.items.length,
					g.tone,
					true,
				);
				for (const t of g.items)
					this.row(section.body, t, text, today, roles, targets);
			}
		}
		if (closed.length) {
			const section = this.section(
				"recent",
				text.recent,
				closed.length,
				"closed",
				true,
			);
			for (const t of closed)
				this.row(section.body, t, text, today, roles, targets);
		}
		if (scroller) scroller.scrollTop = top;
	}

	/** The open tasks, and the most recently changed closed ones. */
	private collect(
		toml: string,
		info: ProfileInfo,
	): { open: CockpitTask[]; closed: CockpitTask[] } {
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
		return { open, closed: recent };
	}

	/**
	 * The events that wait to be processed, with an owning wiki; the inbox
	 * has its own round. An open task is left to the Tasks side; a closed one
	 * whose outcome is not in the wiki yet is listed.
	 */
	private events(toml: string, info: ProfileInfo): CockpitEvent[] {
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
			return [];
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
		return out;
	}

	/** The switch between tasks and events, with their counts. */
	private areas(text: Text, tasks: number, events: number): void {
		const bar = this.root.createDiv({ cls: "bv-ck-areas" });
		for (const [area, count] of [
			["tasks", tasks],
			["events", events],
		] as const) {
			const b = bar.createEl("button", { cls: "bv-ck-area" });
			b.toggleClass("is-active", this.area === area);
			b.createSpan({ text: text.areas[area] });
			b.createSpan({ cls: "bv-ck-count", text: String(count) });
			b.addEventListener("click", () => {
				this.area = area;
				void this.render();
			});
		}
	}

	/** Unprocessed events per dossier: largest first, newest event first. */
	private drawEvents(text: Text, events: CockpitEvent[]): void {
		if (!events.length) {
			this.root.createDiv({ cls: "bv-ck-empty", text: text.eventsEmpty });
			return;
		}
		this.root.createDiv({ cls: "bv-ck-hint", text: text.eventsHint });
		const groups = new Map<string, CockpitEvent[]>();
		for (const e of events) groups.set(e.owner, [...(groups.get(e.owner) ?? []), e]);
		const ordered = [...groups.entries()].sort(
			([, a], [, b]) => b.length - a.length || a[0].dossier.localeCompare(b[0].dossier),
		);
		for (const [owner, items] of ordered) {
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

	private tiles(
		text: Text,
		open: CockpitTask[],
		today: string,
		roles: Roles,
	): void {
		const grid = this.root.createDiv({ cls: "bv-ck-tiles" });
		for (const tile of TILES) {
			const count = open.filter((t) => inTile(t, tile, today, roles)).length;
			const b = grid.createEl("button", {
				cls: `bv-ck-tile bv-ck-tone-${tile}`,
			});
			b.toggleClass("is-active", this.tile === tile);
			b.toggleClass("is-zero", count === 0);
			b.createSpan({ cls: "bv-ck-tile-count", text: String(count) });
			b.createSpan({ cls: "bv-ck-tile-label", text: text.tiles[tile] });
			b.addEventListener("click", () => {
				this.tile = this.tile === tile ? null : tile;
				void this.render();
			});
		}
	}

	private modes(text: Text): void {
		const bar = this.root.createDiv({ cls: "bv-ck-modes" });
		const modes: Mode[] = ["focus", "status", "dossier"];
		for (const mode of modes) {
			const b = bar.createEl("button", {
				cls: "bv-ck-mode",
				text: text.modes[mode],
			});
			b.toggleClass("is-active", this.mode === mode);
			b.addEventListener("click", () => {
				this.mode = mode;
				void this.render();
			});
		}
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
		if (this.mode === "status") {
			const states = info.taskStates.filter((s) => !s.closed);
			const order = [...states.map((s) => s.id), ""];
			return groupBy(open, (t) => t.state ?? "", order).map((g) => ({
				id: `status-${g.key}`,
				title: states.find((s) => s.id === g.key)?.label ?? text.other,
				tone: null,
				items: g.items,
			}));
		}
		if (this.mode === "dossier") {
			return byDossier(open).map((g) => ({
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
	): void {
		const row = parent.createDiv({ cls: "bv-ck-row" });
		row.toggleClass("is-closed", task.closed);
		if (task.state) row.dataset.state = task.state;
		const path = task.file.path;
		const busy = (run: () => Promise<unknown>) => {
			row.addClass("is-busy");
			void run()
				.catch((error) => logError("tasks.cockpit", error, path))
				.finally(() => row.removeClass("is-busy"));
		};
		// Every action asks why; the reason, with any pasted screenshot, goes
		// into the bubble the core writes for the change.
		const why =
			(title: string, run: (reason: string, date: string) => Promise<unknown>, date?: DateAsk) =>
			() =>
				busy(async () => {
					const answer = await this.ask(text, title, task, date ?? null);
					if (answer) await run(answer.reason, answer.date);
				});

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
		if (this.mode !== "dossier")
			meta.createSpan({ cls: "bv-ck-dossier", text: task.dossier || text.inbox });
		if (this.mode !== "status")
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
				act("play", text.start, (r) =>
					this.plugin.taskStatus(targets.start ?? "", r, path),
				);
			act("arrow-right", text.next, (r) =>
				this.plugin.taskShift("next-workday", path, r),
			);
			if (targets.canWait && task.state !== roles.waiting)
				act("hourglass", text.wait, (r) => this.plugin.taskWait(path, r));
		}
		const more = actions.createEl("button", {
			cls: "bv-ck-button clickable-icon",
		});
		setIcon(more, "more-horizontal");
		setTooltip(more, text.more);
		more.setAttr("aria-label", text.more);
		more.addEventListener("click", (e) => this.menu(e, task, text, why, busy, today));
	}

	private menu(
		event: MouseEvent,
		task: CockpitTask,
		text: Text,
		why: (
			title: string,
			run: (reason: string, date: string) => Promise<unknown>,
			date?: DateAsk,
		) => () => void,
		busy: (run: () => Promise<unknown>) => void,
		today: string,
	): void {
		const path = task.file.path;
		const menu = new Menu();
		void this.plugin.profile().then((profile) => {
			if (!profile) return;
			for (const s of profile.info.taskStates) {
				menu.addItem((item) =>
					item
						.setTitle(s.label)
						.setSection("status")
						.setChecked(s.id === task.state)
						.onClick(why(s.label, (r) => this.plugin.taskStatus(s.id, r, path))),
				);
			}
			menu.addItem((item) =>
				item
					.setTitle(text.menuToday)
					.setIcon("sun")
					.setSection("plan")
					.onClick(why(text.menuToday, (r) => this.plugin.taskShift("today", path, r))),
			);
			menu.addItem((item) =>
				item
					.setTitle(text.menuMonday)
					.setIcon("calendar-arrow-up")
					.setSection("plan")
					.onClick(why(text.menuMonday, (r) => this.plugin.taskShift("next-monday", path, r))),
			);
			menu.addItem((item) =>
				item
					.setTitle(text.menuPlan)
					.setIcon("calendar")
					.setSection("plan")
					.onClick(
						why(text.menuPlan, (r, d) => this.plugin.taskDate("plan", d, path, r), {
							label: text.plan,
							current: task.plan || today,
						}),
					),
			);
			if (task.plan)
				menu.addItem((item) =>
					item
						.setTitle(text.menuClearPlan)
						.setIcon("calendar-x")
						.setSection("plan")
						.onClick(why(text.menuClearPlan, (r) => this.plugin.taskDate("plan", "", path, r))),
				);
			menu.addItem((item) =>
				item
					.setTitle(text.menuDeadline)
					.setIcon("flag")
					.setSection("plan")
					.onClick(
						why(text.menuDeadline, (r, d) => this.plugin.taskDate("deadline", d, path, r), {
							label: text.deadline,
							current: task.deadline,
						}),
					),
			);
			if (!task.owner)
				menu.addItem((item) =>
					item
						.setTitle(text.menuAssign)
						.setIcon("folder-input")
						.setSection("note")
						.onClick(() =>
							busy(() => this.plugin.toOwner(true, undefined, path)),
						),
				);
			menu.addItem((item) =>
				item
					.setTitle(text.menuOpen)
					.setIcon("file-plus")
					.setSection("note")
					.onClick(
						() => void this.app.workspace.getLeaf("tab").openFile(task.file),
					),
			);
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

	async onOpen(): Promise<void> {
		this.contentEl.empty();
		const root = this.contentEl.createDiv();
		this.cockpit = new Cockpit(this.plugin, root);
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
	) {
		super(app);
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
				t.onChange((v) => (this.dossier = v));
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
		if (wanted) {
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
	private images: (ClipboardImage & { url: string })[] = [];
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
		const shots = this.contentEl.createDiv({ cls: "bv-ck-shots" });
		const drawShots = () => {
			shots.empty();
			this.images.forEach((image, i) => {
				const shot = shots.createDiv({ cls: "bv-ck-shot" });
				shot.createEl("img", { attr: { src: image.url, alt: image.file.name } });
				const remove = shot.createEl("button", { cls: "bv-ck-shot-remove clickable-icon" });
				setIcon(remove, "x");
				setTooltip(remove, this.text.reasonRemove);
				remove.setAttr("aria-label", this.text.reasonRemove);
				remove.addEventListener("click", () => {
					URL.revokeObjectURL(image.url);
					this.images.splice(i, 1);
					drawShots();
				});
			});
		};
		area.addEventListener("paste", (event) => {
			const pasted = clipboardImages(event.clipboardData);
			if (!pasted.length) return;
			event.preventDefault();
			for (const image of pasted)
				this.images.push({ ...image, url: URL.createObjectURL(image.file) });
			drawShots();
		});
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
		const images = this.images;
		this.images = [];
		this.close();
		const embeds: string[] = [];
		try {
			for (const image of images) {
				embeds.push(
					await this.plugin.saveImage(await image.file.arrayBuffer(), image.file.name, image.ext, this.task.file.path),
				);
			}
		} catch (error) {
			// Without its screenshot the reason would be incomplete: change nothing.
			void logError("tasks.cockpit", error, this.task.file.path);
			new Notice(this.text.reasonImageFailed);
			this.resolve(null);
			return;
		} finally {
			for (const image of images) URL.revokeObjectURL(image.url);
		}
		this.resolve({ reason: [reason, ...embeds].join("\n\n"), date: day });
	}

	onClose(): void {
		for (const image of this.images) URL.revokeObjectURL(image.url);
		this.contentEl.empty();
		if (!this.settled) this.resolve(null);
	}
}
