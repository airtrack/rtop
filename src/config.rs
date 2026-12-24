//! Lightweight persistent user preferences stored in macOS Application Support.

use std::fs;
use std::path::{Path, PathBuf};

use crate::i18n::{Locale, Strings};

/// Available color palette presets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ThemePreset {
    #[default]
    System,
    TokyoNight,
    Dracula,
    Nord,
    Catppuccin,
}

impl ThemePreset {
    pub fn next(self) -> Self {
        match self {
            Self::System => Self::TokyoNight,
            Self::TokyoNight => Self::Dracula,
            Self::Dracula => Self::Nord,
            Self::Nord => Self::Catppuccin,
            Self::Catppuccin => Self::System,
        }
    }

    pub fn label(self, s: &Strings) -> &'static str {
        match self {
            Self::System => s.theme_system,
            Self::TokyoNight => "Tokyo Night",
            Self::Dracula => "Dracula",
            Self::Nord => "Nord",
            Self::Catppuccin => "Catppuccin",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::TokyoNight => "tokyo_night",
            Self::Dracula => "dracula",
            Self::Nord => "nord",
            Self::Catppuccin => "catppuccin",
        }
    }

    pub fn from_key(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "tokyo_night" => Self::TokyoNight,
            "dracula" => Self::Dracula,
            "nord" => Self::Nord,
            "catppuccin" => Self::Catppuccin,
            _ => Self::System,
        }
    }
}

/// Persisted UI and collector preferences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppSettings {
    pub locale: Option<Locale>,
    pub theme_preset: ThemePreset,
    pub dark_mode: Option<bool>,
    pub interval_ms: u64,
    pub background_throttle: bool,
    pub sidebar_collapsed: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            locale: None,
            theme_preset: ThemePreset::System,
            dark_mode: None,
            interval_ms: 1000,
            background_throttle: true,
            sidebar_collapsed: false,
        }
    }
}

impl AppSettings {
    /// Returns the default config file path (`~/Library/Application Support/rtop/settings.conf`).
    pub fn default_path() -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("rtop")
                .join("settings.conf"),
        )
    }

    /// Loads preferences from the default path, falling back to defaults if missing or unreadable.
    pub fn load() -> Self {
        Self::default_path()
            .and_then(|path| fs::read_to_string(path).ok())
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    /// Saves preferences to the default path, ignoring filesystem errors in restricted sandboxes.
    pub fn save(&self) {
        if let Some(path) = Self::default_path() {
            let _ = self.save_to(&path);
        }
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, self.serialize())
    }

    fn serialize(&self) -> String {
        let mut lines = Vec::with_capacity(6);
        if let Some(locale) = self.locale {
            let code = match locale {
                Locale::En => "en",
                Locale::Zh => "zh",
            };
            lines.push(format!("locale={code}"));
        }
        lines.push(format!("theme_preset={}", self.theme_preset.key()));
        if let Some(dark) = self.dark_mode {
            lines.push(format!("dark_mode={dark}"));
        }
        lines.push(format!("interval_ms={}", self.interval_ms));
        lines.push(format!("background_throttle={}", self.background_throttle));
        lines.push(format!("sidebar_collapsed={}", self.sidebar_collapsed));
        lines.join("\n") + "\n"
    }

    fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let Some((key, value)) = trimmed.split_once('=') else {
                continue;
            };
            let val = value.trim();
            match key.trim() {
                "locale" => {
                    settings.locale = match val {
                        "en" => Some(Locale::En),
                        "zh" => Some(Locale::Zh),
                        _ => None,
                    };
                }
                "theme_preset" => {
                    settings.theme_preset = ThemePreset::from_key(val);
                }
                "dark_mode" => {
                    settings.dark_mode = val.parse::<bool>().ok();
                }
                "interval_ms" => {
                    if let Ok(ms) = val.parse::<u64>() {
                        settings.interval_ms = match ms {
                            500 => 500,
                            2000 => 2000,
                            _ => 1000,
                        };
                    }
                }
                "background_throttle" => {
                    if let Ok(flag) = val.parse::<bool>() {
                        settings.background_throttle = flag;
                    }
                }
                "sidebar_collapsed" => {
                    if let Ok(flag) = val.parse::<bool>() {
                        settings.sidebar_collapsed = flag;
                    }
                }
                _ => {}
            }
        }
        settings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip_serialize_parse() {
        let orig = AppSettings {
            locale: Some(Locale::Zh),
            theme_preset: ThemePreset::TokyoNight,
            dark_mode: Some(true),
            interval_ms: 500,
            background_throttle: false,
            sidebar_collapsed: true,
        };
        let encoded = orig.serialize();
        let decoded = AppSettings::parse(&encoded);
        assert_eq!(orig, decoded);
    }

    #[test]
    fn theme_preset_cycles_all_variants() {
        let mut preset = ThemePreset::System;
        for _ in 0..5 {
            preset = preset.next();
        }
        assert_eq!(preset, ThemePreset::System);
    }
}
