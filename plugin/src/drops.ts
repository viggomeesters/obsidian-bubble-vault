// What a drop of vault files on a note links to. Free of Obsidian, so it is
// tested on its own.
import { folderNote } from "./summaries.ts";

/** One dragged item of the vault: a file, or a folder. */
export interface Dragged {
	path: string;
	folder: boolean;
}

export interface DropLinks {
	/** The files to link to, in the order dragged, each once. */
	paths: string[];
	/** Dragged folders that have no folder note. */
	missing: string[];
}

/**
 * The files a drop on the note at `into` links to. A folder stands for its
 * folder note (`folder/folder.md`): that note is what the file explorer shows
 * for it. The note itself is left out.
 */
export function dropLinks(
	items: Dragged[],
	into: string,
	exists: (path: string) => boolean,
): DropLinks {
	const paths: string[] = [];
	const missing: string[] = [];
	for (const item of items) {
		let path = item.path;
		if (item.folder) {
			path = folderNote(item.path);
			if (!item.path.replace(/\/+/g, "") || !exists(path)) {
				missing.push(item.path);
				continue;
			}
		}
		if (path !== into && !paths.includes(path)) paths.push(path);
	}
	return { paths, missing };
}
