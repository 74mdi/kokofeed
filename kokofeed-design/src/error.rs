use thiserror::Error;

/// Everything that can go wrong while reading, checking or importing a theme.
#[derive(Debug, Clone, Error, PartialEq)]
pub enum ThemeError {
    #[error("this is not a valid theme file: {0}")]
    Malformed(String),
    #[error("the theme is too large ({size} bytes, the limit is {limit})")]
    TooLarge { size: usize, limit: usize },
    #[error("this theme was made by a newer version (format {found}, this app reads format {supported})")]
    UnsupportedVersion { found: u32, supported: u32 },
    #[error("\"{value}\" is not a colour. Use #rrggbb or #rrggbbaa")]
    BadColor { value: String },
    #[error("{field} must be between {min} and {max}")]
    OutOfRange {
        field: &'static str,
        min: f32,
        max: f32,
    },
    #[error("the theme name must be 1 to 40 characters with no control characters")]
    BadName,
    #[error("the share string does not look like a Kokofeed theme")]
    BadShareString,
    #[error("the font file is not a TTF, OTF or WOFF2 font")]
    BadFontFormat,
    #[error("the font file is too large ({size} bytes, the limit is {limit})")]
    FontTooLarge { size: usize, limit: usize },
}
