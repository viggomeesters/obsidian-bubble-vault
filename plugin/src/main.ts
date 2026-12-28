import {
	type App,
	Component,
	type Editor,
	FuzzySuggestModal,
	ItemView,
	MarkdownView,
	Menu,
	Modal,
	Notice,
	type ObsidianProtocolData,
	Platform,
	Plugin,
	type TAbstractFile,
	Setting,
	TFile,
	TFolder,
	type WorkspaceLeaf,
	normalizePath,
	setIcon,
	setTooltip,
} from "obsidian";
import {
	CHECKER_VIEW,
	CheckerView,
	type Scope,
	applyCheckedFix,
	applyFix,
	findings,
	fixNote,
	prompt,
	wikisPrompt,
	referenceTexts,
	ruleName,
	vaultBase,
} from "./checker.ts";
import {
	type AddPlan,
	type AddTarget,
	type Finding,
	type NoteKind,
	core,
	type ProfileInfo,
	type Shift,
} from "./core.ts";
import { registerBlocks } from "./blocks.ts";
import { noteTitle, registerTaskViews, shortDate, todayText } from "./taskviews.ts";
import { quickActions, targetsOf } from "./cockpitlogic.ts";
import {
	ACTION_TEXT,
	copyTaskPrompt,
	ownerTitle,
	runner,
	startTask,
	taskMenu,
	taskRef,
} from "./taskactions.ts";
import {
	COCKPIT_VIEW,
	CockpitView,
	type Dossier,
} from "./cockpit.ts";
import { log, logError, startLog } from "./log.ts";
import { Redraw } from "./redraw.ts";
import { createApi } from "./api.ts";
import type { BubbleVaultApi } from "./apilogic.ts";
import { minimalEdit, selectedLines, stamp } from "./diff.ts";
import {
	attachmentName,
	imageExtension,
	imagePath,
	inActivity,
	type ClipboardImage,
	clipboardImages,
} from "./images.ts";
import { type Dragged, dropLinks } from "./drops.ts";
import { hotkeyLabel, submitOnEnter } from "./keys.ts";
import { pasteShots, type Shots } from "./shots.ts";
import { checkReport, fixState, looseMessage } from "./state.ts";
import { BubbleVaultSettingTab, PROFILE_PATH } from "./settings.ts";
import { FINDER_VIEW, FinderView } from "./finder.ts";
import { type FinderSettings, finderSettings } from "./finderlogic.ts";

const VIEW_TYPE = "bubble-vault-actions";
const KIND_LABEL: Record<NoteKind, string> = {
	navigation: "Navigation",
	wiki: "Wiki",
	event: "Event",
	daily: "Daily",
};
const KIND_ICON: Record<NoteKind, string> = {
	navigation: "compass",
	wiki: "folder",
	event: "calendar",
	daily: "calendar-days",
};
const ADD_LABEL: Record<AddTarget, string> = {
	wiki: "New wiki",
	event: "New event",
	bubble: "New bubble",
};
/** The add button in the cockpit, next to its plus icon. */
const ADD_SHORT: Record<AddTarget, string> = { wiki: "Wiki", event: "Event", bubble: "Bubble" };
const SOURCE_ADD = "Add Bubble";
const SOURCE_TO_BUBBLES = "Note to Bubbles";

type DateAction = "plan" | "today" | "deadline";
const DATE_LABEL: Record<DateAction, string> = {
	plan: "Plan",
	today: "Today",
	deadline: "Deadline",
};

interface Profile {
	toml: string;
	info: ProfileInfo;
	/** False when no profile file exists and the defaults apply. */
	custom: boolean;
}

/** Where an action writes: the open editor, or a file on disk. */
type Target = { editor: Editor; file: TFile } | { editor: null; file: TFile };

export default class BubbleVaultPlugin extends Plugin {
	/** The plugin API for other plugins (docs/plugin-api.md); set on load. */
	api: BubbleVaultApi | null = null;
	/** The cockpit view's settings, kept in the plugin's data. */
	finder: FinderSettings = finderSettings(null);

	async onload(): Promise<void> {
		this.finder = finderSettings(await this.loadData());
		this.api = createApi(this.app, (toml, title) => this.makeWiki(toml, title));
		this.register(() => (this.api = null));
		startLog(this.app.vault.adapter);
		this.register(() => startLog(null));
		this.registerView(VIEW_TYPE, (leaf) => new ActionsView(leaf, this));
		registerTaskViews(this);
		this.registerView(COCKPIT_VIEW, (leaf) => new CockpitView(leaf, this));
		this.registerView(FINDER_VIEW, (leaf) => new FinderView(leaf, this));
		this.registerView(
			CHECKER_VIEW,
			(leaf) =>
				new CheckerView(leaf, async () => (await this.profile())?.toml ?? null),
		);

		// Every tile of a `[!navigation]` block gets the one profile icon and
		// the one tile style of styles.css; shortcuts and locations stay as they are.
		this.registerMarkdownPostProcessor(async (el) => {
			const blocks = Array.from(
				el.querySelectorAll<HTMLElement>('.callout[data-callout="navigation"]'),
			).filter((b) => !b.getAttribute("data-callout-metadata"));
			if (blocks.length === 0) return;
			const icon = await this.tileIcon();
			for (const block of blocks) navigationTiles(block, icon);
		});

		registerBlocks(this, () => this.renderInfo());

		this.addRibbonIcon(
			"message-square-plus",
			"Bubble Vault",
			() => void this.showSidebar(),
		);
		this.addCommand({
			id: "open-sidebar",
			name: "Open sidebar",
			icon: "message-square-plus",
			callback: () => void this.showSidebar(),
		});
		this.addRibbonIcon("list-checks", "Task cockpit", () => void this.showCockpit());
		this.addCommand({
			id: "tasks.cockpit",
			name: "Open task cockpit",
			icon: "list-checks",
			callback: () => void this.showCockpit(),
		});
		this.addCommand({
			id: "cockpit.open",
			name: "Open cockpit",
			icon: "compass",
			callback: () => void this.showFinder(true),
		});
		this.addCommand({
			id: "note.fix",
			name: "Fix this note",
			icon: "wand-sparkles",
			callback: () => void this.fixNote(),
		});
		this.addCommand({
			id: "note.add",
			name: "Add to this note",
			icon: "plus",
			callback: () => void this.add(),
		});
		this.addCommand({
			id: "bubble.add",
			name: "Add bubble",
			icon: "message-square-plus",
			callback: () => void this.addBubble(),
		});
		this.addCommand({
			id: "note.ai-prompt",
			name: "AI prompt",
			icon: "bot",
			callback: () => void this.aiPrompt(),
		});
		this.addCommand({
			id: "vault.ai-prompt",
			name: "AI prompt for all dossiers",
			icon: "bot",
			callback: () => void this.aiPromptAll(),
		});
		this.addCommand({
			id: "note.to-bubbles",
			name: "Note to bubbles",
			icon: "messages-square",
			callback: () => void this.noteToBubbles(),
		});
		this.addCommand({
			id: "capture.note",
			name: "Quick note",
			icon: "sticky-note",
			callback: () => void this.capture(false),
		});
		this.addCommand({
			id: "capture.task",
			name: "Quick task",
			icon: "square-check",
			callback: () => void this.capture(true),
		});
		this.addCommand({
			id: "capture.bookmark",
			name: "Quick bookmark",
			icon: "bookmark",
			callback: () => void this.bookmark(),
		});
		this.addCommand({
			id: "task.status",
			name: "Task: set status",
			icon: "circle-dot",
			callback: () => void this.taskStatus(),
		});
		this.addCommand({
			id: "task.plan",
			name: "Task: plan for a day",
			icon: "calendar-clock",
			callback: () => void this.taskDate("plan"),
		});
		this.addCommand({
			id: "task.today",
			name: "Task: plan for today",
			icon: "sun",
			callback: () => void this.taskDate("today"),
		});
		this.addCommand({
			id: "task.wait",
			name: "Task: wait",
			icon: "hourglass",
			callback: () => void this.taskWait(),
		});
		this.addCommand({
			id: "task.deadline",
			name: "Task: set deadline",
			icon: "flag",
			callback: () => void this.taskDate("deadline"),
		});
		this.addCommand({
			id: "task.from-selection",
			name: "Task from selection",
			icon: "list-plus",
			callback: () => void this.taskFromSelection(),
		});
		this.addCommand({
			id: "task.new",
			name: "New task",
			icon: "square-plus",
			callback: () => void this.newTask(),
		});
		this.addCommand({
			id: "task.convert-to-task",
			name: "Convert to task",
			icon: "square-check",
			callback: () => void this.convert("task"),
		});
		this.addCommand({
			id: "task.convert-to-note",
			name: "Convert to note",
			icon: "sticky-note",
			callback: () => void this.convert("note"),
		});
		this.addCommand({
			id: "note.move",
			name: "Move note",
			icon: "folder-input",
			callback: () => void this.moveNote(),
		});
		this.addCommand({
			id: "note.assign",
			name: "Assign to dossier",
			icon: "folder-symlink",
			callback: () => void this.toOwner(true),
		});
		this.addCommand({
			id: "check.note",
			name: "Check this note",
			icon: "file-search",
			callback: () => void this.check("note"),
		});
		this.addCommand({
			id: "check.folder",
			name: "Check this folder",
			icon: "folder-search",
			callback: () => void this.check("folder"),
		});
		this.addCommand({
			id: "check.vault",
			name: "Check vault",
			icon: "scan-search",
			callback: () => void this.check("vault"),
		});
		this.addCommand({
			id: "report.folder",
			name: "Check report: this folder",
			icon: "folder-search",
			callback: () => void this.checkReport("folder"),
		});
		this.addCommand({
			id: "report.vault",
			name: "Check report: whole vault",
			icon: "scan-search",
			callback: () => void this.checkReport("vault"),
		});

		// Paste an image into an event, or under Activity, and it becomes a
		// bubble. In reading view pasted text becomes a bubble too.
		this.registerEvent(
			this.app.workspace.on("editor-paste", (evt, editor, info) => {
				if (evt.defaultPrevented || !info.file) return;
				const images = clipboardImages(evt.clipboardData);
				if (!images.length || this.toml === null) return;
				const toml = this.toml;
				const kind = core.noteKind(toml, info.file.path);
				const activity =
					kind === "event" ||
					(kind === "wiki" &&
						inActivity(editor.getValue(), editor.getCursor().line, core.loadProfile(toml).heading));
				if (!activity) return;
				evt.preventDefault();
				void this.pasteBubble(images, "", info.file.path);
			}),
		);
		this.registerDomEvent(activeDocument, "paste", (evt) => {
			if (evt.defaultPrevented || this.toml === null) return;
			const view = this.app.workspace.getActiveViewOfType(MarkdownView);
			if (!view?.file || view.getMode() !== "preview") return;
			const into = evt.target;
			// Reading view often leaves the focus on the body.
			if (!(into instanceof Node) || !(view.containerEl.contains(into) || into === activeDocument.body))
				return;
			if (into.instanceOf(HTMLElement) && into.closest("input, textarea, [contenteditable='true']")) return;
			const kind = core.noteKind(this.toml, view.file.path);
			if (kind !== "event" && kind !== "wiki") return;
			const images = clipboardImages(evt.clipboardData);
			const text = evt.clipboardData?.getData("text/plain") ?? "";
			if (!images.length && !text.trim()) return;
			evt.preventDefault();
			void this.pasteBubble(images, text, view.file.path);
		});
		// Drop vault files (from the file explorer or another file list) on an
		// event or a daily, or under Activity of a dossier, and they become one
		// bubble that links to them. Capture: the editor and the workspace
		// would take the drop first.
		this.registerDomEvent(
			activeDocument,
			"dragover",
			(evt) => {
				if (!this.dropTarget(evt)) return;
				// Without this a dragged folder may not be dropped at all.
				evt.preventDefault();
				evt.stopPropagation();
				if (evt.dataTransfer) evt.dataTransfer.dropEffect = "link";
			},
			{ capture: true },
		);
		this.registerDomEvent(
			activeDocument,
			"drop",
			(evt) => {
				const drop = this.dropTarget(evt);
				if (!drop) return;
				evt.preventDefault();
				evt.stopPropagation();
				void this.dropBubble(drop.items, drop.path);
			},
			{ capture: true },
		);
		this.app.workspace.onLayoutReady(() => {
			void this.profile();
			if (this.finder.openOnStartup) void this.showFinder(false);
		});
		// Keep the cached profile current for the paste handlers.
		this.registerEvent(this.app.workspace.on("file-open", () => void this.profile()));

		this.addSettingTab(new BubbleVaultSettingTab(this.app, this));

		this.registerObsidianProtocolHandler(
			"bubble-vault",
			(params) => void this.handleUri(params),
		);
	}

	/**
	 * The cockpit view in the left sidebar: the open one, else a new one,
	 * the front tab of its group. `reveal` also opens a collapsed sidebar
	 * and focuses it; on startup the sidebar is left as it is.
	 */
	async showFinder(reveal: boolean): Promise<void> {
		const existing = this.app.workspace.getLeavesOfType(FINDER_VIEW)[0];
		const leaf = existing ?? this.app.workspace.getLeftLeaf(false);
		if (!leaf) return;
		if (!existing) await leaf.setViewState({ type: FINDER_VIEW, active: true });
		if (reveal) await this.app.workspace.revealLeaf(leaf);
	}

	/**
	 * The open note's panel. `compact` is the cockpit's form: the note's
	 * checks, its main action and a menu with the rest, without the heading,
	 * the capture bar and the profile line, which the cockpit draws itself.
	 */
	notePanel(el: HTMLElement, compact = false): Component {
		return new NotePanel(this.app, this, el, compact);
	}

	/** The open note's title, and its kind with an icon; null when no note is open. */
	async noteHead(): Promise<{ title: string; kind: string; icon: string } | null> {
		const file = this.app.workspace.getActiveFile();
		if (!file) return null;
		const title = noteTitle(this.app.metadataCache.getFileCache(file), file.basename);
		const plain = { title, kind: file.extension === "md" ? "Note" : "File", icon: "file" };
		const profile = file.extension === "md" ? await this.profile(true) : null;
		if (!profile) return plain;
		try {
			const kind = core.noteKind(profile.toml, file.path);
			if (kind === "event" && core.taskInfo(profile.toml, await this.app.vault.cachedRead(file)).isTask)
				return { title, kind: "Task", icon: "square-check" };
			return kind ? { title, kind: KIND_LABEL[kind], icon: KIND_ICON[kind] } : plain;
		} catch (error) {
			logRenderError(error, file.path);
			return plain;
		}
	}

	/**
	 * The profile line: the profile in use, a check of the folder or the
	 * vault (these write a report note in the inbox) and a reload. Takes the
	 * profile the caller loaded (null when it is broken) and draws at once.
	 */
	statusBar(footer: HTMLElement, profile: Profile | null, reload: () => void): void {
		footer.empty();
		footer.addClass("bv-status");
		footer.toggleClass("bv-status-error", !profile);
		const profileText = footer.createSpan({ cls: "bv-status-text" });
		profileText.setText(
			!profile
				? `Profile: error in ${PROFILE_PATH}`
				: profile.custom
					? `Profile: ${PROFILE_PATH} · ${profile.info.author}`
					: `Profile: defaults (no ${PROFILE_PATH})`,
		);
		const tool = (icon: string, hint: string, run: () => void) => {
			const el = footer.createEl("button", {
				cls: "bv-reload clickable-icon",
				attr: { "aria-label": hint },
			});
			setIcon(el, icon);
			el.addEventListener("click", run);
		};
		const name = (id: string) => commandTooltip(this.app, `${this.manifest.id}:${id}`, id);
		footer.createSpan({ cls: "bv-status-label", text: "Check" });
		tool("folder-search", name("report.folder"), () => void this.checkReport("folder"));
		tool("scan-search", name("report.vault"), () => void this.checkReport("vault"));
		footer.createSpan({ cls: "bv-status-rule" });
		tool("refresh-cw", "Reload", reload);
	}

	/** Save the cockpit view's settings and, unless told not to, draw open cockpits again. */
	async saveFinder(redraw = true): Promise<void> {
		const data: unknown = await this.loadData();
		const saved = data && typeof data === "object" ? (data as Record<string, unknown>) : {};
		await this.saveData({ ...saved, cockpit: this.finder });
		if (!redraw) return;
		for (const leaf of this.app.workspace.getLeavesOfType(FINDER_VIEW))
			if (leaf.view instanceof FinderView) leaf.view.refresh();
	}

	/** Draw the open cockpits again; one out of view waits until it shows. */
	private refreshCockpits(): void {
		for (const type of [FINDER_VIEW, COCKPIT_VIEW])
			for (const { view } of this.app.workspace.getLeavesOfType(type))
				if (view instanceof FinderView || view instanceof CockpitView) view.refresh();
	}

	async showSidebar(): Promise<void> {
		const existing = this.app.workspace.getLeavesOfType(VIEW_TYPE)[0];
		const leaf = existing ?? this.app.workspace.getRightLeaf(false);
		if (!leaf) return;
		if (!existing) await leaf.setViewState({ type: VIEW_TYPE, active: true });
		await this.app.workspace.revealLeaf(leaf);
	}

	/** Open the checker on the active note, its folder or the whole vault. */
	async check(kind: Scope["kind"]): Promise<void> {
		let scope: Scope = { kind: "vault" };
		if (kind !== "vault") {
			const file = this.app.workspace.getActiveFile();
			if (!file) {
				new Notice("Bubble Vault: open a note first.");
				return;
			}
			scope =
				kind === "note"
					? { kind, path: file.path }
					: { kind, path: file.parent?.path === "/" ? "" : (file.parent?.path ?? "") };
		}
		const existing = this.app.workspace.getLeavesOfType(CHECKER_VIEW)[0];
		const leaf = existing ?? this.app.workspace.getRightLeaf(false);
		if (!leaf) return;
		await leaf.setViewState({ type: CHECKER_VIEW, active: true, state: { scope } });
		await this.app.workspace.revealLeaf(leaf);
	}

	/**
	 * Check the active note's folder (and everything under it) or the whole
	 * vault, and keep the findings as a report note in the inbox.
	 */
	async checkReport(kind: "folder" | "vault"): Promise<void> {
		let scope: Scope = { kind: "vault" };
		if (kind === "folder") {
			const file = this.app.workspace.getActiveFile();
			if (!file) {
				new Notice("Bubble Vault: open a note first.");
				return;
			}
			// A package note checks the folder around its package.
			let folder = file.parent;
			if (folder && folder.name === file.basename) folder = folder.parent;
			scope = { kind, path: !folder || folder.path === "/" ? "" : folder.path };
		}
		const profile = await this.profile();
		if (!profile) return;
		try {
			const list = await findings(this.app, profile.toml, scope);
			const name =
				scope.kind === "vault" ? "whole vault" : scope.path === "" ? "vault root" : scope.path;
			const plan = core.planCapture(
				profile.toml,
				false,
				checkReport(name, list, ruleName),
				stamp(new Date()),
				this.vaultPaths(),
				vaultBase(this.app),
				undefined,
				undefined,
			);
			const folder = plan.path.slice(0, plan.path.lastIndexOf("/"));
			if (folder && !this.app.vault.getAbstractFileByPath(folder)) {
				await this.app.vault.createFolder(folder);
			}
			const file = await this.app.vault.create(plan.path, plan.content);
			new Notice(`Check report saved: ${list.length} ${list.length === 1 ? "finding" : "findings"}`);
			await this.app.workspace.getLeaf(false).openFile(file);
		} catch (error) {
			fail(error);
		}
	}

	/** The last profile read, for paste handlers that must decide at once. */
	toml: string | null = null;

	/** The last profile read or its error; a different one redraws the cockpits. */
	private profileSeen: string | null = null;

	private sawProfile(state: string): void {
		const changed = this.profileSeen !== null && this.profileSeen !== state;
		this.profileSeen = state;
		if (changed) this.refreshCockpits();
	}

	/**
	 * The profile, read fresh for every action so edits apply at once; null
	 * when it cannot be read, with a notice unless `quiet` (only logged then).
	 */
	async profile(quiet = false): Promise<Profile | null> {
		const adapter = this.app.vault.adapter;
		try {
			const custom = await adapter.exists(PROFILE_PATH);
			const toml = custom ? await adapter.read(PROFILE_PATH) : "";
			const info = core.loadProfile(toml);
			this.toml = toml;
			this.sawProfile(`read:${toml}`);
			return { toml, info, custom };
		} catch (error) {
			this.sawProfile(`error:${String(error)}`);
			if (quiet) void logError("profile", error);
			else fail(error);
			return null;
		}
	}

	private infoCache: { at: number; info: Promise<ProfileInfo> } | null = null;

	/** The profile for rendering; the defaults when it cannot be read. The
	 * profile sits in a hidden folder without vault events, so it is read
	 * again after a few seconds rather than on every render. */
	renderInfo(): Promise<ProfileInfo> {
		const now = Date.now();
		if (this.infoCache && now - this.infoCache.at < 5000) return this.infoCache.info;
		const info = (async () => {
			const adapter = this.app.vault.adapter;
			try {
				const toml = (await adapter.exists(PROFILE_PATH)) ? await adapter.read(PROFILE_PATH) : "";
				return core.loadProfile(toml);
			} catch {
				return core.loadProfile("");
			}
		})();
		this.infoCache = { at: now, info };
		info.catch(() => {
			if (this.infoCache?.info === info) this.infoCache = null;
		});
		return info;
	}

	/** The navigation tile icon of the profile; `folder` when it has none. */
	async tileIcon(): Promise<string> {
		return (await this.renderInfo()).navigationTileIcon || "folder";
	}

	// ---- Actions -----------------------------------------------------------

	/**
	 * A full round on one note: check it afresh, apply every fix and move
	 * loose text into bubbles. Always runs, also when the note looks in order.
	 */
	async fixNote(path?: string): Promise<number> {
		const file = path
			? this.app.vault.getFileByPath(path)
			: this.app.workspace.getActiveFile();
		if (!file || file.extension !== "md") {
			new Notice("Bubble Vault: open a note first.");
			return 0;
		}
		const profile = await this.profile();
		if (!profile) return 0;
		try {
			const { done, skipped, left } = await fixNote(this.app, profile.toml, file.path);
			// On disk, like the fixes before it: an editor may not show them yet.
			// A fix may have deleted the note (a moved note keeps its TFile).
			let moved = 0;
			if (this.app.vault.getFileByPath(file.path)) {
				await this.app.vault.process(file, (note) => {
					moved = looseCount(profile.toml, file.path, note);
					if (moved === 0) return note;
					return core.noteToBubbles(profile.toml, file.path, note, stamp(new Date()), SOURCE_TO_BUBBLES, null)
						.note;
				});
			}
			if (moved > 0)
				done.push(`Moved ${moved} ${moved === 1 ? "paragraph" : "paragraphs"} into bubbles`);
			const head =
				done.length > 0
					? `Fixed ${done.length}:`
					: left.length > 0
						? "Nothing Fix can do by itself."
						: "Nothing to fix.";
			const lines = [
				head,
				...done.map((d) => `• ${d}`),
				...skipped.map((s) => `Skipped: ${s}`),
				...(left.length > 0
					? [`Fix by hand (${left.length}):`, ...left.map((m) => `• ${m}`)]
					: []),
			];
			void log({
				action: "fix-note",
				path: file.path,
				result: done.length > 0 ? "fixed" : left.length > 0 ? "by-hand" : "clean",
				messages: [
					...done.map((d) => `done: ${d}`),
					...skipped.map((s) => `skipped: ${s}`),
					...left.map((m) => `left: ${m}`),
				],
			});
			// Skipped fixes and what is left stay on screen until clicked away.
			new Notice(lines.join("\n"), skipped.length + left.length > 0 ? 0 : 4000);
			return left.length;
		} catch (error) {
			fail(error, 0, "fix-note", file.path);
			return 0;
		}
	}

	/**
	 * Copy the AI prompt of a wiki or an event to the clipboard. Nothing runs
	 * an agent: you paste the prompt yourself. An open task gets the prompt
	 * to pick it up, as its AI button in the cockpit does (started, planned
	 * today); `wiki` asks for the prompt that processes it into its wiki.
	 */
	async aiPrompt(path?: string, wiki = false): Promise<void> {
		const file = path
			? this.app.vault.getFileByPath(path)
			: this.app.workspace.getActiveFile();
		if (!file || file.extension !== "md") {
			new Notice("Bubble Vault: open a note first.");
			return;
		}
		const profile = await this.profile();
		if (!profile) return;
		const kind = core.noteKind(profile.toml, file.path);
		if (kind !== "wiki" && kind !== "event") {
			new Notice("Bubble Vault: AI prompt works on a wiki or an event.");
			return;
		}
		try {
			if (kind === "event" && !wiki) {
				const info = core.taskInfo(profile.toml, await this.app.vault.cachedRead(file));
				const task = info.isTask
					? taskRef(
							this.app,
							profile.info.taskStates,
							file,
							info,
							core.captureOwner(profile.toml, file.path),
						)
					: null;
				if (task && !task.closed) {
					const { start } = quickActions(
						task,
						todayText(),
						targetsOf(profile.info.taskStates, profile.info.waitingState),
						profile.info.waitingState,
					);
					await copyTaskPrompt(this, task, ACTION_TEXT, start);
					return;
				}
			}
			const built = await prompt(this.app, profile.toml, file.path);
			await navigator.clipboard.writeText(built.text);
			const nl = core.profileSettings(profile.toml).values.locale === "nl";
			const n = built.events.length;
			new Notice(
				kind === "event"
					? nl
						? "Prompt gekopieerd: verwerken in de wiki"
						: "Prompt copied: process into the wiki"
					: nl
						? `Prompt gekopieerd (${n} events)`
						: `Prompt copied (${n} events)`,
			);
		} catch (error) {
			fail(error);
		}
	}

	private promptingAll = false;

	/**
	 * Copy one prompt that processes the unprocessed events of every dossier,
	 * for the command and the button of both cockpits.
	 */
	async aiPromptAll(): Promise<boolean> {
		// Reading the events can take a moment: a second click waits for nothing.
		if (this.promptingAll) return false;
		this.promptingAll = true;
		try {
			const profile = await this.profile();
			if (!profile) return false;
			const nl = core.profileSettings(profile.toml).values.locale === "nl";
			const built = await wikisPrompt(this.app, profile.toml);
			if (!built.text) {
				new Notice(nl ? "Geen dossier heeft onverwerkte events." : "No dossier has unprocessed events.");
				return false;
			}
			await navigator.clipboard.writeText(built.text);
			const { wikis, events } = built;
			new Notice(
				nl
					? `Prompt gekopieerd (${events} ${events === 1 ? "event" : "events"} in ${wikis} ${wikis === 1 ? "dossier" : "dossiers"})`
					: `Prompt copied (${events} ${events === 1 ? "event" : "events"} in ${wikis} ${wikis === 1 ? "dossier" : "dossiers"})`,
			);
			return true;
		} catch (error) {
			fail(error);
			return false;
		} finally {
			this.promptingAll = false;
		}
	}

	/**
	 * Add the next item for the note: a wiki on a navigation page (an event
	 * in the inbox), an event in a wiki, a bubble in an event.
	 */
	async add(path?: string): Promise<void> {
		const file = path
			? this.app.vault.getFileByPath(path)
			: this.app.workspace.getActiveFile();
		if (!file || file.extension !== "md") {
			new Notice("Bubble Vault: open a note first.");
			return;
		}
		const profile = await this.profile();
		if (!profile) return;
		let what: AddTarget | null;
		try {
			what = core.addTarget(profile.toml, file.path);
		} catch (error) {
			fail(error);
			return;
		}
		if (!what) {
			new Notice("Bubble Vault: Add works on a navigation page, wiki or event.");
			return;
		}
		if (what === "bubble") {
			await this.addBubble(undefined, file.path);
			return;
		}
		const entry =
			what === "wiki"
				? { text: await askText(this.app, ADD_LABEL[what], "Name"), images: [] }
				: await askEntry(this.app, ADD_LABEL[what], "What happened?");
		const text = entry?.text;
		if (!entry || !text?.trim()) return;
		try {
			// A new wiki may land outside this folder, so every folder counts.
			const taken = this.app.vault
				.getAllLoadedFiles()
				.filter((f) => f instanceof TFolder)
				.map((f) => f.path);
			const plan = core.planAdd(
				profile.toml,
				file.path,
				text,
				stamp(new Date()),
				crypto.randomUUID(),
				taken,
				vaultBase(this.app),
				await referenceTexts(this.app, profile.toml),
			);
			if ("bubble" in plan) {
				await this.addBubble(await this.withImages(text, entry.images, file.path), file.path);
				return;
			}
			const made = await this.create(profile.toml, plan);
			await this.attach(profile.toml, made, entry.images, SOURCE_ADD);
			new Notice(`${ADD_LABEL[what]}: ${made.basename}`);
			await this.app.workspace.getLeaf(false).openFile(made);
		} catch (error) {
			fail(error);
		}
	}

	/** A new dossier wiki titled `title`, as New dossier makes it; returns its note's path. */
	async makeWiki(toml: string, title: string): Promise<string> {
		const page = core.noteOwners(toml, "", []).dossiers;
		if (!(this.app.vault.getAbstractFileByPath(page) instanceof TFile))
			throw new Error(`Bubble Vault API: the dossiers page ${page} is missing`);
		const taken = this.app.vault
			.getAllLoadedFiles()
			.filter((f) => f instanceof TFolder)
			.map((f) => f.path);
		const plan = core.planAdd(
			toml,
			page,
			title,
			stamp(new Date()),
			crypto.randomUUID(),
			taken,
			vaultBase(this.app),
			await referenceTexts(this.app, toml),
		);
		if ("bubble" in plan) throw new Error(`Bubble Vault API: ${page} is not a navigation page`);
		return (await this.create(toml, plan)).path;
	}

	/**
	 * Make the files Add planned: the note and, for a wiki, its own Bases and
	 * a tile on its navigation page. Returns the new note, with its buttons
	 * and blocks in place.
	 */
	async create(toml: string, plan: AddPlan): Promise<TFile> {
		const changes = [...plan.changes];
		const page = plan.tile && this.app.vault.getAbstractFileByPath(plan.tile.page);
		if (plan.tile && page instanceof TFile) {
			const tile = core.addTile(
				page.path,
				await this.app.vault.read(page),
				plan.path,
				plan.tile.title,
			);
			if (tile) changes.push(tile);
		}
		await applyFix(this.app, changes);
		const made = this.app.vault.getAbstractFileByPath(plan.path);
		if (!(made instanceof TFile)) throw new Error(`${plan.path} was not created`);
		await fixNote(this.app, toml, made.path);
		return made;
	}

	/** Apply the fix of one finding of the active note, planned afresh. */
	async fixFinding(path: string, id: string): Promise<void> {
		const profile = await this.profile();
		if (!profile) return;
		try {
			const fresh = (
				await findings(this.app, profile.toml, { kind: "note", path })
			).find((f) => f.id === id);
			if (!fresh?.fix) {
				new Notice("Bubble Vault: this check no longer applies.");
				return;
			}
			await applyCheckedFix(this.app, profile.toml, fresh.fix);
			void log({ action: "fix-finding", path, result: "fixed", messages: [`${id}: ${fresh.message}`] });
			new Notice(`Fixed: ${fresh.message}`);
		} catch (error) {
			fail(error);
		}
	}

	/**
	 * Add a bubble. `readPaths` lets a text that is only the path of a local image
	 * copy that image into the vault; links from other apps (the URI) never do.
	 */
	async addBubble(text?: string, path?: string, readPaths = true): Promise<void> {
		const target = this.target(path);
		if (!target) return;
		let body = text;
		if (body === undefined) {
			const entry = await askEntry(this.app, "Add bubble", "What happened?", { imagesAlone: true });
			if (!entry) return;
			try {
				body = await this.withImages(entry.text, entry.images, target.file.path);
			} catch (error) {
				fail(error);
				return;
			}
		}
		if (!body.trim()) return;
		const profile = await this.profile();
		if (!profile) return;
		const embed = readPaths ? await this.embedPath(body, target.file.path) : null;
		await this.rewrite(target, (note) =>
			core.addBubble(profile.toml, note, stamp(new Date()), embed ?? body, SOURCE_ADD),
		);
	}

	/**
	 * When `text` is one local image path, copy the image into the vault's
	 * attachment folder and return its embed. Null leaves the text as it is.
	 */
	async embedPath(text: string, source: string): Promise<string | null> {
		const node = nodeModules();
		const path = node && imagePath(text, node.home);
		const ext = path && imageExtension(path);
		if (!node || !path || !ext) return null;
		try {
			const bytes = await node.readFile(path);
			const data = bytes.buffer.slice(
				bytes.byteOffset,
				bytes.byteOffset + bytes.byteLength,
			) as ArrayBuffer;
			return await this.saveImage(data, path, ext, source);
		} catch (error) {
			fail(error);
			return null;
		}
	}

	/** Save image bytes as an attachment of `source`; returns the embed. */
	async saveImage(data: ArrayBuffer, original: string, ext: string, source: string): Promise<string> {
		const name = attachmentName(original, ext, new Date());
		const path = await this.app.fileManager.getAvailablePathForAttachment(name, source);
		const file = await this.app.vault.createBinary(path, data);
		return `!${this.app.fileManager.generateMarkdownLink(file, source)}`;
	}

	/** Save pasted images as attachments of `source`; returns their embeds. */
	async saveImages(images: ClipboardImage[], source: string): Promise<string[]> {
		const embeds: string[] = [];
		for (const image of images)
			embeds.push(await this.saveImage(await image.file.arrayBuffer(), image.file.name, image.ext, source));
		return embeds;
	}

	/**
	 * `text` with the screenshots pasted next to it saved as attachments of
	 * `source` and embedded below it.
	 */
	async withImages(text: string, images: ClipboardImage[], source: string): Promise<string> {
		const embeds = await this.saveImages(images, source);
		return [text.trim(), ...embeds].filter(Boolean).join("\n\n");
	}

	/** The screenshots pasted with a new note, as one bubble in that note. */
	async attach(toml: string, file: TFile, images: ClipboardImage[], source: string): Promise<void> {
		if (!images.length) return;
		// The note is there already: a failure here must not stop what follows.
		try {
			const embeds = await this.saveImages(images, file.path);
			await this.app.vault.process(file, (note) =>
				core.addBubble(toml, note, stamp(new Date()), embeds.join("\n\n"), source),
			);
		} catch (error) {
			void logError("attach", error, file.path);
			new Notice(`Bubble Vault: a screenshot could not be saved in ${file.basename}.`);
		}
	}

	/** Pasted images, or else pasted text, as one new bubble. */
	async pasteBubble(images: ClipboardImage[], text: string, path: string): Promise<void> {
		try {
			const embeds = await this.saveImages(images, path);
			await this.addBubble(embeds.length ? embeds.join("\n\n") : text, path);
		} catch (error) {
			fail(error);
		}
	}

	/**
	 * The note a drag of vault files would become a bubble in, with what is
	 * dragged; null when the drop is not ours to take.
	 */
	dropTarget(evt: DragEvent): { path: string; items: Dragged[] } | null {
		if (evt.defaultPrevented || this.toml === null) return null;
		const into = evt.target;
		if (!(into instanceof Node)) return null;
		const items = draggedItems(this.app);
		if (!items.length) return null;
		const view = this.app.workspace
			.getLeavesOfType("markdown")
			.map((leaf) => leaf.view)
			.find((v): v is MarkdownView => v instanceof MarkdownView && v.contentEl.contains(into));
		if (!view?.file) return null;
		// Properties and the title take a dropped file themselves.
		const el = into.instanceOf(HTMLElement) ? into : into.parentElement;
		if (el?.closest("input, textarea, .metadata-container, .inline-title")) return null;
		const kind = core.noteKind(this.toml, view.file.path);
		const path = view.file.path;
		// Nothing to link to and nothing to report (the note dragged onto itself).
		if (!items.some((item) => item.folder || item.path !== path)) return null;
		if (kind === "event" || kind === "daily") return { path, items };
		if (kind !== "wiki") return null;
		// A dossier in reading view takes it anywhere, as it does a paste; in
		// the editor only under Activity, so a link can still go in the text.
		if (view.getMode() === "preview") return { path, items };
		const line = lineAt(view.editor, evt);
		if (line === null) return null;
		// A drag asks this many times a second: the answer for a line is kept briefly.
		const key = `${path}:${line}`;
		const now = Date.now();
		if (this.dropLine?.key !== key || now - this.dropLine.at > 1000) {
			const heading = core.loadProfile(this.toml).heading;
			this.dropLine = { key, at: now, activity: inActivity(view.editor.getValue(), line, heading) };
		}
		return this.dropLine.activity ? { path, items } : null;
	}

	private dropLine: { key: string; at: number; activity: boolean } | null = null;

	/** Dropped vault files as one new bubble that links to them. */
	async dropBubble(items: Dragged[], path: string): Promise<void> {
		const { paths, missing } = dropLinks(items, path, (p) => this.app.vault.getFileByPath(p) !== null);
		if (missing.length)
			new Notice(`Bubble Vault: no folder note in ${missing.map((m) => `"${m}"`).join(", ")}.`);
		const links = paths.flatMap((p) => {
			const file = this.app.vault.getFileByPath(p);
			return file ? [this.app.fileManager.generateMarkdownLink(file, path)] : [];
		});
		if (links.length) await this.addBubble(links.join("\n\n"), path, false);
	}

	/**
	 * Move loose paragraphs, or the selected ones, into bubbles. `whole`
	 * ignores the selection.
	 */
	async noteToBubbles(path?: string, whole = false): Promise<boolean> {
		const target = this.target(path);
		if (!target) return false;
		const profile = await this.profile();
		if (!profile) return false;
		const lines = target.editor && !whole
			? selectedLines(
					target.editor.getCursor("from"),
					target.editor.getCursor("to"),
				)
			: null;
		let count = 0;
		const done = await this.rewrite(target, (note) => {
			const moved = core.noteToBubbles(
				profile.toml,
				target.file.path,
				note,
				stamp(new Date()),
				SOURCE_TO_BUBBLES,
				lines,
			);
			count = moved.count;
			return moved.note;
		});
		if (done)
			new Notice(
				`Moved ${count} ${count === 1 ? "paragraph" : "paragraphs"} into bubbles.`,
			);
		return done;
	}

	/** A quick note or task in the inbox, or in the wiki `owner` when given. */
	async capture(task: boolean, text?: string, owner?: string): Promise<void> {
		const title = task ? "Quick task" : "Quick note";
		const entry =
			text === undefined
				? await askEntry(this.app, title, task ? "What needs doing?" : "What do you want to keep?")
				: { text, images: [] };
		const body = entry?.text;
		if (!entry || !body?.trim()) return;
		const profile = await this.profile();
		if (!profile) return;
		try {
			// A quick capture lands in the inbox, whatever note is open, unless
			// the cockpit names the wiki; Assign to dossier gives it one afterwards.
			const plan = core.planCapture(
				profile.toml,
				task,
				body,
				stamp(new Date()),
				this.vaultPaths(),
				vaultBase(this.app),
				owner,
				owner ? this.ownerCategory(profile.toml, owner) : undefined,
			);
			const folder = plan.path.slice(0, plan.path.lastIndexOf("/"));
			if (folder && !this.app.vault.getAbstractFileByPath(folder)) {
				await this.app.vault.createFolder(folder);
			}
			const file = await this.app.vault.create(plan.path, plan.content);
			await this.attach(profile.toml, file, entry.images, task ? "Quick Task" : "Quick Note");
			new Notice(`${title} saved: ${file.basename}`);
			await this.app.workspace.getLeaf(false).openFile(file);
		} catch (error) {
			fail(error);
		}
	}

	/** Keep a URL as a note in the inbox; the same URL anywhere opens that note. */
	async bookmark(url?: string, title?: string): Promise<void> {
		const link =
			url ?? (await askText(this.app, "Quick bookmark", "https://…"));
		if (!link?.trim()) return;
		const name =
			title ??
			(await askText(this.app, "Title", "Title (optional; empty uses the URL)", true));
		if (name === null) return;
		const profile = await this.profile();
		if (!profile) return;
		try {
			// A bookmark always lands in the inbox, like a quick note.
			const plan = core.planBookmark(
				profile.toml,
				link,
				name,
				stamp(new Date()),
				this.vaultPaths(),
				vaultBase(this.app),
				await this.withUrl(),
			);
			if (plan.existing || plan.content === undefined) {
				const file = this.app.vault.getAbstractFileByPath(plan.path);
				new Notice(`Already bookmarked: ${plan.path}`);
				if (file instanceof TFile) await this.app.workspace.getLeaf(false).openFile(file);
				return;
			}
			const dir = plan.path.slice(0, plan.path.lastIndexOf("/"));
			if (dir && !this.app.vault.getAbstractFileByPath(dir)) {
				await this.app.vault.createFolder(dir);
			}
			const file = await this.app.vault.create(plan.path, plan.content);
			new Notice(`Quick bookmark saved: ${file.basename}`);
			await this.app.workspace.getLeaf(false).openFile(file);
		} catch (error) {
			fail(error);
		}
	}

	/** The notes whose frontmatter has a `url`: the bookmark candidates. */
	async withUrl(): Promise<{ path: string; text: string }[]> {
		const notes: { path: string; text: string }[] = [];
		for (const file of this.app.vault.getMarkdownFiles()) {
			if (this.app.metadataCache.getFileCache(file)?.frontmatter?.url === undefined) continue;
			notes.push({ path: file.path, text: await this.app.vault.cachedRead(file) });
		}
		return notes;
	}

	/** Open the task cockpit, or reveal it when it is open already. */
	async showCockpit(): Promise<void> {
		const open = this.app.workspace.getLeavesOfType(COCKPIT_VIEW)[0];
		const leaf = open ?? this.app.workspace.getLeaf("tab");
		if (!open) await leaf.setViewState({ type: COCKPIT_VIEW, active: true });
		await this.app.workspace.revealLeaf(leaf);
	}

	/** Every dossier and contact wiki (a folder note of kind wiki), by title. */
	wikis(toml: string): Dossier[] {
		const files = this.app.vault.getMarkdownFiles().filter((f) => f.basename === f.parent?.name);
		// One call for all: a call per note parses the profile for each.
		const wiki = core.areWikis(
			toml,
			files.map((f) => f.path),
		);
		const out: Dossier[] = files
			.filter((_, i) => wiki[i])
			.map((file) => ({
				title: noteTitle(this.app.metadataCache.getFileCache(file), file.basename),
				path: file.path,
			}));
		return out.sort((a, b) => a.title.localeCompare(b.title));
	}

	/**
	 * A new task from the cockpit: in the dossier of the wiki `owner`, or in
	 * the inbox when it is null, with an optional plan date, logged as a bubble.
	 */
	async createTask(title: string, owner: string | null, plan: string): Promise<TFile | null> {
		const profile = await this.profile();
		if (!profile) return null;
		try {
			const at = stamp(new Date());
			const planned = core.planCapture(
				profile.toml,
				true,
				title,
				at,
				this.vaultPaths(),
				vaultBase(this.app),
				owner ?? undefined,
				owner ? this.ownerCategory(profile.toml, owner) : undefined,
			);
			const content = plan
				? core.taskDate(profile.toml, planned.content, "plan", plan, "", at)
				: planned.content;
			const folder = planned.path.slice(0, planned.path.lastIndexOf("/"));
			if (folder && !this.app.vault.getAbstractFileByPath(folder)) {
				await this.app.vault.createFolder(folder);
			}
			const file = await this.app.vault.create(planned.path, content);
			new Notice(`Task created: ${file.basename}`);
			return file;
		} catch (error) {
			fail(error);
			return null;
		}
	}

	/**
	 * Ask the optional reason for a change to the note at `path`; pasted
	 * screenshots are saved next to it and embedded below the reason. Null
	 * when cancelled or when a screenshot could not be saved.
	 */
	async askReason(path: string): Promise<string | null> {
		const entry = await askEntry(this.app, "Reason", "Why? (optional)", { allowEmpty: true });
		if (!entry) return null;
		try {
			return await this.withImages(entry.text, entry.images, path);
		} catch (error) {
			fail(error);
			return null;
		}
	}

	/** Set the status; asks for the state and an optional reason when missing. */
	async taskStatus(state?: string, reason?: string, path?: string): Promise<boolean> {
		const target = this.target(path);
		if (!target) return false;
		const profile = await this.profile();
		if (!profile) return false;
		let id = state;
		if (!id) {
			const picked = await pick(
				this.app,
				profile.info.taskStates,
				(s) => s.label,
				"New status",
			);
			if (!picked) return false;
			id = picked.id;
		}
		const why = reason ?? (await this.askReason(target.file.path));
		if (why === null) return false;
		const chosen = id;
		return this.rewrite(target, (note) =>
			core.taskStatus(profile.toml, note, chosen, why.trim(), stamp(new Date())),
		);
	}

	/** Convert the note into a task, or the task back into a note. */
	async convert(to: "task" | "note", path?: string): Promise<void> {
		const target = this.target(path);
		if (!target) return;
		const profile = await this.profile();
		if (!profile) return;
		const owner = this.ownerCategory(profile.toml, target.file.path) ?? "";
		await this.rewrite(target, (note) =>
			core.taskConvert(profile.toml, target.file.path, note, to, owner, stamp(new Date())),
		);
	}

	/**
	 * Set or clear the plan date or deadline. `date` "" clears; undefined asks.
	 * `today` plans the task for today. A change or clear is logged as a
	 * bubble; choosing the date the task already has reconfirms it, with an
	 * optional reason.
	 */
	async taskDate(
		which: DateAction,
		date?: string,
		path?: string,
		reason?: string,
	): Promise<boolean> {
		const target = this.target(path);
		if (!target) return false;
		const profile = await this.profile();
		if (!profile) return false;
		const field = which === "deadline" ? "deadline" : "plan";
		const note = target.editor
			? target.editor.getValue()
			: await this.app.vault.read(target.file);
		let current: string | null = null;
		try {
			const info = core.taskInfo(profile.toml, note);
			current = field === "plan" ? info.plan : info.deadline;
		} catch (error) {
			fail(error);
			return false;
		}
		let value = which === "today" ? stamp(new Date()).slice(0, 10) : date;
		if (value === undefined) {
			const asked = await askDate(this.app, DATE_LABEL[which], current);
			if (asked === null) return false;
			value = asked;
		}
		let why = reason ?? "";
		// The core reads values without quotes; trim, and drop any quotes left.
		const same = current?.trim().replace(/^(['"])(.*)\1$/, "$2") ?? null;
		if (value !== "" && value === same && reason === undefined) {
			const asked = await this.askReason(target.file.path);
			if (asked === null) return false;
			why = asked;
		}
		const chosen = value;
		return this.rewrite(target, (text) =>
			core.taskDate(profile.toml, text, field, chosen, why.trim(), stamp(new Date())),
		);
	}

	/**
	 * Set the waiting state and plan the task `waiting_days` days (workdays
	 * with `tasks.workdays`) ahead; both changes are logged as bubbles.
	 */
	async taskWait(path?: string, reason = ""): Promise<boolean> {
		const target = this.target(path);
		if (!target) return false;
		const profile = await this.profile();
		if (!profile) return false;
		const now = stamp(new Date());
		return this.rewrite(target, (note) =>
			core.taskWait(profile.toml, note, now.slice(0, 10), reason.trim(), now),
		);
	}

	/** Plan the task on a date relative to today, such as next Monday. */
	async taskShift(shift: Shift, path?: string, reason = ""): Promise<boolean> {
		const profile = await this.profile();
		if (!profile) return false;
		let date: string;
		try {
			date = core.taskShift(profile.toml, shift, stamp(new Date()).slice(0, 10));
		} catch (error) {
			fail(error);
			return false;
		}
		return this.taskDate("plan", date, path, reason);
	}

	/** Turn the selected lines into a new task with a link back. */
	async taskFromSelection(path?: string): Promise<void> {
		const target = this.target(path);
		if (!target) return;
		if (!target.editor) {
			new Notice("Bubble Vault: open the note in the editor and select lines.");
			return;
		}
		const editor = target.editor;
		const lines = selectedLines(editor.getCursor("from"), editor.getCursor("to"));
		if (!lines) {
			new Notice("Bubble Vault: select the lines for the task first.");
			return;
		}
		const profile = await this.profile();
		if (!profile) return;
		try {
			const source = editor.getValue();
			const title = await askText(
				this.app,
				"Task from selection",
				"Task name",
				false,
				core.taskTitle(source, lines),
			);
			if (!title?.trim()) return;
			const paths = this.vaultPaths();
			const plan = core.taskFromNote(
				profile.toml,
				target.file.path,
				source,
				lines,
				stamp(new Date()),
				this.app.vault.getFiles().map((f) => f.path),
				paths,
				vaultBase(this.app),
				title.trim(),
				this.ownerCategory(profile.toml, target.file.path),
			);
			const folder = plan.path.slice(0, plan.path.lastIndexOf("/"));
			if (folder && !this.app.vault.getAbstractFileByPath(folder)) {
				await this.app.vault.createFolder(folder);
			}
			const file = await this.app.vault.create(plan.path, plan.content);
			const done = await this.rewrite(target, (note) => {
				if (note !== plan.before)
					throw new Error(`the note changed; task ${file.basename} has no link here`);
				return plan.after;
			});
			if (done) new Notice(`Task created: ${file.basename}`);
		} catch (error) {
			fail(error);
		}
	}

	/**
	 * Type a task: it becomes a task note next to this wiki or event, and a
	 * bubble here links to it.
	 */
	async newTask(text?: string, path?: string): Promise<void> {
		const target = this.target(path);
		if (!target) return;
		const profile = await this.profile();
		if (!profile) return;
		const kind = core.noteKind(profile.toml, target.file.path);
		if (kind !== "wiki" && kind !== "event") {
			new Notice("Bubble Vault: New task works on a wiki or an event.");
			return;
		}
		const entry =
			text === undefined
				? await askEntry(this.app, "New task", "What needs doing?")
				: { text, images: [] };
		const body = entry?.text;
		if (!entry || !body?.trim()) return;
		try {
			// The editor's text, as rewrite() compares against it.
			const source = target.editor?.getValue() ?? (await this.app.vault.read(target.file));
			const plan = core.newTask(
				profile.toml,
				target.file.path,
				source,
				body,
				stamp(new Date()),
				this.app.vault.getFiles().map((f) => f.path),
				this.vaultPaths(),
				vaultBase(this.app),
				this.ownerCategory(profile.toml, target.file.path),
			);
			const folder = plan.path.slice(0, plan.path.lastIndexOf("/"));
			if (folder && !this.app.vault.getAbstractFileByPath(folder)) {
				await this.app.vault.createFolder(folder);
			}
			const file = await this.app.vault.create(plan.path, plan.content);
			await this.attach(profile.toml, file, entry.images, "New Task");
			const done = await this.rewrite(target, (note) => {
				if (note !== plan.before)
					throw new Error(`the note changed; task ${file.basename} has no bubble here`);
				return plan.after;
			});
			if (done) new Notice(`Task created: ${file.basename}`);
		} catch (error) {
			fail(error);
		}
	}

	/**
	 * Move the note (its package or folder for a folder note) to another
	 * folder. An event or task is assigned to a dossier instead.
	 */
	async moveNote(to?: string, path?: string): Promise<void> {
		const target = this.target(path);
		if (!target) return;
		const profile = await this.profile();
		if (!profile) return;
		if (core.noteKind(profile.toml, target.file.path) === "event") {
			await this.toOwner(true, to, target.file.path);
			return;
		}
		let folder = to;
		if (folder === undefined) {
			const folders = this.app.vault
				.getAllLoadedFiles()
				.filter((f): f is TFolder => f instanceof TFolder);
			const picked = await pick(this.app, folders, (f) => f.path, "Move to folder");
			if (!picked) return;
			folder = picked.path;
		}
		try {
			const plan = core.planMove(
				profile.toml,
				target.file.path,
				folder,
				this.vaultPaths(),
			);
			const moving = this.app.vault.getAbstractFileByPath(plan.from);
			if (!moving) throw new Error(`nothing at ${plan.from}`);
			const parent = plan.to.includes("/")
				? plan.to.slice(0, plan.to.lastIndexOf("/"))
				: "";
			if (parent && !this.app.vault.getAbstractFileByPath(parent)) {
				await this.app.vault.createFolder(parent);
			}
			await this.app.fileManager.renameFile(moving, plan.to);
			new Notice(`Moved to ${parent || "the vault root"}.`);
		} catch (error) {
			fail(error);
		}
	}

	/**
	 * Move an event or task package into another dossier or contact wiki:
	 * `owner` is its folder, else picked from a list that starts with
	 * "+ New dossier…" (made like New wiki makes it). `assign` writes the
	 * Assign to dossier bubble instead of the Move note one.
	 */
	async toOwner(assign: boolean, owner?: string, path?: string): Promise<void> {
		const target = this.target(path);
		if (!target) return;
		const profile = await this.profile();
		if (!profile) return;
		const note = target.file.path;
		let made: TFile | null = null;
		try {
			if (core.noteKind(profile.toml, note) !== "event") {
				new Notice("Bubble Vault: this works on an event or task.");
				return;
			}
			const found = core.noteOwners(profile.toml, note, this.vaultPaths());
			let folder = owner === undefined ? undefined : normalizePath(owner);
			if (folder === undefined) {
				const NEW = "";
				const picked = await pick(
					this.app,
					[NEW, ...found.owners],
					(o) => (o === NEW ? "+ New dossier…" : o),
					assign ? "Assign to dossier" : "Move to dossier or contact",
				);
				if (picked === null) return;
				folder = picked;
				if (picked === NEW) {
					const name = await askText(this.app, "New dossier", "Name");
					if (!name?.trim()) return;
					const taken = this.app.vault
						.getAllLoadedFiles()
						.filter((f) => f instanceof TFolder)
						.map((f) => f.path);
					const plan = core.planAdd(
						profile.toml,
						found.dossiers,
						name,
						stamp(new Date()),
						crypto.randomUUID(),
						taken,
						vaultBase(this.app),
						await referenceTexts(this.app, profile.toml),
					);
					if ("bubble" in plan) throw new Error(`${found.dossiers} is not a navigation page`);
					made = await this.create(profile.toml, plan);
					folder = made.parent?.path ?? "";
				}
			}
			// The wikis' texts give their categories; a new wiki is not in the
			// metadata cache yet.
			const read = async (path: string | null): Promise<string | undefined> => {
				const file = path ? this.app.vault.getAbstractFileByPath(path) : null;
				return file instanceof TFile ? await this.app.vault.read(file) : undefined;
			};
			const oldWiki = await read(core.captureOwner(profile.toml, note));
			const newWiki = await read(`${folder}/${folder.slice(folder.lastIndexOf("/") + 1)}.md`);
			const changes = core.planOwnerMove(
				profile.toml,
				note,
				await this.app.vault.read(target.file),
				folder,
				assign,
				stamp(new Date()),
				this.vaultPaths(),
				vaultBase(this.app),
				oldWiki,
				newWiki,
			);
			await applyFix(this.app, changes);
			new Notice(`${assign ? "Assigned to" : "Moved to"} ${folder}.`);
		} catch (error) {
			if (made) new Notice(`Bubble Vault: the new dossier ${made.path} was made; the note did not move.`);
			fail(error);
		}
	}

	async handleUri(params: ObsidianProtocolData): Promise<void> {
		const text = params.text;
		const file = params.file;
		switch (params.do) {
			case "bubble.add":
				return this.addBubble(text, file, false);
			case "note.to-bubbles":
				await this.noteToBubbles(file);
				return;
			case "capture.note":
				return this.capture(false, text);
			case "capture.task":
				return this.capture(true, text);
			case "capture.bookmark":
				return this.bookmark(params.url || text || undefined, params.title ?? "");
			case "task.status":
				await this.taskStatus(params.state || undefined, params.reason ?? "", file);
				return;
			case "task.plan":
			case "task.deadline":
				await this.taskDate(
					params.do === "task.plan" ? "plan" : "deadline",
					params.clear === "1" ? "" : params.date || undefined,
					file,
					params.reason,
				);
				return;
			case "task.today":
				await this.taskDate("today", undefined, file, params.reason);
				return;
			case "task.wait":
				await this.taskWait(file, params.reason ?? "");
				return;
			case "task.from-selection":
				return this.taskFromSelection(file);
			case "note.move":
				return this.moveNote(params.to, file);
			case "note.assign":
				return this.toOwner(true, params.to || undefined, file);
			case "tasks.cockpit":
				return this.showCockpit();
			case "check.note":
				return this.check("note");
			case "check.folder":
				return this.check("folder");
			case "check.vault":
				return this.check("vault");
			case "open":
			case undefined:
				return this.showSidebar();
			default:
				new Notice(`Bubble Vault: unknown action "${params.do}".`);
		}
	}

	// ---- Helpers -----------------------------------------------------------

	/** The note an action works on: a given vault path, or the active note. */
	target(path?: string): Target | null {
		if (path) {
			const file = this.app.vault.getAbstractFileByPath(normalizePath(path));
			if (!(file instanceof TFile) || file.extension !== "md") {
				new Notice(`Bubble Vault: no note at "${path}".`);
				return null;
			}
			// Prefer an open editor on that note: it keeps the cursor and undo.
			for (const leaf of this.app.workspace.getLeavesOfType("markdown")) {
				const view = leaf.view;
				if (
					view instanceof MarkdownView &&
					view.file?.path === file.path &&
					view.getMode() === "source"
				) {
					return { editor: view.editor, file };
				}
			}
			return { editor: null, file };
		}
		const view = this.app.workspace.getActiveViewOfType(MarkdownView);
		if (view?.file && view.getMode() === "source")
			return { editor: view.editor, file: view.file };
		// From the sidebar: the last note, in its editor when it has one.
		const file = this.app.workspace.getActiveFile();
		if (file?.extension === "md") return this.target(file.path);
		new Notice("Bubble Vault: open a note first.");
		return null;
	}

	/** Rewrite a note with one minimal edit, in the editor when there is one. */
	async rewrite(
		target: Target,
		change: (note: string) => string,
	): Promise<boolean> {
		try {
			if (target.editor) {
				const editor = target.editor;
				// After a modal the editor may show another note by now.
				const shown = this.app.workspace
					.getLeavesOfType("markdown")
					.map((leaf) => leaf.view)
					.find((view) => view instanceof MarkdownView && view.editor === editor);
				if (!(shown instanceof MarkdownView) || shown.file?.path !== target.file.path)
					throw new Error(`${target.file.path} is no longer open in that editor; nothing changed`);
				const before = editor.getValue();
				const after = change(before);
				const edit = minimalEdit(before, after);
				if (edit) {
					editor.replaceRange(
						edit.text,
						editor.offsetToPos(edit.from),
						editor.offsetToPos(edit.to),
					);
				}
				// Live preview sometimes refuses an edit right at the closing
				// `---` of the frontmatter. Then replace the text, keeping the cursor.
				if (editor.getValue() !== after) {
					const cursor = editor.getCursor();
					editor.setValue(after);
					editor.setCursor(Math.min(cursor.line, editor.lastLine()), cursor.ch);
					if (editor.getValue() !== after)
						throw new Error("Obsidian did not accept the edit; nothing changed");
				}
			} else {
				await this.app.vault.process(target.file, change);
			}
			return true;
		} catch (error) {
			fail(error);
			return false;
		}
	}

	/** Every file and folder path in the vault, without the root. */
	vaultPaths(): string[] {
		return this.app.vault
			.getAllLoadedFiles()
			.map((f: TAbstractFile) => f.path)
			.filter((p) => p !== "/");
	}

	/** The `category` of the wiki a capture made from `from` goes in. */
	ownerCategory(toml: string, from: string | undefined): string | undefined {
		const owner = from ? core.captureOwner(toml, from) : null;
		const file = owner ? this.app.vault.getAbstractFileByPath(owner) : null;
		const value: unknown =
			file instanceof TFile
				? this.app.metadataCache.getFileCache(file)?.frontmatter?.category
				: undefined;
		return typeof value === "string" ? value : undefined;
	}

}

/** Mark a `[!navigation]` tile block and put `icon` in front of each tile. */
function navigationTiles(block: HTMLElement, icon: string): void {
	if (block.hasClass("bv-tiles")) return;
	block.addClass("bv-tiles");
	for (const item of Array.from(block.querySelectorAll<HTMLElement>(".callout-content li"))) {
		// One icon per tile, in front of its first link.
		const link = item.querySelector<HTMLElement>(":scope > a, :scope > p > a");
		if (!link) continue;
		const span = createSpan({ cls: "bv-tile-icon" });
		setIcon(span, icon);
		link.prepend(span);
	}
}

/**
 * The vault files and folders of the drag in progress. Obsidian keeps them in
 * its drag manager (not in the public API); a drag from outside has none.
 */
function draggedItems(app: App): Dragged[] {
	const dragging = (
		app as unknown as { dragManager?: { draggable?: { type?: unknown; file?: unknown; files?: unknown } | null } }
	).dragManager?.draggable;
	if (!dragging) return [];
	const found =
		dragging.type === "files" && Array.isArray(dragging.files)
			? (dragging.files as unknown[])
			: dragging.type === "file" || dragging.type === "folder"
				? [dragging.file]
				: [];
	return found.flatMap((item) =>
		item instanceof TFile || item instanceof TFolder
			? [{ path: item.path, folder: item instanceof TFolder }]
			: [],
	);
}

/** The editor line under the mouse, or null when the editor cannot tell. */
function lineAt(editor: Editor, evt: MouseEvent): number | null {
	const cm = (
		editor as unknown as { cm?: { posAtCoords?: (at: { x: number; y: number }) => number | null } }
	).cm;
	if (typeof cm?.posAtCoords !== "function") return null;
	const offset = cm.posAtCoords({ x: evt.clientX, y: evt.clientY });
	return offset === null ? null : editor.offsetToPos(offset).line;
}

/** Node's file reading and home folder on desktop; null on mobile. */
function nodeModules(): { readFile(path: string): Promise<Uint8Array>; home: string } | null {
	if (!Platform.isDesktopApp) return null;
	const load = (window as unknown as { require?: (id: string) => unknown }).require;
	if (!load) return null;
	const fs = load("fs") as { promises: { readFile(path: string): Promise<Uint8Array> } };
	const os = load("os") as { homedir(): string };
	return { readFile: (path) => fs.promises.readFile(path), home: os.homedir() };
}

const lastRender = new Map<string, string>();

/** Log a render error once per note until its message changes: renders repeat. */
function logRenderError(error: unknown, path: string): void {
	const text = error instanceof Error ? error.message : String(error);
	if (lastRender.get(path) === text) return;
	lastRender.set(path, text);
	void logError("render", error, path);
}

function fail(error: unknown, duration = 8000, action = "error", path?: string): void {
	const message = error instanceof Error ? error.message : String(error);
	new Notice(`Bubble Vault: ${message}`, duration);
	console.error("Bubble Vault", error);
	void logError(action, error, path);
}

/**
 * How many loose paragraphs Note to Bubbles would move; 0 when none. Throws
 * when Note to Bubbles cannot run on the note, so that is not "in order".
 */
function looseCount(toml: string, path: string, note: string): number {
	return core.looseCount(toml, path, note, stamp(new Date()), SOURCE_TO_BUBBLES);
}

// ---- Sidebar -------------------------------------------------------------

class ActionsView extends ItemView {
	constructor(
		leaf: WorkspaceLeaf,
		private readonly plugin: BubbleVaultPlugin,
	) {
		super(leaf);
	}

	getViewType(): string {
		return VIEW_TYPE;
	}

	getDisplayText(): string {
		return "Bubble Vault";
	}

	getIcon(): string {
		return "message-square-plus";
	}

	async onOpen(): Promise<void> {
		this.addChild(new NotePanel(this.app, this.plugin, this.contentEl));
	}
}

/**
 * The panel of the open note: its card, the Fix state, the add and task
 * buttons. Drawn in the sidebar and at the top of the cockpit; it follows
 * the active note and redraws when that note changes.
 */
class NotePanel extends Component {
	constructor(
		readonly app: App,
		private readonly plugin: BubbleVaultPlugin,
		private readonly root: HTMLElement,
		/** The cockpit's compact form; see `notePanel`. */
		private readonly compact = false,
	) {
		super();
	}

	onload(): void {
		const redraw = new Redraw(this.root, () => void this.render(), 200);
		this.registerEvent(this.app.workspace.on("file-open", () => redraw.request()));
		this.registerEvent(
			this.app.metadataCache.on("changed", (file) => {
				if (file.path === this.app.workspace.getActiveFile()?.path) redraw.request();
			}),
		);
		this.register(() => {
			this.stopped = true;
			redraw.stop();
		});
		redraw.now();
	}

	/** Unloaded: a render that finishes late draws nothing. */
	private stopped = false;

	private generation = 0;
	/** Kept between notes: whether the check details are unfolded. */
	private checksOpen = false;
	/**
	 * What the last click on Fix left for a note, and the text it was
	 * checked on. The panel runs no check by itself: a check lists every
	 * file in the vault, too much for every change of the open note.
	 * Forgotten when another note is open or the text has changed since.
	 */
	private checked: { path: string; text: string; checks: Finding[] } | null = null;
	private checkRuns = 0;

	/**
	 * Check the note now, after a click, and keep the result for `render`.
	 * An open editor is saved first, so the check reads what is on screen.
	 * Only the latest call counts.
	 */
	private async check(path: string | undefined): Promise<void> {
		const run = ++this.checkRuns;
		let result: typeof this.checked = null;
		const file = path ? this.app.vault.getFileByPath(path) : null;
		const profile = file?.extension === "md" ? await this.plugin.profile() : null;
		if (file && profile) {
			try {
				for (const leaf of this.app.workspace.getLeavesOfType("markdown")) {
					if (leaf.view instanceof MarkdownView && leaf.view.file === file)
						await leaf.view.save();
				}
				const checks = await findings(this.app, profile.toml, { kind: "note", path: file.path });
				result = { path: file.path, text: await this.app.vault.cachedRead(file), checks };
			} catch (error) {
				console.error("Bubble Vault", error);
				logRenderError(error, file.path);
			}
		}
		if (run === this.checkRuns) this.checked = result;
	}

	async render(): Promise<void> {
		// Load first, then draw in one go: an older render that finishes late
		// stops here instead of drawing a second copy.
		const generation = ++this.generation;
		// Drawn on every note change, in the sidebar and the cockpit: a broken
		// profile is logged here; the buttons announce it when clicked.
		const profile = await this.plugin.profile(true);
		const file = this.app.workspace.getActiveFile();
		let info: ReturnType<typeof core.taskInfo> | null = null;
		if (profile && file?.extension === "md") {
			try {
				info = core.taskInfo(profile.toml, await this.app.vault.cachedRead(file));
			} catch (error) {
				console.error("Bubble Vault", error);
				logRenderError(error, file.path);
			}
		}
		let kind: NoteKind | null = null;
		let adds: AddTarget | null = null;
		/** The wiki the note belongs to; null for none, or for a note that needs none. */
		let owner: string | null = null;
		// Only what a click on Fix found for this note; null until then.
		if (
			this.checked &&
			(!file ||
				this.checked.path !== file.path ||
				this.checked.text !== (await this.app.vault.cachedRead(file)))
		)
			this.checked = null;
		let checks: Finding[] | null = this.checked ? this.checked.checks : null;
		let loose = 0;
		if (profile && file?.extension === "md") {
			try {
				kind = core.noteKind(profile.toml, file.path);
				adds = core.addTarget(profile.toml, file.path);
				if (kind === "event") owner = core.captureOwner(profile.toml, file.path);
			} catch (error) {
				console.error("Bubble Vault", error);
				logRenderError(error, file.path);
			}
			// Note to Bubbles that cannot run shows as a check without a fix,
			// so the note is not "In order" and the reason is visible.
			try {
				loose = looseCount(profile.toml, file.path, await this.app.vault.cachedRead(file));
			} catch (error) {
				console.error("Bubble Vault", error);
				checks = [
					{
						id: "note-to-bubbles",
						rule: "note-to-bubbles",
						path: file.path,
						line: null,
						message: `Note to Bubbles: ${error instanceof Error ? error.message : String(error)}`,
						auto: false,
						fix: null,
					},
					...(checks ?? []),
				];
			}
			// The loose-text row already covers the Activity section.
			if (loose > 0 && checks) checks = checks.filter((f) => f.rule !== "loose-activity-text");
		}
		if (generation !== this.generation || this.stopped) return;

		const root: HTMLElement = this.root;
		root.empty();
		root.addClass("bv-sidebar");
		const text = ACTION_TEXT;
		const today = todayText();
		const path = file?.path ?? "";
		const isEvent = kind === "event";
		// Only an event is a task here: a template with task fields is not.
		const task =
			profile && file && isEvent && info?.isTask
				? taskRef(this.app, profile.info.taskStates, file, info, owner)
				: null;

		// A button with an icon and a label. The tooltip names the command
		// and its hotkey, when it has one.
		const button = (
			parent: HTMLElement,
			cls: string,
			icon: string,
			label: string,
			command: string,
			run: () => void,
		) => {
			const el = parent.createEl("button", {
				cls,
				attr: { "aria-label": this.tooltip(command) },
			});
			setIcon(el.createSpan({ cls: "bv-action-icon" }), icon);
			el.createSpan({ cls: "bv-action-label", text: label });
			el.addEventListener("click", run);
			return el;
		};
		// A square tile: the same in This note and in Task. A tile that does
		// not apply stays in its place, dimmed, so the panel keeps its shape.
		// It is never disabled: a click on it says why it does nothing.
		const tile = (
			parent: HTMLElement,
			icon: string,
			label: string,
			hint: string,
			run: ((event: MouseEvent) => void) | null,
			why = "",
		) => {
			// The name a screen reader hears holds the label on the tile.
			const name = hint.startsWith(label) ? hint : `${label}: ${hint}`;
			const el = parent.createEl("button", { cls: "bv-tile", attr: { "aria-label": name } });
			setIcon(el.createSpan({ cls: "bv-action-icon" }), icon);
			el.createSpan({ cls: "bv-action-label", text: label });
			el.toggleClass("is-off", !run);
			if (!run) el.setAttr("aria-disabled", "true");
			el.addEventListener("click", run ?? (() => new Notice(`Bubble Vault: ${why}`)));
			return el;
		};
		const section = (title: string, columns: number) => {
			root.createDiv({ cls: "bv-section-title", text: title });
			const tiles = root.createDiv({ cls: "bv-tile-row" });
			tiles.setCssProps({ "--bv-tiles": String(columns) });
			return tiles;
		};

		if (this.compact) {
			this.drawCompact(root, {
				file,
				kind,
				owner,
				adds,
				task,
				checks,
				loose,
				taskStates: profile?.info.taskStates ?? [],
				waiting: profile?.info.waitingState ?? "",
			});
			return;
		}

		// Capture: always at the top, also without an open note.
		const bar = root.createDiv({ cls: "bv-capture-bar" });
		button(bar, "bv-capture", "sticky-note", "Note", "capture.note", () => void this.plugin.capture(false));
		button(bar, "bv-capture", "square-check", "Task", "capture.task", () => void this.plugin.capture(true));
		button(bar, "bv-capture", "bookmark", "Bookmark", "capture.bookmark", () => void this.plugin.bookmark());

		// The open note, in one card: its kind and name, its dossier, the Fix
		// state next to the next item to add, and the AI prompt.
		const card = root.createDiv({ cls: "bv-card" });
		const head = card.createDiv({ cls: "bv-note-head" });
		head.createSpan({
			cls: `bv-kind bv-kind-${kind ?? "note"}`,
			text: task ? "Task" : kind ? KIND_LABEL[kind] : "Note",
		});
		head.createSpan({ cls: "bv-note-name", text: file?.basename ?? "No note open" });

		// Every event and task belongs in a dossier: the row names it, and
		// warns when there is none. A wiki is the dossier itself.
		if (file && isEvent) {
			const dossier = card.createEl("button", { cls: "bv-dossier" });
			dossier.toggleClass("is-missing", !owner);
			setIcon(dossier.createSpan({ cls: "bv-action-icon" }), owner ? "folder" : "triangle-alert");
			if (owner) {
				dossier.createSpan({ cls: "bv-dossier-label", text: "Dossier" });
				dossier.createSpan({ cls: "bv-dossier-name", text: ownerTitle(this.app, owner) });
				setIcon(dossier.createSpan({ cls: "bv-action-icon" }), "chevron-down");
				dossier.setAttr("aria-label", text.menuMove);
			} else {
				dossier.createSpan({ cls: "bv-dossier-name", text: "No dossier yet" });
				dossier.createSpan({ cls: "bv-dossier-label", text: "Assign" });
				setIcon(dossier.createSpan({ cls: "bv-action-icon" }), "chevron-right");
				dossier.setAttr("aria-label", text.menuAssign);
			}
			dossier.addEventListener(
				"click",
				() => void this.plugin.toOwner(!owner, undefined, path).then(() => this.render()),
			);
		} else if (kind === "wiki") {
			const dossier = card.createDiv({ cls: "bv-dossier is-self" });
			setIcon(dossier.createSpan({ cls: "bv-action-icon" }), "folder");
			dossier.createSpan({ cls: "bv-dossier-label", text: "This note is the dossier" });
		}

		const state = fixState(checks, loose);
		const runFix = () => {
			void this.plugin.fixNote(file?.path).then((left) => {
				// What Fix cannot do is listed under Details: show it.
				if (left > 0) this.checksOpen = true;
				void this.check(file?.path).then(() => this.render());
			});
		};
		// Green when in order, red with checks, neutral before a check. The
		// button only shows the state: a click always runs a full round.
		const main = card.createDiv({ cls: "bv-card-row" });
		const fix = button(
			main,
			`bv-fix ${state.inOrder ? "bv-fix-ok" : state.checked || state.count > 0 ? "bv-fix-problem" : "bv-fix-unchecked"}`,
			state.icon,
			state.label,
			"note.fix",
			runFix,
		);
		fix.setAttr("aria-label", `${this.tooltip("note.fix")}: check again and apply every fix`);
		if (adds && file) {
			const add = button(main, "bv-add mod-cta", "plus", ADD_LABEL[adds], "note.add", () => {
				void this.plugin.add(path).then(() => this.render());
			});
			add.setAttr("aria-label", `${ADD_LABEL[adds]} (${this.tooltip("note.add")})`);
		}
		// Navigation pages and plain notes have nothing to process. An open
		// task is picked up, as in the cockpit; the wiki prompt stays one
		// click away. Anything else is processed into its wiki.
		const quick =
			task && profile
				? quickActions(
						task,
						today,
						targetsOf(profile.info.taskStates, profile.info.waitingState),
						profile.info.waitingState,
					)
				: null;
		if (file && (kind === "wiki" || isEvent)) {
			const row = card.createDiv({ cls: "bv-card-row" });
			if (task && !task.closed) {
				const start = quick?.start ?? null;
				const ai = button(row, "bv-ai", "bot", "Close with AI", "note.ai-prompt", () => {
					if (ai.hasClass("is-busy")) return;
					ai.addClass("is-busy");
					void copyTaskPrompt(this.plugin, task, text, start).finally(() =>
						ai.removeClass("is-busy"),
					);
				});
				ai.setAttr("aria-label", start ? text.taskPromptStart : text.taskPrompt);
				const other = row.createEl("button", {
					cls: "bv-ai-more",
					attr: { "aria-label": "Other AI prompt" },
				});
				setIcon(other, "chevron-down");
				other.addEventListener("click", (e) => {
					const menu = new Menu();
					menu.addItem((item) =>
						item
							.setTitle("Process into the wiki")
							.setIcon("bot")
							.onClick(() => void this.plugin.aiPrompt(path, true)),
					);
					menu.showAtMouseEvent(e);
				});
			} else {
				const label = kind === "wiki" ? "Process events with AI" : "Process with AI";
				button(row, "bv-ai", "bot", label, "note.ai-prompt", () => {
					void this.plugin.aiPrompt(path, true);
				});
			}
		}

		// The checks themselves, folded away below the card.
		const rows = checks ?? [];
		if (rows.length > 0 || loose > 0) {
			const details = root.createEl("details", { cls: "bv-checks-details" });
			details.open = this.checksOpen;
			details.addEventListener("toggle", () => {
				this.checksOpen = details.open;
			});
			details.createEl("summary", {
				cls: "bv-section-title",
				text: `Details (${rows.length + (loose > 0 ? 1 : 0)})`,
			});
			const list = details.createDiv({ cls: "bv-checks" });
			const row = (message: string, run: (() => Promise<unknown>) | null) => {
				const line = list.createDiv({ cls: "bv-check-row", attr: { title: message } });
				line.createSpan({ cls: "bv-check-message", text: message });
				if (!run) return;
				const one = line.createEl("button", {
					cls: "bv-check-fix clickable-icon",
					attr: { "aria-label": "Fix this one" },
				});
				setIcon(one, "wand-sparkles");
				one.addEventListener("click", () => {
					void run()
						.then(() => this.check(file?.path))
						.then(() => this.render());
				});
			};
			if (loose > 0 && file) {
				row(looseMessage(loose), () => this.plugin.noteToBubbles(path, true));
			}
			for (const f of rows) {
				row(f.message, f.fix && file ? () => this.plugin.fixFinding(path, f.id) : null);
			}
		}

		// This note: always the same three tiles.
		const note = section("This note", 3);
		tile(
			note,
			"square-plus",
			"New task",
			this.tooltip("task.new"),
			file && (kind === "wiki" || isEvent)
				? () => void this.plugin.newTask(undefined, path)
				: null,
			"New task works on a wiki or an event.",
		);
		tile(
			note,
			"list-plus",
			"Sub task",
			this.tooltip("task.from-selection"),
			file ? () => void this.plugin.taskFromSelection() : null,
			"open a note first.",
		);
		const to = task ? "note" : "task";
		tile(
			note,
			to === "task" ? "square-check" : "sticky-note",
			to === "task" ? "To task" : "To note",
			this.tooltip(`task.convert-to-${to}`),
			file && isEvent
				? () => void this.plugin.convert(to, path).then(() => this.render())
				: null,
			"only an event becomes a task.",
		);

		// A task: its state and dates, and the cockpit's buttons. Every change
		// asks why, as in the cockpit, and is logged as a bubble.
		if (task && quick) {
			root.createDiv({ cls: "bv-section-title", text: "Task" });
			const facts = root.createDiv({ cls: "bv-facts" });
			const { busy, why } = runner(this.plugin, facts, task, text);
			const targets = targetsOf(profile?.info.taskStates ?? [], profile?.info.waitingState ?? "");
			const flip = task.closed ? targets.reopen : targets.done;
			const flipLabel = task.closed ? text.reopen : text.done;
			const check = facts.createEl("button", {
				cls: "bv-fact bv-fact-check",
				attr: { "aria-label": flipLabel },
			});
			setIcon(check, task.closed ? "circle-check" : "circle");
			check.toggleClass("is-off", !flip);
			check.addEventListener(
				"click",
				flip
					? why(flipLabel, (r) => this.plugin.taskStatus(flip, r, path))
					: () => new Notice("Bubble Vault: the profile has no state for this."),
			);
			const status = facts.createEl("button", {
				cls: "bv-chip",
				attr: { "aria-label": `${text.menuStatus}: ${task.status || "—"}` },
			});
			if (task.state) status.dataset.state = task.state;
			status.createSpan({ text: task.status || "—" });
			setIcon(status.createSpan({ cls: "bv-action-icon" }), "chevron-down");
			status.addEventListener("click", (e) =>
				taskMenu(this.plugin, e, task, text, why, busy, today, "status"),
			);
			facts.createDiv({ cls: "bv-facts-gap" });
			const fact = (icon: string, day: string, hint: string, run: (e: MouseEvent) => void) => {
				const el = facts.createEl("button", {
					cls: "bv-fact",
					attr: { "aria-label": `${hint}: ${shortDate(day, text.locale)}` },
				});
				setIcon(el.createSpan({ cls: "bv-action-icon" }), icon);
				el.createSpan({ text: shortDate(day, text.locale) });
				el.toggleClass("is-late", !task.closed && !!day && day < today);
				el.toggleClass("is-today", !task.closed && day === today);
				el.addEventListener("click", run);
			};
			const planMenu = (e: MouseEvent) =>
				taskMenu(this.plugin, e, task, text, why, busy, today, "plan");
			fact("calendar", task.plan, text.plan, planMenu);
			fact(
				"flag",
				task.deadline,
				text.deadline,
				why(text.menuDeadline, (r, d) => this.plugin.taskDate("deadline", d, path, r), {
					label: text.deadline,
					current: task.deadline,
				}),
			);

			const tiles = root.createDiv({ cls: "bv-tile-row" });
			tiles.setCssProps({ "--bv-tiles": "4" });
			const start = quick.start;
			// Why a dimmed tile does nothing: a closed task comes first.
			const off = (open: string) =>
				task.closed ? "this task is closed; reopen it first." : open;
			tile(
				tiles,
				"play",
				"Start",
				text.start,
				start ? why(text.start, (r) => startTask(this.plugin, task, start, r)) : null,
				off(
					targets.start
						? "it is already started."
						: "the profile has no in-progress state.",
				),
			);
			tile(
				tiles,
				"sun",
				"Today",
				text.planToday,
				quick.today
					? why(text.planToday, (r) => this.plugin.taskShift("today", path, r))
					: null,
				off("it is already planned for today."),
			);
			tile(tiles, "calendar", "Plan", text.planMenu, task.closed ? null : planMenu, off(""));
			tile(
				tiles,
				"hourglass",
				"Wait",
				text.wait,
				quick.wait ? why(text.wait, (r) => this.plugin.taskWait(path, r)) : null,
				off("it is already waiting, or the profile has no waiting state."),
			);
		}

		// The footer: the profile, a check of the folder or the vault (Fix
		// covers this note), reload.
		this.plugin.statusBar(root.createDiv(), profile, () => void this.render());
	}

	/**
	 * The cockpit's form: what the note needs, each check changed by a click
	 * on its value, then the main action and the next item to add as buttons
	 * with text; the other actions sit by name in the ⋯ menu. A check or an
	 * action that does not apply is left out.
	 */
	private drawCompact(
		root: HTMLElement,
		note: {
			file: TFile | null;
			kind: NoteKind | null;
			owner: string | null;
			adds: AddTarget | null;
			task: ReturnType<typeof taskRef> | null;
			checks: Finding[] | null;
			loose: number;
			taskStates: ProfileInfo["taskStates"];
			waiting: string;
		},
	): void {
		const { file, kind, owner, adds, task, checks, loose } = note;
		const text = ACTION_TEXT;
		const today = todayText();
		const path = file?.path ?? "";
		const isEvent = kind === "event";
		const quick = task
			? quickActions(task, today, targetsOf(note.taskStates, note.waiting), note.waiting)
			: null;
		root.addClass("bv-np");
		// The heading already says that no note is open.
		if (!file) return;
		/** A button with text and, when given, an icon in front. */
		const button = (
			parent: HTMLElement,
			cls: string,
			iconName: string | null,
			label: string,
			hint: string,
			run: (e: MouseEvent) => void,
		) => {
			const b = parent.createEl("button", { cls });
			if (iconName) setIcon(b.createSpan({ cls: "bv-np-icon" }), iconName);
			b.createSpan({ cls: "bv-np-text", text: label });
			setTooltip(b, hint);
			// The name a screen reader hears holds the text on the button.
			b.setAttr("aria-label", hint.startsWith(label) ? hint : `${label}: ${hint}`);
			b.addEventListener("click", run);
			return b;
		};
		/** A value that a click changes; `menu` marks one that opens a choice. */
		const change = (
			parent: HTMLElement,
			label: string,
			hint: string,
			run: (e: MouseEvent) => void,
			menu = true,
		) => {
			const b = button(parent, "bv-np-change", null, label, hint, run);
			if (menu) setIcon(b.createSpan({ cls: "bv-np-caret" }), "chevron-down");
			return b;
		};
		/** One check: a state mark, its name and its value. */
		const line = (ok: boolean | null, label: string) => {
			const row = root.createDiv({ cls: "bv-np-line" });
			row.toggleClass("is-ok", ok === true);
			row.toggleClass("is-problem", ok === false);
			setIcon(row.createSpan({ cls: "bv-np-mark" }), ok === true ? "circle-check" : ok === false ? "circle-alert" : "circle-dashed");
			row.createSpan({ cls: "bv-np-label", text: label });
			return { row, value: row.createDiv({ cls: "bv-np-value" }) };
		};
		/** The actions of the ⋯ menu, in order. */
		const more: { icon: string; label: string; run: () => void }[] = [];
		/** A command's name and hotkey, without the plugin's name in front. */
		const named = (id: string) => this.tooltip(id).replace(`${this.plugin.manifest.name}: `, "");

		// 1. A task: its status and dates. An open task needs a plan or a
		// deadline that has not passed.
		if (task && quick) {
			const targets = targetsOf(note.taskStates, note.waiting);
			const { busy, why } = runner(this.plugin, root, task, text);
			const status = line(!!task.state, "Status");
			change(status.value, task.status || "No status", text.statusMenu, (e) =>
				taskMenu(this.plugin, e, task, text, why, busy, today, "status"),
			);
			const flip = task.closed ? targets.reopen : targets.done;
			if (flip) {
				const label = task.closed ? text.reopen : text.done;
				button(
					status.row,
					"bv-np-button",
					task.closed ? "rotate-ccw" : "check",
					label,
					label,
					why(label, (r) => this.plugin.taskStatus(flip, r, path)),
				);
			}
			const due = [task.plan, task.deadline].filter(Boolean);
			const late = due.some((d) => d < today);
			const plan = line(task.closed || (due.length > 0 && !late), "Plan");
			const mark = (el: HTMLElement, day: string) => {
				el.toggleClass("is-late", !task.closed && !!day && day < today);
				el.toggleClass("is-today", !task.closed && day === today);
			};
			mark(
				change(
					plan.value,
					task.plan ? shortDate(task.plan, text.locale) : "No date",
					quick.start ? text.startPlan : text.planMenu,
					(e) => taskMenu(this.plugin, e, task, text, why, busy, today, "plan", undefined, quick.start),
				),
				task.plan,
			);
			// A deadline only when there is one; the plan menu sets one.
			if (task.deadline) {
				const deadline = change(
					plan.value,
					shortDate(task.deadline, text.locale),
					text.deadline,
					why(text.menuDeadline, (r, d) => this.plugin.taskDate("deadline", d, path, r), {
						label: text.deadline,
						current: task.deadline,
					}),
					false,
				);
				const flag = createSpan({ cls: "bv-np-icon" });
				setIcon(flag, "flag");
				deadline.prepend(flag);
				mark(deadline, task.deadline);
			}
			if (quick.wait)
				more.push({ icon: "hourglass", label: text.wait, run: why(text.wait, (r) => this.plugin.taskWait(path, r)) });
		}

		// 2. Dossier: every event and task belongs in one; a wiki is one.
		if (isEvent) {
			const dossier = line(!!owner, "Dossier");
			change(
				dossier.value,
				owner ? ownerTitle(this.app, owner) : "Choose a dossier",
				owner ? text.menuMove : text.menuAssign,
				() => void this.plugin.toOwner(!owner, undefined, path).then(() => this.render()),
			).toggleClass("is-asking", !owner);
		} else if (kind === "wiki") {
			line(true, "Dossier").value.createSpan({ text: "This note is the dossier" });
		}

		// 3. Format: what Fix found; neutral until Fix has run once.
		const rows = checks ?? [];
		const n = rows.length + (loose > 0 ? 1 : 0);
		const state = fixState(checks, loose);
		const format = line(state.inOrder ? true : state.checked || state.count > 0 ? false : null, "Format");
		const fixHint = `${this.tooltip("note.fix")}: check again and apply every fix`;
		const fix = () => {
			void this.plugin.fixNote(path).then((left) => {
				if (left > 0) this.checksOpen = true;
				void this.check(path).then(() => this.render());
			});
		};
		if (state.count > 0) {
			format.value.createSpan({ text: `${state.count} to fix` });
			button(format.row, "bv-np-button", "wand-sparkles", "Fix", fixHint, fix);
		} else if (state.checked && !state.inOrder) {
			format.value.createSpan({ text: `${n} to look at` });
			button(format.row, "bv-np-button", "refresh-cw", "Check again", fixHint, fix);
		} else {
			change(format.value, state.inOrder ? "In order" : "Check and fix", fixHint, fix, false).toggleClass(
				"is-asking",
				!state.inOrder,
			);
		}

		// The checks themselves, folded away.
		if (n > 0) {
			const details = root.createEl("details", { cls: "bv-checks-details" });
			details.open = this.checksOpen;
			details.addEventListener("toggle", () => {
				this.checksOpen = details.open;
			});
			details.createEl("summary", { cls: "bv-np-summary", text: `Details (${n})` });
			const list = details.createDiv({ cls: "bv-checks" });
			const row = (message: string, run: (() => Promise<unknown>) | null) => {
				const item = list.createDiv({ cls: "bv-check-row", attr: { title: message } });
				item.createSpan({ cls: "bv-check-message", text: message });
				if (!run) return;
				button(item, "bv-np-button", null, "Fix", "Fix this one", () => {
					void run()
						.then(() => this.check(path))
						.then(() => this.render());
				});
			};
			if (loose > 0) row(looseMessage(loose), () => this.plugin.noteToBubbles(path, true));
			for (const f of rows) row(f.message, f.fix ? () => this.plugin.fixFinding(path, f.id) : null);
		}

		// The actions: one that stands out, the next item to add, and ⋯.
		const bar = root.createDiv({ cls: "bv-np-actions" });
		const process = () => void this.plugin.aiPrompt(path, true);
		if (task && !task.closed) {
			const start = quick?.start ?? null;
			const ai = button(bar, "bv-np-main", "bot", "Pick up with AI", start ? text.taskPromptStart : text.taskPrompt, () => {
				if (ai.hasClass("is-busy")) return;
				ai.addClass("is-busy");
				void copyTaskPrompt(this.plugin, task, text, start).finally(() => ai.removeClass("is-busy"));
			});
			more.push({ icon: "bot-message-square", label: "Process into the wiki with AI", run: process });
		} else if (kind === "wiki" || isEvent) {
			button(
				bar,
				"bv-np-main",
				"bot",
				"Process with AI",
				kind === "wiki" ? "Copy the AI prompt that processes the events" : "Copy the AI prompt that processes this event",
				process,
			);
		}
		if (adds)
			button(bar, "bv-np-button", "plus", ADD_SHORT[adds], `${ADD_LABEL[adds]} (${this.tooltip("note.add")})`, () =>
				void this.plugin.add(path).then(() => this.render()),
			);
		if (kind === "wiki" || isEvent)
			more.push({ icon: "square-plus", label: named("task.new"), run: () => void this.plugin.newTask(undefined, path) });
		more.push({ icon: "list-plus", label: named("task.from-selection"), run: () => void this.plugin.taskFromSelection() });
		if (isEvent) {
			const to = task ? "note" : "task";
			more.push({
				icon: to === "task" ? "square-check" : "sticky-note",
				label: named(`task.convert-to-${to}`),
				run: () => void this.plugin.convert(to, path).then(() => this.render()),
			});
		}
		// One action needs no menu.
		const [only] = more;
		if (only && more.length === 1) {
			button(bar, "bv-np-button", only.icon, only.label, only.label, only.run);
			return;
		}
		const dots = bar.createEl("button", { cls: "bv-np-button bv-np-more", attr: { "aria-label": text.more } });
		setIcon(dots, "more-horizontal");
		setTooltip(dots, text.more);
		dots.addEventListener("click", () => {
			const menu = new Menu();
			for (const m of more) menu.addItem((item) => item.setTitle(m.label).setIcon(m.icon).onClick(m.run));
			// Under the button, also when a key opened it.
			const at = dots.getBoundingClientRect();
			menu.showAtPosition({ x: at.left, y: at.bottom }, dots.ownerDocument);
		});
	}

	/** "Command name (hotkey)" for a command of this plugin. */
	private tooltip(id: string): string {
		return commandTooltip(this.app, `${this.plugin.manifest.id}:${id}`, id);
	}
}

/** "Command name (hotkey)" for a command, by its full id. */
function commandTooltip(app: App, full: string, fallback: string): string {
	const name = commands(app).commands?.[full]?.name ?? fallback;
	const keys = hotkeys(app, full);
	return keys ? `${name} (${keys})` : name;
}

// ---- Command names and hotkeys -------------------------------------------

// Obsidian keeps commands and hotkeys on the app without public types.
interface Hotkey {
	modifiers: string[];
	key: string;
}
interface AppInternals {
	commands?: { commands?: Record<string, { name: string }> };
	hotkeyManager?: {
		getHotkeys?(id: string): Hotkey[] | undefined;
		getDefaultHotkeys?(id: string): Hotkey[] | undefined;
	};
}

function commands(app: App): NonNullable<AppInternals["commands"]> {
	return (app as unknown as AppInternals).commands ?? {};
}

/** The first hotkey of a command, as "Cmd+Shift+F"; null when it has none. */
function hotkeys(app: App, id: string): string | null {
	const manager = (app as unknown as AppInternals).hotkeyManager;
	const keys = manager?.getHotkeys?.(id) ?? manager?.getDefaultHotkeys?.(id) ?? [];
	const first = keys[0];
	return first ? hotkeyLabel(first.modifiers, first.key, Platform.isMacOS) : null;
}

// ---- Text input ----------------------------------------------------------

function askText(
	app: App,
	title: string,
	placeholder: string,
	allowEmpty = false,
	initial = "",
): Promise<string | null> {
	return new Promise((resolve) =>
		new TextModal(app, title, placeholder, (entry) => resolve(entry?.text ?? null), {
			allowEmpty,
			initial,
			images: false,
		}).open(),
	);
}

/** What a text popup that takes screenshots was answered with. */
interface Entry {
	text: string;
	images: ClipboardImage[];
}

/**
 * Ask a text; screenshots pasted into the field come along. `imagesAlone`
 * accepts screenshots without a text.
 */
function askEntry(
	app: App,
	title: string,
	placeholder: string,
	options: { allowEmpty?: boolean; imagesAlone?: boolean } = {},
): Promise<Entry | null> {
	return new Promise((resolve) =>
		new TextModal(app, title, placeholder, resolve, { ...options, images: true }).open(),
	);
}

interface TextOptions {
	allowEmpty?: boolean;
	initial?: string;
	/** Take pasted screenshots. */
	images: boolean;
	imagesAlone?: boolean;
}

class TextModal extends Modal {
	private value = "";
	private settled = false;
	private shots: Shots | null = null;

	constructor(
		app: App,
		private readonly title: string,
		private readonly placeholder: string,
		private readonly resolve: (entry: Entry | null) => void,
		private readonly options: TextOptions,
	) {
		super(app);
	}

	onOpen(): void {
		this.titleEl.setText(this.title);
		this.modalEl.addClass("bv-modal");
		const area = this.contentEl.createEl("textarea", {
			cls: "bv-input",
			attr: { placeholder: this.placeholder, rows: "5" },
		});
		area.value = this.options.initial ?? "";
		this.value = area.value;
		area.addEventListener("input", () => (this.value = area.value));
		if (this.options.images) this.shots = pasteShots(area, this.contentEl, "Remove screenshot");
		area.addEventListener(
			"keydown",
			submitOnEnter(() => this.submit()),
		);
		new Setting(this.contentEl)
			.setDesc(
				this.options.images
					? "Enter to save · Shift+Enter for a new line · you can paste a screenshot"
					: "Enter to save · Shift+Enter for a new line",
			)
			.addButton((b) => b.setButtonText("Cancel").onClick(() => this.close()))
			.addButton((b) =>
				b
					.setButtonText("Save")
					.setCta()
					.onClick(() => this.submit()),
			);
		window.setTimeout(() => {
			area.focus();
			area.select();
		}, 0);
	}

	private submit(): void {
		const alone = this.options.imagesAlone && (this.shots?.count() ?? 0) > 0;
		if (!this.options.allowEmpty && !alone && !this.value.trim()) return;
		this.settled = true;
		this.resolve({ text: this.value, images: this.shots?.take() ?? [] });
		this.close();
	}

	onClose(): void {
		this.shots?.discard();
		this.contentEl.empty();
		if (!this.settled) this.resolve(null);
	}
}

// ---- Pickers -------------------------------------------------------------

/** Pick one item with fuzzy search; null when cancelled. */
function pick<T>(
	app: App,
	items: T[],
	text: (item: T) => string,
	placeholder: string,
): Promise<T | null> {
	return new Promise((resolve) =>
		new PickModal(app, items, text, placeholder, resolve).open(),
	);
}

class PickModal<T> extends FuzzySuggestModal<T> {
	private settled = false;

	constructor(
		app: App,
		private readonly items: T[],
		private readonly text: (item: T) => string,
		placeholder: string,
		private readonly resolve: (item: T | null) => void,
	) {
		super(app);
		this.setPlaceholder(placeholder);
	}

	getItems(): T[] {
		return this.items;
	}

	getItemText(item: T): string {
		return this.text(item);
	}

	onChooseItem(item: T): void {
		this.settled = true;
		this.resolve(item);
	}

	onClose(): void {
		// Obsidian closes the modal before it reports the choice.
		window.setTimeout(() => {
			if (!this.settled) this.resolve(null);
		}, 0);
	}
}

/** A date as YYYY-MM-DD, "" to clear, or null when cancelled. */
function askDate(app: App, title: string, current: string | null): Promise<string | null> {
	return new Promise((resolve) => new DateModal(app, title, current, resolve).open());
}

class DateModal extends Modal {
	private settled = false;

	constructor(
		app: App,
		private readonly title: string,
		private readonly current: string | null,
		private readonly resolve: (value: string | null) => void,
	) {
		super(app);
	}

	onOpen(): void {
		this.titleEl.setText(this.title);
		this.modalEl.addClass("bv-modal");
		const input = this.contentEl.createEl("input", {
			cls: "bv-input",
			attr: { type: "date" },
		});
		input.value = this.current ?? stamp(new Date()).slice(0, 10);
		input.addEventListener(
			"keydown",
			submitOnEnter(() => this.finish(input.value)),
		);
		const buttons = new Setting(this.contentEl);
		if (this.current)
			buttons.addButton((b) => b.setButtonText("Clear").onClick(() => this.finish("")));
		buttons
			.addButton((b) => b.setButtonText("Cancel").onClick(() => this.close()))
			.addButton((b) =>
				b
					.setButtonText("Save")
					.setCta()
					.onClick(() => this.finish(input.value)),
			);
		window.setTimeout(() => input.focus(), 0);
	}

	private finish(value: string): void {
		if (value && !/^\d{4}-\d{2}-\d{2}$/.test(value)) return;
		this.settled = true;
		this.resolve(value);
		this.close();
	}

	onClose(): void {
		this.contentEl.empty();
		if (!this.settled) this.resolve(null);
	}
}
