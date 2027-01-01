<script lang="ts">
  import { onMount } from "svelte";
  import type { Account, HomeItem } from "./types";
  import * as core from "./lib/core";
  import { plainProblem } from "./lib/problem";
  import { loadSetting, saveSetting } from "./lib/vault";
  import { applyAppearance, DEFAULT_APPEARANCE, loadAppearance, saveAppearance } from "./lib/appearance";
  import type { Appearance } from "./lib/appearance";
  import Display from "./lib/Display.svelte";
  import PostCard from "./lib/PostCard.svelte";
  import SignIn from "./lib/SignIn.svelte";
  import Compose from "./lib/Compose.svelte";
  import ThreadView from "./lib/ThreadView.svelte";
  import Notifications from "./lib/Notifications.svelte";
  import Search from "./lib/Search.svelte";
  import type { Thread } from "./types";

  let view = $state<"home" | "search" | "notifications" | "thread">("home");
  let open = $state<{ account: string; thread: Thread } | null>(null);

  async function openThread(item: HomeItem) {
    try {
      open = { account: item.account, thread: await core.thread(item.account, item.post) };
      view = "thread";
    } catch (e) {
      error = plainProblem(e);
    }
  }

  async function actIn(account: string, post: Post, action: core.Action) {
    try {
      await core.interact(account, post, action);
      if (open) open = { account, thread: await core.thread(account, open.thread.focus.state === "post" ? open.thread.focus.post : post) };
    } catch (e) {
      error = plainProblem(e);
    }
  }
  import type { Post } from "./types";

  let composing = $state<{ account: string; post: Post } | "new" | null>(null);

  let ready = $state(false);
  let accounts = $state<Account[]>([]);
  let items = $state<HomeItem[]>([]);
  let cursors = $state<Record<string, string>>({});
  let problems = $state<string[]>([]);
  let loading = $state(false);
  // Whether a load finished without failing. The page may only say there is nothing to show when
  // one did: a load that failed says nothing about whether the list is empty, and "Nothing here
  // yet." under an error is the page claiming to know something it does not.
  let loaded = $state(false);
  // The account this page acts as. Every client that holds more than one account needs the answer
  // on screen: the timeline is that account s, the composer starts there, and the line above the
  // timeline says which one it is without opening anything.
  let active = $state("");
  let adding = $state(false);
  let error = $state("");
  let appearance = $state<Appearance>(DEFAULT_APPEARANCE);
  let displayOpen = $state(false);

  async function chooseAppearance(next: Appearance) {
    appearance = next;
    applyAppearance(next);
    // The look is applied before it is written, so a save that fails used to leave the person
    // with a window that looks changed and a file that says otherwise, and no word about it.
    try {
      await saveAppearance(next);
    } catch (e) {
      error = plainProblem(e);
    }
  }

  async function choose(id: string) {
    active = id;
    try {
      await saveSetting("active", id);
    } catch (e) {
      error = plainProblem(e);
    }
  }

  // A saved choice that no longer names an account falls back to the first one held, so a
  // removed account cannot leave the page pointing at nothing.
  async function settle(list: Account[]) {
    if (list.some((a) => a.id === active)) return;
    const saved = await loadSetting("active").catch(() => undefined);
    const pick = list.find((a) => a.id === saved) ?? list[0];
    active = pick ? pick.id : "";
  }

  async function load(more: boolean) {
    loading = true;
    try {
      const page = await core.home(more ? cursors : {});
      items = more ? [...items, ...page.items] : page.items;
      cursors = page.cursors;
      problems = page.failures.map((f) => {
        const who = accounts.find((a) => a.id === f.account);
        // The core writes the sentence in the middle-of-a-sentence form; a line of its own starts
        // with a capital.
        const sentence = f.message.charAt(0).toUpperCase() + f.message.slice(1);
        return `${who ? `@${who.handle}` : "An account"}: ${sentence}`;
      });
      accounts = core.accounts();
      await settle(accounts);
      loaded = page.failures.length === 0;
    } catch (e) {
      error = plainProblem(e);
      loaded = false;
    }
    loading = false;
  }

  async function act(item: HomeItem, action: core.Action) {
    try {
      const updated = await core.interact(item.account, item.post, action);
      items = items.map((i) => (i === item ? { ...i, post: updated } : i));
    } catch (e) {
      error = plainProblem(e);
    }
  }

  async function signOut(id: string) {
    // Removing an account can fail, and it used to fail silently: the chip stayed, nothing was
    // said, and the person pressed it again.
    try {
      await core.removeAccount(id);
    } catch (e) {
      error = plainProblem(e);
      return;
    }
    accounts = core.accounts();
    await settle(accounts);
    await load(false);
  }

  onMount(async () => {
    appearance = await loadAppearance();
    applyAppearance(appearance);
    try {
      await core.start();
      if (core.isReturning()) {
        await core.finishSignIn();
        history.replaceState(null, "", "/app/");
      }
      accounts = core.accounts();
      await settle(accounts);
      ready = true;
      if (accounts.length > 0) await load(false);
    } catch (e) {
      error = plainProblem(e);
      history.replaceState(null, "", "/app/");
      try {
        accounts = core.accounts();
      } catch {
        accounts = [];
      }
      ready = true;
    }
  });

  let who = $derived(accounts.find((a) => a.id === active));
  // The timeline is the chosen account s, not every account s at once: a merged list makes the
  // account switch invisible, which is the thing this change exists to fix.
  let shown = $derived(active === "" ? items : items.filter((i) => i.account === active));
  let showSignIn = $derived(ready && (accounts.length === 0 || adding));
</script>

<a class="skip" href="#main">Skip to the timeline</a>
<div class="shell">
  <header class="bar">
    <strong>Kokofeed</strong>
    <span class="grow"></span>
    {#if accounts.length > 0}
      <button class="primary new" onclick={() => (composing = "new")}>Post</button>
    {/if}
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
    <Display {appearance} onchange={chooseAppearance} />
  {/if}

  {#if error}
    <div class="alert" role="alert">
      {error}
      <button onclick={() => (error = "")}>dismiss</button>
    </div>
  {/if}

  {#if composing}
    <Compose
      {accounts}
      replyTo={composing === "new" ? null : composing}
      defaultAccount={active}
      onclose={() => (composing = null)}
      ondone={() => { composing = null; load(false); }}
    />
  {/if}

  {#if !ready}
    <p class="dim pad">Loading…</p>
  {:else if showSignIn}
    <main class="pad signin" id="main">
      <h1>{accounts.length === 0 ? "Welcome to Kokofeed" : "Add an account"}</h1>
      {#if accounts.length === 0}
        <p class="dim lede">One timeline for Bluesky and Mastodon. No server of ours sits in between.</p>
      {/if}
      <SignIn onerror={(m) => (error = m)} />
      {#if adding}<button class="link" onclick={() => (adding = false)}>Back to the timeline</button>{/if}
    </main>
  {:else}
    <main id="main">
      <nav class="tabs bar2" aria-label="Sections">
        <button class:on={view === "home"} aria-current={view === "home" ? "page" : undefined} onclick={() => (view = "home")}>Home</button>
        <button class:on={view === "search"} aria-current={view === "search" ? "page" : undefined} onclick={() => (view = "search")}>Search</button>
        <button class:on={view === "notifications"} aria-current={view === "notifications" ? "page" : undefined} onclick={() => (view = "notifications")}>Notifications</button>
      </nav>
      {#if view === "search"}
        <Search
          {accounts}
          onerror={(m) => (error = m)}
          onopen={async (a, p) => { try { open = { account: a, thread: await core.thread(a, p) }; view = "thread"; } catch (e) { error = plainProblem(e); } }}
          onreply={(a, p) => (composing = { account: a, post: p })}
        />
      {:else if view === "notifications"}
        <Notifications />
      {:else if view === "thread" && open}
        <ThreadView
          thread={open.thread}
          onact={(p, a) => actIn(open!.account, p, a)}
          onreply={(p) => (composing = { account: open!.account, post: p })}
          onback={() => { view = "home"; open = null; }}
        />
      {:else}
      <nav class="accounts" aria-label="Accounts">
        {#each accounts as a}
          <span class="chip" class:on={a.id === active} title={a.server}>
            <button class="pick" onclick={() => choose(a.id)} aria-pressed={a.id === active} aria-label={`Act as ${a.handle}`}>@{a.handle}</button>
            <button onclick={() => signOut(a.id)} aria-label={`Remove ${a.handle}`}>×</button>
          </span>
        {/each}
        <button class="chip add" onclick={() => (adding = true)}>+ account</button>
      </nav>
      {#if who}
        <p class="acting">Posting as @{who.handle}</p>
      {/if}
      {#each problems as p}<div class="alert">{p}</div>{/each}
      {#each shown as item (item.account + item.post.id)}
        <PostCard post={item.post} onact={(a) => act(item, a)} onreply={() => (composing = { account: item.account, post: item.post })} onopen={() => openThread(item)} />
      {:else}
        {#if loaded && !loading}<p class="dim pad">Nothing here yet.</p>{/if}
      {/each}
      {#if loading}<p class="dim pad">Loading…</p>{/if}
      {#if Object.keys(cursors).length > 0 && !loading}
        <button class="more" onclick={() => load(true)}>Older posts</button>
      {/if}
      {/if}
    </main>
  {/if}
</div>
