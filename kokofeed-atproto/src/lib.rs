//! A client for Bluesky and other AT Protocol servers. Everything goes through a
//! [`kokofeed_http::Transport`].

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
mod discovery;
mod dpop;
mod error;
mod identity;
mod mapping;
mod oauth;
mod xrpc;

pub use api::{BlueskyApi, RecordRef};
pub use compose::{Draft, ImageUpload};
pub use discovery::{
    discover_auth_server, parse_auth_server, parse_protected_resource, AuthServer,
};
pub use dpop::{new_jti, DpopKey, ProofParams};
pub use error::AtprotoError;
pub use identity::{
    fetch_did_document, is_valid_did, is_valid_handle, normalize_handle, parse_did_document,
    resolve_handle, resolve_identity, DidDocument, Identity, PUBLIC_RESOLVER,
};
pub use mapping::{
    map_feed, map_post, map_profile, map_thread, rich_text, FeedResponse, PostView, ProfileView,
};
pub use oauth::{
    begin_login, finish_login, refresh_session, revoke_session, scope_for, JtiSource, LoginRandom,
    OAuthClient, PendingLogin, Session,
};
pub use xrpc::AuthedClient;

#[cfg(test)]
mod tests;
