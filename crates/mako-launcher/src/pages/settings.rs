use std::sync::Mutex;

use anyhow::{Result, anyhow, bail};
use mako_launcher_core::account::DEV_BUILD;
use mako_launcher_core::preferences::{GraphicsApi, Preferences};
use mako_launcher_core::quick_setup::{self, Mode};
use mako_launcher_core::{download, import, servers};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::Ctx;
use crate::state::{self, Launcher, resolve_game_files};
use crate::{AppWindow, Backend, ImportRow};

/// The backup the last import made, so it can be undone from the same screen.
static LAST_IMPORT: Mutex<Option<String>> = Mutex::new(None);

pub fn init(app: &AppWindow, ctx: &Ctx) {
    let backend = app.global::<Backend>();
    backend.on_set_pref({
        let ctx = ctx.clone();
        move |key, value| {
            let (key, value) = (key.to_string(), value.to_string());
            ctx.spawn(move |ctx| {
                let mut launcher = state::lock(&ctx.shared)?;
                let mut preferences = launcher.preferences.clone();
                set(&mut preferences, &key, &value)?;
                preferences.keep_dev_only(DEV_BUILD);
                launcher.save(preferences)
            });
        }
    });
    backend.on_settings_opened({
        let ctx = ctx.clone();
        move || {
            ctx.spawn(|ctx| {
                let saved = servers::load(servers::game_config_dir().as_deref());
                state::lock(&ctx.shared)?.saved_servers = saved;
                Ok(())
            });
        }
    });
    backend.on_quick_start({
        let ctx = ctx.clone();
        move |mode| {
            let mode = mode.to_string();
            ctx.spawn(move |ctx| quick_start(ctx, &mode));
        }
    });
    backend.on_quick_cancel({
        let ctx = ctx.clone();
        move || {
            ctx.spawn(|ctx| {
                state::lock(&ctx.shared)?.quick_setup.cancel();
                Ok(())
            });
        }
    });
    backend.on_quick_undo({
        let ctx = ctx.clone();
        move || {
            ctx.spawn(|ctx| {
                let mut launcher = state::lock(&ctx.shared)?;
                if launcher.quick_setup.running() {
                    bail!("Wait for Quick setup to finish.");
                }
                let mut preferences = launcher.preferences.clone();
                quick_setup::undo(
                    &mut preferences,
                    Launcher::options_path().as_deref(),
                    &launcher.undo_path(),
                )?;
                launcher.save(preferences)?;
                launcher.quick_setup.forget();
                ctx.notice("Your previous graphics settings are back.".into(), false);
                Ok(())
            });
        }
    });
    backend.on_import_detect({
        let ctx = ctx.clone();
        move || {
            ctx.ui(|app| app.global::<Backend>().set_import_searching(true));
            ctx.spawn(|ctx| {
                let rows: Vec<(String, String, String, bool)> = import::detect()
                    .into_iter()
                    .map(|source| {
                        let detail = [source.profile, source.minecraft_version]
                            .into_iter()
                            .flatten()
                            .collect::<Vec<_>>()
                            .join(" · ");
                        let detail = if detail.is_empty() {
                            "Found on this computer.".into()
                        } else {
                            detail
                        };
                        (
                            source.source.id().into(),
                            source.label.into(),
                            detail,
                            source.supported,
                        )
                    })
                    .collect();
                ctx.ui(move |app| {
                    let backend = app.global::<Backend>();
                    backend.set_import_searching(false);
                    backend.set_import_sources(ModelRc::new(VecModel::from(
                        rows.into_iter()
                            .map(|(id, label, detail, supported)| ImportRow {
                                id: id.into(),
                                label: label.into(),
                                detail: detail.into(),
                                supported,
                            })
                            .collect::<Vec<_>>(),
                    )));
                    backend.set_import_can_undo(last_import().is_some());
                });
                Ok(())
            });
        }
    });
    backend.on_import_apply({
        let ctx = ctx.clone();
        move |source| {
            let source = source.to_string();
            ctx.spawn(move |ctx| import_apply(ctx, &source));
        }
    });
    backend.on_import_undo({
        let ctx = ctx.clone();
        move || ctx.spawn(import_undo)
    });
}

fn set(preferences: &mut Preferences, key: &str, value: &str) -> Result<()> {
    let on = value == "true";
    match key {
        "keep_open" => preferences.keep_open = on,
        "vertical_sync" => preferences.vertical_sync = on,
        "checker" => preferences.checker = on,
        "player_name" => preferences.player_name = value.trim().into(),
        "start_server" => preferences.start_server = (!value.is_empty()).then(|| value.into()),
        "graphics_api" => {
            preferences.graphics_api = GraphicsApi::offered()
                .iter()
                .copied()
                .find(|api| api.flag() == value);
        }
        _ => bail!("Unknown setting {key}."),
    }
    preferences.validate()
}

fn quick_start(ctx: &Ctx, mode: &str) -> Result<()> {
    let mode = match mode {
        "balanced" => Mode::Balanced,
        "power_saver" => Mode::PowerSaver,
        _ => Mode::Max,
    };
    let mut launcher = state::lock(&ctx.shared)?;
    if launcher.game_busy()? {
        bail!("Close the game before running Quick setup.");
    }
    if !launcher.client_path.is_file() {
        bail!("Client executable was not found.");
    }
    if launcher.preferences.quick_setup_mode != mode {
        let mut preferences = launcher.preferences.clone();
        preferences.quick_setup_mode = mode;
        launcher.save(preferences)?;
    }
    let job = quick_setup::Job {
        client: launcher.client_path.clone(),
        work_dir: launcher.config_path.with_file_name("quick-setup"),
        mode,
        minecraft_dir: match resolve_game_files(&launcher.minecraft_dir, mako_assets::GAME_VERSION)
        {
            download::GameFiles::Own(dir) => Some(dir),
            _ => None,
        },
    };
    let shared = ctx.shared.clone();
    let done = ctx.clone();
    launcher.quick_setup.start(job, move |report| {
        let applied = finish_quick_setup(&shared, report);
        done.refresh();
        applied
    })?;
    Ok(())
}

/// Applies the chosen settings when Quick setup ends.
fn finish_quick_setup(shared: &state::Shared, report: &quick_setup::Report) -> bool {
    let Ok(mut launcher) = state::lock(shared) else {
        return false;
    };
    report.choice.is_some_and(|choice| {
        let mut preferences = launcher.preferences.clone();
        let result = quick_setup::apply(
            choice,
            &mut preferences,
            Launcher::options_path().as_deref(),
            &launcher.undo_path(),
        )
        .and_then(|()| launcher.save(preferences));
        if let Err(error) = &result {
            launcher.warning = Some(format!(
                "Quick setup could not apply the settings. {error:#}"
            ));
        }
        result.is_ok()
    })
}

fn last_import() -> Option<String> {
    LAST_IMPORT.lock().ok().and_then(|last| last.clone())
}

fn import_player(launcher: &Launcher) -> Result<mako_import::Player> {
    if let Some((uuid, name)) = launcher.accounts.active_player() {
        return Ok(mako_import::Player {
            uuid: Some(uuid),
            name,
        });
    }
    if DEV_BUILD {
        return Ok(mako_import::Player {
            uuid: None,
            name: launcher.preferences.player_name.clone(),
        });
    }
    bail!("Sign in first, so the import knows which player to set up.")
}

/// Marks an import as running. Returns whether the game is running, which the import must know.
fn begin_import(ctx: &Ctx) -> Result<bool> {
    let mut launcher = state::lock(&ctx.shared)?;
    if launcher.import_in_progress {
        bail!("Another settings import is still running.");
    }
    let running = launcher.game_busy()?;
    launcher.import_in_progress = !running;
    Ok(running)
}

fn end_import(ctx: &Ctx) {
    if let Ok(mut launcher) = state::lock(&ctx.shared) {
        launcher.import_in_progress = false;
    }
}

fn import_status(ctx: &Ctx, text: String) {
    let can_undo = last_import().is_some();
    ctx.ui(move |app| {
        let backend = app.global::<Backend>();
        backend.set_import_status(text.into());
        backend.set_import_can_undo(can_undo);
    });
}

fn import_apply(ctx: &Ctx, source: &str) -> Result<()> {
    let player = import_player(&*state::lock(&ctx.shared)?)?;
    let plan = import::preview(source, &player).map_err(anyhow::Error::msg)?;
    let changed: Vec<String> = plan
        .groups
        .iter()
        .flat_map(|group| &group.items)
        .filter(|item| item.selected && !item.unchanged)
        .map(|item| item.id.clone())
        .collect();
    if changed.is_empty() {
        import_status(
            ctx,
            format!(
                "Nothing to import from {}: your settings already match.",
                plan.label
            ),
        );
        return Ok(());
    }
    let running = begin_import(ctx)?;
    let result = import::apply(source, &changed, &player, running);
    end_import(ctx);
    let applied = result.map_err(anyhow::Error::msg)?;
    if let Ok(mut last) = LAST_IMPORT.lock() {
        *last = applied.backup.as_ref().map(|backup| backup.id.clone());
    }
    let count = applied.applied.len();
    let noun = if count == 1 { "setting" } else { "settings" };
    import_status(ctx, format!("Imported {count} {noun} from {}.", plan.label));
    Ok(())
}

fn import_undo(ctx: &Ctx) -> Result<()> {
    let backup = last_import().ok_or_else(|| anyhow!("There is no import to undo."))?;
    let running = begin_import(ctx)?;
    let result = import::undo(&backup, running);
    end_import(ctx);
    let restored = result.map_err(anyhow::Error::msg)?;
    if let Ok(mut last) = LAST_IMPORT.lock() {
        *last = None;
    }
    import_status(
        ctx,
        format!(
            "Settings from before the {} import are back.",
            restored.label
        ),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_change_and_stay_valid() -> Result<()> {
        let mut preferences = Preferences::default();
        set(&mut preferences, "keep_open", "true")?;
        set(&mut preferences, "vertical_sync", "false")?;
        set(&mut preferences, "start_server", "")?;
        assert!(preferences.keep_open);
        assert!(!preferences.vertical_sync);
        assert_eq!(preferences.start_server, None);
        let api = GraphicsApi::offered()[0];
        set(&mut preferences, "graphics_api", api.flag())?;
        assert_eq!(preferences.graphics_api, Some(api));
        set(&mut preferences, "graphics_api", "")?;
        assert_eq!(preferences.graphics_api, None);
        assert!(set(&mut preferences, "player_name", "x").is_err());
        assert!(set(&mut preferences, "nope", "1").is_err());
        Ok(())
    }
}
