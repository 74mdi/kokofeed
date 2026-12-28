//! The Kokofeed theme schema. Clients read a [`Theme`] at runtime, so nothing
//! about the look is fixed at build time. There is no user CSS and no code in a theme.

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

mod color;
mod contrast;
mod error;
mod font;
mod preset;
mod schema;
mod share;

pub use color::Color;
pub use contrast::{contrast_ratio, contrast_warnings, ContrastWarning};
pub use error::ThemeError;
pub use font::{validate_font_bytes, FONT_MAX_BYTES};
pub use preset::{accent_presets, compose, Preset, Shape};
pub use schema::*;
pub use share::{load_or_default, Loaded, FILE_MAX_BYTES};

#[cfg(test)]
mod tests;
