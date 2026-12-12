// The task cockpit: every open task of the vault, or of one dossier, as tiles,
// sections and rows with buttons. It reads the metadata cache and writes only
// through the plugin's task actions, so each change goes through the core and
// is logged as a bubble, exactly like the commands and `bvault task`.
import {
	ItemView,
	MarkdownRenderChild,
	Menu,
	Modal,
	Setting,
	TFile,
	debounce,
	setIcon,
	setTooltip,
	type App,
	type MarkdownPostProcessorContext,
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
import { logError } from "./log.ts";
import { dayOf } from "./taskdates.ts";
import { noteTitle, shortDate, todayText } from "./taskviews.ts";
import type BubbleVaultPlugin from "./main.ts";

export const COCKPIT_VIEW = "bubble-vault-cockpit";
export const COCKPIT_BLOCK = "bubble-tasks";

/** Closed tasks shown under Recently closed. */
const RECENT = 10;

type Mode = "focus" | "status" | "dossier";
type Locale = "en" | "nl";

const TEXT = {
	en: {
		title: "Tasks",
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
		unknownDossier: (name: string) => `No dossier named "${name}".`,
		locale: "en-GB",
	},
	nl: {
		title: "Taken",
		newTask: "Nieuwe taak",
		tiles: {
			today: "Vandaag",
			overdue: "Achterstallig",
			waiting: "Wachten",
			unplanned: "Zonder datum",
			open: "Open",
		} satisfies Record<Tile, string>,
		focus: {
			overdue: "Achterstallig",
			today: "Vandaag",
			week: "Komende 7 dagen",
			waiting: "Wachten op",
			unplanned: "Zonder actiedatum",
			later: "Later",
			backlog: "Backlog",
		} satisfies Record<Focus, string>,
		modes: {
			focus: "Focus",
			status: "Status",
			dossier: "Dossier",
		} satisfies Record<Mode, string>,
		recent: "Recent afgerond",
		inbox: "Inbox",
		other: "Andere status",
		clear: "Alles tonen",
		empty: "Geen open taken.",
		emptyTile: "Hier staan geen taken.",
		look: "Opnieuw bekijken",
		done: "Afronden",
		reopen: "Heropenen",
		start: "Starten: in progress",
		next: "Plan op de volgende werkdag",
		wait: "Wachten: status waiting en later plannen",
		more: "Meer acties",
		menuStatus: "Status",
		menuToday: "Plan op vandaag",
		menuMonday: "Plan op volgende maandag",
		menuPlan: "Kies een actiedatum…",
		menuClearPlan: "Actiedatum wissen",
		menuDeadline: "Deadline kiezen…",
		menuAssign: "Aan een dossier toewijzen…",
		menuOpen: "Openen in een nieuw tabblad",
		plan: "Actiedatum",
		deadline: "Deadline",
		modalTitle: "Nieuwe taak",
		modalName: "Taak",
		modalNameHint: "Wat moet er gebeuren?",
		modalDossier: "Dossier",
		modalDossierHint: "Leeg: de inbox",
		modalPlan: "Actiedatum",
		modalCreate: "Aanmaken",
		modalCancel: "Annuleren",
		unknownDossier: (name: string) => `Geen dossier met de naam "${name}".`,
		locale: "nl-NL",
	},
} as const;

type Text = (typeof TEXT)[Locale];

/** A note's frontmatter says it is a task (`type: task`, any case), as the core reads it. */
function isTask(fm: unknown): boolean {
	if (!fm || typeof fm !== "object") return false;
	const type: unknown = (fm as Record<string, unknown>).type;
	return typeof type === "string" && type.trim().toLowerCase() === "task";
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

/**
 * The cockpit in an element: the whole vault, or only the tasks under
 * `scope` (a folder) with the new task going to `owner`.
 */
class Cockpit {
	private mode: Mode = "focus";
	private tile: Tile | null = null;
	/** Section keys the user folded, kept across renders. */
	private folded = new Set<string>(["later", "backlog", "recent"]);
	private readonly refresh = debounce(() => void this.render(), 250, true);
	private stopped = false;
	/** The dossier of the block: its wiki and folder; null for the whole vault. */
	private scope: { folder: string; owner: string } | null = null;
	/** The task paths of the last render, to skip changes that do not matter. */
	private shown = new Set<string>();
	/** The day of the last render, to redraw after midnight. */
	private day = "";

	constructor(
		private readonly plugin: BubbleVaultPlugin,
		private readonly root: HTMLElement,
		/** The note of a code block (its capture owner is the scope), or null for the whole vault. */
		private readonly from: string | null,
		private readonly embedded: boolean,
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
			if (this.shown.has(file.path) || isTask(meta.frontmatter)) this.refresh();
		});
		const deleted = vault.on("delete", (file) => {
			if (this.shown.has(file.path)) this.refresh();
		});
		const renamed = vault.on("rename", (file, old) => {
			if (this.shown.has(old) || (file instanceof TFile && isTask(cache.getFileCache(file)?.frontmatter)))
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
		const text = TEXT[info.locale];
		const owner = this.from ? core.captureOwner(profile.toml, this.from) : null;
		this.scope = owner ? { folder: owner.slice(0, owner.lastIndexOf("/")), owner } : null;
		const { open, closed } = this.collect(profile.toml, info);
		const today = todayText();
		this.day = today;
		this.shown = new Set([...open, ...closed].map((t) => t.file.path));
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
		this.root.toggleClass("is-embedded", this.embedded);

		this.head(text, open.length, profile.toml);
		// A dossier without tasks: one quiet line instead of empty tiles.
		if (this.embedded && !open.length && !closed.length) {
			this.root.addClass("is-empty");
			this.root.querySelector(".bv-ck-head")?.prepend(
				createSpan({ cls: "bv-ck-empty", text: text.empty }),
			);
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

	/** The open tasks in scope, and the most recently changed closed ones. */
	private collect(
		toml: string,
		info: ProfileInfo,
	): { open: CockpitTask[]; closed: CockpitTask[] } {
		const prefix = this.scope ? `${this.scope.folder}/` : "";
		const notes: [TFile, Record<string, unknown>][] = [];
		for (const file of this.app.vault.getMarkdownFiles()) {
			if (prefix && !file.path.startsWith(prefix)) continue;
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

	private head(text: Text, count: number, toml: string): void {
		const head = this.root.createDiv({ cls: "bv-ck-head" });
		if (!this.embedded) {
			const title = head.createDiv({ cls: "bv-ck-title" });
			setIcon(title.createSpan({ cls: "bv-ck-title-icon" }), "list-checks");
			title.createSpan({ text: text.title });
			title.createSpan({ cls: "bv-ck-pill", text: String(count) });
		}
		const add = head.createEl("button", { cls: "bv-ck-new mod-cta" });
		setIcon(add.createSpan({ cls: "bv-ck-new-icon" }), "plus");
		add.createSpan({ text: text.newTask });
		add.addEventListener("click", () => {
			new NewTaskModal(
				this.app,
				text,
				this.scope ? null : this.plugin.wikis(toml),
				(name, dossier, plan) =>
					this.plugin.createTask(
						name,
						this.scope ? this.scope.owner : dossier,
						plan,
					),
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
		const modes: Mode[] = this.scope
			? ["focus", "status"]
			: ["focus", "status", "dossier"];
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
		if (this.mode === "dossier" && !this.scope) {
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
			void run().finally(() => row.removeClass("is-busy"));
		};

		// The round check: done for an open task, reopen for a closed one.
		const check = row.createEl("button", { cls: "bv-ck-check" });
		const flip = task.closed ? targets.reopen : targets.done;
		setIcon(check, task.closed ? "check" : "circle");
		setTooltip(check, task.closed ? text.reopen : text.done);
		check.disabled = !flip;
		check.addEventListener("click", () => {
			if (!flip) return;
			// Closing asks for an optional reason; reopening does not.
			busy(() =>
				this.plugin.taskStatus(flip, task.closed ? "" : undefined, path),
			);
		});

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
		if (!this.scope && this.mode !== "dossier")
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
		const act = (icon: string, label: string, run: () => Promise<unknown>) => {
			const b = actions.createEl("button", {
				cls: "bv-ck-button clickable-icon",
			});
			setIcon(b, icon);
			setTooltip(b, label);
			b.setAttr("aria-label", label);
			b.addEventListener("click", () => busy(run));
		};
		if (!task.closed) {
			if (targets.start && task.state !== targets.start)
				act("play", text.start, () =>
					this.plugin.taskStatus(targets.start ?? "", "", path),
				);
			act("arrow-right", text.next, () =>
				this.plugin.taskShift("next-workday", path),
			);
			if (targets.canWait && task.state !== roles.waiting)
				act("hourglass", text.wait, () => this.plugin.taskWait(path, ""));
		}
		const more = actions.createEl("button", {
			cls: "bv-ck-button clickable-icon",
		});
		setIcon(more, "more-horizontal");
		setTooltip(more, text.more);
		more.setAttr("aria-label", text.more);
		more.addEventListener("click", (e) => this.menu(e, task, text, busy));
	}

	private menu(
		event: MouseEvent,
		task: CockpitTask,
		text: Text,
		busy: (run: () => Promise<unknown>) => void,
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
						.onClick(() =>
							busy(() =>
								this.plugin.taskStatus(s.id, s.closed ? undefined : "", path),
							),
						),
				);
			}
			menu.addItem((item) =>
				item
					.setTitle(text.menuToday)
					.setIcon("sun")
					.setSection("plan")
					.onClick(() => busy(() => this.plugin.taskShift("today", path))),
			);
			menu.addItem((item) =>
				item
					.setTitle(text.menuMonday)
					.setIcon("calendar-arrow-up")
					.setSection("plan")
					.onClick(() =>
						busy(() => this.plugin.taskShift("next-monday", path)),
					),
			);
			menu.addItem((item) =>
				item
					.setTitle(text.menuPlan)
					.setIcon("calendar")
					.setSection("plan")
					.onClick(() =>
						busy(() => this.plugin.taskDate("plan", undefined, path, "")),
					),
			);
			if (task.plan)
				menu.addItem((item) =>
					item
						.setTitle(text.menuClearPlan)
						.setIcon("calendar-x")
						.setSection("plan")
						.onClick(() =>
							busy(() => this.plugin.taskDate("plan", "", path, "")),
						),
				);
			menu.addItem((item) =>
				item
					.setTitle(text.menuDeadline)
					.setIcon("flag")
					.setSection("plan")
					.onClick(() =>
						busy(() => this.plugin.taskDate("deadline", undefined, path, "")),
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
		return "Task cockpit";
	}

	getIcon(): string {
		return "list-checks";
	}

	async onOpen(): Promise<void> {
		this.contentEl.empty();
		const root = this.contentEl.createDiv();
		this.cockpit = new Cockpit(this.plugin, root, null, false);
		this.cockpit.start((unhook) => this.register(unhook));
	}

	async onClose(): Promise<void> {
		this.cockpit?.stop();
	}
}

/**
 * A `bubble-tasks` code block: the tasks of the dossier the note is in (its
 * folder and below), or of the whole vault with `scope: vault`.
 */
export class CockpitBlock extends MarkdownRenderChild {
	private cockpit: Cockpit;

	constructor(
		plugin: BubbleVaultPlugin,
		el: HTMLElement,
		source: string,
		ctx: MarkdownPostProcessorContext,
	) {
		super(el);
		const vault = /^\s*scope\s*:\s*vault\s*$/im.test(source);
		this.cockpit = new Cockpit(plugin, el.createDiv(), vault ? null : ctx.sourcePath, true);
	}

	onload(): void {
		this.cockpit.start((unhook) => this.register(unhook));
	}

	onunload(): void {
		this.cockpit.stop();
	}
}

/** Title, dossier (vault-wide only) and an optional plan date. */
class NewTaskModal extends Modal {
	private name = "";
	private dossier = "";
	private plan = "";
	private first: HTMLInputElement | null = null;

	constructor(
		app: App,
		private readonly text: Text,
		/** null when the cockpit already belongs to one dossier. */
		private readonly dossiers: Dossier[] | null,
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
		if (this.dossiers) {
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
		}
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
		if (this.dossiers && wanted) {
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
