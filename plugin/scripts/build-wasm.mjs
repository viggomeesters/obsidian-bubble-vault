// Build the Rust core for WebAssembly and generate its JavaScript glue.
// Needs the wasm32-unknown-unknown target and wasm-bindgen-cli 0.2.130.
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const plugin = dirname(dirname(fileURLToPath(import.meta.url)));
const root = dirname(plugin);
const run = (cmd, args) => execFileSync(cmd, args, { cwd: root, stdio: "inherit" });

run("cargo", ["build", "--profile", "wasm", "--target", "wasm32-unknown-unknown", "-p", "bubble-vault-wasm"]);
run("wasm-bindgen", [
  "--target", "web",
  // The function names are only for stack traces and a third of the file:
  // inlined as base64 they cost main.js well over 1 MB.
  "--remove-name-section",
  "--out-dir", join(plugin, "src", "wasm-gen"),
  "--out-name", "core",
  join(process.env.CARGO_TARGET_DIR ?? join(root, "target"), "wasm32-unknown-unknown", "wasm", "bubble_vault_wasm.wasm"),
]);
