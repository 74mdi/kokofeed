use serde::{Deserialize, Serialize};

use crate::{ContentLabel, Network, Profile, RemoteId, RichText, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Post {
    pub network: Network,
    pub id: RemoteId,
    /// Bluesky needs the content id with the record URI to like, repost or quote.
    pub cid: Option<String>,
    pub url: Option<String>,
    pub author: Profile,
    pub created_at: Timestamp,
    pub edited_at: Option<Timestamp>,
    pub text: RichText,
    pub languages: Vec<String>,
    pub content_warning: Option<ContentWarning>,
    pub media: Vec<Media>,
    pub card: Option<LinkCard>,
    pub poll: Option<Poll>,
    pub quote: Option<Box<QuotedPost>>,
    pub reply: Option<ReplyRef>,
    /// Set when this item in a timeline is a boost or repost by someone else.
    pub boosted_by: Option<Profile>,
    pub visibility: Visibility,
    pub counts: Counts,
    pub viewer: PostViewer,
    pub labels: Vec<ContentLabel>,
}

/// A Mastodon content warning, or the text a Bluesky label asks us to fold behind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentWarning {
    pub text: String,
    /// Media is hidden behind a tap even when the text is shown.
    pub sensitive_media: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    Public,
    Unlisted,
    FollowersOnly,
    Direct,
}

/// Root and parent of a reply. Bluesky replies must carry both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyRef {
    pub parent: RemoteId,
    pub parent_cid: Option<String>,
    pub root: RemoteId,
    pub root_cid: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    pub replies: u64,
    pub boosts: u64,
    pub likes: u64,
    pub quotes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostViewer {
    pub liked: bool,
    pub boosted: bool,
    pub bookmarked: bool,
    pub muted_thread: bool,
    /// Bluesky: the record that undoes a like or repost.
    pub like_record: Option<String>,
    pub boost_record: Option<String>,
}

/// A quoted post that may no longer be visible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum QuotedPost {
    Available { post: Box<Post> },
    Deleted,
    Blocked,
    Hidden { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Media {
    pub kind: MediaKind,
    pub url: String,
    pub preview_url: Option<String>,
    pub alt: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Milliseconds, for video and audio.
    pub duration_ms: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Image,
    Video,
    Gif,
    Audio,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkCard {
    pub url: String,
    pub title: String,
    pub description: String,
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Poll {
    pub id: RemoteId,
    pub options: Vec<PollOption>,
    pub multiple: bool,
    pub expires_at: Option<Timestamp>,
    pub voted: bool,
    pub own_votes: Vec<u8>,
    pub total_votes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PollOption {
    pub text: String,
    pub votes: Option<u64>,
}
