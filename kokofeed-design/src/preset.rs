use std::collections::BTreeMap;

use serde::Deserialize;

use crate::color::Color;
use crate::contrast::contrast_ratio;
use crate::error::ThemeError;
use crate::schema::*;

/// `design/tokens.json` is the single source for the built-in themes, accents and shapes.
const TOKENS: &str = include_str!("../../design/tokens.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Dark,
    Light,
    Amoled,
    Contrast,
}

impl Preset {
    pub const ALL: [Preset; 4] = [
        Preset::Dark,
        Preset::Light,
        Preset::Amoled,
        Preset::Contrast,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Preset::Dark => "dark",
            Preset::Light => "light",
            Preset::Amoled => "amoled",
            Preset::Contrast => "contrast",
        }
    }
}

#[derive(Deserialize)]
struct Tokens {
    accents: BTreeMap<String, String>,
    themes: BTreeMap<String, PaletteTokens>,
}

#[derive(Deserialize)]
struct PaletteTokens {
    bg: Color,
    surface: Color,
    surface2: Color,
    highlight: Color,
    ink: Color,
    ink2: Color,
    ink3: Color,
    line: Color,
    accent: Color,
    #[serde(rename = "onAccent")]
    on_accent: Color,
    ok: Color,
    warn: Color,
    danger: Color,
    mention: Color,
    scrim: Color,
}

fn tokens() -> Result<Tokens, ThemeError> {
    serde_json::from_str(TOKENS)
        .map_err(|e| ThemeError::Malformed(format!("design/tokens.json: {e}")))
}

fn title_case(key: &str) -> String {
    let mut chars = key.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

impl Theme {
    /// A built-in theme. Sharp corners, Paper Mono, gutter rows, compact density.
    pub fn preset(preset: Preset) -> Result<Theme, ThemeError> {
        let t = tokens()?;
        let p = t.themes.get(preset.key()).ok_or_else(|| {
            ThemeError::Malformed(format!("design/tokens.json has no theme {}", preset.key()))
        })?;
        Ok(Theme {
            version: SCHEMA_VERSION,
            name: title_case(preset.key()),
            colors: Colors {
                bg: p.bg,
                surface: p.surface,
                surface2: p.surface2,
                highlight: p.highlight,
                ink: p.ink,
                ink2: p.ink2,
                ink3: p.ink3,
                line: p.line,
                accent: p.accent,
                on_accent: p.on_accent,
                link: p.accent,
                ok: p.ok,
                warn: p.warn,
                danger: p.danger,
                mention: p.mention,
                scrim: p.scrim,
            },
            radii: Radii::SHARP,
            font: FontChoice::PaperMono,
            font_scale: 1.0,
            line_height: 1.5,
            density: Density::Compact,
            timeline: TimelineLayout::Gutter,
            avatar_shape: AvatarShape::Rounded,
            media_shape: MediaShape::Rounded,
            motion: Motion::Full,
            show_counts: true,
            action_bar: ActionBarStyle::Icons,
            media_autoplay: Autoplay::WifiOnly,
        })
    }

    /// The default theme.
    pub fn default_theme() -> Result<Theme, ThemeError> {
        Theme::preset(Preset::Dark)
    }

    /// Set the accent, from a hex colour. The link colour follows it and the
    /// text on top of it flips between black and white, whichever reads better.
    /// A light accent on the light theme can miss AA; `contrast_warnings` says so.
    pub fn with_accent(mut self, hex: &str) -> Result<Theme, ThemeError> {
        let accent = Color::parse(hex)?;
        let (black, white) = (Color::rgb(0, 0, 0), Color::rgb(255, 255, 255));
        self.colors.accent = accent;
        self.colors.link = accent;
        self.colors.on_accent = if contrast_ratio(black, accent) >= contrast_ratio(white, accent) {
            black
        } else {
            white
        };
        Ok(self)
    }
}

/// The named accent presets, as (name, colour).
pub fn accent_presets() -> Result<Vec<(String, Color)>, ThemeError> {
    tokens()?
        .accents
        .into_iter()
        .map(|(k, v)| Ok((k, Color::parse(&v)?)))
        .collect()
}

/// The corner shape the appearance controls offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Sharp,
    Rounded,
    Pill,
}

impl Shape {
    pub const ALL: [Shape; 3] = [Shape::Sharp, Shape::Rounded, Shape::Pill];

    /// The key this shape is written as in a saved look.
    pub fn key(self) -> &'static str {
        match self {
            Shape::Sharp => "sharp",
            Shape::Rounded => "rounded",
            Shape::Pill => "pill",
        }
    }

    /// The corner radii this shape draws with.
    pub fn radii(self) -> Radii {
        match self {
            Shape::Sharp => Radii::SHARP,
            Shape::Rounded => Radii::ROUNDED,
            Shape::Pill => Radii::PILL,
        }
    }

    /// The shape a saved key names, or sharp corners for a key this build does not know.
    pub fn from_key(key: &str) -> Shape {
        Shape::ALL
            .into_iter()
            .find(|shape| shape.key() == key)
            .unwrap_or(Shape::Sharp)
    }
}

/// A theme from the three choices the appearance controls offer: a preset, an accent that
/// replaces the preset's own, and a corner shape.
pub fn compose(preset: Preset, accent: Option<&str>, shape: Shape) -> Result<Theme, ThemeError> {
    let theme = Theme::preset(preset)?;
    let mut theme = match accent {
        Some(hex) => theme.with_accent(hex)?,
        None => theme,
    };
    theme.radii = shape.radii();
    Ok(theme)
}
