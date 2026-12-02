// Copy the built plugin into a vault: node scripts/install.mjs <vault>
import { copyFileSync, mkdirSync } from "node:fs";
import { join, resolve } from "node:path";

const vault = process.argv[2];
if (!vault) {
  console.error("usage: npm run install:vault -- <vault folder>");
  process.exit(2);
}
const target = join(resolve(vault), ".obsidian", "plugins", "bubble-vault");
mkdirSync(target, { recursive: true });
for (const file of ["main.js", "manifest.json", "styles.css"]) {
  copyFileSync(file, join(target, file));
}
console.log(`installed in ${target}`);
