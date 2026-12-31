//! Remembers the look between runs, in a small JSON file in the user's config directory.

use std::path::{Path, PathBuf};

use kokofeed_design::{Preset, Radii};
use serde::{Deserialize, Serialize};

/// The theme preset, the accent and the corner shape as they were last chosen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Prefs {
    /// Preset key: dark, light, amoled or contrast.
    pub theme: String,
    /// An accent as #rrggbb, or none to keep the theme's own.
    pub accent: Option<String>,
    /// Corner shape key: sharp, rounded or pill.
    pub shape: String,
    /// An imported theme file, as its text, or empty for none.
    pub custom: String,
    /// The typeface: mono for the bundled Paper Mono, system for the platform's own.
    pub font: String,
    /// Whether sign-ins are kept in a file only this account can read, instead of the system
    /// keystore. Off unless the person chose it on a machine whose keystore did not answer.
    pub file_store: bool,
    /// The account the window last acted as, by its id. Empty until a person chooses one, and a
    /// choice whose account is gone falls back to the first account held.
    pub active: Option<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: Preset::Dark.key().to_owned(),
            accent: None,
            shape: "sharp".to_owned(),
            custom: String::new(),
            font: "mono".to_owned(),
            file_store: false,
            active: None,
        }
    }
}

impl Prefs {
    /// Reads the saved look, falling back to the default when there is no file or it is unusable.
    pub fn load() -> Self {
        match path() {
            Some(path) => Self::load_from(&path),
            None => Self::default(),
        }
    }

    /// Reads a saved look from a file. A missing or unreadable file gives the default.
    pub fn load_from(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(_) => Self::default(),
        }
    }

    /// Reads a saved look from JSON. Keys this build does not know are refused, and a broken
    /// file gives the default rather than a half applied theme.
    pub fn parse(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }

    /// Writes the look where the next run will find it.
    pub fn save(&self) -> Result<(), String> {
        let path = path().ok_or_else(|| "This system has no config directory.".to_owned())?;
        self.save_to(&path)
    }

    /// Writes the look to a file, creating the directory it lives in.
    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
        }
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Could not write the appearance: {e}"))?;
        std::fs::write(path, text).map_err(|e| format!("Could not save {}: {e}", path.display()))
    }

    /// The preset these choices name, or the dark theme for a key this build does not know.
    pub fn preset(&self) -> Preset {
        Preset::ALL
            .into_iter()
            .find(|p| p.key() == self.theme)
            .unwrap_or(Preset::Dark)
    }

    /// The corner shape these choices name, or sharp corners for a key this build does not know.
    pub fn radii(&self) -> Radii {
        match self.shape.as_str() {
            "rounded" => Radii::ROUNDED,
            "pill" => Radii::PILL,
            _ => Radii::SHARP,
        }
    }
}

/// Where an exported theme goes and an imported one is read from, unless the person types
/// another path in the window.
pub fn default_theme_path() -> String {
    path()
        .map(|file| file.with_file_name("kokofeed.kokotheme.json"))
        .map(|file| file.display().to_string())
        .unwrap_or_default()
}

/// Where the file store keeps its secrets, when the person chose that.
pub fn file_store_path() -> Option<PathBuf> {
    path().map(|file| file.with_file_name("secrets.kokofeed"))
}

/// Where the look is saved, when the system has somewhere to put it.
pub fn path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("KOKOFEED_CONFIG_DIR") {
        return Some(PathBuf::from(dir).join("appearance.json"));
    }
    platform_dir().map(|dir| dir.join("appearance.json"))
}

#[cfg(target_os = "windows")]
fn platform_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|base| PathBuf::from(base).join("kokofeed"))
}

#[cfg(target_os = "macos")]
fn platform_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(|home| {
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
        })
        .map(|base| base.join("kokofeed"))
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn platform_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .map(|base| base.join("kokofeed"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("kokofeed-prefs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn the_default_look_is_the_dark_theme_with_sharp_corners() {
        let prefs = Prefs::default();
        assert_eq!(prefs.preset(), Preset::Dark);
        assert_eq!(prefs.radii(), Radii::SHARP);
        assert_eq!(prefs.accent, None);
    }

    #[test]
    fn a_saved_look_comes_back() {
        let prefs = Prefs {
            theme: "light".to_owned(),
            accent: Some("#b897d8".to_owned()),
            shape: "pill".to_owned(),
            custom: String::new(),
            font: "system".to_owned(),
            file_store: false,
            active: None,
        };
        let text = serde_json::to_string(&prefs).unwrap_or_default();
        let back = Prefs::parse(&text);
        assert_eq!(back, prefs);
        assert_eq!(back.preset(), Preset::Light);
        assert_eq!(back.radii(), Radii::PILL);
    }

    #[test]
    fn a_file_round_trips_through_the_disk() {
        let dir = temp("round-trip");
        let file = dir.join("appearance.json");
        let prefs = Prefs {
            theme: "amoled".to_owned(),
            accent: None,
            shape: "rounded".to_owned(),
            custom: String::new(),
            font: "mono".to_owned(),
            file_store: false,
            active: None,
        };
        assert!(prefs.save_to(&file).is_ok());
        assert_eq!(Prefs::load_from(&file), prefs);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_file_and_a_broken_file_give_the_default() {
        let dir = temp("missing");
        assert_eq!(
            Prefs::load_from(&dir.join("nothing.json")),
            Prefs::default()
        );
        assert_eq!(Prefs::parse("{not json"), Prefs::default());
        assert_eq!(Prefs::parse("{\"colour\": \"red\"}"), Prefs::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unknown_theme_or_shape_falls_back_instead_of_failing() {
        let prefs = Prefs::parse("{\"theme\":\"neon\",\"shape\":\"hexagon\"}");
        assert_eq!(prefs.preset(), Preset::Dark);
        assert_eq!(prefs.radii(), Radii::SHARP);
    }

    #[test]
    fn the_config_path_ends_in_the_file_name() {
        if let Some(path) = path() {
            assert_eq!(
                path.file_name().and_then(|n| n.to_str()),
                Some("appearance.json")
            );
        }
    }
}
