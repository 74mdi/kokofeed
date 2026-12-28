<script lang="ts">
  import type { Post } from "../types";
  import type { Action } from "./core";
  import Rich from "./Rich.svelte";

  let {
    post,
    onact,
    onreply,
    onopen,
  }: {
    post: Post;
    onact: (action: Action) => void;
    onreply: () => void;
    onopen?: () => void;
  } = $props();

  // The body and the time are the two big targets on a row, so both open the thread. A link or a
  // control inside the body keeps its own click, and the action row is never a target.
  function openFromBody(event: MouseEvent) {
    if (!onopen) return;
    const target = event.target as HTMLElement | null;
    if (target?.closest("a, button, video, audio")) return;
    onopen();
  }

  function openFromKey(event: KeyboardEvent) {
    if (!onopen) return;
    if (event.key !== "Enter" && event.key !== " ") return;
    event.preventDefault();
    onopen();
  }

  let open = $state(false);
  let hidden = $derived(post.content_warning !== null && !open);

  function initial(): string {
    const name = post.author.display_name ?? post.author.handle;
    return [...name.replace(/^@/, "")][0]?.toUpperCase() ?? "?";
  }

  function when(ms: number): string {
    const s = Math.max(0, (Date.now() - ms) / 1000);
    if (s < 60) return "now";
    if (s < 3600) return `${Math.floor(s / 60)}m`;
    if (s < 86400) return `${Math.floor(s / 3600)}h`;
    return `${Math.floor(s / 86400)}d`;
  }
</script>

<article>
  {#if post.boosted_by}
    <div class="note">{post.boosted_by.display_name ?? post.boosted_by.handle} boosted</div>
  {/if}
  <header>
    {#if post.author.avatar_url}
      <img class="avatar" src={post.author.avatar_url} alt="" loading="lazy" />
    {:else}
      <span class="avatar blank" aria-hidden="true">{initial()}</span>
    {/if}
    <div class="who">
      <strong>{post.author.display_name ?? post.author.handle}</strong>
      <span class="dim">@{post.author.handle}</span>
    </div>
    <span class="dim net">{post.network === "bluesky" ? "bsky" : "masto"} ·
      {#if onopen}
        <button class="time" onclick={onopen} title="Open the thread"><time datetime={new Date(post.created_at).toISOString()} title={new Date(post.created_at).toLocaleString()}>{when(post.created_at)}</time></button>
      {:else}
        <time datetime={new Date(post.created_at).toISOString()} title={new Date(post.created_at).toLocaleString()}>{when(post.created_at)}</time>
      {/if}
    </span>
  </header>

  {#if post.content_warning}
    <button class="cw" aria-expanded={open} onclick={() => (open = !open)}>
      {post.content_warning.text || "Content warning"} · {open ? "hide" : "show"}
    </button>
  {/if}

  {#if !hidden}
    {#if onopen}
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <div class="body openable" role="link" tabindex="0" onclick={openFromBody} onkeydown={openFromKey}><Rich blocks={post.text.blocks} /></div>
    {:else}
      <div class="body"><Rich blocks={post.text.blocks} /></div>
    {/if}
    {#if post.media.length > 0}
      <div class="media">
        {#each post.media as m}
          {#if m.kind === "image" || m.kind === "gif"}
            <img src={m.preview_url ?? m.url} alt={m.alt ?? ""} loading="lazy" />
          {:else if m.kind === "video"}
            <video src={m.url} poster={m.preview_url ?? undefined} controls preload="none" aria-label={m.alt ?? "video"}><track kind="captions" /></video>
          {:else}
            <audio src={m.url} controls preload="none"></audio>
          {/if}
        {/each}
      </div>
    {/if}
  {/if}

  <footer>
    <button onclick={onreply} aria-label={`Reply, ${post.counts.replies} so far`}>reply <span class="n">{post.counts.replies}</span></button>
    {#if onopen}<button onclick={onopen}>thread</button>{/if}
    <button class:on={post.viewer.boosted} aria-pressed={post.viewer.boosted} onclick={() => onact(post.viewer.boosted ? "unboost" : "boost")}>
      {post.network === "bluesky" ? "repost" : "boost"} <span class="n">{post.counts.boosts}</span>
    </button>
    <button class:on={post.viewer.liked} aria-pressed={post.viewer.liked} onclick={() => onact(post.viewer.liked ? "unlike" : "like")}>
      like <span class="n">{post.counts.likes}</span>
    </button>
  </footer>
</article>
