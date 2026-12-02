import {
	type App,
	type Editor,
	FuzzySuggestModal,
	ItemView,
	MarkdownView,
	Modal,
	Notice,
	type ObsidianProtocolData,
	Plugin,
	type TAbstractFile,
	Setting,
	TFile,
	TFolder,
	type WorkspaceLeaf,
	debounce,
	normalizePath,
	setIcon,
} from "obsidian";
import {
	CHECKER_VIEW,
	CheckerView,
	type Scope,
	applyFix,
	findings,
	fixNote,
} from "./checker.ts";
import { type AddTarget, type Finding, type NoteKind, core, type ProfileInfo } from "./core.ts";
import { minimalEdit, selectedLines, stamp } from "./diff.ts";
import { submitOnEnter } from "./keys.ts";
import { fixState, looseMessage } from "./state.ts";
import { BubbleVaultSettingTab, PROFILE_PATH } from "./settings.ts";

const VIEW_TYPE = "bubble-vault-actions";
const KIND_LABEL: Record<NoteKind, string> = {
	navigation: "Navigation",
	wiki: "Wiki",
	event: "Event",
};
const ADD_LABEL: Record<AddTarget, string> = {
	wiki: "New wiki",
	event: "New event",
	bubble: "New bubble",
};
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
	async onload(): Promise<void> {
		this.registerView(VIEW_TYPE, (leaf) => new ActionsView(leaf, this));
		this.registerView(
			CHECKER_VIEW,
			(leaf) =>
				new CheckerView(leaf, async () => (await this.profile())?.toml ?? null),
		);

		this.addRibbonIcon(
			"message-square-plus",
			"Bubble Vault",
			() => void this.showSidebar(),
		);
		this.addCommand({
			id: "open-sidebar",
			name: "Open sidebar",
			callback: () => void this.showSidebar(),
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
			id: "task.status",
			name: "Task: set status",
			icon: "circle-dot",
			callback: () => void this.taskStatus(),
		});
		this.addCommand({
			id: "task.plan",
			name: "Task: plan for a day",
			icon: "calendar",
			callback: () => void this.taskDate("plan"),
		});
		this.addCommand({
			id: "task.today",
			name: "Task: plan for today",
			icon: "calendar-check",
			callback: () => void this.taskDate("today"),
		});
		this.addCommand({
			id: "task.deadline",
			name: "Task: set deadline",
			icon: "calendar-clock",
			callback: () => void this.taskDate("deadline"),
		});
		this.addCommand({
			id: "task.from-selection",
			name: "Task from selection",
			icon: "list-plus",
			callback: () => void this.taskFromSelection(),
		});
		this.addCommand({
			id: "note.move",
			name: "Move note",
			icon: "folder-input",
			callback: () => void this.moveNote(),
		});
		this.addCommand({
			id: "check.note",
			name: "Check this note",
			icon: "file-check",
			callback: () => void this.check("note"),
		});
		this.addCommand({
			id: "check.folder",
			name: "Check this folder",
			icon: "folder-check",
			callback: () => void this.check("folder"),
		});
		this.addCommand({
			id: "check.vault",
			name: "Check vault",
			icon: "list-checks",
			callback: () => void this.check("vault"),
		});

		this.addSettingTab(new BubbleVaultSettingTab(this.app, this));

		this.registerObsidianProtocolHandler(
			"bubble-vault",
			(params) => void this.handleUri(params),
		);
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

	/** The profile is read fresh for every action, so edits apply at once. */
	async profile(): Promise<Profile | null> {
		const adapter = this.app.vault.adapter;
		try {
			const custom = await adapter.exists(PROFILE_PATH);
			const toml = custom ? await adapter.read(PROFILE_PATH) : "";
			return { toml, info: core.loadProfile(toml), custom };
		} catch (error) {
			fail(error);
			return null;
		}
	}

	// ---- Actions -----------------------------------------------------------

	/**
	 * A full round on one note: check it afresh, apply every fix and move
	 * loose text into bubbles. Always runs, also when the note looks in order.
	 */
	async fixNote(path?: string): Promise<void> {
		const file = path
			? this.app.vault.getFileByPath(path)
			: this.app.workspace.getActiveFile();
		if (!file || file.extension !== "md") {
			new Notice("Bubble Vault: open a note first.");
			return;
		}
		const profile = await this.profile();
		if (!profile) return;
		try {
			const { done, skipped } = await fixNote(this.app, profile.toml, file.path);
			// On disk, like the fixes before it: an editor may not show them yet.
			let moved = 0;
			await this.app.vault.process(file, (note) => {
				moved = looseCount(profile.toml, note);
				if (moved === 0) return note;
				return core.noteToBubbles(profile.toml, note, stamp(new Date()), SOURCE_TO_BUBBLES, null)
					.note;
			});
			if (moved > 0)
				done.push(`Moved ${moved} ${moved === 1 ? "paragraph" : "paragraphs"} into bubbles`);
			const lines = [
				done.length === 0 ? "Nothing to fix." : `Fixed ${done.length}:`,
				...done.map((d) => `• ${d}`),
				...skipped.map((s) => `Skipped: ${s}`),
			];
			// A skipped fix stays on screen with its reason until clicked away.
			new Notice(lines.join("\n"), skipped.length > 0 ? 0 : 4000);
		} catch (error) {
			fail(error, 0);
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
		const text = await askText(
			this.app,
			ADD_LABEL[what],
			what === "wiki" ? "Name" : "What happened?",
		);
		if (!text?.trim()) return;
		try {
			const here = file.parent;
			const taken =
				here?.children.filter((c) => c instanceof TFolder).map((c) => c.path) ?? [];
			const plan = core.planAdd(
				profile.toml,
				file.path,
				text,
				stamp(new Date()),
				crypto.randomUUID(),
				taken,
			);
			if ("bubble" in plan) {
				await this.addBubble(text, file.path);
				return;
			}
			const folder = plan.path.slice(0, plan.path.lastIndexOf("/"));
			if (folder && !this.app.vault.getAbstractFileByPath(folder)) {
				await this.app.vault.createFolder(folder);
			}
			const made = await this.app.vault.create(plan.path, plan.content);
			// Give the new note its buttons and blocks straight away.
			await fixNote(this.app, profile.toml, made.path);
			new Notice(`${ADD_LABEL[what]}: ${made.basename}`);
			await this.app.workspace.getLeaf(false).openFile(made);
		} catch (error) {
			fail(error);
		}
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
			await applyFix(this.app, fresh.fix);
			new Notice(`Fixed: ${fresh.message}`);
		} catch (error) {
			fail(error);
		}
	}

	async addBubble(text?: string, path?: string): Promise<void> {
		const target = this.target(path);
		if (!target) return;
		const body =
			text ?? (await askText(this.app, "Add bubble", "What happened?"));
		if (!body?.trim()) return;
		const profile = await this.profile();
		if (!profile) return;
		await this.rewrite(target, (note) =>
			core.addBubble(profile.toml, note, stamp(new Date()), body, SOURCE_ADD),
		);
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

	async capture(task: boolean, text?: string): Promise<void> {
		const title = task ? "Quick task" : "Quick note";
		const body =
			text ??
			(await askText(
				this.app,
				title,
				task ? "What needs doing?" : "What do you want to keep?",
			));
		if (!body?.trim()) return;
		const profile = await this.profile();
		if (!profile) return;
		try {
			const plan = core.planCapture(
				profile.toml,
				task,
				body,
				stamp(new Date()),
				this.inboxFolders(profile),
			);
			const folder = plan.path.slice(0, plan.path.lastIndexOf("/"));
			if (folder && !this.app.vault.getAbstractFileByPath(folder)) {
				await this.app.vault.createFolder(folder);
			}
			const file = await this.app.vault.create(plan.path, plan.content);
			new Notice(`${title} saved: ${file.basename}`);
			await this.app.workspace.getLeaf(false).openFile(file);
		} catch (error) {
			fail(error);
		}
	}

	/** Set the status; asks for the state and an optional reason when missing. */
	async taskStatus(state?: string, reason?: string, path?: string): Promise<void> {
		const target = this.target(path);
		if (!target) return;
		const profile = await this.profile();
		if (!profile) return;
		let id = state;
		if (!id) {
			const picked = await pick(
				this.app,
				profile.info.taskStates,
				(s) => s.label,
				"New status",
			);
			if (!picked) return;
			id = picked.id;
		}
		const why =
			reason ??
			(await askText(this.app, "Reason", "Why? (optional)", true));
		if (why === null) return;
		const chosen = id;
		await this.rewrite(target, (note) =>
			core.taskStatus(profile.toml, note, chosen, why.trim(), stamp(new Date())),
		);
	}

	/**
	 * Set or clear the plan date or deadline. `date` "" clears; undefined asks.
	 * `today` plans the task for today.
	 */
	async taskDate(which: DateAction, date?: string, path?: string): Promise<void> {
		const target = this.target(path);
		if (!target) return;
		const profile = await this.profile();
		if (!profile) return;
		const field = which === "deadline" ? "deadline" : "plan";
		let value = which === "today" ? stamp(new Date()).slice(0, 10) : date;
		if (value === undefined) {
			const note = target.editor
				? target.editor.getValue()
				: await this.app.vault.read(target.file);
			let current: string | null = null;
			try {
				const info = core.taskInfo(profile.toml, note);
				current = field === "plan" ? info.plan : info.deadline;
			} catch (error) {
				fail(error);
				return;
			}
			const asked = await askDate(this.app, DATE_LABEL[which], current);
			if (asked === null) return;
			value = asked;
		}
		const chosen = value;
		await this.rewrite(target, (note) =>
			core.taskDate(profile.toml, note, field, chosen),
		);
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
			const paths = this.vaultPaths();
			const plan = core.taskFromNote(
				profile.toml,
				target.file.path,
				editor.getValue(),
				lines,
				stamp(new Date()),
				this.app.vault.getFiles().map((f) => f.path),
				paths,
			);
			const folder = plan.path.slice(0, plan.path.lastIndexOf("/"));
			if (folder && !this.app.vault.getAbstractFileByPath(folder)) {
				await this.app.vault.createFolder(folder);
			}
			const file = await this.app.vault.create(plan.path, plan.content);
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

	/** Move the note (its package or folder for a folder note) to another folder. */
	async moveNote(to?: string, path?: string): Promise<void> {
		const target = this.target(path);
		if (!target) return;
		const profile = await this.profile();
		if (!profile) return;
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

	async handleUri(params: ObsidianProtocolData): Promise<void> {
		const text = params.text;
		const file = params.file;
		switch (params.do) {
			case "bubble.add":
				return this.addBubble(text, file);
			case "note.to-bubbles":
				await this.noteToBubbles(file);
				return;
			case "capture.note":
				return this.capture(false, text);
			case "capture.task":
				return this.capture(true, text);
			case "task.status":
				return this.taskStatus(params.state || undefined, params.reason ?? "", file);
			case "task.plan":
			case "task.deadline":
				return this.taskDate(
					params.do === "task.plan" ? "plan" : "deadline",
					params.clear === "1" ? "" : params.date || undefined,
					file,
				);
			case "task.today":
				return this.taskDate("today", undefined, file);
			case "task.from-selection":
				return this.taskFromSelection(file);
			case "note.move":
				return this.moveNote(params.to, file);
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

	/** Folders that already exist in the inbox, as vault paths. */
	inboxFolders(profile: Profile): string[] {
		const inbox = this.app.vault.getAbstractFileByPath(
			normalizePath(profile.info.inbox),
		);
		if (!(inbox instanceof TFolder)) return [];
		return inbox.children
			.filter((c) => c instanceof TFolder)
			.map((c) => c.path);
	}
}

function fail(error: unknown, duration = 8000): void {
	const message = error instanceof Error ? error.message : String(error);
	new Notice(`Bubble Vault: ${message}`, duration);
	console.error("Bubble Vault", error);
}

/** How many loose paragraphs Note to Bubbles would move; 0 when none. */
function looseCount(toml: string, note: string): number {
	try {
		return core.noteToBubbles(toml, note, stamp(new Date()), SOURCE_TO_BUBBLES, null)
			.count;
	} catch {
		// The core refuses a note without loose text.
		return 0;
	}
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
		const refresh = debounce(() => void this.render(), 200, true);
		this.registerEvent(this.app.workspace.on("file-open", refresh));
		this.registerEvent(
			this.app.metadataCache.on("changed", (file) => {
				if (file.path === this.app.workspace.getActiveFile()?.path) refresh();
			}),
		);
		await this.render();
	}

	private generation = 0;
	private moreOpen = false;
	/** Kept between notes: whether the check details are unfolded. */
	private checksOpen = false;

	async render(): Promise<void> {
		// Load first, then draw in one go: an older render that finishes late
		// stops here instead of drawing a second copy.
		const generation = ++this.generation;
		const profile = await this.plugin.profile();
		const file = this.app.workspace.getActiveFile();
		let info: ReturnType<typeof core.taskInfo> | null = null;
		if (profile && file?.extension === "md") {
			try {
				info = core.taskInfo(profile.toml, await this.app.vault.cachedRead(file));
			} catch (error) {
				console.error("Bubble Vault", error);
			}
		}
		let kind: NoteKind | null = null;
		let adds: AddTarget | null = null;
		let checks: Finding[] = [];
		let loose = 0;
		if (profile && file?.extension === "md") {
			try {
				loose = looseCount(profile.toml, await this.app.vault.cachedRead(file));
				kind = core.noteKind(profile.toml, file.path);
				adds = core.addTarget(profile.toml, file.path);
				checks = await findings(this.app, profile.toml, {
					kind: "note",
					path: file.path,
				});
			} catch (error) {
				console.error("Bubble Vault", error);
			}
		}
		if (generation !== this.generation) return;

		let root: HTMLElement = this.contentEl;
		root.empty();
		root.addClass("bv-sidebar");

		const section = (title: string) => {
			root.createEl("div", { cls: "bv-section-title", text: title });
			return root.createDiv({ cls: "bv-actions" });
		};
		const action = (
			parent: HTMLElement,
			icon: string,
			label: string,
			hint: string,
			run: () => void,
		) => {
			const button = parent.createEl("button", {
				cls: "bv-action",
				attr: { "aria-label": hint },
			});
			setIcon(button.createSpan({ cls: "bv-action-icon" }), icon);
			button.createSpan({ cls: "bv-action-label", text: label });
			button.addEventListener("click", run);
		};

		// The open note: its kind, Fix and Checks.
		const head = root.createDiv({ cls: "bv-note-head" });
		head.createSpan({
			cls: `bv-kind bv-kind-${kind ?? "note"}`,
			text: kind ? KIND_LABEL[kind] : "Note",
		});
		head.createSpan({ cls: "bv-note-name", text: file?.basename ?? "No note open" });
		const state = fixState(checks, loose);
		// The button shows the state but is always clickable: a click runs a
		// full round on the note, whatever the state says.
		const fix = root.createEl("button", {
			cls: `bv-fix${state.count > 0 ? " mod-cta" : ""}`,
			attr: { "aria-label": "Check this note again and apply every fix" },
		});
		setIcon(fix.createSpan({ cls: "bv-action-icon" }), state.icon);
		fix.createSpan({ text: state.label });
		fix.addEventListener("click", () => {
			void this.plugin.fixNote(file?.path).then(() => this.render());
		});
		if (adds && file) {
			const path = file.path;
			const add = root.createEl("button", {
				cls: "bv-add",
				attr: { "aria-label": ADD_LABEL[adds] },
			});
			setIcon(add.createSpan({ cls: "bv-action-icon" }), "plus");
			add.createSpan({ text: ADD_LABEL[adds] });
			add.addEventListener("click", () => {
				void this.plugin.add(path).then(() => this.render());
			});
		}

		// The checks themselves, folded away below the Fix button.
		if (checks.length > 0 || loose > 0) {
			const details = root.createEl("details", { cls: "bv-checks-details" });
			details.open = this.checksOpen;
			details.addEventListener("toggle", () => {
				this.checksOpen = details.open;
			});
			details.createEl("summary", {
				cls: "bv-section-title",
				text: `Details (${checks.length + (loose > 0 ? 1 : 0)})`,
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
					void run().then(() => this.render());
				});
			};
			if (loose > 0 && file) {
				const path = file.path;
				row(looseMessage(loose), () => this.plugin.noteToBubbles(path, true));
			}
			for (const f of checks) {
				const path = file?.path;
				row(f.message, f.fix && path ? () => this.plugin.fixFinding(path, f.id) : null);
			}
		}

		if (profile && info?.isTask) {
			const task = section("Task");
			action(
				task,
				"circle-dot",
				info.status ?? "Set status",
				"Change the status and add a bubble",
				() => void this.plugin.taskStatus(),
			);
			action(
				task,
				"calendar",
				`Plan${info.plan ? ` · ${info.plan}` : ""}`,
				`Set or clear ${profile.info.planField}`,
				() => void this.plugin.taskDate("plan"),
			);
			action(
				task,
				"calendar-check",
				"Today",
				`Set ${profile.info.planField} to today`,
				() => void this.plugin.taskDate("today"),
			);
			action(
				task,
				"calendar-clock",
				`Deadline${info.deadline ? ` · ${info.deadline}` : ""}`,
				`Set or clear ${profile.info.deadlineField}`,
				() => void this.plugin.taskDate("deadline"),
			);
		}

		// Everything else, folded away.
		const details = root.createEl("details", { cls: "bv-more" });
		details.open = this.moreOpen;
		details.addEventListener("toggle", () => {
			this.moreOpen = details.open;
		});
		details.createEl("summary", { cls: "bv-section-title", text: "More" });
		const outer = root;
		root = details;
		const note = section("This note");
		action(
			note,
			"message-square-plus",
			"Add bubble",
			"Add a bubble to the Activity of this note",
			() => void this.plugin.addBubble(),
		);
		action(
			note,
			"messages-square",
			"Note to bubbles",
			"Move loose paragraphs or the selection into bubbles",
			() => void this.plugin.noteToBubbles(),
		);

		action(
			note,
			"list-plus",
			"Task from selection",
			"Make a task of the selected lines, with a link back",
			() => void this.plugin.taskFromSelection(),
		);
		action(
			note,
			"folder-input",
			"Move note",
			"Move this note, or its package folder, to another folder",
			() => void this.plugin.moveNote(),
		);

		const capture = section("Capture");
		action(
			capture,
			"sticky-note",
			"Quick note",
			"New note in the inbox",
			() => void this.plugin.capture(false),
		);
		action(
			capture,
			"square-check",
			"Quick task",
			"New task in the inbox",
			() => void this.plugin.capture(true),
		);

		const check = section("Check");
		action(
			check,
			"file-check",
			"This note",
			"Check the active note against the vault rules",
			() => void this.plugin.check("note"),
		);
		action(
			check,
			"folder-check",
			"This folder",
			"Check the folder of the active note",
			() => void this.plugin.check("folder"),
		);
		action(
			check,
			"list-checks",
			"Whole vault",
			"Check every folder and note",
			() => void this.plugin.check("vault"),
		);
		root = outer;

		const status = root.createDiv({ cls: "bv-status" });
		if (profile) {
			status.setText(
				profile.custom
					? `Profile: ${PROFILE_PATH} · ${profile.info.author}`
					: `Profile: defaults (no ${PROFILE_PATH})`,
			);
		} else {
			status.addClass("bv-status-error");
			status.setText(`Profile: error in ${PROFILE_PATH}`);
		}
		const reload = status.createEl("button", {
			cls: "bv-reload clickable-icon",
			attr: { "aria-label": "Reload" },
		});
		setIcon(reload, "refresh-cw");
		reload.addEventListener("click", () => void this.render());
	}
}

// ---- Text input ----------------------------------------------------------

function askText(
	app: App,
	title: string,
	placeholder: string,
	allowEmpty = false,
): Promise<string | null> {
	return new Promise((resolve) =>
		new TextModal(app, title, placeholder, resolve, allowEmpty).open(),
	);
}

class TextModal extends Modal {
	private value = "";
	private settled = false;

	constructor(
		app: App,
		private readonly title: string,
		private readonly placeholder: string,
		private readonly resolve: (value: string | null) => void,
		private readonly allowEmpty = false,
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
		area.addEventListener("input", () => (this.value = area.value));
		area.addEventListener(
			"keydown",
			submitOnEnter(() => this.submit()),
		);
		new Setting(this.contentEl)
			.setDesc("Enter to save · Shift+Enter for a new line")
			.addButton((b) => b.setButtonText("Cancel").onClick(() => this.close()))
			.addButton((b) =>
				b
					.setButtonText("Save")
					.setCta()
					.onClick(() => this.submit()),
			);
		window.setTimeout(() => area.focus(), 0);
	}

	private submit(): void {
		if (!this.allowEmpty && !this.value.trim()) return;
		this.settled = true;
		this.resolve(this.value);
		this.close();
	}

	onClose(): void {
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
