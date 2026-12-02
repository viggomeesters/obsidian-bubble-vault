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

/**
 * A hotkey as people read it: Mod is Cmd on macOS and Ctrl elsewhere, and
 * on macOS Alt is Option.
 */
export function hotkeyLabel(modifiers: string[], key: string, mac: boolean): string {
	const name = (m: string): string => {
		if (m === "Mod") return mac ? "Cmd" : "Ctrl";
		if (m === "Meta") return mac ? "Cmd" : "Win";
		if (m === "Alt" && mac) return "Option";
		return m;
	};
	return [...modifiers.map(name), key.length === 1 ? key.toUpperCase() : key].join("+");
}

/** A keydown handler that runs `submit` on Enter and keeps other keys. */
export function submitOnEnter(submit: () => void): (event: KeyPress) => void {
	return (event) => {
		if (!isSubmitKey(event)) return;
		event.preventDefault();
		submit();
	};
}
