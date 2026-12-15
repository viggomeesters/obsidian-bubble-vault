// Screenshots pasted into a popup's text field: kept until the popup is
// answered, shown as thumbnails that can be removed again.

import { setIcon, setTooltip } from "obsidian";
import { type ClipboardImage, clipboardImages } from "./images.ts";

export interface Shots {
	/** How many screenshots are waiting. */
	count(): number;
	/** Hand the screenshots over; the strip forgets them. */
	take(): ClipboardImage[];
	/** Drop the screenshots that were not taken. */
	discard(): void;
}

/**
 * Let `area` take pasted images, shown in a strip added to `parent` right
 * after it is called. Pasted text is left to the text field.
 */
export function pasteShots(
	area: HTMLTextAreaElement,
	parent: HTMLElement,
	removeLabel: string,
): Shots {
	let images: (ClipboardImage & { url: string })[] = [];
	const strip = parent.createDiv({ cls: "bv-ck-shots" });
	const draw = () => {
		strip.empty();
		images.forEach((image, i) => {
			const shot = strip.createDiv({ cls: "bv-ck-shot" });
			shot.createEl("img", { attr: { src: image.url, alt: image.file.name } });
			const remove = shot.createEl("button", { cls: "bv-ck-shot-remove clickable-icon" });
			setIcon(remove, "x");
			setTooltip(remove, removeLabel);
			remove.setAttr("aria-label", removeLabel);
			remove.addEventListener("click", () => {
				URL.revokeObjectURL(image.url);
				images.splice(i, 1);
				draw();
			});
		});
	};
	area.addEventListener("paste", (event) => {
		const pasted = clipboardImages(event.clipboardData);
		if (!pasted.length) return;
		event.preventDefault();
		for (const image of pasted) images.push({ ...image, url: URL.createObjectURL(image.file) });
		draw();
	});
	const release = () => {
		for (const image of images) URL.revokeObjectURL(image.url);
		const out = images.map(({ file, ext }) => ({ file, ext }));
		images = [];
		return out;
	};
	return {
		count: () => images.length,
		take: release,
		discard: () => void release(),
	};
}
