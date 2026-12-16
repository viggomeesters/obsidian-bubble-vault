# Screenshots

![Event note with its Activity timeline and the Bubble Vault sidebar](images/event-sidebar.png)

The README screenshots come from a demo vault with invented content, built by `bvault` itself so they always show the current note format. Regenerate them after a visible UI change.

## Build the demo vault

```bash
cargo build --release
scripts/demo-vault.sh ~/bubble-vault-demo
(cd plugin && npm run build && npm run install:vault -- ~/bubble-vault-demo)
```

The script needs the `bvault` built from this checkout (`target/release/bvault`) and refuses a folder that is not empty.

## Capture

1. Open `~/bubble-vault-demo` as a vault in Obsidian (Open folder as vault) and trust the plugin.
2. Open the sidebar with the ribbon icon or **Bubble Vault: Open sidebar**, and close the left sidebar.
3. Size the window to about 1024 × 800 points.
4. Open each note and capture only the Obsidian window, without its shadow:

```bash
screencapture -x -o -l <window id> docs/images/event-sidebar.png
```

| File | Note to open | Shows |
| --- | --- | --- |
| `images/event-sidebar.png` | `dossiers/new-office/…-call-with-supplier/…` | an event's Activity and the sidebar |
| `images/dossier-wiki.png` | `dossiers/new-office/new-office.md`, scrolled to Activity | the dossier's timeline |
| `images/task-waiting.png` | `dossiers/new-office/…-confirm-the-floor-plan/…`, scrolled to Activity | status history of a waiting task and the task buttons |

Get the window id with a window-listing tool of your choice (for example `GetWindowID Obsidian --list`). On Linux, start Obsidian with `--remote-debugging-port=9223`, set the page to 1024 × 800 at scale 2 with the DevTools protocol (`Emulation.setDeviceMetricsOverride`), capture with `Page.captureScreenshot` and scale the result down to 1024 × 800; the window then has Obsidian's own Linux title bar.

`assets/hero.png` is rendered from `assets/hero.svg`: `rsvg-convert -w 1280 -h 640 assets/hero.svg -o assets/hero.png`. Update the drawn sidebar in the SVG when the real one changes. Check every image for personal data before committing it.
