import {
	type App,
	type Editor,
	ItemView,
	MarkdownView,
	Modal,
	Notice,
	type ObsidianProtocolData,
	Plugin,
	Setting,
	TFile,
	TFolder,
	type WorkspaceLeaf,
	normalizePath,
	setIcon,
} from "obsidian";
import { CHECKER_VIEW, CheckerView, type Scope } from "./checker.ts";
import { core, type ProfileInfo } from "./core.ts";
import { minimalEdit, selectedLines, stamp } from "./diff.ts";

const VIEW_TYPE = "bubble-vault-actions";
const PROFILE_PATH = ".bubble-vault/profile.toml";
const SOURCE_ADD = "Add Bubble";
const SOURCE_TO_BUBBLES = "Note to Bubbles";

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
			id: "bubble.add",
			name: "Add Bubble",
			icon: "message-square-plus",
			callback: () => void this.addBubble(),
		});
		this.addCommand({
			id: "note.to-bubbles",
			name: "Note to Bubbles",
			icon: "messages-square",
			callback: () => void this.noteToBubbles(),
		});
		this.addCommand({
			id: "capture.note",
			name: "Quick Note",
			icon: "sticky-note",
			callback: () => void this.capture(false),
		});
		this.addCommand({
			id: "capture.task",
			name: "Quick Task",
			icon: "square-check",
			callback: () => void this.capture(true),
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

	async addBubble(text?: string, path?: string): Promise<void> {
		const target = this.target(path);
		if (!target) return;
		const body =
			text ?? (await askText(this.app, "Add Bubble", "What happened?"));
		if (!body?.trim()) return;
		const profile = await this.profile();
		if (!profile) return;
		await this.rewrite(target, (note) =>
			core.addBubble(profile.toml, note, stamp(new Date()), body, SOURCE_ADD),
		);
	}

	async noteToBubbles(path?: string): Promise<void> {
		const target = this.target(path);
		if (!target) return;
		const profile = await this.profile();
		if (!profile) return;
		const lines = target.editor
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
	}

	async capture(task: boolean, text?: string): Promise<void> {
		const title = task ? "Quick Task" : "Quick Note";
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

	async handleUri(params: ObsidianProtocolData): Promise<void> {
		const text = params.text;
		const file = params.file;
		switch (params.do) {
			case "bubble.add":
				return this.addBubble(text, file);
			case "note.to-bubbles":
				return this.noteToBubbles(file);
			case "capture.note":
				return this.capture(false, text);
			case "capture.task":
				return this.capture(true, text);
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
		const file = this.app.workspace.getActiveFile();
		if (file?.extension === "md") return { editor: null, file };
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
				const before = editor.getValue();
				const edit = minimalEdit(before, change(before));
				if (edit) {
					editor.replaceRange(
						edit.text,
						editor.offsetToPos(edit.from),
						editor.offsetToPos(edit.to),
					);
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

function fail(error: unknown): void {
	const message = error instanceof Error ? error.message : String(error);
	new Notice(`Bubble Vault: ${message}`, 8000);
	console.error("Bubble Vault", error);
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
		await this.render();
	}

	async render(): Promise<void> {
		const root = this.contentEl;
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

		const note = section("This note");
		action(
			note,
			"message-square-plus",
			"Add Bubble",
			"Add a bubble to the Activity of this note",
			() => void this.plugin.addBubble(),
		);
		action(
			note,
			"messages-square",
			"Note to Bubbles",
			"Move loose paragraphs or the selection into bubbles",
			() => void this.plugin.noteToBubbles(),
		);

		const capture = section("Capture");
		action(
			capture,
			"sticky-note",
			"Quick Note",
			"New note in the inbox",
			() => void this.plugin.capture(false),
		);
		action(
			capture,
			"square-check",
			"Quick Task",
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

		const status = root.createDiv({ cls: "bv-status" });
		const profile = await this.plugin.profile();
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
): Promise<string | null> {
	return new Promise((resolve) =>
		new TextModal(app, title, placeholder, resolve).open(),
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
		area.addEventListener("keydown", (event) => {
			if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
				event.preventDefault();
				this.submit();
			}
		});
		new Setting(this.contentEl)
			.setDesc("Cmd/Ctrl + Enter to save")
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
		if (!this.value.trim()) return;
		this.settled = true;
		this.resolve(this.value);
		this.close();
	}

	onClose(): void {
		this.contentEl.empty();
		if (!this.settled) this.resolve(null);
	}
}
