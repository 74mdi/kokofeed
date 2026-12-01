use serde::{Deserialize, Serialize};

use crate::color::Color;
use crate::error::ThemeError;

/// The theme format this build reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

/// A complete theme. Every field is plain data, so clients read it at runtime.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    pub version: u32,
    pub name: String,
    pub colors: Colors,
    pub radii: Radii,
    pub font: FontChoice,
    /// Multiplies every font size. 0.8 to 1.6.
    pub font_scale: f32,
    /// Line height as a multiple of font size. 1.0 to 2.0.
    pub line_height: f32,
    pub density: Density,
    pub timeline: TimelineLayout,
    pub avatar_shape: AvatarShape,
    pub media_shape: MediaShape,
    pub motion: Motion,
    pub show_counts: bool,
    pub action_bar: ActionBarStyle,
    pub media_autoplay: Autoplay,
}

/// The full colour token set. Muted text comes in two steps, `ink2` and `ink3`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Colors {
    pub bg: Color,
    pub surface: Color,
    pub surface2: Color,
    pub highlight: Color,
    pub ink: Color,
    pub ink2: Color,
    pub ink3: Color,
    pub line: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub link: Color,
    pub ok: Color,
    pub warn: Color,
    pub danger: Color,
    pub mention: Color,
    pub scrim: Color,
}

/// Corner radii in logical pixels, 0 to 48.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Radii {
    pub sm: u8,
    pub md: u8,
    pub lg: u8,
    pub row: u8,
}

impl Radii {
    pub const SHARP: Radii = Radii {
        sm: 3,
        md: 5,
        lg: 10,
        row: 4,
    };
    pub const ROUNDED: Radii = Radii {
        sm: 8,
        md: 14,
        lg: 22,
        row: 10,
    };
    pub const PILL: Radii = Radii {
        sm: 16,
        md: 22,
        lg: 30,
        row: 18,
    };
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FontChoice {
    /// The bundled Paper Mono.
    PaperMono,
    /// The platform's default UI font.
    System,
    /// The platform's default monospace font.
    SystemMono,
    /// A font file the person added. The clients store the bytes by `id`
    /// and check them with `validate_font_bytes` before use.
    Custom { id: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    Compact,
    Comfortable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimelineLayout {
    Gutter,
    Cards,
    Compact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AvatarShape {
    Circle,
    Rounded,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaShape {
    Rounded,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    Full,
    Reduced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionBarStyle {
    /// Icons only, packed to the left.
    Icons,
    /// Icons spread across the row.
    Spread,
    /// Icons with a label under each.
    Labeled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Autoplay {
    Always,
    WifiOnly,
    Never,
}

pub const NAME_MAX: usize = 40;
const SCALE: (f32, f32) = (0.8, 1.6);
const LINE: (f32, f32) = (1.0, 2.0);
const RADIUS_MAX: u8 = 48;

impl Theme {
    /// Check every range and rule that serde cannot express.
    pub fn validate(&self) -> Result<(), ThemeError> {
        if self.version != SCHEMA_VERSION {
            return Err(ThemeError::UnsupportedVersion {
                found: self.version,
                supported: SCHEMA_VERSION,
            });
        }
        let name_len = self.name.chars().count();
        if name_len == 0 || name_len > NAME_MAX || self.name.chars().any(char::is_control) {
            return Err(ThemeError::BadName);
        }
        in_range("font_scale", self.font_scale, SCALE)?;
        in_range("line_height", self.line_height, LINE)?;
        let r = self.radii;
        if [r.sm, r.md, r.lg, r.row].iter().any(|v| *v > RADIUS_MAX) {
            return Err(ThemeError::OutOfRange {
                field: "radii",
                min: 0.0,
                max: f32::from(RADIUS_MAX),
            });
        }
        if let FontChoice::Custom { id } = &self.font {
            let ok = !id.is_empty()
                && id.len() <= 64
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            if !ok {
                return Err(ThemeError::Malformed(
                    "custom font id must be 1 to 64 letters, digits, - or _".into(),
                ));
            }
        }
        Ok(())
    }
}

fn in_range(field: &'static str, v: f32, (min, max): (f32, f32)) -> Result<(), ThemeError> {
    if v.is_finite() && v >= min && v <= max {
        Ok(())
    } else {
        Err(ThemeError::OutOfRange { field, min, max })
    }
}
