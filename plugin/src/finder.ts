// The cockpit view: a left-sidebar view that can stand in for the file
// explorer. A header for the vault's CSS, search over events and dossiers
// with their place, the inbox with chips per kind, the dossiers with open
// work and their events, and tool buttons that run other plugins' commands.
// It reads the same lists as the task cockpit (gather.ts) and writes nothing.
import {
	type Component,
	ItemView,
	getIcon,
	Notice,
	TFile,
	TFolder,
	debounce,
	setIcon,
	setTooltip,
	type App,
	type WorkspaceLeaf,
} from "obsidian";
import { core, type ProfileInfo } from "./core.ts";
import { dossierRows } from "./cockpitlogic.ts";
import {
	INBOX_KINDS,
	type DossierWork,
	type Findable,
	type InboxKind,
	inboxKind,
	parseTools,
	search,
	shortPath,
	splitDossiers,
} from "./finderlogic.ts";
import {
	eventDay,
	gatherEvents,
	gatherTasks,
	isEventPackage,
	isTask,
} from "./gather.ts";
import { logError } from "./log.ts";
import { dayOf } from "./taskdates.ts";
import { noteTitle } from "./taskviews.ts";
import type BubbleVaultPlugin from "./main.ts";

export const FINDER_VIEW = "bubble-vault-finder";

/** Search hits shown at most. */
const HITS = 30;
/** Inbox items listed at most. */
const INBOX_ROWS = 25;
/** Events listed at most under an unfolded dossier. */
const EVENT_ROWS = 50;

const TEXT = {
	en: {
		title: "Cockpit",
		note: "Bubble Vault",
		search: "Find event or dossier",
		noHits: "Nothing found.",
		moreHits: (n: number) => `${n} more; type more to narrow down.`,
		inbox: "Inbox",
		process: "Process",
		processHint: "Open the first item",
		inboxEmpty: "The inbox is empty.",
		kinds: { mail: "Mail", recording: "Recording", note: "Note", task: "Task" } satisfies Record<
			InboxKind,
			string
		>,
		moreItems: (n: number) => `${n} more in the inbox`,
		dossiers: "Dossiers",
		tasks: (n: number) => (n === 1 ? "1 task" : `${n} tasks`),
		fresh: (n: number) => `${n} new`,
		quiet: (n: number) => (n === 1 ? "1 quiet dossier" : `${n} quiet dossiers`),
		noEvents: "No events yet.",
		moreEvents: (n: number) => `${n} more: open the dossier`,
		openDossier: "Open dossier",
		allQuiet: "No dossier has open work.",
		tools: "Tools",
		noCommand: (id: string) => `Bubble Vault: no command "${id}". Is its plugin on?`,
		cannotRun: (name: string) => `Bubble Vault: "${name}" cannot run here; it may need an open note.`,
		missing: "command not found",
		captureNote: "Quick note",
		captureTask: "Quick task",
		captureBookmark: "Quick bookmark",
		noNote: "Bubble Vault: this inbox item has no note to open.",
		event: "Event",
		dossier: "Dossier",
	},
	nl: {
		title: "Cockpit",
		note: "Bubble Vault",
		search: "Zoek event of dossier",
		noHits: "Niets gevonden.",
		moreHits: (n: number) => `Nog ${n}; typ verder om te verfijnen.`,
		inbox: "Inbox",
		process: "Verwerk",
		processHint: "Open het eerste item",
		inboxEmpty: "De inbox is leeg.",
		kinds: { mail: "Mail", recording: "Opname", note: "Notitie", task: "Taak" } satisfies Record<
			InboxKind,
			string
		>,
		moreItems: (n: number) => `Nog ${n} in de inbox`,
		dossiers: "Dossiers",
		tasks: (n: number) => (n === 1 ? "1 taak" : `${n} taken`),
		fresh: (n: number) => `${n} nieuw`,
		quiet: (n: number) => (n === 1 ? "1 rustig dossier" : `${n} rustige dossiers`),
		noEvents: "Nog geen events.",
		moreEvents: (n: number) => `Nog ${n}: open het dossier`,
		openDossier: "Open dossier",
		allQuiet: "Geen dossier heeft open werk.",
		tools: "Tools",
		noCommand: (id: string) => `Bubble Vault: geen commando "${id}". Staat de plugin aan?`,
		cannotRun: (name: string) => `Bubble Vault: "${name}" kan hier niet; het vraagt misschien een open note.`,
		missing: "commando niet gevonden",
		captureNote: "Snelle note",
		captureTask: "Snelle taak",
		captureBookmark: "Snelle bookmark",
		noNote: "Bubble Vault: dit inboxitem heeft geen note om te openen.",
		event: "Event",
		dossier: "Dossier",
	},
};
type Text = (typeof TEXT)["en"];

/** `app.commands` is not in the public API; only these parts are used. */
interface Commands {
	commands?: {
		commands?: Record<string, { name: string; icon?: string }>;
		executeCommandById(id: string): boolean;
	};
}

/** One item directly in the inbox. */
interface InboxItem {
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

/** One event under a dossier, and in the search. */
interface EventRow extends Findable {
	file: TFile;
	/** Waits to be processed into its wiki, or changed since. */
	fresh: boolean;
	task: boolean;
}

interface DossierRow extends DossierWork {
	events: EventRow[];
}

/** Everything one render needs; built from the vault, drawn without reading it again. */
interface Model {
	text: Text;
	root: string;
	inbox: InboxItem[];
	busy: DossierRow[];
	quiet: DossierRow[];
	findable: (Findable & { file: TFile })[];
	/** The most open work of one dossier, for the bars. */
	maxWork: number;
}

/**
 * The inbox the way `bvault inbox list` reads it (core `inbox::list`): every
 * package folder and loose note directly under the inbox folder, without the
 * inbox's own folder note and hidden names.
 */
function inboxItems(app: App, inbox: string): InboxItem[] {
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

function frontmatter(app: App, file: TFile | null): Record<string, unknown> {
	const fm: unknown = file ? app.metadataCache.getFileCache(file)?.frontmatter : null;
	return fm && typeof fm === "object" ? (fm as Record<string, unknown>) : {};
}

export class FinderView extends ItemView {
	private model: Model | null = null;
	private stopped = false;
	private runs = 0;
	/** Kept across renders. */
	private chip: InboxKind | null = null;
	private opened = new Set<string>();
	private quietOpen = false;
	private query = "";

	private searchEl!: HTMLInputElement;
	private hitsEl!: HTMLElement;
	private bodyEl!: HTMLElement;
	private toolsEl!: HTMLElement;
	private footerEl!: HTMLElement;
	private noteLabel!: HTMLElement;
	private readonly refresh = debounce(() => void this.render(), 800, true);

	constructor(
		leaf: WorkspaceLeaf,
		private readonly plugin: BubbleVaultPlugin,
	) {
		super(leaf);
	}

	getViewType(): string {
		return FINDER_VIEW;
	}

	getDisplayText(): string {
		return "Cockpit";
	}

	getIcon(): string {
		return "compass";
	}

	async onOpen(): Promise<void> {
		this.stopped = false;
		const root = this.contentEl;
		root.empty();
		root.addClass("bv-cockpit-view");
		const search = root.createDiv({ cls: "bv-cockpit-search" });
		setIcon(search.createSpan({ cls: "bv-cockpit-search-icon" }), "search");
		this.searchEl = search.createEl("input", {
			cls: "bv-cockpit-search-input",
			attr: { type: "search", spellcheck: "false" },
		});
		this.searchEl.addEventListener("input", () => {
			this.query = this.searchEl.value;
			this.drawHits();
		});
		this.searchEl.addEventListener("keydown", (e) => {
			if (e.key === "Escape") {
				this.searchEl.value = "";
				this.query = "";
				this.drawHits();
			} else if (e.key === "Enter") {
				this.hitsEl.querySelector<HTMLElement>(".bv-cockpit-hit")?.click();
			}
		});
		this.hitsEl = root.createDiv({ cls: "bv-cockpit-hits" });
		this.toolsEl = root.createDiv({ cls: "bv-cockpit-tools" });
		this.drawTools();
		// The vault's CSS puts its logo here (and may move it with `order`); the plugin draws nothing in it.
		root.createDiv({ cls: "bv-cockpit-header" });
		// The open note's panel, as in the Bubble Vault sidebar, folded on request.
		const note = root.createDiv({ cls: "bv-cockpit-note" });
		const toggle = note.createEl("button", { cls: "bv-cockpit-note-toggle" });
		setIcon(toggle.createSpan({ cls: "bv-cockpit-chevron" }), "chevron-right");
		this.noteLabel = toggle.createSpan({ cls: "bv-cockpit-section-title", text: TEXT.en.note });
		const panel = note.createDiv({ cls: "bv-cockpit-note-body" });
		// A folded panel is unloaded, so it listens to nothing and draws nothing.
		let child: Component | null = null;
		const fold = () => {
			const open = !this.plugin.finder.noteFolded;
			note.toggleClass("is-open", open);
			toggle.setAttr("aria-expanded", String(open));
			if (open && !child) child = this.addChild(this.plugin.notePanel(panel, true));
			else if (!open && child) {
				this.removeChild(child);
				child = null;
				panel.empty();
			}
		};
		fold();
		toggle.addEventListener("click", () => {
			this.plugin.finder.noteFolded = !this.plugin.finder.noteFolded;
			fold();
			void this.plugin.saveFinder(false);
		});
		this.bodyEl = root.createDiv({ cls: "bv-cockpit-body" });
		// The profile in use and the vault checks, below everything else.
		this.footerEl = root.createDiv({ cls: "bv-cockpit-footer" });

		const cache = this.app.metadataCache;
		const vault = this.app.vault;
		this.registerEvent(cache.on("changed", () => this.refresh()));
		this.registerEvent(vault.on("create", () => this.refresh()));
		this.registerEvent(vault.on("delete", () => this.refresh()));
		this.registerEvent(vault.on("rename", () => this.refresh()));
		this.app.workspace.onLayoutReady(() => void this.render());
	}

	async onClose(): Promise<void> {
		this.stopped = true;
		this.refresh.cancel();
		this.contentEl.empty();
	}

	/** Read the vault again and draw everything below the search field. */
	async render(): Promise<void> {
		if (this.stopped) return;
		const run = ++this.runs;
		// The view redraws on every change: a broken profile is logged, not announced each time.
		const profile = await this.plugin.profile(true);
		if (this.stopped || run !== this.runs) return;
		// The profile line also says when the profile is broken.
		this.plugin.statusBar(this.footerEl, profile, () => void this.render());
		if (!profile) return;
		try {
			this.model = this.build(profile.toml, profile.info);
		} catch (error) {
			void logError("cockpit", error);
			return;
		}
		const text = this.model.text;
		this.searchEl.placeholder = text.search;
		this.searchEl.setAttr("aria-label", text.search);
		this.noteLabel.setText(text.note);
		this.drawTools();
		this.drawHits();
		this.drawBody();
	}

	/** The inbox, the dossiers with their work and events, and what search finds. */
	private build(toml: string, info: ProfileInfo): Model {
		const app = this.app;
		const text = info.locale === "nl" ? TEXT.nl : TEXT.en;
		const page = core.noteOwners(toml, "", []).dossiers;
		const root = page.includes("/") ? page.slice(0, page.lastIndexOf("/")) : "";
		const wikis = this.plugin
			.wikis(toml)
			.filter((w) => !root || w.path.startsWith(`${root}/`));

		const { open } = gatherTasks(app, toml, info, "cockpit");
		const { notes } = gatherEvents(app, toml, info, "cockpit");
		const pending = new Map(notes.map((n) => [n.path, n.pending]));
		// Every event package, open tasks included, for the lists and the search.
		const events: EventRow[] = [];
		for (const file of app.vault.getMarkdownFiles()) {
			if (!isEventPackage(file)) continue;
			const fm = frontmatter(app, file);
			events.push({
				kind: "event",
				file,
				path: file.path,
				title: noteTitle(app.metadataCache.getFileCache(file), file.basename),
				day: eventDay(file, fm),
				fresh: pending.get(file.path) ?? false,
				task: isTask(fm),
			});
		}
		const owners = core.captureOwners(toml, [
			...open.map((t) => t.file.path),
			...events.map((e) => e.path),
		]);
		const eventOwner = (i: number) => owners[open.length + i] ?? null;
		const counts = dossierRows(
			wikis,
			open.map((_, i) => ({ owner: owners[i] ?? null, closed: false })),
			events.map((e, i) => ({ owner: eventOwner(i), pending: e.fresh })),
			true,
		);
		const byOwner = new Map<string, EventRow[]>();
		events.forEach((e, i) => {
			const owner = eventOwner(i);
			if (owner) byOwner.set(owner, [...(byOwner.get(owner) ?? []), e]);
		});
		const rows: DossierRow[] = counts.map((r) => ({
			path: r.path,
			title: r.title,
			openTasks: r.openTasks,
			newEvents: r.pendingEvents,
			events: (byOwner.get(r.path) ?? []).sort(
				(a, b) => b.day.localeCompare(a.day) || a.title.localeCompare(b.title),
			),
		}));
		const { busy, quiet } = splitDossiers(rows);
		const findable: (Findable & { file: TFile })[] = [...events];
		for (const w of wikis) {
			const file = app.vault.getFileByPath(w.path);
			if (file) findable.push({ kind: "dossier", title: w.title, path: w.path, day: "", file });
		}
		const maxWork = Math.max(0, ...busy.map((r) => r.openTasks + r.newEvents));
		return { text, root, inbox: inboxItems(app, info.inbox), busy, quiet, findable, maxWork };
	}

	private openNote(file: TFile, e: MouseEvent | KeyboardEvent): void {
		void this.app.workspace.getLeaf(e.metaKey || e.ctrlKey).openFile(file);
	}

	/** A row that opens a note: a link with its title and a muted path below. */
	private link(
		parent: HTMLElement,
		cls: string,
		file: TFile,
		title: string,
		where: string,
		icon: string,
	): HTMLElement {
		const a = parent.createEl("a", { cls, href: "#" });
		setIcon(a.createSpan({ cls: "bv-cockpit-icon" }), icon);
		const words = a.createSpan({ cls: "bv-cockpit-words" });
		words.createSpan({ cls: "bv-cockpit-name", text: title });
		if (where) words.createSpan({ cls: "bv-cockpit-path", text: where });
		setTooltip(a, file.path);
		a.addEventListener("click", (e) => {
			e.preventDefault();
			this.openNote(file, e);
		});
		return a;
	}

	private drawHits(): void {
		const model = this.model;
		this.hitsEl.empty();
		const query = this.query.trim();
		this.contentEl.toggleClass("is-searching", !!query);
		if (!model || !query) return;
		const { hits, total } = search(query, model.findable, HITS);
		if (!hits.length) {
			this.hitsEl.createDiv({ cls: "bv-cockpit-empty", text: model.text.noHits });
			return;
		}
		for (const h of hits)
			this.link(
				this.hitsEl,
				`bv-cockpit-hit is-${h.kind}`,
				h.file,
				h.title,
				shortPath(h.path, model.root),
				h.kind === "dossier" ? "folder" : "calendar",
			);
		if (total > hits.length)
			this.hitsEl.createDiv({ cls: "bv-cockpit-more", text: model.text.moreHits(total - hits.length) });
	}

	/** A section with its heading and count; returns the heading and the body. */
	private section(
		key: string,
		title: string,
		count: number | null,
	): { head: HTMLElement; body: HTMLElement } {
		const section = this.bodyEl.createDiv({ cls: "bv-cockpit-section", attr: { "data-section": key } });
		const head = section.createDiv({ cls: "bv-cockpit-section-head" });
		head.createSpan({ cls: "bv-cockpit-section-title", text: title });
		if (count !== null) head.createSpan({ cls: "bv-cockpit-count", text: String(count) });
		return { head, body: section.createDiv({ cls: "bv-cockpit-section-body" }) };
	}

	private drawBody(): void {
		const model = this.model;
		if (!model) return;
		const top = this.contentEl.scrollTop;
		this.bodyEl.empty();
		this.drawInbox(model);
		this.drawDossiers(model);
		this.contentEl.scrollTop = top;
	}

	private drawInbox(model: Model): void {
		const { text, inbox } = model;
		const { head, body } = this.section("inbox", text.inbox, inbox.length);
		if (this.chip && !inbox.some((i) => i.kind === this.chip)) this.chip = null;
		const shown = this.chip ? inbox.filter((i) => i.kind === this.chip) : inbox;
		const go = head.createEl("button", { cls: "bv-cockpit-process", text: text.process });
		setTooltip(go, text.processHint);
		go.disabled = !shown.length;
		go.addEventListener("click", (e) => {
			const first = shown.find((i) => i.file);
			if (first?.file) this.openNote(first.file, e);
			else new Notice(text.noNote);
		});
		if (!inbox.length) {
			body.createDiv({ cls: "bv-cockpit-empty", text: text.inboxEmpty });
			return;
		}
		const chips = body.createDiv({ cls: "bv-cockpit-chips" });
		for (const kind of INBOX_KINDS) {
			const n = inbox.filter((i) => i.kind === kind).length;
			if (!n) continue;
			const chip = chips.createEl("button", {
				cls: "bv-cockpit-chip",
				attr: { "data-kind": kind, "aria-pressed": String(this.chip === kind) },
			});
			chip.toggleClass("is-active", this.chip === kind);
			chip.createSpan({ text: text.kinds[kind] });
			chip.createSpan({ cls: "bv-cockpit-chip-count", text: String(n) });
			chip.addEventListener("click", () => {
				this.chip = this.chip === kind ? null : kind;
				this.drawBody();
			});
		}
		const list = body.createDiv({ cls: "bv-cockpit-list" });
		for (const item of shown.slice(0, INBOX_ROWS)) {
			const icon = KIND_ICON[item.kind];
			if (item.file) {
				this.link(list, "bv-cockpit-item", item.file, item.title, "", icon).setAttr(
					"data-kind",
					item.kind,
				);
			} else {
				const row = list.createDiv({ cls: "bv-cockpit-item is-missing", attr: { "data-kind": item.kind } });
				setIcon(row.createSpan({ cls: "bv-cockpit-icon" }), icon);
				row.createSpan({ cls: "bv-cockpit-name", text: item.title });
			}
		}
		if (shown.length > INBOX_ROWS)
			list.createDiv({ cls: "bv-cockpit-more", text: text.moreItems(shown.length - INBOX_ROWS) });
	}

	private drawDossiers(model: Model): void {
		const { text, busy, quiet } = model;
		const { body } = this.section("dossiers", text.dossiers, busy.length);
		if (!busy.length) body.createDiv({ cls: "bv-cockpit-empty", text: text.allQuiet });
		const list = body.createDiv({ cls: "bv-cockpit-dossiers" });
		for (const row of busy) this.dossier(list, row, model);
		if (!quiet.length) return;
		const fold = body.createDiv({ cls: "bv-cockpit-quiet" });
		fold.toggleClass("is-open", this.quietOpen);
		const toggle = fold.createEl("button", {
			cls: "bv-cockpit-quiet-toggle",
			attr: { "aria-expanded": String(this.quietOpen) },
		});
		setIcon(toggle.createSpan({ cls: "bv-cockpit-chevron" }), "chevron-right");
		toggle.createSpan({ text: text.quiet(quiet.length) });
		toggle.addEventListener("click", () => {
			this.quietOpen = !this.quietOpen;
			this.drawBody();
		});
		if (this.quietOpen) {
			const rest = fold.createDiv({ cls: "bv-cockpit-dossiers" });
			for (const row of quiet) this.dossier(rest, row, model);
		}
	}

	/** One dossier: a fold button with its badges, and its events when unfolded. */
	private dossier(parent: HTMLElement, row: DossierRow, model: Model): void {
		const { text } = model;
		const open = this.opened.has(row.path);
		const el = parent.createDiv({ cls: "bv-cockpit-dossier", attr: { "data-path": row.path } });
		el.toggleClass("is-open", open);
		el.toggleClass("is-quiet", row.openTasks + row.newEvents === 0);
		const head = el.createDiv({ cls: "bv-cockpit-dossier-head" });
		const toggle = head.createEl("button", {
			cls: "bv-cockpit-dossier-toggle",
			attr: { "aria-expanded": String(open) },
		});
		setIcon(toggle.createSpan({ cls: "bv-cockpit-chevron" }), "chevron-right");
		toggle.createSpan({ cls: "bv-cockpit-name", text: row.title });
		const badges = toggle.createSpan({ cls: "bv-cockpit-badges" });
		const badge = (cls: string, icon: string, n: number, label: string) => {
			const b = badges.createSpan({ cls: `bv-cockpit-badge ${cls}` });
			setIcon(b.createSpan({ cls: "bv-cockpit-badge-icon" }), icon);
			b.createSpan({ cls: "bv-cockpit-badge-count", text: String(n) });
			setTooltip(b, label);
		};
		if (row.openTasks) badge("is-tasks", "list-checks", row.openTasks, text.tasks(row.openTasks));
		if (row.newEvents) badge("is-new", "sparkles", row.newEvents, text.fresh(row.newEvents));
		// A bar under the row: its open work against the busiest dossier.
		const work = row.openTasks + row.newEvents;
		if (work && model.maxWork)
			el.createDiv({ cls: "bv-cockpit-work" }).setCssProps({
				"--bv-cockpit-work": String(work / model.maxWork),
			});
		toggle.addEventListener("click", () => {
			if (!this.opened.delete(row.path)) this.opened.add(row.path);
			this.drawBody();
		});
		const wiki = this.app.vault.getFileByPath(row.path);
		if (wiki) {
			const go = head.createEl("button", { cls: "bv-cockpit-open clickable-icon" });
			setIcon(go, "file-text");
			setTooltip(go, text.openDossier);
			go.setAttr("aria-label", text.openDossier);
			go.addEventListener("click", (e) => this.openNote(wiki, e));
		}
		if (!open) return;
		const events = el.createDiv({ cls: "bv-cockpit-events" });
		if (!row.events.length) events.createDiv({ cls: "bv-cockpit-empty", text: text.noEvents });
		for (const e of row.events.slice(0, EVENT_ROWS)) {
			const a = this.link(
				events,
				"bv-cockpit-event",
				e.file,
				e.title,
				shortPath(e.path, model.root),
				e.task ? "square-check" : "calendar",
			);
			a.toggleClass("is-new", e.fresh);
			a.toggleClass("is-task", e.task);
		}
		if (row.events.length > EVENT_ROWS && wiki)
			this.link(events, "bv-cockpit-more", wiki, text.moreEvents(row.events.length - EVENT_ROWS), "", "more-horizontal");
	}

	/**
	 * The tool buttons in one compact row under the search field: capture
	 * first (note, task, bookmark), then the tools of the settings.
	 */
	private drawTools(): void {
		const text = this.model?.text ?? TEXT.en;
		const el = this.toolsEl;
		el.empty();
		const tools = parseTools(this.plugin.finder.tools);
		el.setAttr("aria-label", text.tools);
		const capture = (icon: string, label: string, run: () => void) => {
			const b = el.createEl("button", { cls: "bv-cockpit-tool bv-cockpit-capture clickable-icon" });
			setIcon(b, icon);
			setTooltip(b, label);
			b.addEventListener("click", run);
		};
		capture("sticky-note", text.captureNote, () => void this.plugin.capture(false));
		capture("square-check", text.captureTask, () => void this.plugin.capture(true));
		capture("bookmark", text.captureBookmark, () => void this.plugin.bookmark());
		if (tools.length) el.createSpan({ cls: "bv-cockpit-tools-rule" });
		const commands = (this.app as unknown as Commands).commands;
		for (const tool of tools) {
			const known = commands?.commands?.[tool.command];
			const b = el.createEl("button", {
				cls: "bv-cockpit-tool clickable-icon",
				attr: { "data-command": tool.command },
			});
			b.toggleClass("is-missing", !known);
			// A misspelt icon name would leave an empty button: take the first that exists.
			const icon = known ? [tool.icon, known.icon].find((i) => i && getIcon(i)) : "circle-alert";
			// A command without an icon shows the first letter of its label.
			if (icon) setIcon(b, icon);
			else b.createSpan({ cls: "bv-cockpit-tool-letter", text: (tool.label || tool.command).charAt(0).toUpperCase() });
			setTooltip(b, known ? tool.label : `${tool.label} (${text.missing})`);
			b.addEventListener("click", () => {
				const now = commands?.commands?.[tool.command];
				if (!now) new Notice(text.noCommand(tool.command));
				else if (!commands?.executeCommandById(tool.command)) new Notice(text.cannotRun(now.name));
			});
		}
	}
}

const KIND_ICON: Record<InboxKind, string> = {
	mail: "mail",
	recording: "mic",
	note: "sticky-note",
	task: "square-check",
};
