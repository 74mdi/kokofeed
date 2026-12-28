// Serves the built client the way the deployed site does, so a local check cannot pass on a path
// production would refuse: only files that exist, the shell only where the app routes live, and a
// redirect for a path that names a folder, which is what Cloudflare Pages does.
import { createServer } from "node:http";
import { readFile, stat } from "node:fs/promises";
import { extname, join, normalize } from "node:path";

const root = new URL("../dist/", import.meta.url).pathname;
const port = Number(process.argv[2] ?? 5299);
const types = {
  ".html": "text/html",
  ".js": "text/javascript",
  ".css": "text/css",
  ".json": "application/json",
  ".wasm": "application/wasm",
  ".woff2": "font/woff2",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".webmanifest": "application/manifest+json",
};
// The app answers these itself; nothing else gets the shell.
const shellPaths = new Set(["/app", "/app/", "/app/index.html", "/app/oauth/callback", "/app/oauth/callback/"]);

async function file(path) {
  try {
    const info = await stat(path);
    return info.isFile() ? info : null;
  } catch {
    return null;
  }
}

createServer(async (req, res) => {
  const url = new URL(req.url ?? "/", "http://127.0.0.1");
  let path = decodeURIComponent(url.pathname);
  if (!path.startsWith("/app")) {
    res.writeHead(404, { "content-type": "text/plain" });
    res.end("not found");
    return;
  }
  const inner = path.slice(4) || "/";
  if (path !== "/app" && !inner.startsWith("/")) {
    res.writeHead(404, { "content-type": "text/plain" });
    res.end("not found");
    return;
  }
  const target = join(root, normalize(inner));
  const info = await file(target);
  if (info) {
    const body = await readFile(target);
    res.writeHead(200, { "content-type": types[extname(target)] ?? "application/octet-stream" });
    res.end(body);
    return;
  }
  // A path that names a folder gets the redirect Pages would give, not the shell. Pages does this
  // for any folder, whether or not the folder has a page in it, and the OAuth callback path is one.
  const isFolder = await stat(target).then((info) => info.isDirectory()).catch(() => false);
  if (isFolder && !path.endsWith("/")) {
    res.writeHead(308, { location: `${path}/${url.search}` });
    res.end();
    return;
  }
  if (shellPaths.has(path)) {
    const body = await readFile(join(root, "index.html"));
    res.writeHead(200, { "content-type": "text/html" });
    res.end(body);
    return;
  }
  res.writeHead(404, { "content-type": "text/plain" });
  res.end("not found");
}).listen(port, "127.0.0.1", () => console.log(`serving the built client on ${port}`));
