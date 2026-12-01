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

mod error;
mod instance;
mod oauth;

pub use error::MastodonError;
pub use instance::{
    fetch_instance, parse_instance, parse_version, InstanceInfo, MediaLimits, Software, Version,
};

pub use oauth::{
    authorize_url, exchange_code, parse_callback, register_app, revoke, state_from_random,
    AppCredentials, Pkce, Token, SCOPES,
};

#[cfg(test)]
mod tests;
