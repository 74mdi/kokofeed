use serde::{Deserialize, Serialize};

use crate::{AccountId, Post, RemoteId};

/// A source of posts for one account.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FeedKind {
    /// Bluesky following feed, Mastodon home.
    Home,
    /// Mastodon only.
    Local,
    /// Mastodon only.
    Federated,
    /// A Bluesky custom feed, by its generator URI.
    CustomFeed {
        uri: RemoteId,
    },
    List {
        id: RemoteId,
    },
    Hashtag {
        tag: String,
    },
    Profile {
        id: RemoteId,
    },
    Bookmarks,
    Likes,
}

/// Which accounts a timeline shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "snake_case")]
pub enum FeedScope {
    One {
        account: AccountId,
    },
    /// Every signed-in account merged by time. Only `Home` merges.
    Unified,
}

/// A page of posts and the cursor for the next one, in the order the server gave them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedPage {
    pub posts: Vec<Post>,
    /// `None` when there is nothing older. The cursor is opaque and belongs to the network.
    pub next_cursor: Option<String>,
}

/// A post with its replies as a tree. Branches the server hid are kept as markers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    pub ancestors: Vec<ThreadNode>,
    pub focus: ThreadNode,
    pub replies: Vec<ThreadReply>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ThreadNode {
    Post { post: Box<Post> },
    Deleted,
    Blocked,
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadReply {
    pub node: ThreadNode,
    pub replies: Vec<ThreadReply>,
}
