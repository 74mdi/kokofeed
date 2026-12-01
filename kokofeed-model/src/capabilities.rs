use serde::{Deserialize, Serialize};

use crate::Network;

/// What an account's server supports. UIs read these flags and never branch on the network name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub network: Network,
    pub max_chars: u32,
    pub max_media: u8,
    pub max_alt_chars: u32,
    pub max_poll_options: u8,
    pub content_warnings: bool,
    pub visibility: bool,
    pub polls: bool,
    pub quotes: bool,
    pub edit_posts: bool,
    pub scheduled_posts: bool,
    pub bookmarks: bool,
    pub threadgate: bool,
    pub labelers: bool,
    pub custom_feeds: bool,
    pub lists: bool,
    pub follow_hashtags: bool,
    pub local_timeline: bool,
    pub federated_timeline: bool,
    pub language_tags: bool,
    pub video: bool,
}

impl Capabilities {
    /// Bluesky's documented limits: 300 graphemes, four images, 2000 characters of alt text.
    pub fn bluesky() -> Self {
        Self {
            network: Network::Bluesky,
            max_chars: 300,
            max_media: 4,
            max_alt_chars: 2000,
            max_poll_options: 0,
            content_warnings: false,
            visibility: false,
            polls: false,
            quotes: true,
            edit_posts: false,
            scheduled_posts: false,
            bookmarks: true,
            threadgate: true,
            labelers: true,
            custom_feeds: true,
            lists: true,
            follow_hashtags: false,
            local_timeline: false,
            federated_timeline: false,
            language_tags: true,
            video: true,
        }
    }

    /// A Mastodon baseline before `/api/v2/instance` is read. The instance's own limits replace these.
    pub fn mastodon_default() -> Self {
        Self {
            network: Network::Mastodon,
            max_chars: 500,
            max_media: 4,
            max_alt_chars: 1500,
            max_poll_options: 4,
            content_warnings: true,
            visibility: true,
            polls: true,
            quotes: false,
            edit_posts: true,
            scheduled_posts: true,
            bookmarks: true,
            threadgate: false,
            labelers: false,
            custom_feeds: false,
            lists: true,
            follow_hashtags: true,
            local_timeline: true,
            federated_timeline: true,
            language_tags: true,
            video: true,
        }
    }
}
