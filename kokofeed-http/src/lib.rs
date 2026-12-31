//! HTTP for every Kokofeed crate. Protocol code talks to a [`Transport`], so the same
//! code runs on reqwest, in the browser and against scripted fakes in tests.

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

pub mod cert;
mod client;
mod error;
#[cfg(feature = "native")]
mod native;
#[cfg(any(test, feature = "test-util"))]
pub mod testing;
mod types;
mod url_check;

pub use cert::{classify, Refusal, RefusalClass};
pub use client::{Client, MAX_ATTEMPTS};
pub use error::{advice_for, NetError};
#[cfg(feature = "native")]
pub use native::NativeTransport;
pub use types::{BoxFuture, Limits, Method, Request, Response, Transport};
pub use url_check::{origin_from_input, parse_public_https};

#[cfg(test)]
mod tests;
