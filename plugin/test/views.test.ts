// Obsidian calls View.open, Modal.open and Component.load itself. A method of
// the same name in a subclass replaces Obsidian's, and the view never shows.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";

const RESERVED = ["open", "close", "load", "unload"];

test("views and modals do not override Obsidian's lifecycle methods", () => {
	const dir = new URL("../src/", import.meta.url);
	for (const name of readdirSync(dir).filter((n) => n.endsWith(".ts"))) {
		const source = readFileSync(new URL(name, dir), "utf8");
		const classes = source.split(/^(?:export )?(?:default )?class /m).slice(1);
		for (const body of classes) {
			if (
				!/^\w+(?:<[^>]*>)? extends (ItemView|View|Component|Modal|SuggestModal|FuzzySuggestModal|SettingTab|PluginSettingTab|Plugin)\b/.test(
					body,
				)
			)
				continue;
			for (const method of RESERVED) {
				const def = new RegExp(
					`^\\s+(?:private |protected |public )?(?:override )?(?:async )?${method}\\s*[(=]`,
					"m",
				);
				assert.doesNotMatch(
					body,
					def,
					`${name}: class ${body.split(" ")[0]} defines ${method}()`,
				);
			}
		}
	}
});
