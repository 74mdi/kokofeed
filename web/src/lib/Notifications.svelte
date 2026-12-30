<script lang="ts">
  import { onMount } from "svelte";
  import { notifications } from "./core";
  import { plainProblem } from "../lib/problem";
  import type { Notification } from "../types";

  let items = $state<Notification[]>([]);
  let failures = $state<string[]>([]);
  let loading = $state(true);
  // Only a call that came back with no failures can say there is nothing to show. One account
  // that failed is not the same as no notifications.
  let loaded = $state(false);

  const verbs: Record<string, string> = {
    mention: "mentioned you",
    reply: "replied to you",
    quote: "quoted you",
    like: "liked your post",
    boost: "boosted your post",
    follow: "followed you",
    follow_request: "asked to follow you",
    poll: "a poll you voted in ended",
    post_update: "edited a post",
    new_post: "posted",
    other: "did something",
  };

  function preview(n: Notification): string {
    const blocks = n.post?.text.blocks ?? [];
    return blocks
      .map((b) => (b.kind === "paragraph" ? b.inlines.map((i) => ("text" in i ? i.text : "")).join("") : ""))
      .join(" ")
      .slice(0, 140);
  }

  onMount(async () => {
    // A call that throws used to leave the tab saying "Loading…" for ever with no word about
    // why: the one state worse than a failure line is a screen that pretends to still be waiting.
    try {
      const result = await notifications();
      items = result.items;
      failures = result.failures;
      loaded = result.failures.length === 0;
    } catch (e) {
      failures = [plainProblem(e)];
      loaded = false;
    } finally {
      loading = false;
    }
  });
</script>

{#each failures as f}<div class="alert">{f}</div>{/each}
{#if loading}<p class="dim pad">Loading…</p>{/if}
{#each items as n (n.account + n.id)}
  <article class="note-row">
    <div>
      <span class="kind kind-{n.kind}" aria-hidden="true">{n.kind === "like" ? "♥" : n.kind === "boost" ? "↻" : n.kind === "follow" ? "+" : "@"}</span>
      <strong>{n.actor?.display_name ?? n.actor?.handle ?? "Someone"}</strong>
      <span class="dim">{verbs[n.kind] ?? verbs.other}</span>
    </div>
    {#if preview(n)}<p class="dim small">{preview(n)}</p>{/if}
  </article>
{:else}
  {#if loaded && !loading}<p class="dim pad">No notifications.</p>{/if}
{/each}
