<script lang="ts">
  import type { Account, Post } from "../types";
  import * as core from "./core";
  import { plainProblem } from "./problem";
  import PostCard from "./PostCard.svelte";
  import Rich from "./Rich.svelte";

  let { accounts, onerror, onopen, onreply }: {
    accounts: Account[];
    onerror: (m: string) => void;
    onopen: (account: string, post: Post) => void;
    onreply: (account: string, post: Post) => void;
  } = $props();

  let account = $state("");
  let query = $state("");
  let busy = $state(false);
  let result = $state<core.SearchPage | null>(null);
  let shown = $state<core.FullProfile | null>(null);

  $effect(() => {
    if (!account && accounts.length > 0) account = accounts[0].id;
  });

  async function run(event: Event) {
    event.preventDefault();
    if (!query.trim() || !account) return;
    busy = true;
    shown = null;
    try {
      result = await core.search(account, query.trim());
    } catch (e) {
      onerror(plainProblem(e));
    }
    busy = false;
  }

  async function show(p: core.FullProfile) {
    try {
      shown = await core.profile(account, p.network, p.remote_id);
    } catch (e) {
      onerror(plainProblem(e));
    }
  }

  async function relate(action: core.Relation) {
    if (!shown) return;
    try {
      const viewer = await core.relate(account, shown, action);
      shown = { ...shown, viewer };
    } catch (e) {
      onerror(plainProblem(e));
    }
  }
</script>

<form class="search pad" onsubmit={run}>
  {#if accounts.length > 1}
    <select bind:value={account} aria-label="Search as">
      {#each accounts as a}<option value={a.id}>@{a.handle}</option>{/each}
    </select>
  {/if}
  <input type="search" bind:value={query} placeholder="Search people and posts" aria-label="Search" />
  <button class="primary" disabled={busy || !query.trim()}>Search</button>
</form>

{#if shown}
  <section class="profile">
    <div class="back"><button class="link" onclick={() => (shown = null)}>&larr; Results</button></div>
    <div class="pad head">
      {#if shown.avatar_url}
        <img class="avatar big" src={shown.avatar_url} alt="" />
      {:else}
        <span class="avatar big blank" aria-hidden="true">{[...(shown.display_name ?? shown.handle)][0]?.toUpperCase() ?? "?"}</span>
      {/if}
      <div class="who">
        <h2>{shown.display_name ?? shown.handle}</h2>
        <span class="dim">@{shown.handle}</span>
      </div>
    </div>
    {#if shown.bio}<div class="pad bio body"><Rich blocks={shown.bio.blocks} /></div>{/if}
    <dl class="stats pad">
      <div><dt>posts</dt><dd>{shown.posts ?? "?"}</dd></div>
      <div><dt>following</dt><dd>{shown.following ?? "?"}</dd></div>
      <div><dt>followers</dt><dd>{shown.followers ?? "?"}</dd></div>
    </dl>
    {#if shown.viewer.followed_by}<p class="dim small pad tight">Follows you</p>{/if}
    <div class="row pad">
      {#if shown.viewer.following}
        <button onclick={() => relate("unfollow")}>Unfollow</button>
      {:else if shown.viewer.requested}
        <button onclick={() => relate("unfollow")}>Cancel request</button>
      {:else}
        <button class="primary" onclick={() => relate("follow")}>Follow</button>
      {/if}
      <button aria-pressed={shown.viewer.muted} onclick={() => relate(shown!.viewer.muted ? "unmute" : "mute")}>{shown.viewer.muted ? "Unmute" : "Mute"}</button>
      <button aria-pressed={shown.viewer.blocked} onclick={() => relate(shown!.viewer.blocked ? "unblock" : "block")}>{shown.viewer.blocked ? "Unblock" : "Block"}</button>
    </div>
  </section>
{:else if result}
  {#each result.people as p (p.remote_id)}
    <button class="person" onclick={() => show(p)}>
      <strong>{p.display_name ?? p.handle}</strong>
      <span class="dim">@{p.handle}</span>
    </button>
  {/each}
  {#each result.posts as post (post.id)}
    <PostCard
      {post}
      onact={() => {}}
      onreply={() => onreply(account, post)}
      onopen={() => onopen(account, post)}
    />
  {/each}
  {#if result.people.length === 0 && result.posts.length === 0}
    <p class="dim pad">Nothing found.</p>
  {/if}
{/if}
