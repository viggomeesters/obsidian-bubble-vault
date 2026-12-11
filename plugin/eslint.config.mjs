// The official Obsidian lint rules, run from this folder so that manifest.json
// and package.json are linted too. `scripts/check.sh` in the repository root runs it.
// Findings that predate this lint are recorded in eslint-suppressions.json: they stay
// visible there, and any new error fails the check. Warnings are printed but do not fail.
import { defineConfig, globalIgnores } from "eslint/config";
import obsidianmd from "eslint-plugin-obsidianmd";

export default defineConfig([
	globalIgnores(["node_modules", "main.js", "src/wasm-gen", "scripts"]),
	...obsidianmd.configs.recommended,
	{ languageOptions: { parserOptions: { projectService: { allowDefaultProject: ["eslint.config.*"] } } } },
	{
		// Tests are not shipped. node:test registers each `test(...)` call without an
		// await, and the tests read untyped WebAssembly and JSON results on purpose.
		files: ["test/**/*.ts"],
		rules: {
			"@typescript-eslint/no-floating-promises": "off",
			"@typescript-eslint/no-unsafe-argument": "off",
			"@typescript-eslint/no-unsafe-assignment": "off",
			"@typescript-eslint/no-unsafe-call": "off",
			"@typescript-eslint/no-unsafe-member-access": "off",
			"@typescript-eslint/no-unsafe-return": "off",
		},
	},
]);
