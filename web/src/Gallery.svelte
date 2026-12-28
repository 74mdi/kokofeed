<script lang="ts">
  // Development only: the real components with fixed sample data, for screenshots and design review.
  // It is not part of the production build.
  import PostCard from "./lib/PostCard.svelte";
  import Compose from "./lib/Compose.svelte";
  import SignIn from "./lib/SignIn.svelte";
  import ThreadView from "./lib/ThreadView.svelte";
  import Search from "./lib/Search.svelte";
  import Display from "./lib/Display.svelte";
  import type { Appearance } from "./lib/appearance";
  import type { Account, Block, Post, Thread } from "./types";

  const params = new URLSearchParams(location.search);
  const view = params.get("view") ?? "home";
  let appearance = $state<Appearance>({
    theme: params.get("theme") ?? "dark",
    accent: params.get("accent") ?? "",
    shape: params.get("shape") ?? "sharp",
    custom: "",
    font: params.get("font") ?? "",
    scale: Number(params.get("scale") ?? 0),
    lineHeight: Number(params.get("lineHeight") ?? 0),
    density: params.get("density") ?? "",
  });
  let displayOpen = $state(view === "display");
  function change(next: Appearance) {
    appearance = next;
  }

  const para = (text: string): Block[] => [{ kind: "paragraph", inlines: [{ kind: "text", text, style: { bold: false, italic: false, code: false } }] }];
  const now = Date.now();
  const base: Post = {
    network: "bluesky",
    id: "1",
    author: { handle: "ada.example.com", display_name: "Ada Lovelace", avatar_url: null },
    created_at: now - 12 * 60_000,
    text: { blocks: para("The loom weaves patterns, the engine could weave anything we can describe in symbols.") },
    content_warning: null,
    media: [],
    boosted_by: null,
    counts: { replies: 4, boosts: 12, likes: 281, quotes: 1 },
    viewer: { liked: false, boosted: false },
  };
  const posts: Post[] = [
    base,
    { ...base, id: "2", network: "mastodon", author: { handle: "grace@hopper.social", display_name: "Grace Hopper", avatar_url: null }, created_at: now - 3 * 3600_000, text: { blocks: para("Nobody believed a compiler was possible, so we built one. The best phrase in engineering is still: it worked on my machine, here is the proof.") }, counts: { replies: 31, boosts: 204, likes: 1830, quotes: 9 }, viewer: { liked: true, boosted: true }, boosted_by: { handle: "ada.example.com", display_name: "Ada Lovelace", avatar_url: null } },
    { ...base, id: "3", network: "mastodon", author: { handle: "alan@bletchley.social", display_name: null, avatar_url: null }, created_at: now - 2 * 86400_000, content_warning: { text: "Long thread about halting", sensitive_media: false }, counts: { replies: 0, boosts: 0, likes: 3, quotes: 0 } },
  ];
  const thread: Thread = {
    ancestors: [{ state: "post", post: posts[0] }],
    focus: { state: "post", post: posts[1] },
    replies: [
      { node: { state: "post", post: { ...posts[0], id: "r1", counts: { replies: 1, boosts: 0, likes: 5, quotes: 0 } } }, replies: [{ node: { state: "deleted" }, replies: [] }] },
      { node: { state: "blocked" }, replies: [] },
    ],
  };
  const accounts: Account[] = [
    { id: "a", network: "bluesky", server: "bsky.social", handle: "7amdi.bsky.social", display_name: null, state: "active" },
  ];
</script>

<div class="shell">
  <header class="bar">
    <strong>Kokofeed</strong>
    <span class="grow"></span>
    <button class="primary new">Post</button>
    <button
      class="icon"
      aria-expanded={displayOpen}
      aria-controls="display-panel"
      aria-label="Display settings"
      title="Display"
      onclick={() => (displayOpen = !displayOpen)}
    >
      <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
        <circle cx="8" cy="8" r="6.25" fill="none" stroke="currentColor" stroke-width="1.5" />
        <path d="M8 1.75a6.25 6.25 0 0 0 0 12.5z" fill="currentColor" />
      </svg>
    </button>
  </header>
  {#if displayOpen}
    <Display {appearance} onchange={change} />
  {/if}
  {#if view === "signin"}
    <main class="pad" id="main">
      <h1>Welcome to Kokofeed</h1>
      <p class="dim lede">One timeline for Bluesky and Mastodon. No server of ours sits in between.</p>
      <SignIn onerror={() => {}} />
    </main>
  {:else if view === "thread"}
    <main id="main"><ThreadView {thread} onact={() => {}} onreply={() => {}} onback={() => {}} /></main>
  {:else}
  <main id="main">
    <nav class="tabs bar2" aria-label="Sections">
      <button class="on" aria-current="page">Home</button>
      <button>Search</button>
      <button>Notifications</button>
    </nav>
    <nav class="accounts">
      <span class="chip">@7amdi.bsky.social <button aria-label="Remove 7amdi.bsky.social">×</button></span>
      <button class="chip add">+ account</button>
    </nav>
    {#each posts as post (post.id)}
      <PostCard {post} onact={() => {}} onreply={() => {}} onopen={() => {}} />
    {/each}
    <Compose {accounts} replyTo={null} onclose={() => {}} ondone={() => {}} />
  </main>
  {/if}
</div>
