use crate::color::Color;
use crate::schema::{Colors, Theme};

/// WCAG contrast ratio of two opaque colours, 1.0 to 21.0.
pub fn contrast_ratio(a: Color, b: Color) -> f64 {
    let (la, lb) = (a.luminance(), b.luminance());
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// One pair of tokens that falls under the WCAG AA level it should meet.
#[derive(Debug, Clone, PartialEq)]
pub struct ContrastWarning {
    pub foreground: &'static str,
    pub background: &'static str,
    pub ratio: f64,
    pub required: f64,
}

/// Text needs 4.5. Muted text, the accent used for controls, and borders
/// of controls need 3.0.
const PAIRS: [(&str, &str, f64); 8] = [
    ("ink", "bg", 4.5),
    ("ink", "surface", 4.5),
    ("ink2", "bg", 4.5),
    ("ink3", "bg", 3.0),
    ("link", "bg", 4.5),
    ("danger", "bg", 4.5),
    ("accent", "bg", 3.0),
    ("on_accent", "accent", 4.5),
];

fn token(c: &Colors, name: &str) -> Color {
    match name {
        "ink" => c.ink,
        "ink2" => c.ink2,
        "ink3" => c.ink3,
        "link" => c.link,
        "danger" => c.danger,
        "accent" => c.accent,
        "on_accent" => c.on_accent,
        "surface" => c.surface,
        _ => c.bg,
    }
}

/// Pairs that miss WCAG AA. The caller shows these as a warning and never blocks the theme.
pub fn contrast_warnings(theme: &Theme) -> Vec<ContrastWarning> {
    let c = &theme.colors;
    PAIRS
        .iter()
        .filter_map(|&(fg, bg, required)| {
            let back = token(c, bg).over(c.bg);
            let ratio = contrast_ratio(token(c, fg).over(back), back);
            (ratio < required).then_some(ContrastWarning {
                foreground: fg,
                background: bg,
                ratio,
                required,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_on_white_is_21() {
        let r = contrast_ratio(Color::rgb(0, 0, 0), Color::rgb(255, 255, 255));
        assert!((r - 21.0).abs() < 1e-9);
    }

    #[test]
    fn identical_colours_are_1() {
        let c = Color::rgb(10, 20, 30);
        assert!((contrast_ratio(c, c) - 1.0).abs() < 1e-9);
    }
}
