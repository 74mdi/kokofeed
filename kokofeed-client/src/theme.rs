//! Maps a design-system theme onto an iced theme, so the desktop app uses the same colours as the
//! web and Android clients.

use iced::theme::Palette;
use iced::Color as IcedColor;
use kokofeed_design::{Color, Theme};

pub fn color(c: Color) -> IcedColor {
    IcedColor::from_rgba8(c.r, c.g, c.b, f32::from(c.a) / 255.0)
}

pub fn iced_theme(theme: &Theme) -> iced::Theme {
    let c = &theme.colors;
    iced::Theme::custom(
        theme.name.clone(),
        Palette {
            background: color(c.bg),
            text: color(c.ink),
            primary: color(c.accent),
            success: color(c.ok),
            warning: color(c.warn),
            danger: color(c.danger),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_theme_maps_its_background_and_accent() {
        let theme = Theme::default_theme().unwrap_or_else(|_| unreachable!());
        let mapped = iced_theme(&theme);
        let palette = mapped.palette();
        assert_eq!(palette.background, color(theme.colors.bg));
        assert_eq!(palette.primary, color(theme.colors.accent));
    }
}
