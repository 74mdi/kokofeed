<script lang="ts">
  import type { Block, Inline } from "../types";
  import Rich from "./Rich.svelte";

  let { blocks }: { blocks: Block[] } = $props();

  // Posts only link to web addresses. Anything else is shown as plain text.
  function safe(url: string): boolean {
    return /^https?:\/\//i.test(url);
  }
</script>

{#snippet inlines(list: Inline[])}
  {#each list as part}
    {#if part.kind === "text"}
      {#if part.style.code}<code>{part.text}</code>{:else if part.style.bold}<strong>{part.text}</strong>{:else if part.style.italic}<em>{part.text}</em>{:else}{part.text}{/if}
    {:else if part.kind === "line_break"}
      <br />
    {:else if part.kind === "mention"}
      {#if safe(part.target)}<a class="mention" href={part.target} target="_blank" rel="noopener noreferrer nofollow">{part.label}</a>{:else}<span class="mention">{part.label}</span>{/if}
    {:else if part.kind === "hashtag"}
      {#if safe(part.target)}<a class="tag" href={part.target} target="_blank" rel="noopener noreferrer nofollow">#{part.tag}</a>{:else}<span class="tag">#{part.tag}</span>{/if}
    {:else if part.kind === "link"}
      {#if safe(part.url)}<a href={part.url} target="_blank" rel="noopener noreferrer nofollow">{part.text}</a>{:else}{part.text}{/if}
    {:else if part.kind === "emoji"}
      <img class="emoji" src={part.url} alt={`:${part.shortcode}:`} loading="lazy" />
    {/if}
  {/each}
{/snippet}

{#each blocks as block}
  {#if block.kind === "paragraph"}
    <p>{@render inlines(block.inlines)}</p>
  {:else if block.kind === "quote"}
    <blockquote><Rich blocks={block.blocks} /></blockquote>
  {:else if block.kind === "code"}
    <pre>{block.text}</pre>
  {:else if block.kind === "list"}
    {#if block.ordered}
      <ol>{#each block.items as item}<li>{@render inlines(item)}</li>{/each}</ol>
    {:else}
      <ul>{#each block.items as item}<li>{@render inlines(item)}</li>{/each}</ul>
    {/if}
  {/if}
{/each}
