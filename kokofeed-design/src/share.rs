use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;

use crate::error::ThemeError;
use crate::preset::Preset;
use crate::schema::{Theme, SCHEMA_VERSION};

/// Largest `.kokotheme.json` file the app reads.
pub const FILE_MAX_BYTES: usize = 64 * 1024;
const SHARE_PREFIX: &str = "kokotheme1:";
const SHARE_MAX_CHARS: usize = 16 * 1024;

impl Theme {
    /// The text of a `.kokotheme.json` file.
    pub fn to_json(&self) -> Result<String, ThemeError> {
        serde_json::to_string_pretty(self).map_err(|e| ThemeError::Malformed(e.to_string()))
    }

    /// Read and check a `.kokotheme.json` file.
    pub fn from_json(text: &str) -> Result<Theme, ThemeError> {
        if text.len() > FILE_MAX_BYTES {
            return Err(ThemeError::TooLarge {
                size: text.len(),
                limit: FILE_MAX_BYTES,
            });
        }
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|e| ThemeError::Malformed(e.to_string()))?;
        let found = value.get("version").and_then(serde_json::Value::as_u64);
        if let Some(v) = found.filter(|v| *v != u64::from(SCHEMA_VERSION)) {
            return Err(ThemeError::UnsupportedVersion {
                found: u32::try_from(v).unwrap_or(u32::MAX),
                supported: SCHEMA_VERSION,
            });
        }
        let theme: Theme =
            serde_json::from_value(value).map_err(|e| ThemeError::Malformed(e.to_string()))?;
        theme.validate()?;
        Ok(theme)
    }

    /// A copyable one-line form of the theme.
    pub fn to_share_string(&self) -> Result<String, ThemeError> {
        let json = serde_json::to_string(self).map_err(|e| ThemeError::Malformed(e.to_string()))?;
        Ok(format!("{SHARE_PREFIX}{}", URL_SAFE_NO_PAD.encode(json)))
    }

    pub fn from_share_string(text: &str) -> Result<Theme, ThemeError> {
        let text = text.trim();
        if text.chars().count() > SHARE_MAX_CHARS {
            return Err(ThemeError::TooLarge {
                size: text.len(),
                limit: SHARE_MAX_CHARS,
            });
        }
        let body = text
            .strip_prefix(SHARE_PREFIX)
            .ok_or(ThemeError::BadShareString)?;
        if body.is_empty() {
            return Err(ThemeError::BadShareString);
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(body)
            .map_err(|_| ThemeError::BadShareString)?;
        let json = String::from_utf8(bytes).map_err(|_| ThemeError::BadShareString)?;
        Theme::from_json(&json)
    }
}

/// The result of loading a theme that may be bad.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub theme: Theme,
    /// Set when the input was rejected and the default theme is in use.
    pub error: Option<ThemeError>,
}

/// Read a stored theme and fall back to the default if it is broken, so a bad
/// file never stops the app from starting.
pub fn load_or_default(text: &str) -> Result<Loaded, ThemeError> {
    match Theme::from_json(text) {
        Ok(theme) => Ok(Loaded { theme, error: None }),
        Err(error) => Ok(Loaded {
            theme: Theme::preset(Preset::Dark)?,
            error: Some(error),
        }),
    }
}
