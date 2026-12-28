// After the build: the sign-in return address has no file of its own, so give it a copy of the
// app page, and write the service worker that lets the app open offline.
import { cpSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { join } from "node:path";
import { workerSource } from "./service-worker.mjs";

mkdirSync("dist/oauth/callback", { recursive: true });
cpSync("dist/index.html", "dist/oauth/callback/index.html");

// The app's font lives beside the marketing site, so copy it in and the worker can carry it too.
mkdirSync("dist/fonts", { recursive: true });
cpSync("../site/fonts/PaperMono-var.subset.woff2", "dist/fonts/PaperMono-var.subset.woff2");

function walk(dir, prefix = "") {
  const found = [];
  for (const item of readdirSync(dir, { withFileTypes: true })) {
    const path = prefix ? `${prefix}/${item.name}` : item.name;
    if (item.isDirectory()) found.push(...walk(join(dir, item.name), path));
    else found.push(path);
  }
  return found;
}

const assets = walk("dist")
  .filter((path) => path !== "sw.js")
  .sort();
const version = createHash("sha256")
  .update(assets.join("\n"))
  .update(readFileSync("dist/index.html"))
  .digest("hex")
  .slice(0, 12);
writeFileSync("dist/sw.js", workerSource({ version, assets }));
console.log(`service worker written for ${assets.length} files, version ${version}`);
