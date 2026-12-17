# Install

The plugin works on its own; the `bvault` CLI is optional and adds capture from launchers and scripts.

## Plugin

Install **Bubble Vault** from Settings → Community plugins: choose **Browse**, search for **Bubble Vault**, then **Install** and **Enable**. The plugin is in Obsidian's [community directory](https://community.obsidian.md/plugins/bubble-vault), so updates arrive through Obsidian.

To install by hand instead, download `main.js`, `manifest.json` and `styles.css` from the [latest release](https://github.com/viggomeesters/obsidian-bubble-vault/releases/latest) into `<vault>/.obsidian/plugins/bubble-vault/`, reload Obsidian and enable the plugin.

## Build the plugin from source

To build it yourself, you need Rust 1.89+, the `wasm32-unknown-unknown` target, `wasm-bindgen-cli` 0.2.130 and Node 22.18+.

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130
cd plugin
npm install
npm run build          # Rust core to WebAssembly, type check, bundle main.js
npm test               # diff helper and the WebAssembly bindings
npm run install:vault -- ~/Notes
```

To reproduce a released `main.js` without entering `plugin/`, run `npm ci && npm run build` in the repository root: it builds the plugin the same way and copies `main.js` to the root.

Then enable **Bubble Vault** under Settings → Community plugins. The sidebar opens from the ribbon icon or the command **Bubble Vault: Open sidebar**.

## Build the CLI

You need Rust 1.89 or newer.

```bash
cargo build --release
./target/release/bvault check --vault ~/Notes
```

Put `target/release/bvault` on your `PATH` to use it from launchers; see [launchers.md](launchers.md).
