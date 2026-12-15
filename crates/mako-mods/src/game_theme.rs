//! The look the game currently uses, read from its saved mod settings, and the launcher look that fits it.

use std::path::Path;

use crate::config::{DEFAULT_ACCENT, MenuTheme, ModConfig};
use crate::launcher_theme::{LauncherPalette, LauncherTheme};

const MODS_DIR: &str = "mods";

/// What a `.makotheme` leaves in the game's settings: the menu preset and the accent colour. The launcher section
/// of a theme is not stored there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameTheme {
    pub menu_theme: MenuTheme,
    pub accent: u32,
}

impl GameTheme {
    pub fn from_config(config: &ModConfig) -> Self {
        Self {
            menu_theme: config.menu_theme,
            accent: config.accent & 0xff_ffff,
        }
    }

    /// The theme of the player who played last: the newest settings file in the `mods` folder of the game's
    /// config folder. `None` when there is no readable file, so a new install keeps the default look.
    pub fn read(config_dir: &Path) -> Option<Self> {
        let newest = std::fs::read_dir(config_dir.join(MODS_DIR))
            .ok()?
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
            .filter_map(|entry| {
                let meta = entry.metadata().ok().filter(std::fs::Metadata::is_file)?;
                Some((meta.modified().ok()?, entry.path()))
            })
            .max()?;
        ModConfig::load(&newest.1)
            .ok()
            .map(|config| Self::from_config(&config))
    }

    /// The launcher look for the menu preset. A custom accent colour replaces the preset's.
    pub fn launcher(&self) -> LauncherTheme {
        let mut palette = preset_palette(self.menu_theme);
        if self.accent != DEFAULT_ACCENT {
            palette.accent = Some(self.accent);
        }
        LauncherTheme {
            palette,
            ..LauncherTheme::default()
        }
    }
}

fn preset_palette(theme: MenuTheme) -> LauncherPalette {
    let colors = |bg, surface, surface_hover, text, text_dim, accent| LauncherPalette {
        bg: Some(bg),
        surface: Some(surface),
        surface_hover: Some(surface_hover),
        text: Some(text),
        text_dim: Some(text_dim),
        accent: Some(accent),
        ..LauncherPalette::default()
    };
    match theme {
        MenuTheme::Default => LauncherPalette::default(),
        MenuTheme::Sakura => colors(0x180d14, 0x23141d, 0x3a2231, 0xfdeef4, 0xb58a9f, 0xe0508a),
        MenuTheme::Autumn => colors(0x16100a, 0x211810, 0x382919, 0xf8eddc, 0xb39a78, 0xe07a2f),
        MenuTheme::Winter => colors(0x0a1118, 0x111b25, 0x1d2f40, 0xeaf5ff, 0x8aa6bd, 0x5ab4e8),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn config(menu_theme: MenuTheme, accent: u32) -> ModConfig {
        let mut config = ModConfig::default();
        config.menu_theme = menu_theme;
        config.accent = accent;
        config
    }

    #[test]
    fn the_default_menu_keeps_the_default_launcher_look() {
        let theme = GameTheme::from_config(&config(MenuTheme::Default, DEFAULT_ACCENT));
        assert_eq!(theme.launcher(), LauncherTheme::default());
    }

    #[test]
    fn every_preset_has_its_own_palette() {
        let palettes: Vec<_> = MenuTheme::ALL
            .iter()
            .map(|theme| GameTheme::from_config(&config(*theme, DEFAULT_ACCENT)).launcher())
            .collect();
        for (i, a) in palettes.iter().enumerate() {
            for b in &palettes[i + 1..] {
                assert_ne!(a, b);
            }
        }
        let sakura = &palettes[1].palette;
        assert_eq!(sakura.accent, Some(0xe0508a));
        assert!(sakura.bg.is_some() && sakura.surface.is_some() && sakura.text.is_some());
    }

    #[test]
    fn a_custom_accent_replaces_the_preset_accent() {
        let theme = GameTheme::from_config(&config(MenuTheme::Winter, 0x123456));
        assert_eq!(theme.launcher().palette.accent, Some(0x123456));
        assert_eq!(theme.launcher().palette.bg, Some(0x0a1118));
        let plain = GameTheme::from_config(&config(MenuTheme::Default, 0x123456));
        assert_eq!(plain.launcher().palette.accent, Some(0x123456));
        assert_eq!(plain.launcher().palette.bg, None);
    }

    #[test]
    fn reads_the_newest_settings_file() {
        let dir = std::env::temp_dir().join(format!("mako-game-theme-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(GameTheme::read(&dir), None);
        let mods = dir.join(MODS_DIR);
        std::fs::create_dir_all(&mods).unwrap();
        assert_eq!(GameTheme::read(&dir), None);
        config(MenuTheme::Autumn, DEFAULT_ACCENT)
            .save(&mods.join("old.json"))
            .unwrap();
        std::fs::write(mods.join("notes.txt"), b"x").unwrap();
        assert_eq!(
            GameTheme::read(&dir).map(|theme| theme.menu_theme),
            Some(MenuTheme::Autumn)
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
        config(MenuTheme::Sakura, 0x445566)
            .save(&mods.join("new.json"))
            .unwrap();
        assert_eq!(
            GameTheme::read(&dir),
            Some(GameTheme {
                menu_theme: MenuTheme::Sakura,
                accent: 0x445566
            })
        );
        std::fs::write(mods.join("new.json"), b"not json").unwrap();
        assert_eq!(GameTheme::read(&dir), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
