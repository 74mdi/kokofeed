//! A client for Mastodon and Mastodon-API-compatible servers (GoToSocial, Pleroma, Akkoma
//! are best effort). Everything goes through a [`kokofeed_http::Transport`].

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

mod api;
mod compose;
mod error;
mod html;
mod instance;
mod mapping;
mod oauth;
mod push;
mod social;
mod stream;

pub use api::{MastodonApi, NewPoll, NewPost};
pub use compose::{ScheduledPost, UploadedMedia};
pub use error::MastodonError;
pub use instance::{
    fetch_instance, parse_instance, parse_version, InstanceInfo, MediaLimits, Software, Version,
};
pub use push::{parse_push_payload, PushAlerts, PushKeys, PushPayload};
pub use social::{ListInfo, SearchKind, SearchResults};
pub use stream::{parse_stream_event, stream_url, StreamEvent, StreamKind};

pub use html::html_to_rich_text;
pub use mapping::{next_cursor, parse_account, parse_status, parse_statuses, ParsedStatuses};
pub use oauth::{
    authorize_url, exchange_code, parse_callback, register_app, revoke, state_from_random,
    AppCredentials, Pkce, Token, SCOPES,
};

#[cfg(test)]
mod tests;
