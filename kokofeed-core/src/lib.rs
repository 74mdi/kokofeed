//! What every client needs above the protocol crates: a place for secrets, the list of
//! signed-in accounts, and merging several accounts into one timeline.

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

mod accounts;
mod merge;
mod secrets;

pub use accounts::{AccountBook, CoreError, Credentials};
pub use merge::{merge_home, MergedItem, MergedPage};
pub use secrets::{MemorySecrets, SecretError, SecretStore};

#[cfg(test)]
mod tests;
