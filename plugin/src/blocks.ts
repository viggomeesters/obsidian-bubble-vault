// The code blocks Bubble Vault renders: `wiki-toc` and the `vault-*`
// summaries and details. The markup and classes match the former
// vault-wiki-toc and vault-raw-summary plugins, so vault CSS keeps working.
import {
	type App,
	type MarkdownPostProcessorContext,
	MarkdownRenderChild,
	type Plugin,
	type TAbstractFile,
	TFile,
} from "obsidian";
import type { ProfileInfo } from "./core.ts";
import {
	type Card,
	type Frontmatter,
	INBOX_METRICS,
	type Metric,
	SOURCE_METRICS,
	TEMPLATE_METRICS,
	TOC_MIN_HEADINGS,
	count,
	detailRows,
	folderNote,
	inboxState,
	sourceState,
	taskCards,
	taskMetrics,
	taskState,
	templateIndex,
	templateState,
	tocApplies,
	tocTitle,
	totalCards,
} from "./summaries.ts";

const frontmatter = (app: App, file: TFile): Frontmatter | undefined =>
	app.metadataCache.getFileCache(file)?.frontmatter;

class WikiContents extends MarkdownRenderChild {
	private app: App;
	private file: TFile;
	private title: string;

	constructor(container: HTMLElement, app: App, file: TFile, title: string) {
		super(container);
		this.app = app;
		this.file = file;
		this.title = title;
	}

	onload(): void {
		this.registerEvent(
			this.app.metadataCache.on("changed", (file) => {
				if (file === this.file) this.render();
			}),
		);
		this.render();
	}

	private render(): void {
		const headings = (
			this.app.metadataCache.getFileCache(this.file)?.headings ?? []
		).filter(({ level }) => level === 2);
		this.containerEl.empty();
		this.containerEl.hidden = headings.length < TOC_MIN_HEADINGS;
		if (this.containerEl.hidden) return;
		const nav = this.containerEl.createEl("nav", {
			attr: { "aria-label": this.title },
		});
		nav.createEl("strong", { text: this.title });
		const list = nav.createEl("ul");
		for (const { heading } of headings) {
			const target = `#${heading}`;
			const link = list
				.createEl("li")
				.createEl("a", { text: heading, href: target });
			link.addEventListener("click", (event) => {
				event.preventDefault();
				event.stopPropagation();
				void this.app.workspace.openLinkText(
					target,
					this.file.path,
					event.metaKey || event.ctrlKey,
				);
			});
		}
	}
}

/** Counts of the notes below the index note's folder, as cards. */
class FolderSummary extends MarkdownRenderChild {
	private app: App;
	private file: TFile;
	private metrics: Metric[];
	private classify: (file: TFile, note: Frontmatter) => string | null;
	private cards: (counts: Map<string, number>) => Card[];
	private directOnly: boolean;

	constructor(
		container: HTMLElement,
		app: App,
		file: TFile,
		classify: (file: TFile, note: Frontmatter) => string | null,
		cards: (counts: Map<string, number>) => Card[],
		metrics: Metric[],
		directOnly = false,
	) {
		super(container);
		this.app = app;
		this.file = file;
		this.classify = classify;
		this.cards = cards;
		this.metrics = metrics;
		this.directOnly = directOnly;
	}

	private contains(path: string): boolean {
		const prefix = `${this.file.parent?.path}/`;
		return (
			path.startsWith(prefix) &&
			path !== this.file.path &&
			(!this.directOnly || !path.slice(prefix.length).includes("/"))
		);
	}

	onload(): void {
		const refresh = (file: TAbstractFile, previous = file.path): void => {
			if (
				file === this.file ||
				this.contains(file.path) ||
				this.contains(previous)
			)
				this.render();
		};
		this.registerEvent(
			this.app.metadataCache.on("changed", (file) => refresh(file)),
		);
		this.registerEvent(this.app.vault.on("delete", (file) => refresh(file)));
		this.registerEvent(this.app.vault.on("rename", refresh));
		this.render();
	}

	private render(): void {
		const states = this.app.vault
			.getMarkdownFiles()
			.filter((file) => this.contains(file.path))
			.map((file) => this.classify(file, frontmatter(this.app, file) ?? {}));
		this.containerEl.empty();
		const summary = this.containerEl.createEl("dl", {
			cls: "vault-raw-summary",
		});
		for (const [label, value, tone, breakdown] of this.cards(
			count(this.metrics, states),
		)) {
			const metric = summary.createDiv();
			if (tone) metric.dataset.tone = tone;
			// Task cards reflow by the block's own width (see styles.css).
			if (tone === "total") summary.addClass("vault-raw-summary-tasks");
			metric.createEl("dt", { text: label });
			metric.createEl("dd", { text: String(value) });
			if (!breakdown) continue;
			const list = metric
				.createEl("dd")
				.createEl("dl", { cls: "vault-task-breakdown" });
			for (const [status, n] of breakdown) {
				const item = list.createDiv();
				item.createEl("dt", { text: status });
				item.createEl("dd", { text: String(n) });
			}
		}
	}
}

class NoteDetail extends MarkdownRenderChild {
	private app: App;
	private file: TFile;
	private info: ProfileInfo;
	private event: boolean;

	constructor(
		container: HTMLElement,
		app: App,
		file: TFile,
		info: ProfileInfo,
		event: boolean,
	) {
		super(container);
		this.app = app;
		this.file = file;
		this.info = info;
		this.event = event;
	}

	onload(): void {
		this.registerEvent(
			this.app.metadataCache.on("changed", (file) => {
				if (file === this.file) this.render();
			}),
		);
		this.render();
	}

	private render(): void {
		this.containerEl.empty();
		const note = frontmatter(this.app, this.file);
		if (!this.event && note?.type !== "task") return;
		const kind = this.event ? "vault-event-detail" : "vault-task-detail";
		const summary = this.containerEl.createEl("dl", {
			cls: `vault-raw-summary ${kind}`,
		});
		for (const [label, value, tone] of detailRows(
			note,
			this.file.basename,
			this.event,
			this.info,
		)) {
			const metric = summary.createDiv();
			if (tone) metric.dataset.tone = tone;
			metric.createEl("dt", { text: label });
			metric.createEl("dd", { text: value });
		}
	}
}

/** Registers every code block. `info` gives the profile at render time. */
export function registerBlocks(
	plugin: Plugin,
	info: () => Promise<ProfileInfo>,
): void {
	const app = plugin.app;
	const block = (
		language: string,
		render: (
			file: TFile,
			profile: ProfileInfo,
			el: HTMLElement,
			ctx: MarkdownPostProcessorContext,
		) => void,
	): void => {
		plugin.registerMarkdownCodeBlockProcessor(
			language,
			async (source, el, ctx) => {
				if (source.trim()) return;
				const file = app.vault.getAbstractFileByPath(ctx.sourcePath);
				if (!(file instanceof TFile)) return;
				render(file, await info(), el, ctx);
			},
		);
	};

	block("wiki-toc", (file, profile, el, ctx) => {
		if (
			!tocApplies(
				file.path,
				file.basename,
				file.parent?.name,
				frontmatter(app, file),
			)
		)
			return;
		ctx.addChild(new WikiContents(el, app, file, tocTitle(profile)));
	});
	block("vault-event-detail", (file, profile, el, ctx) => {
		ctx.addChild(new NoteDetail(el, app, file, profile, true));
	});
	block("vault-task-detail", (file, profile, el, ctx) => {
		ctx.addChild(new NoteDetail(el, app, file, profile, false));
	});
	block("vault-raw-summary", (file, _profile, el, ctx) => {
		if (!file.path.endsWith("/raw/raw.md")) return;
		const classify = (f: TFile, note: Frontmatter): string | null =>
			sourceState(f.basename, note);
		const cards = (counts: Map<string, number>): Card[] =>
			totalCards("Total events", SOURCE_METRICS, counts);
		ctx.addChild(
			new FolderSummary(el, app, file, classify, cards, SOURCE_METRICS),
		);
	});
	block("vault-task-summary", (file, profile, el, ctx) => {
		if (file.basename !== file.parent?.name) return;
		const classes = frontmatter(app, file)?.cssclasses;
		if (!Array.isArray(classes) || !classes.includes("vault-dossier-dashboard"))
			return;
		const classify = (f: TFile, note: Frontmatter): string | null =>
			taskState(f.basename, note, profile);
		const cards = (counts: Map<string, number>): Card[] =>
			taskCards(profile, counts);
		ctx.addChild(
			new FolderSummary(el, app, file, classify, cards, taskMetrics(profile)),
		);
	});
	block("vault-template-summary", (file, profile, el, ctx) => {
		if (file.path !== templateIndex(profile)) return;
		const classify = (f: TFile): string | null => templateState(f.basename);
		const cards = (counts: Map<string, number>): Card[] =>
			totalCards("Totaal", TEMPLATE_METRICS, counts);
		ctx.addChild(
			new FolderSummary(el, app, file, classify, cards, TEMPLATE_METRICS, true),
		);
	});
	block("vault-inbox-summary", (file, profile, el, ctx) => {
		if (file.path !== folderNote(profile.inbox)) return;
		const inbox = file.parent?.path ?? profile.inbox;
		const classify = (f: TFile, note: Frontmatter): string | null =>
			inboxState(f.basename, note, f.parent?.path ?? "", inbox);
		const cards = (counts: Map<string, number>): Card[] =>
			totalCards("Binnengekomen", INBOX_METRICS, counts);
		ctx.addChild(
			new FolderSummary(el, app, file, classify, cards, INBOX_METRICS),
		);
	});
}
