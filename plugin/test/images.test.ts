import { test } from "node:test";
import assert from "node:assert/strict";
import { attachmentName, imagePath, inActivity, mimeExtension } from "../src/images.ts";

test("imagePath recognises one local image path", () => {
	const clop = "/Users/v/Library/Caches/Clop/images/20261204-1208-53-screenshot.png";
	assert.equal(imagePath(clop), clop);
	assert.equal(imagePath(`  "${clop}" `), clop);
	assert.equal(imagePath("file:///Users/v/My%20Shot.PNG"), "/Users/v/My Shot.PNG");
	assert.equal(imagePath("/Users/v/My\\ Shot.jpg"), "/Users/v/My Shot.jpg");
	assert.equal(imagePath("~/Desktop/a.webp", "/Users/v/"), "/Users/v/Desktop/a.webp");
	assert.equal(imagePath("C:\\Users\\v\\a.png"), "C:\\Users\\v\\a.png");
	assert.equal(imagePath("file:///C:/x/a.png"), "C:/x/a.png");
});

test("imagePath leaves ordinary text alone", () => {
	assert.equal(imagePath("Kylian cursus debrief"), null);
	assert.equal(imagePath("/Users/v/notes.md"), null);
	assert.equal(imagePath("relative/a.png"), null);
	assert.equal(imagePath("~/a.png"), null);
	assert.equal(imagePath("/a.png\n/b.png"), null);
	assert.equal(imagePath("zie /Users/v/a.png"), null);
});

test("attachmentName stamps and slugs", () => {
	const at = new Date(2026, 11, 4, 12, 8, 53);
	assert.equal(attachmentName("/x/20261204-1208-53-screenshot.png", "png", at), "20261204-120853-screenshot.png");
	assert.equal(attachmentName("Schermafbeelding Ölé 3.PNG", "png", at), "20261204-120853-schermafbeelding-ole-3.png");
	assert.equal(attachmentName("", "jpeg", at), "20261204-120853-image.jpg");
});

test("mimeExtension", () => {
	assert.equal(mimeExtension("image/png"), "png");
	assert.equal(mimeExtension("image/svg+xml"), "svg");
	assert.equal(mimeExtension("text/plain"), null);
});

test("inActivity", () => {
	const note = "# T\n\nbody\n\n## Activity\n\n> [!day|x]\n> ### Fri\n";
	assert.equal(inActivity(note, 2, "Activity"), false);
	assert.equal(inActivity(note, 4, "Activity"), true);
	assert.equal(inActivity(note, 7, "Activity"), true);
	assert.equal(inActivity("## Activity\n## Other\nx", 2, "Activity"), false);
});

test("inActivity skips headings inside code fences", () => {
	const note = "# T\n\n## Activity\n\n```sh\n# comment\n```\nhere";
	assert.equal(inActivity(note, 7, "Activity"), true);
});
