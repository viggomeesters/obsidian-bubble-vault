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
