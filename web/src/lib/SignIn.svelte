<script lang="ts">
  import { plainProblem } from "./problem";
  import { signInBluesky, signInMastodon } from "./core";

  let { onerror }: { onerror: (message: string) => void } = $props();
  let network = $state<"bluesky" | "mastodon">("bluesky");
  let value = $state("");
  let busy = $state(false);

  async function go(e: Event) {
    e.preventDefault();
    busy = true;
    try {
      if (network === "bluesky") await signInBluesky(value.trim());
      else await signInMastodon(value.trim());
    } catch (err) {
      onerror(plainProblem(err));
      busy = false;
    }
  }
</script>

<form onsubmit={go}>
  <div class="tabs">
    <button type="button" class:on={network === "bluesky"} onclick={() => (network = "bluesky")}>Bluesky</button>
    <button type="button" class:on={network === "mastodon"} onclick={() => (network = "mastodon")}>Mastodon</button>
  </div>
  <label>
    <span class="dim">{network === "bluesky" ? "Your handle" : "Your instance"}</span>
    <input
      bind:value
      placeholder={network === "bluesky" ? "alice.bsky.social" : "mastodon.social"}
      autocapitalize="off"
      autocomplete="off"
      spellcheck="false"
      required
    />
  </label>
  <button class="primary" disabled={busy}>{busy ? "Opening your server…" : "Continue"}</button>
  <p class="dim small">
    You approve access on your own server. Kokofeed never sees your password, and keeps its keys
    encrypted in this browser.
  </p>
</form>
