use serde::{Deserialize, Serialize};

use crate::{AccountId, Post, Profile, RemoteId, Timestamp};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationKind {
    Mention,
    Reply,
    Quote,
    Like,
    Boost,
    Follow,
    FollowRequest,
    Poll,
    PostUpdate,
    NewPost,
    /// A kind the network added after this app was built. It is kept, not dropped.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notification {
    pub account: AccountId,
    pub id: RemoteId,
    pub kind: NotificationKind,
    pub created_at: Timestamp,
    pub read: bool,
    pub actor: Option<Profile>,
    pub post: Option<Post>,
}
