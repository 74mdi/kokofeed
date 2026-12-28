use super::*;

fn dark() -> Theme {
    Theme::preset(Preset::Dark).unwrap()
}

#[test]
fn every_preset_loads_and_validates() {
    for p in Preset::ALL {
        let t = Theme::preset(p).unwrap();
        t.validate().unwrap();
        assert_eq!(t.radii, Radii::SHARP);
    }
}

#[test]
fn accent_presets_parse() {
    let accents = accent_presets().unwrap();
    assert_eq!(accents.len(), 6);
    assert!(accents.iter().any(|(k, _)| k == "blue"));
}

#[test]
fn json_round_trips() {
    let t = dark().with_accent("#d897b8").unwrap();
    assert_eq!(Theme::from_json(&t.to_json().unwrap()).unwrap(), t);
}

#[test]
fn share_string_round_trips() {
    let mut t = Theme::preset(Preset::Light).unwrap();
    t.font = FontChoice::Custom {
        id: "my-font_1".into(),
    };
    let s = t.to_share_string().unwrap();
    assert!(s.starts_with("kokotheme1:"));
    assert_eq!(Theme::from_share_string(&format!("  {s}\n")).unwrap(), t);
}

#[test]
fn bad_share_strings_are_rejected() {
    for bad in [
        "",
        "hello",
        "kokotheme1:",
        "kokotheme1:!!!",
        "kokotheme2:abcd",
    ] {
        assert_eq!(
            Theme::from_share_string(bad),
            Err(ThemeError::BadShareString),
            "{bad}"
        );
    }
    let huge = format!("kokotheme1:{}", "A".repeat(20_000));
    assert!(matches!(
        Theme::from_share_string(&huge),
        Err(ThemeError::TooLarge { .. })
    ));
}

#[test]
fn unknown_fields_and_bad_colours_are_rejected() {
    let mut v: serde_json::Value = serde_json::from_str(&dark().to_json().unwrap()).unwrap();
    v["css"] = "body{}".into();
    assert!(matches!(
        Theme::from_json(&v.to_string()),
        Err(ThemeError::Malformed(_))
    ));
    let mut v: serde_json::Value = serde_json::from_str(&dark().to_json().unwrap()).unwrap();
    v["colors"]["bg"] = "red".into();
    assert!(
        matches!(Theme::from_json(&v.to_string()), Err(ThemeError::Malformed(m)) if m.contains("not a colour"))
    );
}

#[test]
fn newer_version_gets_its_own_error() {
    let mut v: serde_json::Value = serde_json::from_str(&dark().to_json().unwrap()).unwrap();
    v["version"] = 2.into();
    v["somethingNew"] = true.into();
    assert_eq!(
        Theme::from_json(&v.to_string()),
        Err(ThemeError::UnsupportedVersion {
            found: 2,
            supported: 1
        })
    );
}

#[test]
fn ranges_and_names_are_enforced() {
    let mut t = dark();
    t.font_scale = 3.0;
    assert!(matches!(
        t.validate(),
        Err(ThemeError::OutOfRange {
            field: "font_scale",
            ..
        })
    ));
    t.font_scale = f32::NAN;
    assert!(t.validate().is_err());
    let mut t = dark();
    t.radii.md = 49;
    assert!(t.validate().is_err());
    let mut t = dark();
    t.name = String::new();
    assert_eq!(t.validate(), Err(ThemeError::BadName));
    t.name = "a\u{7}b".into();
    assert_eq!(t.validate(), Err(ThemeError::BadName));
    t.name = "x".repeat(41);
    assert_eq!(t.validate(), Err(ThemeError::BadName));
    let mut t = dark();
    t.font = FontChoice::Custom {
        id: "../etc/passwd".into(),
    };
    assert!(t.validate().is_err());
}

#[test]
fn oversized_file_is_refused_before_parsing() {
    let big = " ".repeat(FILE_MAX_BYTES + 1);
    assert!(matches!(
        Theme::from_json(&big),
        Err(ThemeError::TooLarge { .. })
    ));
}

#[test]
fn broken_file_falls_back_to_default() {
    let loaded = load_or_default("{ nope").unwrap();
    assert!(loaded.error.is_some());
    assert_eq!(loaded.theme, dark());
    let good = Theme::preset(Preset::Amoled).unwrap();
    let loaded = load_or_default(&good.to_json().unwrap()).unwrap();
    assert!(loaded.error.is_none());
    assert_eq!(loaded.theme, good);
}

#[test]
fn built_in_themes_meet_aa() {
    for p in Preset::ALL {
        let t = Theme::preset(p).unwrap();
        let w = contrast_warnings(&t);
        assert!(w.is_empty(), "{p:?}: {w:?}");
    }
}

#[test]
fn low_contrast_theme_warns_but_stays_valid() {
    let mut t = dark();
    t.colors.ink = t.colors.bg;
    t.validate().unwrap();
    let w = contrast_warnings(&t);
    assert!(w
        .iter()
        .any(|w| w.foreground == "ink" && w.background == "bg"));
}

#[test]
fn accent_picks_readable_text_colour() {
    let light_accent = dark().with_accent("#ffe14d").unwrap();
    assert_eq!(light_accent.colors.on_accent, Color::rgb(0, 0, 0));
    let dark_accent = dark().with_accent("#1a2f5a").unwrap();
    assert_eq!(dark_accent.colors.on_accent, Color::rgb(255, 255, 255));
    assert!(dark().with_accent("blue").is_err());
}

#[test]
fn compose_applies_the_accent_and_the_shape() {
    let theme = compose(Preset::Light, Some("#b897d8"), Shape::Pill).unwrap();
    assert_eq!(theme.radii, Radii::PILL);
    assert_eq!(theme.colors.accent.to_hex(), "#b897d8");
    assert_eq!(theme.colors.link.to_hex(), "#b897d8");
}

#[test]
fn compose_without_an_accent_keeps_the_presets_own() {
    let plain = Theme::preset(Preset::Dark).unwrap();
    let theme = compose(Preset::Dark, None, Shape::Rounded).unwrap();
    assert_eq!(theme.colors.accent, plain.colors.accent);
    assert_eq!(theme.radii, Radii::ROUNDED);
}

#[test]
fn compose_refuses_an_accent_it_cannot_read() {
    assert!(compose(Preset::Dark, Some("not a colour"), Shape::Sharp).is_err());
}

#[test]
fn every_shape_key_round_trips() {
    for shape in Shape::ALL {
        assert_eq!(Shape::from_key(shape.key()), shape);
    }
    assert_eq!(Shape::from_key("hexagon"), Shape::Sharp);
}
