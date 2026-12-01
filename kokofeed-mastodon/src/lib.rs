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

pub use error::MastodonError;
pub use instance::{
    fetch_instance, parse_instance, parse_version, InstanceInfo, MediaLimits, Software, Version,
};

#[cfg(test)]
mod tests;
