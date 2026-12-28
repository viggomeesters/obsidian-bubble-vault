// When the cockpits draw again. A redraw reads every note of the vault on the
// main thread, so it waits until the view is in view and skips a change that
// cannot show in it.
import { type CachedMetadata, debounce, type TFile } from "obsidian";
import { noteTitle } from "./taskviews.ts";

/** Draws `el` again after `wait` ms without changes; out of view it waits until `el` shows. */
export class Redraw {
	private stale = false;
	private readonly observer: IntersectionObserver;
	private readonly later: ReturnType<typeof debounce>;

	constructor(
		private readonly el: HTMLElement,
		private readonly draw: () => void,
		wait: number,
	) {
		this.later = debounce(() => this.now(), wait, true);
		// A tab that comes to the front and a sidebar that opens both show here.
		this.observer = new IntersectionObserver((entries) => {
			if (this.stale && entries.some((e) => e.isIntersecting)) this.now();
		});
		this.observer.observe(el);
	}

	/** Something changed: draw in a moment. */
	request(): void {
		this.later();
	}

	/** Draw now, or as soon as the view shows. */
	now(): void {
		this.stale = !this.el.isShown() || this.el.clientWidth === 0;
		if (!this.stale) this.draw();
	}

	stop(): void {
		this.later.cancel();
		this.observer.disconnect();
		this.stale = false;
	}
}

/**
 * What the lists show of each note: its title and properties. Text typed in
 * the body changes neither, so it needs no redraw.
 */
export class ShownNotes {
	private readonly seen = new Map<string, string>();

	private static of(file: TFile, cache: CachedMetadata): string {
		return JSON.stringify([noteTitle(cache, file.basename), cache.frontmatter ?? null]);
	}

	/** Keep a note as it is now, so the first edit after opening it compares. */
	remember(file: TFile | null, cache: CachedMetadata | null): void {
		if (file && cache) this.seen.set(file.path, ShownNotes.of(file, cache));
	}

	/** Whether the title or a property changed; true for a note not seen before. */
	changed(file: TFile, cache: CachedMetadata): boolean {
		const now = ShownNotes.of(file, cache);
		const same = this.seen.get(file.path) === now;
		this.seen.set(file.path, now);
		return !same;
	}

	/** A deleted or renamed note: another may take its path. */
	forget(path: string): void {
		this.seen.delete(path);
	}
}
