// The plugin API for other plugins (docs/plugin-api.md): on the plugin
// instance as `api`. Every write goes the way the plugin's own actions go:
// planned by the core, applied with a refusal on concurrent change, logged.
import { type App, normalizePath, TFile, TFolder } from "obsidian";
import { applyFix, vaultBase } from "./checker.ts";
import { core } from "./core.ts";
import { stamp } from "./diff.ts";
import { log, logError } from "./log.ts";
import { PROFILE_PATH } from "./settings.ts";
import {
	API_VERSION,
	bubbleArgs,
	type BubbleRequest,
	type BubbleVaultApi,
	eventJson,
	type EventRequest,
	type WikiRequest,
	wikiTitle,
} from "./apilogic.ts";

/** Makes a dossier wiki the way New dossier does: its note, Bases and tile. Returns the note's path. */
export type MakeWiki = (toml: string, title: string) => Promise<string>;

/** The profile as the plugin's own actions read it: fresh, empty for defaults. */
async function profileToml(app: App): Promise<string> {
	const adapter = app.vault.adapter;
	return (await adapter.exists(PROFILE_PATH)) ? adapter.read(PROFILE_PATH) : "";
}

function paths(app: App): { folders: string[]; files: string[] } {
	const folders: string[] = [];
	const files: string[] = [];
	for (const f of app.vault.getAllLoadedFiles()) {
		if (f.path === "/") continue;
		if (f instanceof TFolder) folders.push(f.path);
		else files.push(f.path);
	}
	return { folders, files };
}

function plan(app: App, toml: string, request: EventRequest): { path: string; content: string } {
	const { folders, files } = paths(app);
	return core.planEvent(toml, eventJson(request, stamp(new Date()), vaultBase(app)), folders, files);
}

export function createApi(app: App, makeWiki: MakeWiki): BubbleVaultApi {
	// One write at a time, so two calls never plan the same new package.
	let queue: Promise<unknown> = Promise.resolve();
	const serial = <T>(run: () => Promise<T>): Promise<T> => {
		const next = queue.then(run, run);
		queue = next.catch(() => undefined);
		return next;
	};
	return Object.freeze({
		version: API_VERSION,
		eventPath(request: EventRequest): Promise<string> {
			// After the writes before it, so it sees what they made.
			return serial(async () => plan(app, await profileToml(app), request).path);
		},
		createEvent(request: EventRequest): Promise<string> {
			return serial(async () => {
				try {
					const toml = await profileToml(app);
					const { path, content } = plan(app, toml, request);
					await applyFix(app, [{ op: "create", path, content }]);
					void log({ action: "api.create-event", path, result: "created", messages: [request.source ?? ""] });
					return path;
				} catch (error) {
					void logError("api.create-event", error);
					throw error;
				}
			});
		},
		addBubble(request: BubbleRequest): Promise<void> {
			return serial(async () => {
				let note: string | undefined;
				try {
					const args = bubbleArgs(request, stamp(new Date()));
					note = normalizePath(args.note);
					const file = app.vault.getAbstractFileByPath(note);
					if (!(file instanceof TFile)) throw new Error(`Bubble Vault API: no note at ${note}`);
					const toml = await profileToml(app);
					if (core.addTarget(toml, note) !== "bubble")
						throw new Error(`Bubble Vault API: ${note} is no event or daily note`);
					// `process` reads and writes in one step: nothing written in between is lost.
					await app.vault.process(file, (text) =>
						core.addBubbleBy(toml, text, args.at, args.text, args.source, args.author),
					);
					void log({ action: "api.add-bubble", path: note, result: "added", messages: [args.source] });
				} catch (error) {
					void logError("api.add-bubble", error, note);
					throw error;
				}
			});
		},
		createWiki(request: WikiRequest): Promise<string> {
			return serial(async () => {
				try {
					const title = wikiTitle(request);
					const path = await makeWiki(await profileToml(app), title);
					void log({ action: "api.create-wiki", path, result: "created" });
					return path;
				} catch (error) {
					void logError("api.create-wiki", error);
					throw error;
				}
			});
		},
	});
}
