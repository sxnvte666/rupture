use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::path::Path;

use base64::Engine as _;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::catalog::BUILTIN;
use crate::config::{
    MAX_PEAKSTONE_PLACEMENTS, PEAKSTONE_PREFIX, number, parse_color, placement_to,
    valid_peakstone_id, write_atomically,
};
use crate::launcher_theme::{AssetKind, LauncherTheme, MAX_ASSETS};
use crate::{CROSSHAIR_GRID, CrosshairPixels, MenuTheme, ModConfig, Placement, Wallpaper};

pub const THEME_VERSION: u32 = 1;
pub const THEME_CODE_PREFIX: &str = "MAKO1.";
pub const THEME_FILE_EXTENSION: &str = "makotheme";
pub const MAX_CODE_CHARS: usize = 64 * 1024;
pub const MAX_THEME_BYTES: u64 = 64 * 1024;
pub const MAX_FILE_BYTES: u64 = 40 * 1024 * 1024;
const MAX_FILE_ENTRIES: usize = 64;
const MAX_ENTRY_BYTES: u64 = crate::launcher_theme::MAX_VIDEO_BYTES;
const MAX_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
const MAX_NAME_CHARS: usize = 32;
const MAX_AUTHOR_CHARS: usize = 32;
const MAX_DESCRIPTION_CHARS: usize = 140;
pub const MAX_TAGS: usize = 5;
pub const THEME_TAGS: [&str; 8] = [
    "anime", "romance", "cute", "dark", "minimal", "seasonal", "pvp", "nature",
];
const ASSET_DIR: &str = "assets/";
const MAX_HUD_KEYS: usize = 512;
const THEME_JSON: &str = "theme.json";

#[derive(Debug, thiserror::Error)]
pub enum ThemeError {
    #[error("this is not a Mako theme code")]
    NotACode,
    #[error("the theme code is longer than {MAX_CODE_CHARS} characters")]
    CodeTooLong,
    #[error("the theme code is damaged")]
    BadCode,
    #[error("the theme is larger than {MAX_THEME_BYTES} bytes")]
    TooLarge,
    #[error("the theme file is larger than the allowed size")]
    FileTooLarge,
    #[error("the theme is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the theme is not a JSON object")]
    NotObject,
    #[error("the theme has no version number")]
    NoVersion,
    #[error(
        "this theme needs a newer Mako Client (theme version {found}, this client reads up to {THEME_VERSION})"
    )]
    Newer { found: u64 },
    #[error("the theme name is missing or not valid")]
    BadName,
    #[error("the theme value \"{0}\" is not valid")]
    Invalid(&'static str),
    #[error("the theme file is not a valid zip: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("the theme file has too many entries")]
    TooManyEntries,
    #[error("the theme file holds a part that is too large")]
    EntryTooLarge,
    #[error("the theme file has no {THEME_JSON}")]
    MissingJson,
    #[error("a share code cannot carry files such as images, fonts or sounds")]
    AssetsNotAllowed,
    #[error("the theme file does not hold the file \"{0}\"")]
    MissingAsset(String),
    #[error("the file \"{0}\" is larger than allowed")]
    AssetTooLarge(String),
    #[error("the file \"{0}\" does not match its checksum")]
    AssetHashMismatch(String),
    #[error("cannot read or write the theme: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub name: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub tags: Vec<String>,
    pub launcher: Option<LauncherTheme>,
    pub menu_theme: Option<MenuTheme>,
    pub wallpaper: Option<Wallpaper>,
    pub accent: Option<u32>,
    pub panel_opacity: Option<f32>,
    pub crosshair: Option<Option<CrosshairPixels>>,
    pub hud: Option<BTreeMap<String, Placement>>,
}

fn clean_name(text: &str) -> Option<String> {
    let name = text.trim();
    let valid = !name.is_empty()
        && name.chars().count() <= MAX_NAME_CHARS
        && !name.chars().any(char::is_control);
    valid.then(|| name.to_string())
}

fn clean_text(text: &str, max_chars: usize) -> Option<Option<String>> {
    let text = text.trim();
    if text.is_empty() {
        return Some(None);
    }
    let valid = text.chars().count() <= max_chars && !text.chars().any(char::is_control);
    valid.then(|| Some(text.to_string()))
}

fn optional_text(
    root: &Map<String, Value>,
    key: &str,
    max_chars: usize,
    what: &'static str,
) -> Result<Option<String>, ThemeError> {
    section(root, key)
        .map(|value| {
            value
                .as_str()
                .and_then(|text| clean_text(text, max_chars))
                .ok_or(ThemeError::Invalid(what))
        })
        .transpose()
        .map(Option::flatten)
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn section<'a>(root: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    root.get(key).filter(|value| !value.is_null())
}

fn strict_placement(entry: &Value) -> Result<Placement, ThemeError> {
    let entry = entry.as_object().ok_or(ThemeError::Invalid("hud"))?;
    let x = number(entry, "x").ok_or(ThemeError::Invalid("hud"))?;
    let y = number(entry, "y").ok_or(ThemeError::Invalid("hud"))?;
    let scale = match entry.get("scale") {
        None => 1.0,
        Some(_) => number(entry, "scale").ok_or(ThemeError::Invalid("hud"))?,
    };
    let in_range = (0.0..=1.0).contains(&x)
        && (0.0..=1.0).contains(&y)
        && (Placement::MIN_SCALE..=Placement::MAX_SCALE).contains(&scale);
    if in_range {
        Ok(Placement { x, y, scale })
    } else {
        Err(ThemeError::Invalid("hud"))
    }
}

fn hud_key_known(id: &str) -> bool {
    match id.strip_prefix(PEAKSTONE_PREFIX) {
        Some(mod_id) => valid_peakstone_id(mod_id),
        None => BUILTIN.iter().any(|m| m.id == id && m.movable_hud()),
    }
}

impl Theme {
    pub const DEFAULT_NAME: &'static str = "My theme";

    pub fn from_config(config: &ModConfig, name: &str) -> Self {
        let placed = BUILTIN
            .iter()
            .filter(|info| info.movable_hud())
            .filter_map(|info| {
                config
                    .saved_placement(info.id)
                    .map(|placement| (info.id.to_string(), placement))
            });
        let peakstone = config
            .peakstone_placements()
            .map(|(id, placement)| (format!("{PEAKSTONE_PREFIX}{id}"), placement));
        Self {
            name: clean_name(name).unwrap_or_else(|| Self::DEFAULT_NAME.to_string()),
            author: None,
            description: None,
            tags: Vec::new(),
            launcher: None,
            menu_theme: Some(config.menu_theme),
            wallpaper: Some(config.wallpaper),
            accent: Some(config.accent & 0xff_ffff),
            panel_opacity: Some(config.panel_opacity),
            crosshair: Some(config.crosshair_pixels()),
            hud: Some(placed.chain(peakstone).collect()),
        }
    }

    pub fn apply(&self, config: &mut ModConfig) {
        if let Some(theme) = self.menu_theme {
            config.menu_theme = theme;
        }
        if let Some(wallpaper) = self.wallpaper {
            config.wallpaper = wallpaper;
        }
        if let Some(accent) = self.accent {
            config.accent = accent & 0xff_ffff;
        }
        if let Some(opacity) = self.panel_opacity {
            config.panel_opacity = opacity.clamp(0.0, 1.0);
        }
        if let Some(pixels) = self.crosshair {
            config.set_crosshair_pixels(pixels);
        }
        if let Some(hud) = &self.hud {
            for info in BUILTIN.iter().filter(|info| info.movable_hud()) {
                config.set_placement(info.id, hud.get(info.id).copied());
            }
            config.clear_peakstone_placements();
            for (id, placement) in hud {
                if id.starts_with(PEAKSTONE_PREFIX) {
                    config.set_placement(id, Some(*placement));
                }
            }
        }
    }

    pub fn launcher(&self) -> Option<&LauncherTheme> {
        self.launcher.as_ref()
    }

    pub fn asset_refs(&self) -> Vec<(AssetKind, &str)> {
        self.launcher
            .as_ref()
            .map(LauncherTheme::asset_refs)
            .unwrap_or_default()
    }

    pub fn to_json(&self) -> String {
        self.json_with_assets(&BTreeMap::new())
    }

    fn json_with_assets(&self, hashes: &BTreeMap<String, String>) -> String {
        let mut root = Map::new();
        root.insert("theme_version".into(), Value::from(THEME_VERSION));
        root.insert("name".into(), Value::from(self.name.as_str()));
        if let Some(author) = &self.author {
            root.insert("author".into(), Value::from(author.as_str()));
        }
        if let Some(description) = &self.description {
            root.insert("description".into(), Value::from(description.as_str()));
        }
        if !self.tags.is_empty() {
            root.insert("tags".into(), Value::from(self.tags.as_slice()));
        }
        if let Some(theme) = self.menu_theme {
            root.insert("menu_theme".into(), Value::from(theme.name()));
        }
        if let Some(wallpaper) = self.wallpaper {
            root.insert("wallpaper".into(), Value::from(wallpaper.key()));
        }
        if let Some(accent) = self.accent {
            root.insert(
                "accent".into(),
                Value::from(format!("#{:06x}", accent & 0xff_ffff)),
            );
        }
        if let Some(number) = self
            .panel_opacity
            .and_then(|opacity| serde_json::Number::from_f64(f64::from(opacity)))
        {
            root.insert("panel_opacity".into(), Value::Number(number));
        }
        match self.crosshair {
            Some(Some(pixels)) => {
                root.insert("crosshair".into(), Value::from(pixels.rows().as_slice()));
            }
            Some(None) => {
                root.insert("crosshair".into(), Value::from("shape"));
            }
            None => {}
        }
        if let Some(hud) = &self.hud {
            let placed: Map<String, Value> = hud
                .iter()
                .map(|(id, placement)| (id.clone(), placement_to(*placement)))
                .collect();
            root.insert("hud".into(), Value::Object(placed));
        }
        if let Some(launcher) = &self.launcher {
            root.insert("launcher".into(), launcher.to_value());
        }
        if !hashes.is_empty() {
            let manifest: Map<String, Value> = hashes
                .iter()
                .map(|(name, hash)| (name.clone(), Value::from(hash.as_str())))
                .collect();
            root.insert("assets".into(), Value::Object(manifest));
        }
        serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Result<Self, ThemeError> {
        let (theme, _) = Self::parse(text)?;
        if theme
            .launcher
            .as_ref()
            .is_some_and(LauncherTheme::has_assets)
        {
            return Err(ThemeError::AssetsNotAllowed);
        }
        Ok(theme)
    }

    fn parse(text: &str) -> Result<(Self, BTreeMap<String, String>), ThemeError> {
        if text.len() as u64 > MAX_THEME_BYTES {
            return Err(ThemeError::TooLarge);
        }
        let root: Value = serde_json::from_str(text)?;
        let root = root.as_object().ok_or(ThemeError::NotObject)?;
        let version = root
            .get("theme_version")
            .and_then(Value::as_u64)
            .ok_or(ThemeError::NoVersion)?;
        if version > u64::from(THEME_VERSION) {
            return Err(ThemeError::Newer { found: version });
        }
        if version == 0 {
            return Err(ThemeError::Invalid("theme_version"));
        }
        let name = root
            .get("name")
            .and_then(Value::as_str)
            .and_then(clean_name)
            .ok_or(ThemeError::BadName)?;
        let author = optional_text(root, "author", MAX_AUTHOR_CHARS, "author")?;
        let description = optional_text(root, "description", MAX_DESCRIPTION_CHARS, "description")?;
        let tags = section(root, "tags")
            .map(|value| {
                let list = value.as_array().ok_or(ThemeError::Invalid("tags"))?;
                let mut tags: Vec<String> = Vec::new();
                for tag in list.iter().filter_map(Value::as_str) {
                    let known = THEME_TAGS.contains(&tag) && !tags.iter().any(|t| t == tag);
                    if known && tags.len() < MAX_TAGS {
                        tags.push(tag.to_string());
                    }
                }
                Ok::<Vec<String>, ThemeError>(tags)
            })
            .transpose()?
            .unwrap_or_default();
        let launcher = section(root, "launcher")
            .map(LauncherTheme::from_value)
            .transpose()?;
        let mut hashes = BTreeMap::new();
        if let Some(launcher) = &launcher {
            let manifest = section(root, "assets").and_then(Value::as_object);
            for (_, name) in launcher.asset_refs() {
                let hash = manifest
                    .and_then(|manifest| manifest.get(name))
                    .and_then(Value::as_str)
                    .filter(|hash| {
                        hash.len() == 64
                            && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                    });
                if let Some(hash) = hash {
                    hashes.insert(name.to_string(), hash.to_string());
                }
            }
        }
        let menu_theme = section(root, "menu_theme")
            .map(|value| {
                let text = value.as_str();
                MenuTheme::ALL
                    .into_iter()
                    .find(|preset| Some(preset.name()) == text)
                    .ok_or(ThemeError::Invalid("menu_theme"))
            })
            .transpose()?;
        let wallpaper = section(root, "wallpaper")
            .map(|value| {
                value
                    .as_str()
                    .and_then(Wallpaper::from_key)
                    .ok_or(ThemeError::Invalid("wallpaper"))
            })
            .transpose()?;
        let accent = section(root, "accent")
            .map(|value| {
                value
                    .as_str()
                    .filter(|text| text.len() == 7)
                    .and_then(parse_color)
                    .map(|rgba| rgba >> 8)
                    .ok_or(ThemeError::Invalid("accent"))
            })
            .transpose()?;
        let panel_opacity = section(root, "panel_opacity")
            .map(|value| {
                value
                    .as_f64()
                    .map(|opacity| opacity as f32)
                    .filter(|opacity| (0.0..=1.0).contains(opacity))
                    .ok_or(ThemeError::Invalid("panel_opacity"))
            })
            .transpose()?;
        let crosshair = section(root, "crosshair")
            .map(|value| {
                if value.as_str() == Some("shape") {
                    return Ok(None);
                }
                serde_json::from_value::<[u16; CROSSHAIR_GRID]>(value.clone())
                    .ok()
                    .and_then(CrosshairPixels::from_rows)
                    .map(Some)
                    .ok_or(ThemeError::Invalid("crosshair"))
            })
            .transpose()?;
        let hud = section(root, "hud")
            .map(|value| {
                let entries = value.as_object().ok_or(ThemeError::Invalid("hud"))?;
                if entries.len() > MAX_HUD_KEYS {
                    return Err(ThemeError::Invalid("hud"));
                }
                let mut placed = BTreeMap::new();
                for (id, entry) in entries.iter().filter(|(id, _)| hud_key_known(id)) {
                    placed.insert(id.clone(), strict_placement(entry)?);
                }
                let peakstone = placed
                    .keys()
                    .filter(|id| id.starts_with(PEAKSTONE_PREFIX))
                    .count();
                if peakstone > MAX_PEAKSTONE_PLACEMENTS {
                    return Err(ThemeError::Invalid("hud"));
                }
                Ok(placed)
            })
            .transpose()?;
        let theme = Self {
            name,
            author,
            description,
            tags,
            launcher,
            menu_theme,
            wallpaper,
            accent,
            panel_opacity,
            crosshair,
            hud,
        };
        Ok((theme, hashes))
    }

    pub fn to_code(&self) -> Result<String, ThemeError> {
        if !self.asset_refs().is_empty() {
            return Err(ThemeError::AssetsNotAllowed);
        }
        let mut packed =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        packed.write_all(self.to_json().as_bytes())?;
        let bytes = packed.finish()?;
        Ok(format!(
            "{THEME_CODE_PREFIX}{}",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
        ))
    }

    pub fn from_code(text: &str) -> Result<Self, ThemeError> {
        let text = text.trim();
        let body = text
            .strip_prefix(THEME_CODE_PREFIX)
            .ok_or(ThemeError::NotACode)?;
        if body.len() > MAX_CODE_CHARS {
            return Err(ThemeError::CodeTooLong);
        }
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(body.trim_end_matches('='))
            .map_err(|_| ThemeError::BadCode)?;
        let mut json = Vec::new();
        flate2::read::DeflateDecoder::new(bytes.as_slice())
            .take(MAX_THEME_BYTES + 1)
            .read_to_end(&mut json)
            .map_err(|_| ThemeError::BadCode)?;
        if json.len() as u64 > MAX_THEME_BYTES {
            return Err(ThemeError::TooLarge);
        }
        let json = String::from_utf8(json).map_err(|_| ThemeError::BadCode)?;
        Self::from_json(&json)
    }

    pub fn to_file_bytes(&self) -> Result<Vec<u8>, ThemeError> {
        self.to_file_bytes_with_assets(&BTreeMap::new())
    }

    pub fn to_file_bytes_with_assets(
        &self,
        assets: &BTreeMap<String, Vec<u8>>,
    ) -> Result<Vec<u8>, ThemeError> {
        let mut hashes = BTreeMap::new();
        for (kind, name) in self.asset_refs() {
            let bytes = assets
                .get(name)
                .ok_or_else(|| ThemeError::MissingAsset(name.to_string()))?;
            if bytes.len() as u64 > kind.max_bytes() {
                return Err(ThemeError::AssetTooLarge(name.to_string()));
            }
            hashes.insert(name.to_string(), sha256_hex(bytes));
        }
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(THEME_JSON, options)?;
        zip.write_all(self.json_with_assets(&hashes).as_bytes())?;
        for name in hashes.keys() {
            zip.start_file(format!("{ASSET_DIR}{name}"), options)?;
            zip.write_all(&assets[name])?;
        }
        Ok(zip.finish()?.into_inner())
    }

    pub fn from_file_bytes(bytes: &[u8]) -> Result<Self, ThemeError> {
        ThemeBundle::from_bytes(bytes.to_vec()).map(|bundle| bundle.theme)
    }

    pub fn load_file(path: &Path) -> Result<Self, ThemeError> {
        ThemeBundle::load_file(path).map(|bundle| bundle.theme)
    }

    pub fn save_file(&self, path: &Path) -> Result<(), ThemeError> {
        write_atomically(path, &self.to_file_bytes()?)?;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct ThemeBundle {
    theme: Theme,
    archive: Vec<u8>,
    hashes: BTreeMap<String, String>,
}

impl ThemeBundle {
    pub fn from_bytes(archive: Vec<u8>) -> Result<Self, ThemeError> {
        if archive.len() as u64 > MAX_FILE_BYTES {
            return Err(ThemeError::FileTooLarge);
        }
        let mut zip = zip::ZipArchive::new(Cursor::new(archive.as_slice()))?;
        if zip.len() > MAX_FILE_ENTRIES {
            return Err(ThemeError::TooManyEntries);
        }
        let mut total = 0u64;
        for index in 0..zip.len() {
            let size = zip.by_index_raw(index)?.size();
            total = total.saturating_add(size);
            if size > MAX_ENTRY_BYTES || total > MAX_TOTAL_BYTES {
                return Err(ThemeError::EntryTooLarge);
            }
        }
        let mut json = Vec::new();
        {
            let entry = match zip.by_name(THEME_JSON) {
                Ok(entry) => entry,
                Err(zip::result::ZipError::FileNotFound) => return Err(ThemeError::MissingJson),
                Err(error) => return Err(error.into()),
            };
            if entry.size() > MAX_THEME_BYTES {
                return Err(ThemeError::TooLarge);
            }
            entry.take(MAX_THEME_BYTES + 1).read_to_end(&mut json)?;
        }
        if json.len() as u64 > MAX_THEME_BYTES {
            return Err(ThemeError::TooLarge);
        }
        let json = String::from_utf8(json).map_err(|_| ThemeError::BadCode)?;
        let (theme, hashes) = Theme::parse(&json)?;
        let refs = theme.asset_refs();
        if refs.len() > MAX_ASSETS {
            return Err(ThemeError::Invalid("launcher"));
        }
        for (kind, name) in refs {
            if !hashes.contains_key(name) {
                return Err(ThemeError::Invalid("assets"));
            }
            let entry = match zip.by_name(&format!("{ASSET_DIR}{name}")) {
                Ok(entry) => entry,
                Err(zip::result::ZipError::FileNotFound) => {
                    return Err(ThemeError::MissingAsset(name.to_string()));
                }
                Err(error) => return Err(error.into()),
            };
            if entry.size() > kind.max_bytes() {
                return Err(ThemeError::AssetTooLarge(name.to_string()));
            }
        }
        drop(zip);
        Ok(Self {
            theme,
            archive,
            hashes,
        })
    }

    pub fn load_file(path: &Path) -> Result<Self, ThemeError> {
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)?;
        Self::from_bytes(bytes)
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    pub fn into_theme(self) -> Theme {
        self.theme
    }

    pub fn asset(&self, name: &str) -> Result<Vec<u8>, ThemeError> {
        let kind = self
            .theme
            .asset_refs()
            .into_iter()
            .find_map(|(kind, referenced)| (referenced == name).then_some(kind))
            .ok_or_else(|| ThemeError::MissingAsset(name.to_string()))?;
        let expected = self
            .hashes
            .get(name)
            .ok_or_else(|| ThemeError::MissingAsset(name.to_string()))?;
        let mut zip = zip::ZipArchive::new(Cursor::new(self.archive.as_slice()))?;
        let entry = match zip.by_name(&format!("{ASSET_DIR}{name}")) {
            Ok(entry) => entry,
            Err(zip::result::ZipError::FileNotFound) => {
                return Err(ThemeError::MissingAsset(name.to_string()));
            }
            Err(error) => return Err(error.into()),
        };
        if entry.size() > kind.max_bytes() {
            return Err(ThemeError::AssetTooLarge(name.to_string()));
        }
        let mut bytes = Vec::new();
        entry.take(kind.max_bytes() + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > kind.max_bytes() {
            return Err(ThemeError::AssetTooLarge(name.to_string()));
        }
        if sha256_hex(&bytes) != *expected {
            return Err(ThemeError::AssetHashMismatch(name.to_string()));
        }
        Ok(bytes)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn styled() -> ModConfig {
        let mut config = ModConfig::default();
        config.menu_theme = MenuTheme::Sakura;
        config.wallpaper = Wallpaper::Panorama;
        config.accent = 0xe14a8f;
        config.panel_opacity = 0.5;
        let mut pixels = CrosshairPixels::EMPTY;
        pixels.set(3, 4, true);
        pixels.set(14, 14, true);
        config.set_crosshair_pixels(Some(pixels));
        config.set_placement(
            crate::KEYSTROKES,
            Some(Placement {
                x: 0.25,
                y: 0.75,
                scale: 1.5,
            }),
        );
        config.set_placement(
            "peakstone:my-mod",
            Some(Placement {
                x: 0.5,
                y: 0.5,
                scale: 2.0,
            }),
        );
        config
    }

    fn same_look(a: &ModConfig, b: &ModConfig) -> bool {
        a.menu_theme == b.menu_theme
            && a.wallpaper == b.wallpaper
            && a.accent == b.accent
            && a.panel_opacity == b.panel_opacity
            && a.crosshair_pixels() == b.crosshair_pixels()
            && a.saved_placement(crate::KEYSTROKES) == b.saved_placement(crate::KEYSTROKES)
            && a.saved_placement("peakstone:my-mod") == b.saved_placement("peakstone:my-mod")
    }

    fn with(extra: Value) -> String {
        let mut root = json!({ "theme_version": 1, "name": "Test" });
        root.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        root.to_string()
    }

    fn code_of(json: &[u8]) -> String {
        let mut packed =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        packed.write_all(json).unwrap();
        format!(
            "{THEME_CODE_PREFIX}{}",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(packed.finish().unwrap())
        )
    }

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in entries {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn a_code_round_trips() {
        let config = styled();
        let theme = Theme::from_config(&config, "Pink");
        let code = theme.to_code().unwrap();
        assert!(code.starts_with(THEME_CODE_PREFIX));
        let read = Theme::from_code(&format!("  {code}\n")).unwrap();
        assert_eq!(read, theme);
        let mut other = ModConfig::default();
        read.apply(&mut other);
        assert!(same_look(&config, &other));
    }

    #[test]
    fn a_file_round_trips() {
        let config = styled();
        let theme = Theme::from_config(&config, "Pink");
        let read = Theme::from_file_bytes(&theme.to_file_bytes().unwrap()).unwrap();
        assert_eq!(read, theme);
        let dir = tempfile_dir();
        let path = dir.join("pink.makotheme");
        theme.save_file(&path).unwrap();
        assert_eq!(Theme::load_file(&path).unwrap(), theme);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn tempfile_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mako-theme-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_newer_version_is_refused() {
        let text = json!({ "theme_version": 2, "name": "Future", "layout": [] }).to_string();
        assert!(matches!(
            Theme::from_json(&text),
            Err(ThemeError::Newer { found: 2 })
        ));
        let code = code_of(text.as_bytes());
        assert!(matches!(
            Theme::from_code(&code),
            Err(ThemeError::Newer { found: 2 })
        ));
        let file = zip_of(&[(THEME_JSON, text.as_bytes())]);
        assert!(matches!(
            Theme::from_file_bytes(&file),
            Err(ThemeError::Newer { found: 2 })
        ));
    }

    #[test]
    fn a_missing_or_zero_version_is_refused() {
        let missing = json!({ "name": "Old" }).to_string();
        assert!(matches!(
            Theme::from_json(&missing),
            Err(ThemeError::NoVersion)
        ));
        let zero = json!({ "theme_version": 0, "name": "Zero" }).to_string();
        assert!(matches!(
            Theme::from_json(&zero),
            Err(ThemeError::Invalid("theme_version"))
        ));
    }

    #[test]
    fn an_oversized_code_is_refused_before_decoding() {
        let code = format!("{THEME_CODE_PREFIX}{}", "A".repeat(MAX_CODE_CHARS + 1));
        assert!(matches!(
            Theme::from_code(&code),
            Err(ThemeError::CodeTooLong)
        ));
    }

    #[test]
    fn oversized_inflated_data_is_refused() {
        let bomb = vec![b' '; MAX_THEME_BYTES as usize * 64];
        let code = code_of(&bomb);
        assert!(code.len() < MAX_CODE_CHARS);
        assert!(matches!(Theme::from_code(&code), Err(ThemeError::TooLarge)));
        let file = zip_of(&[(THEME_JSON, &bomb)]);
        assert!(matches!(
            Theme::from_file_bytes(&file),
            Err(ThemeError::TooLarge)
        ));
    }

    #[test]
    fn garbage_is_refused() {
        for text in [
            "",
            "hello",
            "MAKO1.",
            "MAKO1.!!!!",
            "MAKO1.AAAA",
            "MAKO2.AAAA",
        ] {
            assert!(Theme::from_code(text).is_err(), "{text:?}");
        }
        assert!(Theme::from_code(&code_of(b"not json")).is_err());
        assert!(Theme::from_code(&code_of(b"[1,2]")).is_err());
        assert!(Theme::from_file_bytes(b"not a zip").is_err());
        assert!(Theme::from_json("{").is_err());
    }

    #[test]
    fn a_file_needs_theme_json_and_few_entries() {
        let none = zip_of(&[("other.txt", b"x")]);
        assert!(matches!(
            Theme::from_file_bytes(&none),
            Err(ThemeError::MissingJson)
        ));
        let names: Vec<String> = (0..=MAX_FILE_ENTRIES).map(|n| format!("f{n}")).collect();
        let entries: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
        assert!(matches!(
            Theme::from_file_bytes(&zip_of(&entries)),
            Err(ThemeError::TooManyEntries)
        ));
    }

    #[test]
    fn missing_sections_keep_the_current_values() {
        let theme = Theme::from_json(&with(json!({ "accent": "#112233" }))).unwrap();
        assert_eq!(theme.menu_theme, None);
        assert_eq!(theme.hud, None);
        let mut config = styled();
        let before = config.clone();
        theme.apply(&mut config);
        assert_eq!(config.accent, 0x112233);
        assert_eq!(config.menu_theme, before.menu_theme);
        assert_eq!(config.wallpaper, before.wallpaper);
        assert_eq!(config.panel_opacity, before.panel_opacity);
        assert_eq!(config.crosshair_pixels(), before.crosshair_pixels());
        assert_eq!(
            config.saved_placement(crate::KEYSTROKES),
            before.saved_placement(crate::KEYSTROKES)
        );
    }

    #[test]
    fn a_hud_section_replaces_the_layout() {
        let theme = Theme::from_json(&with(json!({
            "hud": { "cps": { "x": 0.1, "y": 0.2 } }
        })))
        .unwrap();
        let mut config = styled();
        theme.apply(&mut config);
        assert_eq!(config.saved_placement(crate::KEYSTROKES), None);
        assert_eq!(config.saved_placement("peakstone:my-mod"), None);
        assert_eq!(
            config.saved_placement(crate::CPS),
            Some(Placement {
                x: 0.1,
                y: 0.2,
                scale: 1.0
            })
        );
    }

    #[test]
    fn unknown_fields_and_unknown_hud_elements_are_ignored() {
        let theme = Theme::from_json(&with(json!({
            "future": { "a": 1 },
            "accent": "#aabbcc",
            "hud": { "not_a_mod": { "x": 9, "y": 9 }, "peakstone:Bad Id": 5 }
        })))
        .unwrap();
        assert_eq!(theme.accent, Some(0xaabbcc));
        assert_eq!(theme.hud, Some(BTreeMap::new()));
    }

    #[test]
    fn invalid_numbers_and_values_are_refused() {
        let bad = [
            json!({ "accent": "#12345" }),
            json!({ "accent": "#gggggg" }),
            json!({ "accent": "#112233ff" }),
            json!({ "accent": 5 }),
            json!({ "panel_opacity": 1.5 }),
            json!({ "panel_opacity": -0.1 }),
            json!({ "panel_opacity": "half" }),
            json!({ "menu_theme": "Neon" }),
            json!({ "wallpaper": "../../etc/passwd" }),
            json!({ "crosshair": [0, 1, 2] }),
            json!({ "crosshair": vec![0u32; CROSSHAIR_GRID + 1] }),
            json!({ "crosshair": vec![0x8000u32; CROSSHAIR_GRID] }),
            json!({ "crosshair": vec![70000u32; CROSSHAIR_GRID] }),
            json!({ "hud": { "cps": { "x": 1.5, "y": 0.5 } } }),
            json!({ "hud": { "cps": { "x": 0.5, "y": -0.5 } } }),
            json!({ "hud": { "cps": { "x": 0.5, "y": 0.5, "scale": 99 } } }),
            json!({ "hud": { "cps": { "x": 0.5, "y": 0.5, "scale": 0.1 } } }),
            json!({ "hud": { "cps": { "x": 0.5 } } }),
            json!({ "hud": { "cps": "left" } }),
            json!({ "hud": [] }),
        ];
        for extra in bad {
            assert!(
                Theme::from_json(&with(extra.clone())).is_err(),
                "{extra} was accepted"
            );
        }
        assert!(matches!(
            Theme::from_json(r#"{"theme_version":1,"name":""}"#),
            Err(ThemeError::BadName)
        ));
        let long = json!({ "theme_version": 1, "name": "x".repeat(MAX_NAME_CHARS + 1) });
        assert!(matches!(
            Theme::from_json(&long.to_string()),
            Err(ThemeError::BadName)
        ));
    }

    #[test]
    fn shape_mode_clears_the_recipients_pixel_grid() {
        let sender = ModConfig::default();
        let theme = Theme::from_config(&sender, "Shape");
        assert_eq!(theme.crosshair, Some(None));
        let read = Theme::from_code(&theme.to_code().unwrap()).unwrap();
        assert_eq!(read.crosshair, Some(None));
        let mut recipient = styled();
        assert!(recipient.crosshair_pixels().is_some());
        read.apply(&mut recipient);
        assert_eq!(recipient.crosshair_pixels(), None);
    }

    #[test]
    fn an_old_theme_without_a_crosshair_section_leaves_the_crosshair_alone() {
        let theme = Theme::from_json(&with(json!({ "accent": "#112233" }))).unwrap();
        assert_eq!(theme.crosshair, None);
        let mut config = styled();
        let before = config.crosshair_pixels();
        theme.apply(&mut config);
        assert_eq!(config.crosshair_pixels(), before);
    }

    #[test]
    fn a_bad_name_falls_back_when_exporting() {
        let theme = Theme::from_config(&ModConfig::default(), "  ");
        assert_eq!(theme.name, Theme::DEFAULT_NAME);
    }

    fn full_launcher() -> Value {
        json!({
            "palette": {
                "bg": "#101018", "surface": "#1c1c28", "surface_hover": "#262636",
                "text": "#f0f0ff", "text_dim": "#9090a8", "accent": "#e14a8f",
                "accent_hover": "#f060a0", "accent_bright": "#ff80b8", "danger": "#ff4040"
            },
            "gradient": { "from": "#101018", "to": "#301030", "angle_deg": 135 },
            "corner_radius": 12,
            "panel_opacity": 0.75,
            "blur": 16,
            "background": { "kind": "image", "file": "bg.png" },
            "fit": "contain",
            "dim": 0.25,
            "logo": "logo.png",
            "art": { "file": "girl.png", "side": "left", "scale": 0.8, "opacity": 0.9 },
            "font": "font.ttf",
            "sounds": { "click": "click.ogg", "hover": "hover.wav", "launch": "launch.ogg" },
            "particles": { "kind": "petals", "density": 80, "color": "#ffc0d8", "speed": 1.5 }
        })
    }

    fn launcher_assets() -> BTreeMap<String, Vec<u8>> {
        [
            "bg.png",
            "logo.png",
            "girl.png",
            "font.ttf",
            "click.ogg",
            "hover.wav",
            "launch.ogg",
        ]
        .into_iter()
        .map(|name| (name.to_string(), format!("data of {name}").into_bytes()))
        .collect()
    }

    fn launcher_theme() -> Theme {
        let (parsed, _) = Theme::parse(&with(json!({ "launcher": full_launcher() }))).unwrap();
        Theme {
            author: Some("Sakura Fan".into()),
            description: Some("Pink and calm".into()),
            ..parsed
        }
    }

    #[test]
    fn metadata_and_tags_default_and_round_trip() {
        let plain = Theme::from_json(&with(json!({}))).unwrap();
        assert!(plain.tags.is_empty());
        assert_eq!(
            (plain.author.as_deref(), plain.description.as_deref()),
            (None, None)
        );
        assert!(!plain.to_json().contains("tags"));
        let theme = Theme::from_json(&with(json!({
            "author": "  Sakura Fan ", "description": "Pink", "tags": ["anime", "romance"]
        })))
        .unwrap();
        assert_eq!(theme.author.as_deref(), Some("Sakura Fan"));
        assert_eq!(theme.tags, vec!["anime".to_string(), "romance".to_string()]);
        let read = Theme::from_code(&theme.to_code().unwrap()).unwrap();
        assert_eq!(read, theme);
        let empty = Theme::from_json(&with(json!({ "author": "  " }))).unwrap();
        assert_eq!(empty.author, None);
    }

    #[test]
    fn bad_metadata_is_refused() {
        let bad = [
            json!({ "author": "x".repeat(MAX_AUTHOR_CHARS + 1) }),
            json!({ "author": "a\nb" }),
            json!({ "author": 5 }),
            json!({ "description": "x".repeat(MAX_DESCRIPTION_CHARS + 1) }),
            json!({ "description": "a\u{0007}" }),
            json!({ "tags": "anime" }),
            json!({ "tags": { "a": 1 } }),
        ];
        for extra in bad {
            assert!(Theme::from_json(&with(extra.clone())).is_err(), "{extra}");
        }
    }

    #[test]
    fn a_launcher_section_round_trips_through_a_file() {
        let theme = launcher_theme();
        let assets = launcher_assets();
        let bytes = theme.to_file_bytes_with_assets(&assets).unwrap();
        let bundle = ThemeBundle::from_bytes(bytes).unwrap();
        assert_eq!(bundle.theme(), &theme);
        let launcher = bundle.theme().launcher().unwrap();
        assert_eq!(launcher.palette.accent, Some(0xe14a8f));
        assert_eq!(launcher.gradient.unwrap().angle_deg, 135.0);
        assert_eq!(launcher.corner_radius, Some(12.0));
        let art = launcher.art.as_ref().unwrap();
        assert_eq!(
            (art.file.as_str(), art.side),
            ("girl.png", crate::ArtSide::Left)
        );
        assert_eq!(
            launcher.particles.unwrap().kind,
            crate::ParticleKind::Petals
        );
        assert_eq!(bundle.theme().asset_refs().len(), 7);
        for (name, bytes) in &assets {
            assert_eq!(&bundle.asset(name).unwrap(), bytes);
        }
        assert!(matches!(
            bundle.asset("other.png"),
            Err(ThemeError::MissingAsset(_))
        ));
        assert_eq!(Theme::from_file_bytes(&bundle.archive).unwrap(), theme);
    }

    #[test]
    fn a_launcher_section_without_assets_works_in_a_code() {
        let text = with(json!({ "launcher": {
            "palette": { "accent": "#112233" },
            "background": { "kind": "scene" },
            "particles": { "kind": "snow" },
            "blur": 0
        }}));
        let theme = Theme::from_json(&text).unwrap();
        let read = Theme::from_code(&theme.to_code().unwrap()).unwrap();
        assert_eq!(read, theme);
        assert_eq!(read.launcher().unwrap().palette.accent, Some(0x112233));
    }

    #[test]
    fn codes_refuse_asset_files() {
        let theme = launcher_theme();
        assert!(matches!(theme.to_code(), Err(ThemeError::AssetsNotAllowed)));
        let text = with(json!({ "launcher": { "logo": "logo.png" } }));
        assert!(matches!(
            Theme::from_json(&text),
            Err(ThemeError::AssetsNotAllowed)
        ));
        assert!(matches!(
            Theme::from_code(&code_of(text.as_bytes())),
            Err(ThemeError::AssetsNotAllowed)
        ));
    }

    #[test]
    fn invalid_launcher_values_are_refused() {
        let bad = [
            json!({ "launcher": 5 }),
            json!({ "launcher": { "palette": { "bg": "#12345" } } }),
            json!({ "launcher": { "palette": { "danger": "red" } } }),
            json!({ "launcher": { "palette": { "text": "#112233ff" } } }),
            json!({ "launcher": { "palette": [] } }),
            json!({ "launcher": { "gradient": { "from": "#000000" } } }),
            json!({ "launcher": { "gradient": { "from": "#000000", "to": "#111111", "angle_deg": 361 } } }),
            json!({ "launcher": { "gradient": { "from": "#000000", "to": "#111111", "angle_deg": -1 } } }),
            json!({ "launcher": { "corner_radius": 25 } }),
            json!({ "launcher": { "corner_radius": -1 } }),
            json!({ "launcher": { "panel_opacity": 1.1 } }),
            json!({ "launcher": { "blur": 33 } }),
            json!({ "launcher": { "blur": "lots" } }),
            json!({ "launcher": { "dim": 2 } }),
            json!({ "launcher": { "fit": "stretch" } }),
            json!({ "launcher": { "background": { "kind": "gif" } } }),
            json!({ "launcher": { "background": { "kind": "image" } } }),
            json!({ "launcher": { "background": { "kind": "video", "file": "bg.png" } } }),
            json!({ "launcher": { "background": { "kind": "image", "file": "bg.mp4" } } }),
            json!({ "launcher": { "background": { "kind": "scene", "file": "bg.png" } } }),
            json!({ "launcher": { "logo": "logo.jpg" } }),
            json!({ "launcher": { "font": "font.woff" } }),
            json!({ "launcher": { "art": {} } }),
            json!({ "launcher": { "art": { "file": "../a.png" } } }),
            json!({ "launcher": { "art": { "file": "a.jpg" } } }),
            json!({ "launcher": { "art": { "file": "a.png", "side": "top" } } }),
            json!({ "launcher": { "art": { "file": "a.png", "scale": 2 } } }),
            json!({ "launcher": { "art": { "file": "a.png", "opacity": 1.5 } } }),
            json!({ "launcher": { "sounds": { "click": "click.mp3" } } }),
            json!({ "launcher": { "particles": {} } }),
            json!({ "launcher": { "particles": { "kind": "fire" } } }),
            json!({ "launcher": { "particles": { "kind": "snow", "density": 201 } } }),
            json!({ "launcher": { "particles": { "kind": "snow", "density": -1 } } }),
            json!({ "launcher": { "particles": { "kind": "snow", "density": 1.5 } } }),
            json!({ "launcher": { "particles": { "kind": "snow", "speed": 0.05 } } }),
            json!({ "launcher": { "particles": { "kind": "snow", "speed": 3.5 } } }),
            json!({ "launcher": { "particles": { "kind": "snow", "color": "#12" } } }),
        ];
        for extra in bad {
            assert!(Theme::from_json(&with(extra.clone())).is_err(), "{extra}");
        }
    }

    #[test]
    fn launcher_boundary_values_are_accepted() {
        let text = with(json!({ "launcher": {
            "corner_radius": 24, "panel_opacity": 1, "blur": 32, "dim": 0,
            "gradient": { "from": "#000000", "to": "#ffffff", "angle_deg": 360 },
            "particles": { "kind": "stars", "density": 200, "speed": 3 }
        }}));
        assert!(Theme::from_json(&text).is_ok());
        let low = with(json!({ "launcher": {
            "corner_radius": 0, "panel_opacity": 0, "blur": 0, "dim": 1,
            "particles": { "kind": "none", "density": 0, "speed": 0.1 }
        }}));
        assert!(Theme::from_json(&low).is_ok());
    }

    #[test]
    fn asset_names_cannot_leave_the_bundle() {
        for name in [
            "../bg.png",
            "..\\bg.png",
            "a/bg.png",
            "/etc/passwd.png",
            "C:bg.png",
            "bg..png",
            ".hidden.png",
            ".png",
            "bg",
            "bg.png ",
            "b g.png",
            "",
        ] {
            let text = with(json!({ "launcher": { "logo": name } }));
            assert!(Theme::parse(&text).is_err(), "{name:?} was accepted");
        }
        let long = format!(
            "{}.png",
            "a".repeat(crate::launcher_theme::MAX_ASSET_NAME_CHARS)
        );
        assert!(Theme::parse(&with(json!({ "launcher": { "logo": long } }))).is_err());
        assert!(Theme::parse(&with(json!({ "launcher": { "logo": "Logo-1_a.PNG" } }))).is_ok());
    }

    #[test]
    fn a_bundle_needs_every_referenced_file() {
        let theme = launcher_theme();
        let mut assets = launcher_assets();
        assets.remove("font.ttf");
        assert!(matches!(
            theme.to_file_bytes_with_assets(&assets),
            Err(ThemeError::MissingAsset(name)) if name == "font.ttf"
        ));
        assert!(matches!(
            theme.to_file_bytes(),
            Err(ThemeError::MissingAsset(_))
        ));
        let manifest = launcher_hashes();
        let json = theme.json_with_assets(&manifest);
        let without_file = zip_of(&[(THEME_JSON, json.as_bytes())]);
        assert!(matches!(
            Theme::from_file_bytes(&without_file),
            Err(ThemeError::MissingAsset(_))
        ));
        let no_manifest = zip_of(&[(THEME_JSON, theme.to_json().as_bytes())]);
        assert!(matches!(
            Theme::from_file_bytes(&no_manifest),
            Err(ThemeError::Invalid("assets"))
        ));
    }

    fn launcher_hashes() -> BTreeMap<String, String> {
        launcher_assets()
            .into_iter()
            .map(|(name, bytes)| (name, sha256_hex(&bytes)))
            .collect()
    }

    #[test]
    fn a_changed_file_fails_its_checksum() {
        let theme = launcher_theme();
        let json = theme.json_with_assets(&launcher_hashes());
        let mut entries: Vec<(String, Vec<u8>)> = vec![(THEME_JSON.into(), json.into_bytes())];
        for (name, bytes) in launcher_assets() {
            let bytes = if name == "bg.png" {
                b"tampered".to_vec()
            } else {
                bytes
            };
            entries.push((format!("assets/{name}"), bytes));
        }
        let refs: Vec<(&str, &[u8])> = entries
            .iter()
            .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
            .collect();
        let bundle = ThemeBundle::from_bytes(zip_of(&refs)).unwrap();
        assert!(matches!(
            bundle.asset("bg.png"),
            Err(ThemeError::AssetHashMismatch(_))
        ));
        assert!(bundle.asset("logo.png").is_ok());
    }

    #[test]
    fn asset_size_limits_are_checked_per_kind() {
        let theme = Theme::from_json(&with(json!({ "launcher": {
            "sounds": { "click": "click.ogg" }
        }})))
        .unwrap_err();
        assert!(matches!(theme, ThemeError::AssetsNotAllowed));
        let (theme, _) = Theme::parse(&with(json!({ "launcher": {
            "sounds": { "click": "click.ogg" }
        }})))
        .unwrap();
        let big = BTreeMap::from([(
            "click.ogg".to_string(),
            vec![0u8; crate::launcher_theme::MAX_SOUND_BYTES as usize + 1],
        )]);
        assert!(matches!(
            theme.to_file_bytes_with_assets(&big),
            Err(ThemeError::AssetTooLarge(_))
        ));
        let hashes = BTreeMap::from([("click.ogg".to_string(), "0".repeat(64))]);
        let json = theme.json_with_assets(&hashes);
        let oversized = vec![0u8; crate::launcher_theme::MAX_SOUND_BYTES as usize + 1];
        let file = zip_of(&[
            (THEME_JSON, json.as_bytes()),
            ("assets/click.ogg", &oversized),
        ]);
        assert!(matches!(
            Theme::from_file_bytes(&file),
            Err(ThemeError::AssetTooLarge(_))
        ));
    }

    #[test]
    fn a_video_background_may_be_larger_than_an_image() {
        assert!(AssetKind::Video.max_bytes() > AssetKind::Image.max_bytes());
        assert_eq!(AssetKind::Image.max_bytes(), 8 * 1024 * 1024);
        assert_eq!(AssetKind::Video.max_bytes(), 32 * 1024 * 1024);
        let (theme, _) = Theme::parse(&with(json!({ "launcher": {
            "background": { "kind": "video", "file": "loop.mp4" }
        }})))
        .unwrap();
        let assets = BTreeMap::from([("loop.mp4".to_string(), vec![7u8; 9 * 1024 * 1024])]);
        let bytes = theme.to_file_bytes_with_assets(&assets).unwrap();
        let bundle = ThemeBundle::from_bytes(bytes).unwrap();
        assert_eq!(bundle.asset("loop.mp4").unwrap().len(), 9 * 1024 * 1024);
    }

    #[test]
    fn a_version_1_theme_without_the_new_fields_parses_the_same() {
        let theme =
            Theme::from_json(&with(json!({ "accent": "#112233", "panel_opacity": 0.5 }))).unwrap();
        assert_eq!(theme.launcher, None);
        assert!(theme.launcher().is_none());
        assert!(theme.tags.is_empty());
        assert_eq!(theme.accent, Some(0x112233));
        assert_eq!(theme.panel_opacity, Some(0.5));
        let json: Value = serde_json::from_str(&theme.to_json()).unwrap();
        for key in ["author", "description", "tags", "launcher", "assets"] {
            assert!(json.get(key).is_none(), "{key} written for an old theme");
        }
        assert_eq!(json["theme_version"], 1);
    }

    #[test]
    fn unknown_duplicate_and_extra_tags_are_ignored() {
        let theme = Theme::from_json(&with(json!({
            "tags": ["anime", "nope", 5, "anime", "cute", "dark", "minimal", "pvp", "nature"]
        })))
        .unwrap();
        assert_eq!(theme.tags, ["anime", "cute", "dark", "minimal", "pvp"]);
        let none = Theme::from_json(&with(json!({ "tags": ["x"] }))).unwrap();
        assert!(none.tags.is_empty());
        assert!(!none.to_json().contains("tags"));
    }
}
