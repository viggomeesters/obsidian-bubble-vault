// Images in bubbles: recognise a pasted image path and name the attachment.

const EXTENSIONS = [
	"png",
	"jpg",
	"jpeg",
	"gif",
	"webp",
	"bmp",
	"svg",
	"avif",
	"heic",
	"tif",
	"tiff",
];

/** The lower-case image extension of a name or path, or null. */
export function imageExtension(name: string): string | null {
	const match = /\.([A-Za-z0-9]+)$/.exec(name.trim());
	const ext = match?.[1]?.toLowerCase();
	return ext && EXTENSIONS.includes(ext) ? ext : null;
}

/**
 * The absolute local path when `text` is just one image path: a POSIX or
 * Windows path, a `~/` path (with `home`) or a `file://` URL, optionally in
 * quotes. Null for anything else, so ordinary text stays text.
 */
export function imagePath(text: string, home = ""): string | null {
	let value = text.trim();
	if (!value || value.includes("\n")) return null;
	if (/^(["']).*\1$/.test(value)) value = value.slice(1, -1).trim();
	if (/^file:\/\//i.test(value)) {
		try {
			const url = new URL(value);
			value = decodeURIComponent(url.pathname);
			// file:///C:/x.png has the pathname /C:/x.png.
			if (/^\/[A-Za-z]:\//.test(value)) value = value.slice(1);
		} catch {
			return null;
		}
	} else if (value.startsWith("~/")) {
		if (!home) return null;
		value = home.replace(/\/+$/, "") + value.slice(1);
	} else {
		// A path copied from a shell escapes its spaces.
		value = value.replace(/\\ /g, " ");
	}
	const absolute = value.startsWith("/") || /^[A-Za-z]:[\\/]/.test(value);
	return absolute && imageExtension(value) ? value : null;
}

const pad = (n: number) => String(n).padStart(2, "0");

/**
 * A kebab-case attachment name: `YYYYMMDD-HHMMSS-<slug>.<ext>`. The slug
 * comes from the original name; a stamp already in front is not repeated.
 */
export function attachmentName(
	original: string,
	ext: string,
	at: Date,
): string {
	const stamp =
		`${at.getFullYear()}${pad(at.getMonth() + 1)}${pad(at.getDate())}-` +
		`${pad(at.getHours())}${pad(at.getMinutes())}${pad(at.getSeconds())}`;
	const base = original.replace(/^.*[\\/]/, "").replace(/\.[^.]*$/, "");
	const slug = base
		.normalize("NFKD")
		.replace(/[\u0300-\u036f]/g, "")
		.toLowerCase()
		.replace(/[^a-z0-9]+/g, "-")
		.replace(/^-+|-+$/g, "")
		.replace(/^\d{8}-\d{2}-?\d{2}(?:-?\d{2})?-?/, "")
		.slice(0, 60)
		.replace(/-+$/, "");
	return `${stamp}-${slug || "image"}.${ext === "jpeg" ? "jpg" : ext}`;
}

/** The extension for a clipboard MIME type such as image/png, or null. */
export function mimeExtension(type: string): string | null {
	const match = /^image\/([a-z0-9.+-]+)$/i.exec(type);
	if (!match) return null;
	const sub = match[1]
		.toLowerCase()
		.replace("svg+xml", "svg")
		.replace("x-icon", "ico");
	return EXTENSIONS.includes(sub) ? sub : null;
}

/** Whether the line at `line` lies under the Activity heading. */
export function inActivity(
	note: string,
	line: number,
	heading: string,
): boolean {
	const target = `## ${heading}`;
	const lines = note.split("\n").slice(0, line + 1);
	// The last level-1 or level-2 heading above the line, outside code fences.
	let fence: string | null = null;
	let last = "";
	for (const raw of lines) {
		const text = raw.trimEnd();
		// A backtick fence's info string holds no backtick (CommonMark).
		const marker = /^\s*(`{3,}(?!.*`)|~{3,})/.exec(text)?.[1];
		if (marker) {
			if (fence === null) fence = marker;
			else if (marker[0] === fence[0] && marker.length >= fence.length) fence = null;
			continue;
		}
		if (fence === null && /^#{1,2} /.test(text)) last = text;
	}
	return last === target;
}

export interface ClipboardImage {
	file: File;
	ext: string;
}

/**
 * The image files on the clipboard, with their extension. None when the
 * clipboard also holds HTML: Office and Numbers add a picture of copied text.
 */
export function clipboardImages(data: DataTransfer | null): ClipboardImage[] {
	const images: ClipboardImage[] = [];
	if (data?.types.includes("text/html")) return images;
	for (const file of Array.from(data?.files ?? [])) {
		const ext = mimeExtension(file.type) ?? imageExtension(file.name);
		if (ext) images.push({ file, ext });
	}
	return images;
}
