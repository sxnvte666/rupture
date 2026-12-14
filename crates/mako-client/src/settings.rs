use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use mako_audio::{Category, Volumes};
use serde::{Deserialize, Serialize};

const MAX_SETTINGS_BYTES: u64 = 1 << 20;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub sound: BTreeMap<String, f32>,
    #[serde(default)]
    pub screenshot_publish: bool,
    #[serde(flatten)]
    pub other: BTreeMap<String, serde_json::Value>,
}

impl Settings {
    pub fn load(path: Option<&Path>) -> Self {
        let Some(path) = path else {
            return Self::default();
        };
        let text = match std::fs::metadata(path) {
            Ok(meta) if meta.len() <= MAX_SETTINGS_BYTES => std::fs::read_to_string(path),
            Ok(_) => {
                log::warn!("{} is too large; using default settings", path.display());
                return Self::default();
            }
            Err(_) => return Self::default(),
        };
        match text
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str::<Self>(&t).map_err(|e| e.to_string()))
        {
            Ok(settings) => settings,
            Err(error) => {
                log::warn!("cannot read {}: {error}", path.display());
                Self::default()
            }
        }
    }

    pub fn save(&self, path: Option<&Path>) -> std::io::Result<()> {
        let Some(path) = path else {
            return Ok(());
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let temp = path.with_extension("json.tmp");
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(serde_json::to_string_pretty(self)?.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(temp, path)
    }

    pub fn apply_sound(&self, volumes: &Volumes) {
        for category in Category::ALL {
            if let Some(&volume) = self.sound.get(category.name()) {
                volumes.set(category, volume);
            }
        }
    }

    pub fn capture_sound(&mut self, volumes: &Volumes) {
        for category in Category::ALL {
            self.sound
                .insert(category.name().to_string(), volumes.get(category));
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mako-settings-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn volumes_round_trip_through_the_file() {
        let dir = scratch("roundtrip");
        let path = dir.join("settings.json");
        let volumes = Volumes::default();
        volumes.set(Category::Music, 0.25);
        volumes.set(Category::Block, 0.0);
        let mut settings = Settings::default();
        settings.capture_sound(&volumes);
        settings.save(Some(&path)).unwrap();

        let loaded = Settings::load(Some(&path));
        let restored = Volumes::default();
        loaded.apply_sound(&restored);
        assert_eq!(restored.get(Category::Music), 0.25);
        assert_eq!(restored.get(Category::Block), 0.0);
        assert_eq!(restored.get(Category::Master), 1.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn screenshot_publish_is_off_unless_the_file_turns_it_on() {
        let dir = scratch("publish");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        assert!(!Settings::load(Some(&path)).screenshot_publish);
        std::fs::write(&path, r#"{"sound":{}}"#).unwrap();
        assert!(!Settings::load(Some(&path)).screenshot_publish);
        std::fs::write(&path, r#"{"screenshot_publish":true}"#).unwrap();
        assert!(Settings::load(Some(&path)).screenshot_publish);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unknown_keys_survive_a_save() {
        let dir = scratch("unknown");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, r#"{"video":{"fov":90},"sound":{"music":0.5}}"#).unwrap();
        let mut settings = Settings::load(Some(&path));
        settings.sound.insert("master".into(), 0.5);
        settings.save(Some(&path)).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"fov\": 90"));
        assert!(text.contains("\"master\": 0.5"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_broken_or_hostile_files_give_defaults() {
        let dir = scratch("broken");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        assert_eq!(Settings::load(Some(&path)), Settings::default());
        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(Settings::load(Some(&path)), Settings::default());
        std::fs::write(&path, r#"{"sound":{"music":"loud"}}"#).unwrap();
        assert_eq!(Settings::load(Some(&path)), Settings::default());
        assert_eq!(Settings::load(None), Settings::default());
        let volumes = Volumes::default();
        let mut hostile = Settings::default();
        hostile.sound.insert("music".into(), f32::MAX);
        hostile.sound.insert("block".into(), -4.0);
        hostile.apply_sound(&volumes);
        assert_eq!(volumes.get(Category::Music), 1.0);
        assert_eq!(volumes.get(Category::Block), 0.0);
        let _ = std::fs::remove_dir_all(dir);
    }
}
