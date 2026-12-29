import init, {
  Kokofeed,
  beginBlueskyLogin,
  themeFile,
  themeFromFile,
  beginMastodonLogin,
  finishBlueskyLogin,
  finishMastodonLogin,
} from "../wasm/kokofeed_wasm.js";
import type { Account, Block, Home, Notification, Post, Profile, Thread } from "../types";
import { loadSecrets, saveSecrets } from "./vault";
import { plainProblem } from "./problem";

const SITE = "https://kokofeed.pages.dev";
const BLUESKY_CLIENT_ID = `${SITE}/oauth/client-metadata-web.json`;
const BLUESKY_REDIRECT = `${SITE}/app/oauth/callback`;
const PENDING = "kokofeed.pending";

let core: Kokofeed | undefined;

function need(): Kokofeed {
  if (!core) throw new Error("The core is not loaded yet.");
  return core;
}

export async function start(): Promise<void> {
  await init();
  core = new Kokofeed(await loadSecrets(), BLUESKY_CLIENT_ID, BLUESKY_REDIRECT);
}

async function persist(): Promise<void> {
  await saveSecrets(need().dump());
}

export function accounts(): Account[] {
  return JSON.parse(need().accounts());
}

export async function removeAccount(id: string): Promise<void> {
  need().removeAccount(id);
  await persist();
}

/** Sends the person to their server to approve. Does not return when it succeeds. */
export async function signInBluesky(handle: string): Promise<void> {
  const begun = JSON.parse(await beginBlueskyLogin(handle, BLUESKY_CLIENT_ID, BLUESKY_REDIRECT));
  sessionStorage.setItem(
    PENDING,
    JSON.stringify({ network: "bluesky", pending: begun.pending, dpopSeed: begun.dpopSeed }),
  );
  location.assign(begun.url);
}

function mastodonRedirect(): string {
  return `${location.origin}/app/oauth/callback`;
}

export async function signInMastodon(instance: string): Promise<void> {
  const begun = JSON.parse(await beginMastodonLogin(instance, mastodonRedirect(), SITE));
  sessionStorage.setItem(PENDING, JSON.stringify({ network: "mastodon", begun }));
  location.assign(begun.url);
}

/** True when the page was opened by a server sending the person back. */
export function isReturning(): boolean {
  return location.pathname.replace(/\/$/, "").endsWith("/oauth/callback") && sessionStorage.getItem(PENDING) !== null;
}

export async function finishSignIn(): Promise<Account> {
  const raw = sessionStorage.getItem(PENDING);
  sessionStorage.removeItem(PENDING);
  if (!raw) throw new Error("There is no sign-in waiting to finish. Start again.");
  const saved = JSON.parse(raw);
  let account: string;
  if (saved.network === "bluesky") {
    const done = await finishBlueskyLogin(
      JSON.stringify(saved.pending),
      location.href,
      Uint8Array.from(saved.dpopSeed),
      BLUESKY_CLIENT_ID,
      BLUESKY_REDIRECT,
    );
    account = need().addBlueskyAccount(done);
  } else {
    const b = saved.begun;
    const token = await finishMastodonLogin(
      b.origin,
      b.clientId,
      b.clientSecret,
      mastodonRedirect(),
      location.href,
      b.verifier,
      b.state,
    );
    account = await need().addMastodonAccount(JSON.stringify(b), token);
  }
  await persist();
  return JSON.parse(account);
}

export async function home(cursors: Record<string, string>): Promise<Home> {
  const empty = Object.keys(cursors).length === 0;
  const result = JSON.parse(await need().home(empty ? "" : JSON.stringify(cursors)));
  // Bluesky may rotate tokens during a fetch, so keep what the core now holds.
  await persist();
  return result;
}

export type Action = "like" | "unlike" | "boost" | "unboost";

export async function interact(account: string, post: Post, action: Action): Promise<Post> {
  const updated = JSON.parse(await need().interact(account, JSON.stringify(post), action));
  await persist();
  return updated;
}

export async function publish(
  account: string,
  text: string,
  replyTo: Post | null,
  contentWarning: string,
): Promise<string> {
  const id = await need().publish(account, text, replyTo ? JSON.stringify(replyTo) : "", contentWarning);
  await persist();
  return id;
}

export async function thread(account: string, post: Post): Promise<Thread> {
  return JSON.parse(await need().thread(account, JSON.stringify(post)));
}

/** Notifications from every account that answers, newest first. Failures come back by name. */
export async function notifications(): Promise<{ items: Notification[]; failures: string[] }> {
  const items: Notification[] = [];
  const failures: string[] = [];
  for (const a of accounts()) {
    try {
      const page = JSON.parse(await need().notifications(a.id, undefined));
      items.push(...page.items);
    } catch (e) {
      failures.push(`@${a.handle}: ${plainProblem(e)}`);
    }
  }
  await persist();
  items.sort((x, y) => y.created_at - x.created_at);
  return { items, failures };
}

export interface FullProfile extends Profile {
  network: "bluesky" | "mastodon";
  remote_id: string;
  bio: { blocks: Block[] } | null;
  followers: number | null;
  following: number | null;
  posts: number | null;
  viewer: {
    following: boolean;
    followed_by: boolean;
    requested?: boolean;
    muted: boolean;
    blocked: boolean;
    blocked_by: boolean;
  };
}

export interface SearchPage {
  people: FullProfile[];
  posts: Post[];
  hashtags: string[];
  cursor: string | null;
}

export type Relation = "follow" | "unfollow" | "mute" | "unmute" | "block" | "unblock";

export async function search(account: string, query: string): Promise<SearchPage> {
  return JSON.parse(await need().search(account, query, undefined));
}

export async function profile(account: string, network: string, who: string): Promise<FullProfile> {
  return JSON.parse(await need().profile(account, network, who));
}

export async function relate(account: string, person: FullProfile, action: Relation): Promise<FullProfile["viewer"]> {
  return JSON.parse(await need().relate(account, JSON.stringify(person), action));
}

/** The theme file for the look the person is showing, as JSON. */
export function themeFileJson(appearance: { theme: string; accent: string; shape: string }): string {
  const accent = appearance.accent === "" ? undefined : appearance.accent;
  return themeFile(appearance.theme, accent, appearance.shape);
}

/** Checks a theme file and answers it as JSON, or throws with the reason it was refused. */
export function readThemeFile(text: string): string {
  return themeFromFile(text);
}
