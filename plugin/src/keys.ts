// Keys in the input dialogs: Enter saves, Shift+Enter starts a new line.

/** The parts of a KeyboardEvent the dialogs look at. */
export interface KeyPress {
	key: string;
	shiftKey: boolean;
	isComposing: boolean;
	preventDefault(): void;
}

/**
 * True for Enter without Shift, outside IME composition. Cmd/Ctrl+Enter
 * also counts.
 */
export function isSubmitKey(event: KeyPress): boolean {
	return event.key === "Enter" && !event.shiftKey && !event.isComposing;
}

/** A keydown handler that runs `submit` on Enter and keeps other keys. */
export function submitOnEnter(submit: () => void): (event: KeyPress) => void {
	return (event) => {
		if (!isSubmitKey(event)) return;
		event.preventDefault();
		submit();
	};
}
