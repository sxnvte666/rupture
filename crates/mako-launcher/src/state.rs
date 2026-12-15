//! Launcher state shared by the UI thread, the poll thread and action threads. Taken over from the Tauri binary.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::{Context, Result, anyhow};
use mako_launcher_core::account::{self, Accounts};
use mako_launcher_core::preferences::{self, Preferences};
use mako_launcher_core::process::{ClientProcess, Session};
use mako_launcher_core::{
    client_binary, crash, download, import, keychain, quick_setup, servers, versions,
};

/// The Tauri app identifier. The folders under it hold accounts, preferences and logs, so they must not change.
const IDENTIFIER: &str = "eu.makomc.launcher";

pub struct Folders {
    pub config: PathBuf,
    pub logs: PathBuf,
    pub cache: PathBuf,
}

impl Folders {
    /// The same folders Tauri's path resolver used for `app_config_dir`, `app_log_dir` and `app_cache_dir`.
    pub fn for_user() -> Result<Self> {
        let config = dirs::config_dir().context("No config folder")?;
        let logs = if cfg!(target_os = "macos") {
            dirs::home_dir()
                .context("No home folder")?
                .join("Library/Logs")
                .join(IDENTIFIER)
        } else {
            dirs::data_local_dir()
                .context("No local data folder")?
                .join(IDENTIFIER)
                .join("logs")
        };
        let cache = dirs::cache_dir().context("No cache folder")?;
        Ok(Self {
            config: config.join(IDENTIFIER),
            logs,
            cache: cache.join(IDENTIFIER),
        })
    }
}

pub struct Launcher {
    pub preferences: Preferences,
    pub config_path: PathBuf,
    pub client_path: PathBuf,
    pub log_path: PathBuf,
    pub warning: Option<String>,
    pub process: ClientProcess,
    pub launch_in_progress: bool,
    pub import_in_progress: bool,
    pub accounts: Arc<Accounts>,
    pub quick_setup: Arc<quick_setup::QuickSetup>,
    pub downloader: Arc<download::VersionInstaller>,
    pub minecraft_dir: PathBuf,
    pub game_files_ready: bool,
    pub game_files_present: bool,
    pub game_files_for: String,
    pub saved_servers: Vec<servers::Saved>,
    /// Play was pressed before sign-in or the game files were done; start the game once they are.
    pub launch_after_sign_in: bool,
    pub launch_after_files: bool,
}

pub type Shared = Arc<Mutex<Launcher>>;

pub fn lock(shared: &Shared) -> Result<MutexGuard<'_, Launcher>> {
    shared
        .lock()
        .map_err(|_| anyhow!("Launcher state is unavailable."))
}

pub struct Snapshot {
    pub preferences: Preferences,
    pub client_available: bool,
    pub session: Session,
    pub warning: Option<String>,
    pub account: account::View,
    pub quick_setup: quick_setup::Progress,
    pub quick_setup_can_undo: bool,
    pub on_battery: bool,
    pub game_files_ready: bool,
    pub game_files_present: bool,
    pub download: download::Progress,
    pub installed_versions: Vec<String>,
    pub saved_servers: Vec<servers::Saved>,
    pub busy: bool,
}

impl Launcher {
    pub fn load(folders: &Folders) -> Result<Self> {
        let config_path = folders.config.join("preferences.json");
        std::fs::create_dir_all(&folders.logs)?;
        let (preferences, warning) = if config_path.exists() {
            match preferences::load(&config_path) {
                Ok(preferences) => (preferences, None),
                Err(_) => {
                    let kept =
                        std::fs::copy(&config_path, config_path.with_extension("bak")).is_ok();
                    let detail = if kept {
                        " A copy was kept as preferences.bak."
                    } else {
                        ""
                    };
                    (
                        Preferences::default(),
                        Some(format!(
                            "Saved preferences could not be loaded. Defaults are in use; saving settings will replace the old file.{detail}"
                        )),
                    )
                }
            }
        } else {
            (Preferences::default(), None)
        };
        let client_path = match std::env::var_os("MAKO_CLIENT_PATH") {
            Some(path) => std::path::absolute(PathBuf::from(path))?,
            None => {
                let file_name = format!("mako-client{}", std::env::consts::EXE_SUFFIX);
                let beside = std::env::current_exe()?.with_file_name(file_name);
                client_binary::choose(beside, client_binary::cpu_supports_v3())
            }
        };
        let minecraft_dir = config_path.with_file_name("minecraft");
        import::set_launcher_minecraft_dir(minecraft_dir.clone());
        let accounts = Arc::new(Accounts::new(
            account::client_id(
                option_env!("MAKO_MSA_CLIENT_ID"),
                std::env::var("MAKO_MSA_CLIENT_ID").ok().as_deref(),
            ),
            account::DEV_BUILD,
            mako_auth::Endpoints::default(),
            keychain::TokenStore::new(Box::new(keychain::SystemKeychain)),
            Some(folders.cache.join("skins")),
            config_path.with_file_name("accounts.json").into(),
            config_path.with_file_name("entitlements.json").into(),
        ));
        accounts.restore();
        Ok(Self {
            preferences,
            config_path,
            client_path,
            log_path: folders.logs.join("client.log"),
            warning,
            process: ClientProcess::with_crash_dir(crash::reports_dir()),
            launch_in_progress: false,
            import_in_progress: false,
            accounts,
            quick_setup: Arc::default(),
            downloader: Arc::default(),
            minecraft_dir,
            game_files_ready: false,
            game_files_present: false,
            game_files_for: String::new(),
            saved_servers: servers::load(servers::game_config_dir().as_deref()),
            launch_after_sign_in: false,
            launch_after_files: false,
        })
    }

    pub fn snapshot(&mut self) -> Result<Snapshot> {
        self.track_crashes()?;
        if self.game_files_for != self.preferences.game_version {
            self.game_files_for
                .clone_from(&self.preferences.game_version);
            self.game_files_present = false;
        }
        if !self.game_files_present {
            self.game_files_present = !self.needs_game_files()
                || resolve_game_files(&self.minecraft_dir, &self.preferences.game_version)
                    != download::GameFiles::Missing;
        }
        let installed_versions = mako_assets::MinecraftDir::default_root()
            .map(|root| {
                versions::VERSIONS
                    .iter()
                    .filter(|version| {
                        version.available && download::is_version_installed(&root, version.id)
                    })
                    .map(|version| version.id.to_string())
                    .collect()
            })
            .unwrap_or_default();
        Ok(Snapshot {
            preferences: self.preferences.clone(),
            client_available: self.client_path.is_file(),
            session: self.process.status()?,
            warning: self.warning.clone(),
            account: self.accounts.view(),
            quick_setup: self.quick_setup.progress(),
            quick_setup_can_undo: quick_setup::can_undo(&self.undo_path()),
            on_battery: mako_sysmem::power::on_battery(),
            game_files_ready: self.game_files_ready,
            game_files_present: self.game_files_present,
            download: self.downloader.progress(),
            installed_versions,
            saved_servers: self.saved_servers.clone(),
            busy: self.launch_in_progress || self.import_in_progress,
        })
    }

    pub fn needs_game_files(&self) -> bool {
        !(account::DEV_BUILD && self.preferences.checker)
    }

    pub fn undo_path(&self) -> PathBuf {
        self.config_path.with_file_name("quick-setup-undo.json")
    }

    pub fn options_path() -> Option<PathBuf> {
        crash::client_dir().map(|dir| dir.join("options.txt"))
    }

    pub fn save(&mut self, preferences: Preferences) -> Result<()> {
        preferences::save(&self.config_path, &preferences)?;
        self.preferences = preferences;
        self.warning = None;
        Ok(())
    }

    pub fn game_busy(&mut self) -> Result<bool> {
        Ok(self.launch_in_progress || self.process.status()?.running)
    }

    fn track_crashes(&mut self) -> Result<()> {
        let Some(ended) = self.process.take_ended()? else {
            return Ok(());
        };
        let before = self.preferences.clone();
        let recovery = self.preferences.record_session(ended.failed);
        if recovery.safe_mode {
            let mut warning = String::from(
                "The game crashed twice in a row, so Rupture is in safe mode. All mods are off and graphics are on default settings. Nothing was deleted.",
            );
            if recovery.api_dropped {
                warning.push_str(" The graphics API is back on automatic.");
            }
            warning.push_str(" Press Turn them back on when you are ready.");
            self.warning = Some(warning);
        }
        if self.preferences != before
            && let Err(error) = preferences::save(&self.config_path, &self.preferences)
        {
            eprintln!("Cannot save the crash count: {error:#}");
        }
        Ok(())
    }
}

pub fn resolve_game_files(own_dir: &Path, version_id: &str) -> download::GameFiles {
    let existing = mako_assets::MinecraftDir::locate().ok();
    download::resolve_version(existing.as_ref(), own_dir, version_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_keep_the_tauri_identifier() -> Result<()> {
        let folders = Folders::for_user()?;
        for dir in [&folders.config, &folders.cache] {
            assert!(dir.ends_with(IDENTIFIER), "{}", dir.display());
        }
        assert!(folders.logs.to_string_lossy().contains(IDENTIFIER));
        Ok(())
    }
}
