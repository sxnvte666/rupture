use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use mako_launcher_core::account::Phase;
use mako_launcher_core::process::{self, WindowControl};
use mako_launcher_core::{beta, crash, download, link, versions};
use slint::ComponentHandle;

use super::Ctx;
use crate::state::{self, Launcher, resolve_game_files};
use crate::{AppWindow, Backend};

/// Hides the launcher while the game runs and shows it again after, as the Tauri window did.
pub struct Window(pub slint::Weak<AppWindow>);

impl WindowControl for Window {
    fn close(&self) {
        let _ = self.0.upgrade_in_event_loop(|app| {
            let _ = app.hide();
        });
    }

    fn show(&self) {
        let _ = self.0.upgrade_in_event_loop(|app| {
            let _ = app.show();
            app.window().set_minimized(false);
        });
    }
}

pub fn init(app: &AppWindow, ctx: &Ctx) {
    let backend = app.global::<Backend>();
    let on = |work: fn(&Ctx) -> Result<()>| {
        let ctx = ctx.clone();
        move || ctx.spawn(work)
    };
    backend.on_play(on(play));
    backend.on_stop(on(|ctx| state::lock(&ctx.shared)?.process.stop().map(drop)));
    backend.on_cancel_download(on(|ctx| {
        let mut launcher = state::lock(&ctx.shared)?;
        launcher.launch_after_files = false;
        launcher.downloader.cancel();
        Ok(())
    }));
    backend.on_recheck_beta(on(|ctx| {
        state::lock(&ctx.shared)?.accounts.recheck_beta();
        ctx.notice("Checking your beta access again.".into(), false);
        Ok(())
    }));
    backend.on_leave_safe_mode(on(|ctx| {
        let mut launcher = state::lock(&ctx.shared)?;
        let mut preferences = launcher.preferences.clone();
        preferences.leave_safe_mode();
        launcher.save(preferences)
    }));
    backend.on_choose_version({
        let ctx = ctx.clone();
        move |id| {
            let id = id.to_string();
            ctx.spawn(move |ctx| {
                let mut launcher = state::lock(&ctx.shared)?;
                if versions::playable(&id).is_none() {
                    bail!("Choose an available Minecraft version.");
                }
                if launcher.game_busy()? {
                    bail!("Close the game before you change the version.");
                }
                let mut preferences = launcher.preferences.clone();
                preferences.game_version = id;
                launcher.save(preferences)
            });
        }
    });
    backend.on_sign_in({
        let ctx = ctx.clone();
        move |via_link| ctx.spawn(move |ctx| sign_in(ctx, via_link))
    });
    backend.on_cancel_sign_in(on(|ctx| {
        let mut launcher = state::lock(&ctx.shared)?;
        launcher.launch_after_sign_in = false;
        launcher.accounts.cancel_sign_in();
        Ok(())
    }));
    backend.on_sign_out(on(|ctx| {
        let launcher = account_change(ctx)?;
        launcher.accounts.sign_out().map_err(anyhow::Error::msg)
    }));
    backend.on_switch_account({
        let ctx = ctx.clone();
        move |uuid| {
            let uuid = uuid.to_string();
            ctx.spawn(move |ctx| {
                let launcher = account_change(ctx)?;
                launcher
                    .accounts
                    .switch_account(&uuid)
                    .map_err(anyhow::Error::msg)
            });
        }
    });
    backend.on_remove_account({
        let ctx = ctx.clone();
        move |uuid| {
            let uuid = uuid.to_string();
            ctx.spawn(move |ctx| {
                let launcher = account_change(ctx)?;
                launcher
                    .accounts
                    .remove_account(&uuid)
                    .map_err(anyhow::Error::msg)
            });
        }
    });
    backend.on_refresh_log(on(|ctx| {
        let text = read_log(&state::lock(&ctx.shared)?.log_path)?;
        ctx.ui(move |app| app.global::<Backend>().set_log_text(text.into()));
        Ok(())
    }));
    backend.on_open_crash(on(|ctx| {
        let path = crash_report(ctx)?;
        crash::open_report(&path).context("Could not open the crash report.")
    }));
    backend.on_copy_crash(on(|ctx| {
        let path = crash_report(ctx)?;
        let text = crash::read_report(&path).context("Could not read the crash report.")?;
        let status = match arboard::Clipboard::new().and_then(|mut board| board.set_text(text)) {
            Ok(()) => "Crash report copied.".to_string(),
            Err(error) => format!("Could not copy the report: {error}"),
        };
        ctx.ui(move |app| app.global::<Backend>().set_crash_status(status.into()));
        Ok(())
    }));
}

fn account_change(ctx: &Ctx) -> Result<std::sync::MutexGuard<'_, Launcher>> {
    let mut launcher = state::lock(&ctx.shared)?;
    if launcher.game_busy()? {
        bail!("Close the game first, or change the account in its Accounts screen.");
    }
    Ok(launcher)
}

fn sign_in(ctx: &Ctx, via_link: bool) -> Result<()> {
    let launcher = account_change(ctx)?;
    let window = ctx.app.clone();
    launcher
        .accounts
        .sign_in(via_link, move || {
            let _ = window.upgrade_in_event_loop(|app| {
                let _ = app.show();
                app.window().set_minimized(false);
            });
        })
        .map_err(anyhow::Error::msg)
}

fn read_log(path: &std::path::Path) -> Result<String> {
    use std::io::{Read, Seek, SeekFrom};
    const TAIL: u64 = 16384;
    let mut file = std::fs::File::open(path).context("No client log is available yet.")?;
    let length = file.metadata()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(TAIL)))?;
    let mut bytes = Vec::new();
    file.take(TAIL).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn crash_report(ctx: &Ctx) -> Result<PathBuf> {
    state::lock(&ctx.shared)?
        .process
        .crash_report()
        .map(PathBuf::from)
        .context("There is no crash report.")
}

/// Play: sign in first, then fetch the game files, then start the game. Each wait resumes from the poll thread.
pub fn play(ctx: &Ctx) -> Result<()> {
    let mut launcher = state::lock(&ctx.shared)?;
    if launcher.game_busy()? {
        return Ok(());
    }
    let account = launcher.accounts.view();
    let signed_in = matches!(account.phase, Phase::SignedIn { .. });
    if !account.dev_build && account.available && !signed_in {
        launcher.launch_after_sign_in = true;
        if matches!(account.phase, Phase::SignedOut | Phase::Failed { .. }) {
            drop(launcher);
            sign_in(ctx, false)?;
        }
        ctx.ui(|app| app.global::<Backend>().set_sign_in_open(true));
        return Ok(());
    }
    if signed_in && !account.dev_build && account.beta.state != beta::State::Open {
        return Ok(());
    }
    if launcher.import_in_progress {
        bail!("Wait for the settings import to finish.");
    }
    if launcher.quick_setup.running() {
        bail!("Wait for Quick setup to finish.");
    }
    if launcher.downloader.running() {
        launcher.launch_after_files = true;
        return Ok(());
    }
    let own_dir = launcher.minecraft_dir.clone();
    let version_id = launcher.preferences.game_version.clone();
    drop(launcher);
    let files = resolve_game_files(&own_dir, &version_id);
    let mut launcher = state::lock(&ctx.shared)?;
    let missing = files == download::GameFiles::Missing && launcher.needs_game_files();
    launcher.game_files_ready = !missing;
    if missing {
        launcher.downloader.start(own_dir, version_id)?;
        launcher.launch_after_files = true;
        return Ok(());
    }
    drop(launcher);
    start_client(ctx)
}

fn start_client(ctx: &Ctx) -> Result<()> {
    let (accounts, own_dir, version_id) = {
        let mut launcher = state::lock(&ctx.shared)?;
        if launcher.game_busy()? {
            bail!("The client is already starting or running.");
        }
        launcher.launch_in_progress = true;
        (
            launcher.accounts.clone(),
            launcher.minecraft_dir.clone(),
            launcher.preferences.game_version.clone(),
        )
    };
    ctx.refresh();
    let session = accounts.launch_session();
    let files = resolve_game_files(&own_dir, &version_id);
    let mut launcher = state::lock(&ctx.shared)?;
    launcher.launch_in_progress = false;
    let session = session.map_err(anyhow::Error::msg)?;
    let minecraft_dir = match files {
        download::GameFiles::Own(dir) => Some(dir),
        download::GameFiles::Existing => None,
        download::GameFiles::Missing if !launcher.needs_game_files() => None,
        download::GameFiles::Missing => {
            bail!(
                "The Minecraft {version_id} files are missing. Press Play again to download them."
            )
        }
    };
    let start = match launcher.preferences.start_server.clone() {
        Some(address) => process::Start::Join(address),
        None => process::Start::Multiplayer,
    };
    let args = process::arguments(&launcher.preferences, session.as_ref(), start)?;
    let provider: Arc<dyn link::Provider> = Arc::new(launcher.accounts.clone());
    let Launcher {
        process,
        client_path,
        log_path,
        ..
    } = &mut *launcher;
    process.launch(
        client_path,
        log_path,
        &args,
        session.as_ref(),
        minecraft_dir.as_deref(),
        provider,
    )?;
    let keep_open = launcher.preferences.keep_open;
    drop(launcher);
    if !keep_open {
        let shared = ctx.shared.clone();
        process::close_until_exit(Arc::new(Window(ctx.app.clone())), move || {
            client_running(&shared)
        });
    }
    Ok(())
}

pub fn client_running(shared: &state::Shared) -> bool {
    state::lock(shared)
        .ok()
        .and_then(|mut launcher| launcher.process.status().ok())
        .is_some_and(|session| session.running)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_tail_is_the_last_16_kb() -> Result<()> {
        let dir = tempfile_dir()?;
        let path = dir.join("client.log");
        let text = format!("{}END", "x".repeat(20000));
        std::fs::write(&path, &text)?;
        let tail = read_log(&path)?;
        assert_eq!(tail.len(), 16384);
        assert!(tail.ends_with("END"));
        assert!(read_log(&dir.join("missing.log")).is_err());
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    fn tempfile_dir() -> Result<PathBuf> {
        let dir = std::env::temp_dir().join(format!("rupture-log-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }
}
