// Two Bases view types for the tasks a base filters: Review (the tasks to
// check today, with one-click actions) and Agenda (tasks per plan date in a
// month grid). The base keeps the filters; the core keeps the rules.
import {
	BasesView,
	requireApiVersion,
	setIcon,
	setTooltip,
	TFile,
	type CachedMetadata,
	type QueryController,
} from "obsidian";
import { core, type ReviewGroup, type Shift } from "./core.ts";
import { stamp } from "./diff.ts";
import { dayOf, monthGrid, plainTitle } from "./taskdates.ts";
import type BubbleVaultPlugin from "./main.ts";

// The Bases API arrived in Obsidian 1.10.0. The guards below spell the version as a
// string literal: the community review only recognises a literal as a guard.

export const REVIEW_VIEW = "bubble-vault-review";
export const AGENDA_VIEW = "bubble-vault-agenda";

type Locale = "en" | "nl";

const TEXT = {
	en: {
		review: "Review",
		agenda: "Agenda",
		incomplete: "Incomplete",
		incompleteHint: "No dossier or no plan date",
		overdue: "Overdue",
		today: "Today",
		empty: "Nothing to review. Every open task is planned later.",
		none: "No open tasks on this day.",
		noProfile: "Bubble Vault: no profile.",
		colTask: "Task",
		colDossier: "Dossier",
		colStatus: "Status",
		colPlan: "Plan date",
		colDeadline: "Deadline",
		colActions: "Actions",
		actToday: "Plan for today",
		actWait: "Wait: set to waiting and plan later",
		actNext: "Plan for the next workday",
		actMonday: "Plan for next Monday",
		actDate: "Pick a plan date…",
		actStatus: "Change status…",
		actAssign: "Assign to a dossier…",
		previous: "Previous month",
		next: "Next month",
		thisMonth: "Today",
		overdueCount: (n: number) => `${n} overdue`,
		unplanned: (n: number) => `${n} without plan date`,
		weekdays: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
		locale: "en-GB",
	},
	nl: {
		review: "Controleren",
		agenda: "Agenda",
		incomplete: "Onvolledig",
		incompleteHint: "Geen dossier of geen actiedatum",
		overdue: "Achterstallig",
		today: "Vandaag",
		empty: "Niets te controleren. Elke open taak staat later gepland.",
		none: "Geen open taken op deze dag.",
		noProfile: "Bubble Vault: geen profiel.",
		colTask: "Taak",
		colDossier: "Dossier",
		colStatus: "Status",
		colPlan: "Actiedatum",
		colDeadline: "Deadline",
		colActions: "Acties",
		actToday: "Plan op vandaag",
		actWait: "Wachten: status waiting en later plannen",
		actNext: "Plan op de volgende werkdag",
		actMonday: "Plan op volgende maandag",
		actDate: "Kies een actiedatum…",
		actStatus: "Status wijzigen…",
		actAssign: "Aan een dossier toewijzen…",
		previous: "Vorige maand",
		next: "Volgende maand",
		thisMonth: "Vandaag",
		overdueCount: (n: number) => `${n} achterstallig`,
		unplanned: (n: number) => `${n} zonder actiedatum`,
		weekdays: ["ma", "di", "wo", "do", "vr", "za", "zo"],
		locale: "nl-NL",
	},
} as const;

/** One open task of the base. */
interface Task {
	file: TFile;
	title: string;
	status: string;
	/** YYYY-MM-DD, or "" when there is none. */
	plan: string;
	deadline: string;
	assigned: boolean;
	/** Name of the owning dossier or wiki, or "" in the inbox. */
	dossier: string;
}

/** A short local date such as "ma 7 dec", or "—". */
export function shortDate(day: string, locale: string): string {
	if (!day) return "—";
	return new Date(`${day}T00:00:00Z`).toLocaleDateString(locale, {
		weekday: "short",
		day: "numeric",
		month: "short",
		timeZone: "UTC",
	});
}

/** A note's title: frontmatter `title`, else its first H1, else the fallback. */
export function noteTitle(cache: CachedMetadata | null, fallback: string): string {
	const named: unknown = cache?.frontmatter?.title;
	const plain = typeof named === "string" ? plainTitle(named) : "";
	if (plain) return plain;
	const heading = cache?.headings?.find((h) => h.level === 1)?.heading;
	return (heading && plainTitle(heading)) || fallback;
}

/** Today in local time, YYYY-MM-DD. */
export function todayText(): string {
	return stamp(new Date()).slice(0, 10);
}

// BasesView exists since Obsidian 1.10. On an older app the import is
// undefined; a stand-in keeps this module loadable and the views unregistered.
const Base: typeof BasesView =
	typeof BasesView === "function" ? BasesView : (class {} as unknown as typeof BasesView);

abstract class TaskView extends Base {
	protected readonly plugin: BubbleVaultPlugin;
	protected readonly root: HTMLElement;
	private canWait = true;

	constructor(
		controller: QueryController,
		containerEl: HTMLElement,
		plugin: BubbleVaultPlugin,
	) {
		super(controller);
		this.plugin = plugin;
		this.root = containerEl.createDiv({ cls: "bv-tasks" });
	}

	onDataUpdated(): void {
		void this.render();
	}

	protected abstract draw(
		tasks: Task[],
		text: (typeof TEXT)[Locale],
		toml: string,
	): void;

	private async render(): Promise<void> {
		// Bases views exist from Obsidian 1.10.0; registerTaskViews only registers them there.
		if (!requireApiVersion("1.10.0")) return;
		const profile = await this.plugin.profile();
		this.root.empty();
		if (!profile) {
			this.root.createDiv({ cls: "bv-tasks-empty", text: TEXT.en.noProfile });
			return;
		}
		const info = profile.info;
		const closed = new Set(
			info.taskStates.filter((s) => s.closed).flatMap((s) => [s.id, s.label]),
		);
		const tasks: Task[] = [];
		for (const entry of this.data.data) {
			const file = entry.file;
			if (file.extension !== "md") continue;
			const cache = this.app.metadataCache.getFileCache(file);
			const fm = cache?.frontmatter ?? {};
			const raw: unknown = fm[info.taskField];
			const status = typeof raw === "string" ? raw.trim() : "";
			if (closed.has(status)) continue;
			const owner = core.captureOwner(profile.toml, file.path);
			tasks.push({
				file,
				title: noteTitle(cache, file.basename),
				status,
				plan: dayOf(fm[info.planField]),
				deadline: dayOf(fm[info.deadlineField]),
				assigned: owner !== null,
				dossier: this.ownerTitle(owner),
			});
		}
		tasks.sort(
			(a, b) =>
				(a.plan || "0").localeCompare(b.plan || "0") ||
				a.title.localeCompare(b.title),
		);
		// Wait needs its state in the profile; without it the button is left out.
		const wait = info.waitingState;
		this.canWait = info.taskStates.some((s) => s.id === wait || s.label === wait);
		this.draw(tasks, TEXT[info.locale], profile.toml);
	}

	/** The title of an owner note ("dossiers/x/x.md"), or "" in the inbox. */
	private ownerTitle(owner: string | null): string {
		if (!owner) return "";
		const slug = owner.replace(/\.md$/, "").split("/").pop() ?? "";
		// Unreachable before 1.10 (render() returns first); the lint needs the guard here too.
		if (!requireApiVersion("1.10.0")) return slug;
		const file = this.app.vault.getFileByPath(owner);
		if (!file) return slug;
		return noteTitle(this.app.metadataCache.getFileCache(file), slug);
	}

	/** The tasks as a table with their values and action buttons. */
	protected table(
		parent: HTMLElement,
		tasks: Task[],
		text: (typeof TEXT)[Locale],
	): void {
		const today = todayText();
		const table = parent
			.createDiv({ cls: "bv-task-table-wrap" })
			.createEl("table", { cls: "bv-task-table" });
		const head = table.createEl("thead").createEl("tr");
		for (const label of [
			text.colTask,
			text.colDossier,
			text.colStatus,
			text.colPlan,
			text.colDeadline,
			text.colActions,
		])
			head.createEl("th", { text: label });
		const body = table.createEl("tbody");
		for (const task of tasks) this.row(body, task, text, today);
	}

	/** One task row. */
	private row(
		body: HTMLElement,
		task: Task,
		text: (typeof TEXT)[Locale],
		today: string,
	): void {
		const row = body.createEl("tr");
		const link = row
			.createEl("td", { cls: "bv-task-title" })
			.createEl("a", { cls: "bv-task-link", text: task.title, href: "#" });
		link.addEventListener("click", (event) => {
			event.preventDefault();
			// Unreachable before 1.10 (render() returns first); the lint needs the guard here too.
			if (!requireApiVersion("1.10.0")) return;
			void this.app.workspace
				.getLeaf(event.metaKey || event.ctrlKey)
				.openFile(task.file);
		});
		row.createEl("td", { cls: "bv-task-dossier", text: task.dossier || "—" });
		row.createEl("td", { cls: "bv-task-status", text: task.status || "—" });
		const plan = row.createEl("td", {
			cls: "bv-task-date",
			text: shortDate(task.plan, text.locale),
		});
		plan.toggleClass("bv-task-late", Boolean(task.plan) && task.plan < today);
		const deadline = row.createEl("td", {
			cls: "bv-task-date",
			text: shortDate(task.deadline, text.locale),
		});
		deadline.toggleClass(
			"bv-task-late",
			Boolean(task.deadline) && task.deadline < today,
		);
		deadline.toggleClass("bv-task-due-today", task.deadline === today);

		const actions = row
			.createEl("td", { cls: "bv-task-actions-cell" })
			.createDiv({ cls: "bv-task-actions" });
		const path = task.file.path;
		const act = (
			icon: string,
			label: string,
			run: () => Promise<unknown>,
		): void => {
			const b = actions.createEl("button", { cls: "bv-task-button" });
			setIcon(b, icon);
			setTooltip(b, label);
			b.addEventListener("click", () => {
				b.disabled = true;
				void run().finally(() => (b.disabled = false));
			});
		};
		const shift = (to: Shift) => () => this.plugin.taskShift(to, path);
		act("sun", text.actToday, shift("today"));
		if (this.canWait) act("hourglass", text.actWait, () => this.plugin.taskWait(path, ""));
		act("arrow-right", text.actNext, shift("next-workday"));
		act("calendar-arrow-up", text.actMonday, shift("next-monday"));
		act("calendar", text.actDate, () =>
			this.plugin.taskDate("plan", undefined, path, ""),
		);
		act("circle-dot", text.actStatus, () =>
			this.plugin.taskStatus(undefined, "", path),
		);
		if (!task.assigned)
			act("folder-input", text.actAssign, () =>
				this.plugin.toOwner(true, undefined, path),
			);
	}
}

/** Incomplete, Overdue and Today: the tasks to check at the start of the day. */
export class ReviewView extends TaskView {
	type = REVIEW_VIEW;

	protected draw(tasks: Task[], text: (typeof TEXT)[Locale]): void {
		const today = todayText();
		const groups: Record<ReviewGroup, Task[]> = {
			incomplete: [],
			overdue: [],
			today: [],
		};
		for (const task of tasks) {
			const group = core.taskReview(task.plan, task.assigned, today);
			if (group) groups[group].push(task);
		}
		if (
			!groups.incomplete.length &&
			!groups.overdue.length &&
			!groups.today.length
		) {
			this.root.createDiv({ cls: "bv-tasks-empty", text: text.empty });
			return;
		}
		const order: [ReviewGroup, string, string | null][] = [
			["incomplete", text.incomplete, text.incompleteHint],
			["overdue", text.overdue, null],
			["today", text.today, null],
		];
		for (const [id, title, hint] of order) {
			const items = groups[id];
			if (!items.length) continue;
			const section = this.root.createDiv({
				cls: `bv-task-group bv-task-group-${id}`,
			});
			const head = section.createDiv({ cls: "bv-task-group-head" });
			head.createSpan({ cls: "bv-task-group-title", text: title });
			head.createSpan({ cls: "bv-task-count", text: String(items.length) });
			if (hint) head.createSpan({ cls: "bv-task-hint", text: hint });
			this.table(section, items, text);
		}
	}
}

/** A month grid with the number of open tasks per plan date. */
export class AgendaView extends TaskView {
	type = AGENDA_VIEW;
	private month: { year: number; month: number } | null = null;
	private selected: string | null = null;

	protected draw(tasks: Task[], text: (typeof TEXT)[Locale]): void {
		const today = todayText();
		if (!this.month) {
			this.month = {
				year: Number(today.slice(0, 4)),
				month: Number(today.slice(5, 7)) - 1,
			};
		}
		const { year, month } = this.month;
		const perDay = new Map<string, Task[]>();
		for (const task of tasks) {
			if (!task.plan) continue;
			const list = perDay.get(task.plan) ?? [];
			list.push(task);
			perDay.set(task.plan, list);
		}
		const overdue = tasks.filter((t) => t.plan && t.plan < today).length;
		const unplanned = tasks.filter((t) => !t.plan).length;

		const head = this.root.createDiv({ cls: "bv-agenda-head" });
		const nav = (icon: string, label: string, delta: number | null): void => {
			const b = head.createEl("button", { cls: "bv-task-button" });
			setIcon(b, icon);
			setTooltip(b, label);
			b.addEventListener("click", () => {
				if (delta === null) {
					this.month = null;
					this.selected = today;
				} else {
					const d = new Date(Date.UTC(year, month + delta, 1));
					this.month = { year: d.getUTCFullYear(), month: d.getUTCMonth() };
				}
				this.onDataUpdated();
			});
		};
		nav("chevron-left", text.previous, -1);
		head.createSpan({
			cls: "bv-agenda-month",
			text: new Date(Date.UTC(year, month, 1)).toLocaleDateString(text.locale, {
				month: "long",
				year: "numeric",
				timeZone: "UTC",
			}),
		});
		nav("chevron-right", text.next, 1);
		nav("calendar-check", text.thisMonth, null);
		if (overdue)
			head.createSpan({
				cls: "bv-agenda-flag bv-agenda-overdue",
				text: text.overdueCount(overdue),
			});
		if (unplanned)
			head.createSpan({
				cls: "bv-agenda-flag",
				text: text.unplanned(unplanned),
			});

		const grid = this.root.createDiv({ cls: "bv-agenda-grid" });
		text.weekdays.forEach((w, i) =>
			grid.createDiv({
				cls: `bv-agenda-weekday${i > 4 ? " bv-agenda-weekend" : ""}`,
				text: w,
			}),
		);
		monthGrid(year, month).forEach(({ day, inMonth }, i) => {
			const count = perDay.get(day)?.length ?? 0;
			const cell = grid.createDiv({ cls: "bv-agenda-day" });
			cell.toggleClass("bv-agenda-outside", !inMonth);
			cell.toggleClass("bv-agenda-weekend", i % 7 > 4);
			cell.toggleClass("bv-agenda-today", day === today);
			cell.toggleClass("bv-agenda-past", day < today && count > 0);
			cell.toggleClass("bv-agenda-selected", day === this.selected);
			cell.createSpan({
				cls: "bv-agenda-date",
				text: String(Number(day.slice(8))),
			});
			if (count)
				cell.createSpan({ cls: "bv-agenda-count", text: String(count) });
			cell.addEventListener("click", () => {
				this.selected = this.selected === day ? null : day;
				this.onDataUpdated();
			});
		});

		if (this.selected) {
			const section = this.root.createDiv({ cls: "bv-task-group" });
			const label = new Date(`${this.selected}T00:00:00Z`).toLocaleDateString(
				text.locale,
				{
					weekday: "long",
					day: "numeric",
					month: "long",
					timeZone: "UTC",
				},
			);
			const items = perDay.get(this.selected) ?? [];
			const top = section.createDiv({ cls: "bv-task-group-head" });
			top.createSpan({ cls: "bv-task-group-title", text: label });
			top.createSpan({ cls: "bv-task-count", text: String(items.length) });
			if (items.length) this.table(section, items, text);
			else section.createDiv({ cls: "bv-tasks-empty", text: text.none });
		}
	}
}

/** Register both views with Bases. */
export function registerTaskViews(plugin: BubbleVaultPlugin): void {
	if (typeof BasesView !== "function" || typeof plugin.registerBasesView !== "function") return;
	plugin.registerBasesView(REVIEW_VIEW, {
		name: "Review (Bubble Vault)",
		icon: "list-checks",
		factory: (controller, el) => new ReviewView(controller, el, plugin),
	});
	plugin.registerBasesView(AGENDA_VIEW, {
		name: "Agenda (Bubble Vault)",
		icon: "calendar-days",
		factory: (controller, el) => new AgendaView(controller, el, plugin),
	});
}
