# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Obsidian plugin (`plugin/`): sidebar with Add Bubble, Note to Bubbles, Quick Note and Quick Task; commands with the action ids; text modals; `styles.css` for day headers, bubbles and the sidebar. The profile is read from `.bubble-vault/profile.toml` for every action.
- `crates/bubble-vault-wasm`: the core as WebAssembly, inlined into the plugin's `main.js`.
- Note to Bubbles in the core: loose paragraphs or a selection become bubbles, one per paragraph, a list stays one bubble.
- Route B: `obsidian://bubble-vault?do=<action>` and `bvault open <action>` (with `--print`). Edits on an open note keep the cursor and undo history.
- `bvault capture note|task`: Quick Note and Quick Task as a new inbox event package, with `--text` or `--stdin`, an atomic create that never overwrites, and a `[capture]` profile section (initial task state and source labels).
- Launcher examples in `examples/launchers/` (Raycast script commands and a generic shell script for Alfred, Shortcuts and hotkey tools), documented in `docs/launchers.md`.
- Design document (`docs/design.md`): concepts, profile, actions, the two launcher routes, rules, architecture and roadmap.
- Rust core: profile with versioned defaults, dates and localized day headers (`en`, `nl`), slugs, event package naming, Activity bubble rendering and insertion, the `empty-folder` rule, and the `WriteSet` change model.
- `bvault` CLI: `version`, `profile check`, `check`, `event path` and `bubble` with an atomic, drift-checked write.
- README with hero image, example profile, contributing and security guides.
