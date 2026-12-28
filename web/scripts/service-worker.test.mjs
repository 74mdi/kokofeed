import test from "node:test";
import assert from "node:assert/strict";
import { workerSource } from "./service-worker.mjs";

const build = {
  version: "abc123",
  assets: ["index.html", "assets/index-AAA.js", "assets/index-BBB.css", "icon.svg"],
};
const source = workerSource(build);

test("every built file is precached, under the app path", () => {
  for (const asset of build.assets) {
    assert.ok(source.includes(`"/app/${asset}"`), asset);
  }
});

test("the cache name carries the build version, so a new build starts a new cache", () => {
  assert.ok(source.includes('"kokofeed-shell-abc123"'));
  assert.ok(!source.includes("kokofeed-shell-undefined"));
});

test("the worker ignores anything that is not a plain same-origin GET", () => {
  assert.ok(source.includes('request.method !== "GET"'));
  assert.ok(source.includes("url.origin !== self.location.origin"));
});

test("a navigation with no cached page falls back to the app page", () => {
  assert.ok(source.includes('caches.match("/app/index.html")'));
});

test("a navigation the cache cannot answer still reaches the network", () => {
  assert.ok(source.includes(".then((hit) => hit || fetch(request))"), "navigate handler falls back to fetch");
});

test("a navigation the cache and the network both fail still lands on a page", () => {
  assert.ok(source.includes("OFFLINE_PAGE"), "the worker carries an offline page");
  assert.ok(source.includes(".catch("), "the navigate handler catches a failed fetch");
});

test("old caches are dropped on activate", () => {
  assert.ok(source.includes("keys.filter((key) => key !== CACHE)"));
});

test("an empty build still produces a worker that parses", () => {
  const empty = workerSource({ version: "none", assets: [] });
  assert.ok(empty.includes("const SHELL = []"));
  assert.doesNotThrow(() => new Function(empty));
});
