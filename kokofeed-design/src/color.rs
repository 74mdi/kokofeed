use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::ThemeError;

/// An sRGB colour with alpha. Serialised as `#rrggbb` or `#rrggbbaa`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub fn parse(text: &str) -> Result<Self, ThemeError> {
        let bad = || ThemeError::BadColor {
            value: text.chars().take(16).collect(),
        };
        let hex = text.strip_prefix('#').ok_or_else(bad)?;
        if !hex.is_ascii() || !(hex.len() == 6 || hex.len() == 8) {
            return Err(bad());
        }
        let byte = |i: usize| -> Result<u8, ThemeError> {
            let pair = hex.get(i..i + 2).ok_or_else(bad)?;
            u8::from_str_radix(pair, 16).map_err(|_| bad())
        };
        let a = if hex.len() == 8 { byte(6)? } else { 255 };
        Ok(Self {
            r: byte(0)?,
            g: byte(2)?,
            b: byte(4)?,
            a,
        })
    }

    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }

    /// Lay this colour over an opaque background.
    pub fn over(self, bg: Color) -> Color {
        let mix = |f: u8, b: u8| {
            let a = u32::from(self.a);
            ((u32::from(f) * a + u32::from(b) * (255 - a) + 127) / 255) as u8
        };
        Color::rgb(mix(self.r, bg.r), mix(self.g, bg.g), mix(self.b, bg.b))
    }

    /// WCAG relative luminance of the colour ignoring alpha.
    pub fn luminance(self) -> f64 {
        let lin = |c: u8| {
            let v = f64::from(c) / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }
}

impl Serialize for Color {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Color::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_prints_both_forms() {
        assert_eq!(
            Color::parse("#8fb4e8").unwrap(),
            Color::rgb(0x8f, 0xb4, 0xe8)
        );
        let c = Color::parse("#ffffff14").unwrap();
        assert_eq!(c.a, 0x14);
        assert_eq!(c.to_hex(), "#ffffff14");
    }

    #[test]
    fn rejects_junk() {
        for bad in [
            "",
            "fff",
            "#fff",
            "#12345g",
            "#1234567",
            "rgb(0,0,0)",
            "#ééé",
        ] {
            assert!(Color::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn alpha_composites_over_background() {
        let line = Color::parse("#ffffff14").unwrap().over(Color::rgb(0, 0, 0));
        assert_eq!(line, Color::rgb(20, 20, 20));
    }
}
