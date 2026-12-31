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
mod hub;
mod merge;
mod people;
mod redact;
mod secrets;

pub use accounts::{AccountBook, CoreError, Credentials};
pub use hub::{Entropy, Hub, Interaction, Outgoing, UnifiedHome};
pub use merge::{merge_home, MergedItem, MergedPage};
pub use people::{Relation, SearchPage};
pub use redact::redacted_for_log;
pub use secrets::{FileSecrets, MemorySecrets, SecretError, SecretStore};

#[cfg(test)]
mod tests;
