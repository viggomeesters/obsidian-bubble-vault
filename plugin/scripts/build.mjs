// Bundle the plugin into main.js with the WebAssembly core inlined.
import { build } from "esbuild";

const production = !process.argv.includes("--dev");
await build({
  entryPoints: ["src/main.ts"],
  bundle: true,
  format: "cjs",
  platform: "browser",
  target: "es2020",
  outfile: "main.js",
  external: ["obsidian", "electron", "@codemirror/*", "@lezer/*"],
  loader: { ".wasm": "binary" },
  // The glue's default loader fetches a file next to it; we use initSync.
  define: { "import.meta.url": '""' },
  minify: production,
  sourcemap: production ? false : "inline",
  logLevel: "info",
});
