// After the build: the sign-in return address has no file of its own, so give it a copy of
// the app page. Without this the host would answer 404 when the browser comes back.
import { cpSync, mkdirSync } from "node:fs";

mkdirSync("dist/oauth/callback", { recursive: true });
cpSync("dist/index.html", "dist/oauth/callback/index.html");
