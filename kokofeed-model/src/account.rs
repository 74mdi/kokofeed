use serde::{Deserialize, Serialize};

/// Milliseconds since the Unix epoch, UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Timestamp(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Network {
    Bluesky,
    Mastodon,
}

/// Identifies one signed-in account inside this app. Generated locally.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AccountId(pub String);

/// An id as the network knows it: an `at://` URI or DID on Bluesky, a numeric string on Mastodon.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RemoteId(pub String);

/// Where a signed-in account stands. Anything but `Active` needs a human-readable state in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    Active,
    /// The refresh token expired or the session ended. Sign in again.
    Expired,
    /// The person revoked this app on the server.
    Revoked,
    SignedOut,
}

/// An account the person is signed in to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: AccountId,
    pub network: Network,
    /// The PDS host on Bluesky, the instance domain on Mastodon.
    pub server: String,
    /// Handle without a leading `@`, for example `alice.bsky.social` or `alice@mastodon.social`.
    pub handle: String,
    /// The DID on Bluesky, the numeric account id on Mastodon.
    pub remote_id: RemoteId,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub state: SessionState,
}

/// Any person or bot, as shown on a post or in search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub network: Network,
    pub remote_id: RemoteId,
    pub handle: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub banner_url: Option<String>,
    pub bio: Option<crate::RichText>,
    pub followers: Option<u64>,
    pub following: Option<u64>,
    pub posts: Option<u64>,
    pub is_bot: bool,
    pub viewer: ProfileViewer,
    pub labels: Vec<ContentLabel>,
}

/// How the signed-in account relates to a profile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileViewer {
    pub following: bool,
    pub followed_by: bool,
    pub muted: bool,
    pub blocked: bool,
    pub blocked_by: bool,
}

/// A moderation label on a post or profile. Bluesky labelers set these; Mastodon
/// has no equivalent, so its content warnings map to [`crate::ContentWarning`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentLabel {
    pub value: String,
    /// The DID of the labeler that applied it.
    pub source: String,
}
