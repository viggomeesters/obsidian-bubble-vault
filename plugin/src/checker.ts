// The checker: run the core rules over the vault, show the findings and
// apply their planned fixes through the Obsidian API.
import {
	type App,
	FileSystemAdapter,
	ItemView,
	Modal,
	Notice,
	Setting,
	TFile,
	TFolder,
	type ViewStateResult,
	type WorkspaceLeaf,
	normalizePath,
	setIcon,
} from "obsidian";
import { type Change, type Finding, type Snapshot, core } from "./core.ts";
import { isEventPackage } from "./gather.ts";
import { minimalEdit, stamp } from "./diff.ts";
import { linkingNotes, safeSnippetName, writableHidden } from "./paths.ts";
import { isSubmitKey } from "./keys.ts";
import { allowanceOf, changedPaths, confirmKey, fingerprint, planRound, progressOf, totalOf } from "./rounds.ts";
import { RULES } from "./settings.ts";
import { type GroupBy, groupFindings, isFolderNote, PeerCache, shortFolder, splitPath } from "./state.ts";
import { log, logError } from "./log.ts";

export const CHECKER_VIEW = "bubble-vault-checker";

/** Operating-system files that do not make a folder "used" (as in the core). */
const SYSTEM_FILES = [".DS_Store", "Thumbs.db", "desktop.ini"];

export type Scope =
	| { kind: "vault" }
	| { kind: "folder"; path: string }
	| { kind: "note"; path: string };

/** Reads the profile TOML; null after it reported an error. */
export type ProfileSource = () => Promise<string | null>;

function inScope(path: string, scope: Scope): boolean {
	switch (scope.kind) {
		case "vault":
			return true;
		case "note":
			return path === scope.path;
		case "folder":
			return (
				scope.path === "" ||
				path === scope.path ||
				path.startsWith(`${scope.path}/`)
			);
	}
}

function scopeLabel(scope: Scope): string {
	switch (scope.kind) {
		case "vault":
			return "Whole vault";
		case "folder":
			return scope.path === "" ? "Vault root" : `Folder ${scope.path}`;
		case "note":
			return `Note ${scope.path}`;
	}
}

/** Reduced wiki texts for `peers`, across checks. */
const peerCache = new PeerCache((text) => core.peerText(text));

/**
 * The vault tree plus the text of the notes in scope, the `.base` files
 * next to a wiki in scope, and the `reference` files (the reference wikis'
 * notes and Bases, see `referenceFiles`). When a note or folder scope holds
 * a wiki, the other wikis go along as `peers`, reduced (see `isFolderNote`,
 * `PeerCache`). Findings stay filtered by scope.
 */
async function snapshot(
	app: App,
	scope: Scope,
	reference: string[] = [],
	read: (file: TFile) => boolean = () => true,
): Promise<Snapshot> {
	const entries: Snapshot["entries"] = [];
	const notes: Record<string, string> = {};
	const baseFiles: TFile[] = [];
	const wikis: TFile[] = [];
	const wanted = new Set(reference);
	let scopeHasWiki = false;
	for (const item of app.vault.getAllLoadedFiles()) {
		if (item instanceof TFolder) {
			if (!item.isRoot()) entries.push({ path: item.path, kind: "folder" });
		} else if (item instanceof TFile) {
			entries.push({ path: item.path, kind: "file" });
			if (item.extension === "md") {
				const wiki = isFolderNote(item.path);
				const mine = inScope(item.path, scope) && read(item);
				if (mine || wanted.has(item.path)) {
					notes[item.path] = await app.vault.cachedRead(item);
				}
				if (wiki && mine) scopeHasWiki = true;
				if (wiki && !mine) wikis.push(item);
			} else if (item.extension === "base") {
				baseFiles.push(item);
			}
		}
	}
	let peers: Record<string, string> | undefined;
	if (scope.kind !== "vault" && scopeHasWiki) {
		peers = {};
		for (const file of wikis) {
			if (file.path in notes) continue;
			peers[file.path] = await peerCache.get(file.path, file.stat.mtime, () =>
				app.vault.cachedRead(file),
			);
		}
		peerCache.keep(new Set(wikis.map((f) => f.path)));
	}
	const bases: Record<string, string> = {};
	for (const file of baseFiles) {
		const folder = file.parent?.path ?? "";
		const name = folder.slice(folder.lastIndexOf("/") + 1);
		if (wanted.has(file.path) || (folder !== "/" && `${folder}/${name}.md` in notes)) {
			bases[file.path] = await app.vault.cachedRead(file);
		}
	}
	const base = vaultBase(app);
	const now = stamp(new Date());
	const snippets = await enabledSnippets(app);
	return { entries, notes, today: now.slice(0, 10), now, base, snippets, bases, peers };
}

/** The reference wikis' notes and Bases of the profile; none when it does not load. */
export function referenceFiles(toml: string): string[] {
	try {
		return core.loadProfile(toml).referenceFiles ?? [];
	} catch {
		return [];
	}
}

/** The vault's folder on disk, for Finder buttons; undefined on mobile. */
export function vaultBase(app: App): string | undefined {
	const adapter = app.vault.adapter;
	return adapter instanceof FileSystemAdapter ? adapter.getBasePath() : undefined;
}

/** The CSS snippets turned on under Appearance, by vault path. */
async function enabledSnippets(app: App): Promise<Record<string, string>> {
	const adapter = app.vault.adapter;
	const dir = app.vault.configDir;
	const out: Record<string, string> = {};
	try {
		const appearance: unknown = JSON.parse(
			await adapter.read(`${dir}/appearance.json`),
		);
		const names =
			typeof appearance === "object" && appearance !== null
				? (appearance as { enabledCssSnippets?: unknown }).enabledCssSnippets
				: undefined;
		if (!Array.isArray(names)) return out;
		for (const name of names) {
			if (typeof name !== "string" || !safeSnippetName(name)) continue;
			const path = `${dir}/snippets/${name}.css`;
			if (await adapter.exists(path)) out[path] = await adapter.read(path);
		}
	} catch {
		// No appearance settings: no snippets.
	}
	return out;
}

/** The text of the reference wikis' notes and Bases that exist, for `planAdd`. */
export async function referenceTexts(app: App, toml: string): Promise<Record<string, string>> {
	const out: Record<string, string> = {};
	for (const path of referenceFiles(toml)) {
		const file = app.vault.getFileByPath(path);
		if (file) out[path] = await app.vault.cachedRead(file);
	}
	return out;
}

/** Run the rules and keep the findings in scope. */
export async function findings(
	app: App,
	toml: string,
	scope: Scope,
): Promise<Finding[]> {
	const all = core.check(toml, await snapshot(app, scope, referenceFiles(toml)));
	return all.filter((f) => inScope(f.path, scope));
}

/**
 * The AI prompt for a wiki or an event. The snapshot holds the notes below
 * the note's folder, where its events live. Throws when there is nothing to
 * process or the note is not a wiki or an event.
 */
export async function prompt(
	app: App,
	toml: string,
	path: string,
): Promise<{ text: string; wiki: string; events: string[] }> {
	const folder = path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "";
	return core.prompt(toml, await snapshot(app, { kind: "folder", path: folder }), path);
}

/**
 * The AI prompt for every dossier with unprocessed events, and how many. Only
 * the events are read: a wiki counts by its path.
 */
export async function wikisPrompt(
	app: App,
	toml: string,
): Promise<{ text: string; wikis: number; events: number }> {
	return core.wikisPrompt(toml, await snapshot(app, { kind: "vault" }, [], isEventPackage));
}

/** One line per change, for previews and confirmations. */
export function describe(change: Change): string {
	switch (change.op) {
		case "create":
			return `Create ${change.path}`;
		case "replace":
			return `Edit ${change.path}`;
		case "rename":
			return `Rename ${change.from} → ${change.to}`;
		case "delete-empty-folder":
			return `Move empty folder ${change.path}/ to the trash`;
		case "copy":
			return `Copy ${change.from} → ${change.to}`;
	}
}

// ---- Applying fixes --------------------------------------------------------

function parent(path: string): string {
	const slash = path.lastIndexOf("/");
	return slash < 0 ? "" : path.slice(0, slash);
}

/** A file or folder at this path in any case (disks may ignore case). */
function taken(app: App, path: string): boolean {
	const wanted = path.toLowerCase();
	return app.vault
		.getAllLoadedFiles()
		.some((item) => item.path.toLowerCase() === wanted);
}

/** A path in a hidden folder (such as the config folder): not in the vault index. */
function hidden(path: string): boolean {
	return path.split("/").some((part) => part.startsWith("."));
}

async function ensureFolder(app: App, path: string): Promise<void> {
	if (path === "" || app.vault.getAbstractFileByPath(path) instanceof TFolder)
		return;
	await app.vault.createFolder(path);
}

/** Refuse unless the folder holds only empty folders and system files. */
async function verifyEmpty(app: App, path: string): Promise<void> {
	const listed = await app.vault.adapter.list(path);
	for (const file of listed.files) {
		const name = file.slice(file.lastIndexOf("/") + 1);
		if (!SYSTEM_FILES.includes(name))
			throw new Error(`${path} is no longer empty (${name}); nothing deleted`);
	}
	for (const folder of listed.folders) {
		const name = folder.slice(folder.lastIndexOf("/") + 1);
		if (name.startsWith("."))
			throw new Error(`${path} is no longer empty (${name}); nothing deleted`);
		await verifyEmpty(app, folder);
	}
}

/**
 * Check the whole plan before the first write: hidden paths stay in the
 * snippets folder, and every create and replace still fits the vault (a
 * path an earlier change of the plan makes is checked when it is applied).
 */
async function preflight(app: App, changes: Change[]): Promise<void> {
	const adapter = app.vault.adapter;
	const made = new Set<string>();
	for (const change of changes) {
		if (change.op === "copy")
			throw new Error(`Copying ${change.from} needs bvault; nothing changed`);
		const path = change.op === "rename" ? change.to : change.path;
		if (hidden(path) && !writableHidden(path, app.vault.configDir))
			throw new Error(`${path} is outside the snippets folder; nothing changed`);
		if (change.op === "rename") {
			made.add(change.to);
			continue;
		}
		if ([...made].some((m) => change.path === m || change.path.startsWith(`${m}/`)))
			continue;
		if (change.op === "create") {
			const exists = hidden(change.path)
				? await adapter.exists(change.path)
				: taken(app, change.path);
			if (exists)
				throw new Error(`${change.path} already exists; nothing changed`);
			made.add(change.path);
		} else if (change.op === "replace") {
			let current: string | null = null;
			if (hidden(change.path)) {
				if (await adapter.exists(change.path))
					current = await adapter.read(change.path);
			} else {
				const file = app.vault.getFileByPath(change.path);
				if (file) current = await app.vault.read(file);
			}
			if (current === null)
				throw new Error(`${change.path} no longer exists; nothing changed`);
			if (current !== change.before)
				throw new Error(
					`${change.path} changed since the check; run the check again`,
				);
		}
	}
}

/**
 * Apply a fix change by change; stop at the first change that no longer
 * fits the vault. Renames go through the file manager, so links follow
 * Obsidian's "Automatically update internal links" setting.
 */
export async function applyFix(app: App, changes: Change[]): Promise<void> {
	await preflight(app, changes);
	let applied = 0;
	try {
		await applyChanges(app, changes, () => applied++);
	} catch (error) {
		// Changes before the failing one stay written: the log names them.
		// The caller reports the error itself, with its stack.
		void log({
			action: "apply",
			result: `failed after ${applied} of ${changes.length}`,
			messages: changes.map(describe),
			error: message(error),
		});
		throw error;
	}
	void log({ action: "apply", result: `${changes.length} applied`, messages: changes.map(describe) });
}

async function applyChanges(app: App, changes: Change[], done: () => void): Promise<void> {
	for (const [index, change] of changes.entries()) {
		switch (change.op) {
			case "create": {
				if (hidden(change.path)) {
					const adapter = app.vault.adapter;
					if (await adapter.exists(change.path))
						throw new Error(`${change.path} already exists; nothing created`);
					await adapter.write(change.path, change.content);
					break;
				}
				if (taken(app, change.path))
					throw new Error(`${change.path} already exists; nothing created`);
				await ensureFolder(app, parent(change.path));
				await app.vault.create(change.path, change.content);
				break;
			}
			case "replace": {
				if (hidden(change.path)) {
					const adapter = app.vault.adapter;
					if (!(await adapter.exists(change.path)))
						throw new Error(`${change.path} no longer exists`);
					if ((await adapter.read(change.path)) !== change.before)
						throw new Error(
							`${change.path} changed since the check; run the check again`,
						);
					await adapter.write(change.path, change.after);
					break;
				}
				const file = app.vault.getFileByPath(change.path);
				if (!file) throw new Error(`${change.path} no longer exists`);
				let drift = false;
				await app.vault.process(file, (current) => {
					if (current !== change.before) {
						drift = true;
						return current;
					}
					return change.after;
				});
				if (drift)
					throw new Error(
						`${change.path} changed since the check; run the check again`,
					);
				break;
			}
			case "rename": {
				const source = app.vault.getAbstractFileByPath(change.from);
				if (!source) {
					// An earlier change of this fix may have done it already:
					// folder-note plugins rename the folder with its folder note.
					if (index > 0 && app.vault.getAbstractFileByPath(change.to)) {
						done();
						continue;
					}
					throw new Error(`${change.from} no longer exists`);
				}
				const caseOnly = change.from.toLowerCase() === change.to.toLowerCase();
				if (!caseOnly && taken(app, change.to))
					throw new Error(`${change.to} already exists; nothing renamed`);
				await ensureFolder(app, parent(change.to));
				await app.fileManager.renameFile(source, change.to);
				break;
			}
			case "delete-empty-folder": {
				const folder = app.vault.getFolderByPath(change.path);
				if (!folder) throw new Error(`${change.path} is not a folder`);
				await verifyEmpty(app, change.path);
				await app.fileManager.trashFile(folder);
				break;
			}
			case "copy":
				throw new Error(`Copying ${change.from} needs bvault`);
		}
		done();
	}
}

/**
 * Apply a finding's fix unless its result would hold a finding no fix
 * resolves (`core.fixGuard`); then it throws and nothing is written. A new
 * finding that has a fix of its own is fine: the next round takes it.
 */
export async function applyCheckedFix(app: App, toml: string, changes: Change[]): Promise<void> {
	// A copy's `from` lies outside the vault. A rename also brings the notes
	// it moves and the notes that link to them: `fixGuard` plans the link
	// updates Obsidian makes, like the CLI's `with_link_updates`. The core plans
	// them in the link's own form; Obsidian may write its own form, or none
	// when "Automatically update internal links" is off.
	const paths = new Set(
		changes.flatMap((c) => (c.op === "copy" ? [c.to] : changedPaths(c))),
	);
	const renamed = changes.flatMap((c) => (c.op === "rename" ? [c.from] : []));
	if (renamed.length > 0) {
		for (const file of app.vault.getMarkdownFiles()) {
			if (renamed.some((from) => file.path.startsWith(`${from}/`))) paths.add(file.path);
		}
		for (const source of linkingNotes(app.metadataCache.resolvedLinks, renamed)) {
			paths.add(source);
		}
	}
	const first = [...paths].find((p) => p.endsWith(".md")) ?? "";
	const snap = await snapshot(app, { kind: "note", path: first }, [...referenceFiles(toml), ...paths]);
	const refused = core.fixGuard(toml, snap, changes);
	if (refused) throw new Error(refused);
	await applyFix(app, changes);
}

/**
 * Apply every fix for one note, planning each one afresh after the last.
 * A fix that fails is skipped; the rest still run.
 */
export async function fixNote(
	app: App,
	toml: string,
	path: string,
): Promise<{ done: string[]; skipped: string[]; left: string[] }> {
	const scope: Scope = { kind: "note", path };
	const tried = new Set<string>();
	const done: string[] = [];
	const skipped: string[] = [];
	while (tried.size < 50) {
		const next = (await findings(app, toml, scope)).find(
			(f) => f.fix && !tried.has(f.id),
		);
		if (!next?.fix) break;
		tried.add(next.id);
		try {
			await applyCheckedFix(app, toml, next.fix);
			done.push(next.message);
		} catch (error) {
			skipped.push(`${next.message} ${message(error)}`);
		}
	}
	// What no fix covers: a fix may have deleted or moved the note.
	const exists = app.vault.getFileByPath(path) !== null;
	const left = exists
		? (await findings(app, toml, scope)).filter((f) => !f.fix).map((f) => f.message)
		: [];
	return { done, skipped, left };
}

// ---- View ------------------------------------------------------------------

export class CheckerView extends ItemView {
	private target: Scope = { kind: "vault" };
	private list: Finding[] = [];
	private preview = false;
	private busy = false;
	private groupBy: GroupBy = "rule";
	private filter = "";
	/** Groups unfolded by the user, as "rule:<id>" or "folder:<path>". */
	private opened = new Set<string>();
	/** Counts runs, so a slow run never draws over a newer one. */
	private runs = 0;

	constructor(
		leaf: WorkspaceLeaf,
		private readonly profile: ProfileSource,
	) {
		super(leaf);
	}

	getViewType(): string {
		return CHECKER_VIEW;
	}

	getDisplayText(): string {
		return "Bubble Vault check";
	}

	getIcon(): string {
		return "list-checks";
	}

	getState(): Record<string, unknown> {
		return { scope: this.target, preview: this.preview };
	}

	async setState(state: unknown, result: ViewStateResult): Promise<void> {
		const s = state as { scope?: Scope; preview?: boolean } | null;
		if (s?.scope) this.target = s.scope;
		if (typeof s?.preview === "boolean") this.preview = s.preview;
		await super.setState(state, result);
		await this.run();
	}

	async onOpen(): Promise<void> {
		await this.run();
	}

	/** Check a new scope (or the current one again) and redraw. */
	async run(scope?: Scope): Promise<void> {
		if (scope) this.target = scope;
		const run = ++this.runs;
		const toml = await this.profile();
		if (toml === null || run !== this.runs) return;
		let list: Finding[] = [];
		try {
			list = await findings(this.app, toml, this.target);
		} catch (error) {
			fail(error);
		}
		if (run !== this.runs) return;
		this.list = list;
		this.render();
	}

	private render(): void {
		const root = this.contentEl;
		root.empty();
		root.addClass("bv-checker");

		const head = root.createDiv({ cls: "bv-checker-head" });
		head.createDiv({ cls: "bv-section-title", text: scopeLabel(this.target) });
		const tools = head.createDiv({ cls: "bv-checker-tools" });
		const rerun = tools.createEl("button", {
			cls: "clickable-icon",
			attr: { "aria-label": "Check again" },
		});
		setIcon(rerun, "refresh-cw");
		rerun.addEventListener("click", () => void this.run());

		if (this.list.length === 0) {
			root.createDiv({ cls: "bv-checker-summary", text: "No findings." });
			return;
		}

		// Summary: one chip per rule; a click opens that group.
		const summary = root.createDiv({ cls: "bv-checker-summary" });
		summary.createDiv({
			text: `${this.list.length} ${this.list.length === 1 ? "finding" : "findings"}`,
		});
		const chips = summary.createDiv({ cls: "bv-checker-chips" });
		for (const group of groupFindings(this.list, "rule", "", ruleName)) {
			const chip = chips.createEl("button", {
				cls: "bv-checker-chip",
				text: `${group.name} · ${group.findings.length}`,
			});
			chip.addEventListener("click", () => {
				this.groupBy = "rule";
				this.filter = "";
				this.opened.add(`rule:${group.key}`);
				this.render();
				this.contentEl
					.querySelector(`[data-group="rule:${CSS.escape(group.key)}"]`)
					?.scrollIntoView({ block: "start" });
			});
		}

		const bar = root.createDiv({ cls: "bv-checker-bar" });
		const by = bar.createEl("select", { cls: "dropdown" });
		for (const [value, label] of [
			["rule", "Group by rule"],
			["folder", "Group by folder"],
		] as const) {
			const option = by.createEl("option", { text: label, value });
			option.selected = this.groupBy === value;
		}
		by.addEventListener("change", () => {
			this.groupBy = by.value === "folder" ? "folder" : "rule";
			this.drawGroups(groups);
		});
		const search = bar.createEl("input", {
			cls: "bv-checker-filter",
			attr: { type: "search", placeholder: "Filter by path or name" },
		});
		search.value = this.filter;
		search.addEventListener("input", () => {
			this.filter = search.value;
			this.drawGroups(groups);
		});

		new Setting(root).setName("Show planned fixes").addToggle((t) =>
			t.setValue(this.preview).onChange((on) => {
				this.preview = on;
				this.drawGroups(groups);
			}),
		);
		const auto = this.list.filter((f) => f.auto && f.fix);
		if (auto.length > 0) {
			const all = root.createEl("button", {
				cls: "bv-checker-fix-all",
				text: `Fix all automatic (${auto.length})`,
			});
			all.addEventListener("click", () => void this.fixAll(auto, true));
		}

		const groups = root.createDiv({ cls: "bv-checker-groups" });
		this.drawGroups(groups);
	}

	/** The groups, folded unless opened; redrawn on filter or grouping. */
	private drawGroups(parent: HTMLElement): void {
		parent.empty();
		const groups = groupFindings(this.list, this.groupBy, this.filter, ruleName);
		if (groups.length === 0) {
			parent.createDiv({ cls: "bv-checker-summary", text: "Nothing matches the filter." });
			return;
		}
		for (const group of groups) {
			const key = `${this.groupBy}:${group.key}`;
			const section = parent.createEl("details", {
				cls: "bv-checker-group",
				attr: { "data-group": key },
			});
			section.open = this.opened.has(key);
			section.addEventListener("toggle", () => {
				if (section.open) this.opened.add(key);
				else this.opened.delete(key);
			});
			const title = section.createEl("summary", { cls: "bv-checker-rule" });
			title.createSpan({ cls: "bv-checker-rule-name", text: group.name });
			title.createSpan({ cls: "bv-checker-count", text: String(group.findings.length) });
			const fixable = group.findings.filter((f) => f.fix);
			if (fixable.length > 0) {
				const all = title.createEl("button", {
					cls: "bv-checker-group-fix",
					text: `Fix all (${fixable.length})`,
				});
				all.addEventListener("click", (event) => {
					// Fix, without folding the group open or shut.
					event.preventDefault();
					event.stopPropagation();
					void this.fixAll(fixable, false);
				});
			}
			for (const f of group.findings) this.row(section, f);
		}
	}

	private row(parent: HTMLElement, f: Finding): void {
		const row = parent.createDiv({ cls: "bv-checker-row" });
		const { name, folder } = splitPath(f.path);
		const text = row.createDiv({ cls: "bv-checker-text" });
		const where = text.createEl("a", {
			cls: "bv-checker-name",
			text: name,
			href: "#",
			attr: { "aria-label": f.line ? `${f.path}:${f.line}` : f.path },
		});
		where.addEventListener("click", (event) => {
			event.preventDefault();
			void this.openFinding(f);
		});
		if (folder)
			text.createDiv({ cls: "bv-checker-folder", text: shortFolder(folder), attr: { title: folder } });
		text.createDiv({ cls: "bv-checker-message", text: f.message, attr: { title: f.message } });
		if (f.fix) {
			const actions = row.createDiv({ cls: "bv-checker-actions" });
			if (f.auto) actions.createSpan({ cls: "bv-badge", text: "auto" });
			const fix = actions.createEl("button", {
				cls: "clickable-icon",
				attr: { "aria-label": "Fix" },
			});
			setIcon(fix, "wand-sparkles");
			fix.addEventListener("click", () => void this.fixOne(f));
			if (this.preview) plan(row, f.fix);
		}
	}

	/** Open the note (at the line) or the folder note of a finding. */
	private async openFinding(f: Finding): Promise<void> {
		const item = this.app.vault.getAbstractFileByPath(f.path);
		const file =
			item instanceof TFolder
				? this.app.vault.getFileByPath(
						normalizePath(`${item.path}/${item.name}.md`),
					)
				: item instanceof TFile
					? item
					: null;
		if (!file) {
			new Notice(`Bubble Vault: nothing to open at ${f.path}.`);
			return;
		}
		await this.app.workspace.getLeaf(false).openFile(file, {
			eState: f.line ? { line: f.line - 1 } : undefined,
		});
	}

	/** Plan the finding afresh and apply it; the shown plan may be stale. */
	private async fixOne(f: Finding): Promise<void> {
		if (!f.fix || this.busy) return;
		this.busy = true;
		try {
			const toml = await this.profile();
			if (toml === null) return;
			const fresh = (await findings(this.app, toml, this.target)).find(
				(g) => g.id === f.id,
			);
			if (!fresh?.fix) {
				new Notice(`Bubble Vault: ${f.id} no longer applies.`);
				return;
			}
			await applyCheckedFix(this.app, toml, fresh.fix);
			void log({ action: "fix-finding", path: fresh.path, result: "fixed", messages: [`${fresh.id}: ${fresh.message}`] });
			new Notice("1 fixed.");
		} catch (error) {
			fail(error);
		} finally {
			this.busy = false;
		}
		await this.run();
	}

	/**
	 * Apply the confirmed fixes in rounds. Each round runs the rules once
	 * and applies every fix that only edits notes no other fix of the round
	 * touched; a fix that creates, renames or moves runs alone. Each rule
	 * and note may try as many fixes as it had fixable findings when Fix all
	 * was confirmed, so a line that shifts stays confirmed, other rules and
	 * notes are left alone, and the run always ends; `auto`
	 * keeps to rules in fix mode. A fix that failed, or that comes back
	 * unchanged after it was applied, is not tried again.
	 */
	private async fixAll(current: Finding[], auto: boolean): Promise<void> {
		if (this.busy) return;
		this.busy = true;
		const allowance = allowanceOf(current.filter((f) => f.auto || !auto));
		const seen = new Set<string>();
		const skipped: string[] = [];
		let done = 0;
		let progress: FixProgress | undefined;
		try {
			const ok = await confirm(this.app, current, auto);
			const toml = ok ? await this.profile() : null;
			if (toml === null) return;
			progress = new FixProgress(totalOf(allowance));
			for (let n = 1; !progress.stopped; n++) {
				progress.checking(n, done + skipped.length);
				const round = (await findings(this.app, toml, this.target)).filter(
					(f) => f.auto || !auto,
				);
				const batch = planRound(round, seen, allowance);
				if (batch.length === 0) break;
				for (const next of batch) {
					if (progress.stopped) break;
					progress.fixing(n, done + skipped.length, ruleName(next.rule));
					const key = confirmKey(next);
					allowance.set(key, (allowance.get(key) ?? 0) - 1);
					seen.add(fingerprint(next.id, next.fix));
					try {
						await applyCheckedFix(this.app, toml, next.fix);
						done++;
					} catch (error) {
						skipped.push(`${next.id}: ${message(error)}`);
					}
				}
			}
		} finally {
			this.busy = false;
			progress?.hide();
		}
		const stopped = progress?.stopped ? ", stopped" : "";
		void log({
			action: auto ? "fix-auto" : "fix-all",
			result: `${done} fixed, ${skipped.length} skipped${stopped}`,
			messages: skipped.map((s) => `skipped: ${s}`),
		});
		new Notice(
			skipped.length === 0
				? `${done} fixed${stopped}.`
				: `${done} fixed, ${skipped.length} skipped${stopped}:\n${skipped.join("\n")}`,
			skipped.length === 0 ? 4000 : 0,
		);
		await this.run();
	}
}

/**
 * The Fix all progress: a notice that stays until the run ends, with a bar,
 * the tried fixes out of the confirmed total, what the run does now and a
 * Stop button that lets the current fix finish.
 */
class FixProgress {
	stopped = false;
	private readonly notice: Notice;
	private readonly fill: HTMLElement;
	private readonly count: HTMLElement;
	private readonly status: HTMLElement;

	constructor(private readonly total: number) {
		this.notice = new Notice("", 0);
		const el = this.notice.messageEl;
		el.empty();
		const box = el.createDiv({ cls: "bv-progress" });
		// A click on a notice hides it; keep the bar and its Stop button visible.
		box.addEventListener("click", (event) => event.stopPropagation());
		const head = box.createDiv({ cls: "bv-progress-head" });
		head.createSpan({ cls: "bv-progress-title", text: "Fix all" });
		this.count = head.createSpan({ cls: "bv-progress-count" });
		const bar = box.createDiv({ cls: "bv-progress-bar" });
		this.fill = bar.createDiv({ cls: "bv-progress-fill" });
		const foot = box.createDiv({ cls: "bv-progress-foot" });
		this.status = foot.createSpan({ cls: "bv-progress-status" });
		const stop = foot.createEl("button", { cls: "bv-progress-stop", text: "Stop" });
		stop.addEventListener("click", () => {
			this.stopped = true;
			stop.disabled = true;
			this.status.setText("Stopping after this fix…");
		});
		this.show(0);
	}

	checking(round: number, tried: number): void {
		this.show(tried);
		if (!this.stopped) this.status.setText(`Round ${round} · checking…`);
	}

	fixing(round: number, tried: number, rule: string): void {
		this.show(tried);
		if (!this.stopped) this.status.setText(`Round ${round} · ${rule}`);
	}

	hide(): void {
		this.notice.hide();
	}

	private show(tried: number): void {
		const { percent, label } = progressOf(tried, this.total);
		this.fill.setCssProps({ width: `${percent}%` });
		this.count.setText(label);
	}
}

/** The planned changes of a fix, with the edited text for replacements. */
function plan(parent: HTMLElement, changes: Change[]): void {
	const box = parent.createDiv({ cls: "bv-checker-plan" });
	for (const change of changes) {
		box.createDiv({ cls: "bv-checker-change", text: describe(change) });
		if (change.op === "replace") {
			const edit = minimalEdit(change.before, change.after);
			if (!edit) continue;
			const removed = change.before.slice(edit.from, edit.to);
			if (removed) box.createEl("pre", { cls: "bv-del", text: clip(removed) });
			if (edit.text)
				box.createEl("pre", { cls: "bv-ins", text: clip(edit.text) });
		} else if (change.op === "create") {
			box.createEl("pre", { cls: "bv-ins", text: clip(change.content) });
		}
	}
}

function clip(text: string): string {
	return text.length > 400 ? `${text.slice(0, 400)}…` : text;
}

function message(error: unknown): string {
	return error instanceof Error ? error.message : String(error);
}

function fail(error: unknown): void {
	new Notice(`Bubble Vault: ${message(error)}`, 8000);
	console.error("Bubble Vault", error);
	void logError("error", error);
}

function confirm(app: App, list: Finding[], auto: boolean): Promise<boolean> {
	return new Promise((resolve) => new ConfirmModal(app, list, auto, resolve).open());
}

export function ruleName(rule: string): string {
	return RULES[rule]?.[0] ?? rule;
}

class ConfirmModal extends Modal {
	private settled = false;

	constructor(
		app: App,
		private readonly list: Finding[],
		private readonly auto: boolean,
		private readonly resolve: (ok: boolean) => void,
	) {
		super(app);
	}

	onOpen(): void {
		this.titleEl.setText(
			this.auto ? `Fix ${this.list.length} automatically?` : `Fix ${this.list.length}?`,
		);
		this.modalEl.addClass("bv-modal");
		this.contentEl.createEl("p", {
			text: "Each fix is planned again just before it runs. Deleted folders go to the trash.",
		});
		const box = this.contentEl.createDiv({ cls: "bv-checker-plan" });
		for (const f of this.list)
			for (const change of f.fix ?? [])
				box.createDiv({ cls: "bv-checker-change", text: describe(change) });
		const ok = () => {
			this.settled = true;
			this.resolve(true);
			this.close();
		};
		let fixButton: HTMLElement | null = null;
		new Setting(this.contentEl)
			.setDesc("Enter to fix")
			.addButton((b) => b.setButtonText("Cancel").onClick(() => this.close()))
			.addButton((b) => {
				b.setButtonText("Fix all").setCta().onClick(ok);
				fixButton = b.buttonEl;
			});
		this.scope.register([], "Enter", (event) => {
			if (!isSubmitKey(event)) return;
			// Enter on a focused Cancel (or other button) presses that button.
			const active = activeDocument.activeElement;
			if (active?.instanceOf(HTMLButtonElement) && active !== fixButton) return;
			ok();
			return false;
		});
	}

	onClose(): void {
		this.contentEl.empty();
		if (!this.settled) this.resolve(false);
	}
}
