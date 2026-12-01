<script lang="ts">
  import type { Thread, ThreadNode, ThreadReply, Post } from "../types";
  import type { Action } from "./core";
  import PostCard from "./PostCard.svelte";

  let {
    thread,
    onact,
    onreply,
    onback,
  }: {
    thread: Thread;
    onact: (post: Post, action: Action) => void;
    onreply: (post: Post) => void;
    onback: () => void;
  } = $props();

  const gone: Record<string, string> = {
    deleted: "This post was deleted.",
    blocked: "This post is hidden because of a block.",
    not_found: "This post could not be found.",
  };

  // Replies arrive as a tree. Drawing it as an indented list keeps long threads readable.
  function flatten(list: ThreadReply[], depth: number): { node: ThreadNode; depth: number }[] {
    return list.flatMap((r) => [{ node: r.node, depth }, ...flatten(r.replies, depth + 1)]);
  }
  let replies = $derived(flatten(thread.replies, 0));
</script>

{#snippet node(n: ThreadNode)}
  {#if n.state === "post"}
    <PostCard post={n.post} onact={(a) => onact(n.post, a)} onreply={() => onreply(n.post)} />
  {:else}
    <p class="dim pad small">{gone[n.state]}</p>
  {/if}
{/snippet}

<div class="back"><button class="link" onclick={onback}>&larr; Back</button></div>
{#each thread.ancestors as a}<div class="ancestor">{@render node(a)}</div>{/each}
<div class="focus">{@render node(thread.focus)}</div>
{#each replies as r}
  <div style={`margin-left: ${16 + Math.min(r.depth, 5) * 12}px`} class="reply">{@render node(r.node)}</div>
{:else}
  <p class="dim pad small">No replies yet.</p>
{/each}
