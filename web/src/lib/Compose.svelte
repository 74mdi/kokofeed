<script lang="ts">
  import type { Account, Post } from "../types";
  import { onMount } from "svelte";
  import { publish } from "./core";
  import { loadSetting, saveSetting } from "./vault";

  let {
    accounts,
    replyTo,
    defaultAccount,
    onclose,
    ondone,
  }: {
    accounts: Account[];
    replyTo: { account: string; post: Post } | null;
    defaultAccount?: string;
    onclose: () => void;
    ondone: () => void;
  } = $props();

  // The starting account is only the first choice; the person can change it.
  // svelte-ignore state_referenced_locally
  let account = $state(replyTo?.account ?? defaultAccount ?? accounts[0]?.id ?? "");
  let text = $state("");
  let warning = $state("");
  let busy = $state(false);
  let error = $state("");

  // A draft is kept per reply target, so Cancel does not lose what was typed.
  // svelte-ignore state_referenced_locally
  const draftKey = `draft:${replyTo ? `${replyTo.account}:${replyTo.post.id}` : "new"}`;
  let loaded = $state(false);

  onMount(async () => {
    const saved = await loadSetting(draftKey);
    if (saved && text === "") text = saved;
    loaded = true;
  });

  $effect(() => {
    if (!loaded) return;
    const value = text;
    const timer = setTimeout(() => saveSetting(draftKey, value), 400);
    return () => clearTimeout(timer);
  });

  async function discard() {
    text = "";
    await saveSetting(draftKey, "");
    onclose();
  }

  let chosen = $derived(accounts.find((a) => a.id === account));
  // Bluesky counts graphemes (300), Mastodon counts characters, and the limit differs by server.
  let limit = $derived(chosen?.network === "bluesky" ? 300 : null);
  let length = $derived([...new Intl.Segmenter().segment(text)].length);
  let tooLong = $derived(limit !== null && length > limit);

  async function send(e: Event) {
    e.preventDefault();
    busy = true;
    error = "";
    try {
      await publish(account, text, replyTo?.post ?? null, chosen?.network === "mastodon" ? warning : "");
      await saveSetting(draftKey, "");
      ondone();
    } catch (err) {
      error = String(err);
      busy = false;
    }
  }
</script>

<form class="compose" onsubmit={send}>
  <div class="row">
    <strong>{replyTo ? `Reply to @${replyTo.post.author.handle}` : "New post"}</strong>
    <span class="grow"></span>
    {#if text !== ""}<button type="button" class="link" onclick={discard}>Discard</button>{/if}
    <button type="button" class="link" onclick={onclose}>Close</button>
  </div>
  {#if accounts.length > 1 && !replyTo}
    <select bind:value={account} aria-label="Post as">
      {#each accounts as a}<option value={a.id}>@{a.handle} ({a.network})</option>{/each}
    </select>
  {/if}
  {#if chosen?.network === "mastodon"}
    <input bind:value={warning} placeholder="Content warning (optional)" />
  {/if}
  <textarea bind:value={text} rows="5" placeholder="What is happening?" aria-label="Post text"></textarea>
  <div class="row">
    <span class:over={tooLong} class="dim small">{length}{limit ? ` / ${limit}` : ""}</span>
    <span class="grow"></span>
    <button class="primary send" disabled={busy || tooLong || text.trim() === ""}>{busy ? "Posting…" : "Post"}</button>
  </div>
  {#if error}<div class="alert">{error}</div>{/if}
</form>
