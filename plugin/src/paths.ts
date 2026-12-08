// Path guards for files outside the vault index (the config folder).

/** A snippet name from appearance.json that stays inside the snippets folder. */
export function safeSnippetName(name: string): boolean {
	return (
		name !== "" &&
		!name.includes("/") &&
		!name.includes("\\") &&
		!name.includes("..")
	);
}

/**
 * A hidden path a fix may write: a file directly in `${configDir}/snippets/`,
 * with no `..` or empty segment.
 */
export function writableHidden(path: string, configDir: string): boolean {
	const folder = `${configDir}/snippets/`;
	if (!path.startsWith(folder)) return false;
	const name = path.slice(folder.length);
	return safeSnippetName(name) && !path.split("/").some((part) => part === "");
}

/**
 * The notes that link to a file a rename moves: the file itself, or a file
 * under a renamed folder. `resolved` is Obsidian's
 * `metadataCache.resolvedLinks` (source path → target path → count).
 */
export function linkingNotes(
	resolved: Record<string, Record<string, number>>,
	renamed: string[],
): string[] {
	const moves = (target: string) =>
		renamed.some((from) => target === from || target.startsWith(`${from}/`));
	return Object.entries(resolved)
		.filter(([, targets]) => Object.keys(targets).some(moves))
		.map(([source]) => source);
}
