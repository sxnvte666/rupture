use std::path::PathBuf;
use std::time::{Duration, Instant};

use mako_mods::{THEME_FILE_EXTENSION, Theme};
use mako_render::{Ui, Weight, rgb};

use super::{ClipboardRequest, DANGER, ModMenu, wrap};
use crate::mods::Mods;
use crate::widgets::Rect;

const MAX_FILES: usize = 64;
const RESCAN: Duration = Duration::from_secs(1);
const SMALL: f32 = 4.8;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum ThemeHit {
    Copy,
    Paste,
    Export,
    Folder,
    Apply(usize),
}

pub(super) struct ThemeFile {
    pub(super) stem: String,
    name: std::ffi::OsString,
}

#[derive(Default)]
pub(super) struct ThemeShare {
    files: Vec<ThemeFile>,
    scanned: Option<Instant>,
    notice: Option<(String, bool)>,
    request: Option<ClipboardRequest>,
}

impl ThemeShare {
    pub(super) fn files(&self) -> &[ThemeFile] {
        &self.files
    }

    pub(super) fn reset(&mut self) {
        self.scanned = None;
        self.notice = None;
    }

    pub(super) fn take_request(&mut self) -> Option<ClipboardRequest> {
        self.request.take()
    }
}

fn themes_dir(mods: &Mods) -> Option<PathBuf> {
    Some(mods.path()?.parent()?.join("themes"))
}

fn file_path(dir: &std::path::Path, stem: &str) -> PathBuf {
    dir.join(format!("{stem}.{THEME_FILE_EXTENSION}"))
}

fn scan(dir: &std::path::Path) -> Vec<ThemeFile> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<ThemeFile> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            let path = entry.path();
            let matches = path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case(THEME_FILE_EXTENSION));
            matches
                .then(|| {
                    Some(ThemeFile {
                        stem: path.file_stem()?.to_str()?.to_string(),
                        name: path.file_name()?.to_owned(),
                    })
                })
                .flatten()
        })
        .collect();
    files.sort_by_key(|file| file.stem.to_lowercase());
    files.truncate(MAX_FILES);
    files
}

fn free_stem(dir: &std::path::Path) -> String {
    let base = Theme::DEFAULT_NAME;
    let mut stem = base.to_string();
    let mut n = 2;
    while file_path(dir, &stem).exists() {
        stem = format!("{base} {n}");
        n += 1;
    }
    stem
}

impl ModMenu {
    pub(super) fn theme_sync(&mut self, mods: &Mods) {
        let due = self
            .theme_share
            .scanned
            .is_none_or(|at| at.elapsed() >= RESCAN);
        if !due {
            return;
        }
        self.theme_share.scanned = Some(Instant::now());
        self.theme_share.files = themes_dir(mods).map(|dir| scan(&dir)).unwrap_or_default();
    }

    pub(super) fn draw_theme_notice(&mut self, ui: &mut Ui, rect: Rect) {
        let Some((text, danger)) = self.theme_share.notice.clone() else {
            return;
        };
        let color = if danger {
            rgb(DANGER)
        } else {
            self.palette.muted
        };
        let line = ui.line_height(SMALL);
        for (n, text) in wrap(ui, &text, SMALL, rect.w).iter().enumerate() {
            ui.text(
                rect.x,
                rect.y + n as f32 * line,
                text,
                SMALL,
                Weight::Regular,
                color,
            );
        }
    }

    pub(super) fn theme_notice_height(&self, ui: &mut Ui, width: f32) -> f32 {
        let Some((text, _)) = &self.theme_share.notice else {
            return 0.0;
        };
        let lines = wrap(ui, text, SMALL, width).len().max(1);
        lines as f32 * ui.line_height(SMALL) + 4.0
    }

    pub(super) fn theme_action(&mut self, action: ThemeHit, mods: &mut Mods) {
        self.theme_share.notice = None;
        match action {
            ThemeHit::Copy => {
                let theme = Theme::from_config(&mods.config, Theme::DEFAULT_NAME);
                match theme.to_code() {
                    Ok(code) => {
                        self.theme_share.request = Some(ClipboardRequest::Copy(code));
                        self.theme_share.notice =
                            Some(("Theme code copied. Paste it in chat.".into(), false));
                    }
                    Err(error) => self.theme_share.notice = Some((error.to_string(), true)),
                }
            }
            ThemeHit::Paste => self.theme_share.request = Some(ClipboardRequest::PasteTheme),
            ThemeHit::Export => self.export_theme(mods),
            ThemeHit::Folder => match themes_dir(mods) {
                Some(dir) => {
                    if let Err(error) = crate::packs::open_folder(&dir) {
                        self.theme_share.notice =
                            Some((format!("Cannot open the themes folder: {error}"), true));
                    }
                }
                None => self.theme_share.notice = Some((NO_FOLDER.into(), true)),
            },
            ThemeHit::Apply(index) => self.import_theme(index, mods),
        }
    }

    fn export_theme(&mut self, mods: &Mods) {
        let Some(dir) = themes_dir(mods) else {
            self.theme_share.notice = Some((NO_FOLDER.into(), true));
            return;
        };
        let stem = free_stem(&dir);
        let theme = Theme::from_config(&mods.config, &stem);
        self.theme_share.notice = Some(match theme.save_file(&file_path(&dir, &stem)) {
            Ok(()) => (
                format!("Saved {stem}.{THEME_FILE_EXTENSION} in the themes folder."),
                false,
            ),
            Err(error) => (error.to_string(), true),
        });
        self.theme_share.scanned = None;
    }

    fn import_theme(&mut self, index: usize, mods: &mut Mods) {
        let Some(dir) = themes_dir(mods) else {
            self.theme_share.notice = Some((NO_FOLDER.into(), true));
            return;
        };
        let Some(name) = self
            .theme_share
            .files
            .get(index)
            .map(|file| file.name.clone())
        else {
            return;
        };
        match Theme::load_file(&dir.join(name)) {
            Ok(theme) => self.apply_theme(&theme, mods),
            Err(error) => self.theme_share.notice = Some((error.to_string(), true)),
        }
    }

    pub fn paste_theme_code(&mut self, text: &str, mods: &mut Mods) {
        self.theme_share.notice = None;
        match Theme::from_code(text) {
            Ok(theme) => self.apply_theme(&theme, mods),
            Err(error) => self.theme_share.notice = Some((error.to_string(), true)),
        }
    }

    fn apply_theme(&mut self, theme: &Theme, mods: &mut Mods) {
        theme.apply(&mut mods.config);
        mods.changed();
        self.reset_hud_history();
        self.theme_share.notice = Some((format!("Applied {}.", theme.name), false));
    }
}

const NO_FOLDER: &str = "Rupture cannot find a folder for your themes.";

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use mako_mods::{ModConfig, Wallpaper};

    use super::*;

    fn menu_and_mods(dir: &std::path::Path) -> (ModMenu, Mods) {
        let path = dir.join("mods").join("player.json");
        (ModMenu::new(), Mods::new(ModConfig::default(), Some(path)))
    }

    #[test]
    fn a_copied_code_applies_on_another_setup() {
        let dir = tempfile::tempdir().unwrap();
        let (mut menu, mut mods) = menu_and_mods(dir.path());
        mods.config.accent = 0xe14a8f;
        mods.config.wallpaper = Wallpaper::Panorama;
        menu.theme_action(ThemeHit::Copy, &mut mods);
        let Some(ClipboardRequest::Copy(code)) = menu.take_clipboard_request() else {
            panic!("no copy request");
        };
        let other = tempfile::tempdir().unwrap();
        let (mut menu, mut mods) = menu_and_mods(other.path());
        menu.paste_theme_code(&code, &mut mods);
        assert_eq!(mods.config.accent, 0xe14a8f);
        assert_eq!(mods.config.wallpaper, Wallpaper::Panorama);
        assert_eq!(
            menu.theme_share.notice,
            Some(("Applied My theme.".into(), false))
        );
    }

    #[test]
    fn a_bad_code_shows_an_error_and_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (mut menu, mut mods) = menu_and_mods(dir.path());
        let before = mods.config.accent;
        menu.paste_theme_code("hello", &mut mods);
        assert_eq!(mods.config.accent, before);
        assert!(matches!(menu.theme_share.notice, Some((_, true))));
    }

    #[test]
    fn paste_asks_the_app_for_the_clipboard() {
        let dir = tempfile::tempdir().unwrap();
        let (mut menu, mut mods) = menu_and_mods(dir.path());
        menu.theme_action(ThemeHit::Paste, &mut mods);
        assert_eq!(
            menu.take_clipboard_request(),
            Some(ClipboardRequest::PasteTheme)
        );
    }

    #[test]
    fn an_exported_file_is_listed_and_can_be_applied() {
        let dir = tempfile::tempdir().unwrap();
        let (mut menu, mut mods) = menu_and_mods(dir.path());
        mods.config.accent = 0x123456;
        menu.theme_action(ThemeHit::Export, &mut mods);
        menu.theme_action(ThemeHit::Export, &mut mods);
        let themes = dir.path().join("mods").join("themes");
        assert!(themes.join("My theme.makotheme").exists());
        assert!(themes.join("My theme 2.makotheme").exists());
        menu.theme_sync(&mods);
        let stems: Vec<&str> = menu
            .theme_share
            .files()
            .iter()
            .map(|file| file.stem.as_str())
            .collect();
        assert_eq!(stems, ["My theme", "My theme 2"]);
        mods.config.accent = 0x654321;
        menu.theme_action(ThemeHit::Apply(1), &mut mods);
        assert_eq!(mods.config.accent, 0x123456);
    }

    #[test]
    fn export_without_a_config_path_says_why() {
        let mut menu = ModMenu::new();
        let mut mods = Mods::paused();
        menu.theme_action(ThemeHit::Export, &mut mods);
        assert!(matches!(menu.theme_share.notice, Some((_, true))));
    }

    #[test]
    fn a_file_with_a_capital_extension_is_opened_by_its_real_name() {
        let dir = tempfile::tempdir().unwrap();
        let (mut menu, mut mods) = menu_and_mods(dir.path());
        mods.config.accent = 0x123456;
        menu.theme_action(ThemeHit::Export, &mut mods);
        let themes = dir.path().join("mods").join("themes");
        std::fs::rename(
            themes.join("My theme.makotheme"),
            themes.join("Shared.MAKOTHEME"),
        )
        .unwrap();
        menu.theme_share.scanned = None;
        menu.theme_sync(&mods);
        assert_eq!(menu.theme_share.files().len(), 1);
        mods.config.accent = 0x654321;
        menu.theme_action(ThemeHit::Apply(0), &mut mods);
        assert_eq!(mods.config.accent, 0x123456);
    }
}
