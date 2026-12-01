//! Types shared by every Kokofeed crate and client.
//!
//! Both networks map onto these types. Where one network has something the
//! other lacks, the type carries it as an `Option` or a variant and
//! [`Capabilities`] says whether the network supports it. Nothing is reduced to
//! the lowest common denominator.

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

mod account;
mod capabilities;
mod feed;
mod notification;
mod post;
mod richtext;

pub use account::*;
pub use capabilities::*;
pub use feed::*;
pub use notification::*;
pub use post::*;
pub use richtext::*;

/// The product name shown to people. Rename the project by changing
/// `brand.json` and running `scripts/rename.py`; a test keeps this in sync.
pub const APP_NAME: &str = "Kokofeed";

/// Lowercase form used in package names, file names and URL schemes.
pub const APP_SLUG: &str = "kokofeed";

#[cfg(test)]
mod tests;
