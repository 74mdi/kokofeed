// The shapes the Rust core sends as JSON. Only the fields this client draws are listed.
export interface Account {
  id: string;
  network: "bluesky" | "mastodon";
  server: string;
  handle: string;
  display_name: string | null;
  state: string;
}

export type Inline =
  | { kind: "text"; text: string; style: { bold: boolean; italic: boolean; code: boolean } }
  | { kind: "line_break" }
  | { kind: "mention"; label: string; target: string }
  | { kind: "hashtag"; tag: string; target: string }
  | { kind: "link"; text: string; url: string }
  | { kind: "emoji"; shortcode: string; url: string };

export type Block =
  | { kind: "paragraph"; inlines: Inline[] }
  | { kind: "quote"; blocks: Block[] }
  | { kind: "code"; text: string }
  | { kind: "list"; ordered: boolean; items: Inline[][] };

export interface Profile {
  handle: string;
  display_name: string | null;
  avatar_url: string | null;
}

export interface Media {
  kind: "image" | "video" | "gif" | "audio";
  url: string;
  preview_url: string | null;
  alt: string | null;
}

export interface Post {
  network: "bluesky" | "mastodon";
  id: string;
  author: Profile;
  created_at: number;
  text: { blocks: Block[] };
  content_warning: { text: string; sensitive_media: boolean } | null;
  media: Media[];
  boosted_by: Profile | null;
  counts: { replies: number; boosts: number; likes: number; quotes: number };
  viewer: { liked: boolean; boosted: boolean };
}

export interface HomeItem {
  account: string;
  post: Post;
}

export interface Home {
  items: HomeItem[];
  cursors: Record<string, string>;
  failures: { account: string; message: string }[];
}

export type ThreadNode =
  | { state: "post"; post: Post }
  | { state: "deleted" | "blocked" | "not_found" };

export interface ThreadReply {
  node: ThreadNode;
  replies: ThreadReply[];
}

export interface Thread {
  ancestors: ThreadNode[];
  focus: ThreadNode;
  replies: ThreadReply[];
}

export interface Notification {
  account: string;
  id: string;
  kind: string;
  created_at: number;
  read: boolean;
  actor: Profile | null;
  post: Post | null;
}
