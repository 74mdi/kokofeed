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

mod discovery;
mod dpop;
mod error;
mod identity;

pub use discovery::{
    discover_auth_server, parse_auth_server, parse_protected_resource, AuthServer,
};
pub use dpop::{new_jti, DpopKey, ProofParams};
pub use error::AtprotoError;
pub use identity::{
    fetch_did_document, is_valid_did, is_valid_handle, normalize_handle, parse_did_document,
    resolve_handle, resolve_identity, DidDocument, Identity, PUBLIC_RESOLVER,
};

#[cfg(test)]
mod tests;
