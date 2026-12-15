//! Turns a backend snapshot into the plain values the UI shows, and sets them on the `Backend` global.

use base64::Engine;
use mako_launcher_core::account::Phase;
use mako_launcher_core::beta;
use mako_launcher_core::download::{DownloadPhase, Progress};
use mako_launcher_core::preferences::GraphicsApi;
use mako_launcher_core::quick_setup::{self, Cap, Mode, Outcome};
use mako_launcher_core::versions;
use slint::{Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};

use crate::state::Snapshot;
use crate::ui::{AccountRow, AppWindow, Backend, Choice, VersionRow};
use slint::ComponentHandle;

/// The game's exit code when the Minecraft files are missing.
const MISSING_FILES_EXIT_CODE: i32 = 78;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub badge: String,
    pub version_id: String,
    pub version_name: String,
    pub versions: Vec<(String, String, String, bool, bool)>,
    pub running: bool,
    pub can_play: bool,
    pub play_hint: String,
    pub progress: i32,
    pub files_detail: String,
    pub files_running: bool,
    pub files_failed: bool,
    pub status_line: String,
    pub status_ok: bool,
    pub beta_state: &'static str,
    pub beta_text: String,
    pub safe_mode: bool,
    pub account_visible: bool,
    pub account_label: String,
    pub head: Option<String>,
    pub accounts: Vec<(String, String, bool)>,
    pub phase: &'static str,
    pub user_code: String,
    pub verification_uri: String,
    pub offline_only: bool,
    pub dev_build: bool,
    pub crash: Option<String>,
    pub player_name: String,
    pub checker: bool,
    pub keep_open: bool,
    pub vsync: bool,
    pub graphics_api: String,
    pub api_options: Vec<(String, String)>,
    pub start_server: String,
    pub start_options: Vec<(String, String)>,
    pub quick_state: &'static str,
    pub quick_step: String,
    pub quick_done: f32,
    pub quick_summary: String,
    pub quick_results: Vec<String>,
    pub quick_choice: String,
    pub quick_can_undo: bool,
    pub quick_ready: bool,
    pub on_battery: bool,
    pub quick_mode: &'static str,
    /// Messages to show once each: account errors, the safe mode warning, how the game ended.
    pub messages: Vec<String>,
}

pub fn api_name(api: GraphicsApi) -> &'static str {
    match api {
        GraphicsApi::Dx12 => "DirectX 12",
        GraphicsApi::Vulkan => "Vulkan",
        GraphicsApi::Gl => "OpenGL",
    }
}

pub fn mode_id(mode: Mode) -> &'static str {
    match mode {
        Mode::Max => "max",
        Mode::Balanced => "balanced",
        Mode::PowerSaver => "power_saver",
    }
}

fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Max => "Max performance",
        Mode::Balanced => "Balanced",
        Mode::PowerSaver => "Power saver",
    }
}

pub fn badge(launcher_version: &str, dev_build: bool) -> &'static str {
    if dev_build {
        "DEV"
    } else if launcher_version.starts_with("0.") || launcher_version.contains('-') {
        "BETA"
    } else {
        ""
    }
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

fn step_text(phase: DownloadPhase) -> &'static str {
    match phase {
        DownloadPhase::Manifest => "Asking Mojang for the file list",
        DownloadPhase::VersionMeta => "Reading the version file list",
        DownloadPhase::ClientJar => "The game's textures and models",
        DownloadPhase::AssetIndex => "Reading the list of sounds and languages",
        DownloadPhase::AssetObjects => "Sounds, music and languages",
        DownloadPhase::Reports => "Building the block list with Java, one time",
    }
}

fn exit_message(
    session: &mako_launcher_core::process::Session,
    client_available: bool,
) -> Option<String> {
    if session.running {
        return None;
    }
    if session.failed && session.exit_code == Some(MISSING_FILES_EXIT_CODE) {
        return Some("The Minecraft files are missing. Press Play to download them.".into());
    }
    if session.failed {
        return Some(match session.exit_code {
            Some(code) => format!("Game exited with code {code}. Open Client log for details."),
            None => "Game stopped unexpectedly. Open Client log for details.".into(),
        });
    }
    (!client_available).then(|| {
        "Game executable not found. Built from source? Run: cargo build --release -p mako-client"
            .into()
    })
}

fn video_text(video: quick_setup::Video) -> String {
    let lighting = [
        "smooth lighting off",
        "smooth lighting min",
        "smooth lighting max",
    ]
    .get(usize::from(video.smooth_lighting))
    .copied()
    .unwrap_or_default();
    format!(
        "render distance {}, {}, {lighting}",
        video.render_distance,
        if video.fancy { "Fancy" } else { "Fast" }
    )
}

fn result_line(report: &quick_setup::Report) -> String {
    let Some(choice) = report.choice else {
        return "No graphics API worked on this PC. Nothing was changed.".into();
    };
    if !report.applied {
        return "The settings could not be saved. Nothing was changed.".into();
    }
    let cap = match choice.cap {
        Cap::Limit { fps } => format!(" Frame rate capped at {fps} FPS."),
        Cap::Uncapped => " No frame rate limit, VSync off.".into(),
    };
    format!(
        "{}: {}, {}.{cap}",
        mode_label(report.mode),
        api_name(choice.api),
        video_text(choice.video)
    )
}

pub fn build(snap: &Snapshot, launcher_version: &str) -> View {
    let prefs = &snap.preferences;
    let account = &snap.account;
    let signed_in = matches!(account.phase, Phase::SignedIn { .. });
    let offline_only = account.dev_build && !account.available;
    let beta_state = if account.dev_build || !signed_in {
        "open"
    } else {
        match account.beta.state {
            beta::State::Open => "open",
            beta::State::Checking => "checking",
            beta::State::Locked => "locked",
        }
    };
    let version = versions::find(&prefs.game_version);
    let mut versions_list: Vec<_> = versions::VERSIONS
        .iter()
        .filter(|version| version.available)
        .map(|version| {
            (
                version.id.to_string(),
                version.name.to_string(),
                version.summary.to_string(),
                true,
                snap.installed_versions.iter().any(|id| id == version.id),
            )
        })
        .collect();
    versions_list.push((
        String::new(),
        "Newer versions".into(),
        String::new(),
        false,
        false,
    ));

    let files_running = matches!(snap.download, Progress::Running { .. });
    let files_failed = !snap.game_files_ready
        && matches!(snap.download, Progress::Failed { .. })
        && !snap.session.running;
    let (mut play_hint, mut files_detail, mut progress) = (String::new(), String::new(), -1);
    match &snap.download {
        Progress::Running {
            version,
            phase,
            done,
            total,
            bytes_done,
            bytes_total,
            percent,
        } => {
            play_hint = format!("Downloading Minecraft {version} from Mojang, only needed once");
            let mut parts = vec![step_text(*phase).to_string()];
            if *phase == DownloadPhase::AssetObjects {
                parts.push(format!("{done} of {total} files"));
            }
            if *bytes_total > 0 {
                parts.push(format!(
                    "{} of {}",
                    megabytes(*bytes_done),
                    megabytes(*bytes_total)
                ));
            }
            files_detail = parts.join(", ");
            progress = i32::from(*percent);
        }
        Progress::Failed { message, .. } if files_failed => {
            play_hint = "Could not download the Minecraft files".into();
            files_detail.clone_from(message);
        }
        _ => {}
    }
    if play_hint.is_empty() {
        play_hint = if snap.session.running {
            format!("Rupture is running · {}", prefs.game_version)
        } else if snap.busy {
            "Launching…".into()
        } else if beta_state == "checking" {
            "Checking beta access…".into()
        } else {
            String::new()
        };
    }

    let account_part = if signed_in {
        "Signed in"
    } else if account.dev_build {
        "Offline mode"
    } else {
        "Not signed in"
    };
    let api_part = prefs.graphics_api.map_or("Automatic", api_name);
    let vsync_part = if prefs.vertical_sync {
        "V-sync on"
    } else {
        "V-sync off"
    };

    let account_label = match &account.phase {
        Phase::SignedIn { name, .. } => name.clone(),
        _ if offline_only => prefs.player_name.clone(),
        Phase::Starting | Phase::Checking | Phase::Waiting { .. } | Phase::Browser => {
            "Signing in…".into()
        }
        _ => "Sign in".into(),
    };
    let (user_code, verification_uri) = match &account.phase {
        Phase::Waiting {
            user_code,
            verification_uri,
        } => (
            user_code.clone(),
            verification_uri
                .trim_start_matches("https://")
                .trim_start_matches("www.")
                .to_string(),
        ),
        _ => Default::default(),
    };

    let mut messages = Vec::new();
    if let Phase::Failed { message } = &account.phase {
        messages.push(message.clone());
    }
    messages.extend(account.warning.clone());
    messages.extend(snap.warning.clone());
    messages.extend(exit_message(&snap.session, snap.client_available));

    let (quick_state, quick_step, quick_done) = match &snap.quick_setup {
        quick_setup::Progress::Idle => ("idle", String::new(), 0.0),
        quick_setup::Progress::Running { done, total, api } => (
            "running",
            format!(
                "Testing {} ({} of {})…",
                api_name(*api),
                done + 1,
                total.max(&1)
            ),
            *done as f32 / (*total).max(1) as f32,
        ),
        quick_setup::Progress::Finished(_) => ("done", String::new(), 1.0),
        quick_setup::Progress::Failed { message } => ("failed", message.clone(), 0.0),
        quick_setup::Progress::Cancelled => ("cancelled", String::new(), 0.0),
    };
    let (quick_results, quick_choice, quick_summary) = match &snap.quick_setup {
        quick_setup::Progress::Finished(report) => (
            report
                .runs
                .iter()
                .map(|run| match run.outcome {
                    Outcome::Ok => format!(
                        "{:<11} {:>5.0} FPS  (1% low {:.0})",
                        api_name(run.api),
                        run.fps,
                        run.low1_fps
                    ),
                    Outcome::Failed => format!("{:<11} did not start", api_name(run.api)),
                    Outcome::Crashed => format!("{:<11} crashed", api_name(run.api)),
                    Outcome::Timeout => format!("{:<11} timed out", api_name(run.api)),
                })
                .collect(),
            result_line(report),
            match report.choice {
                Some(choice) if report.applied => {
                    format!("{}: {}", mode_label(report.mode), api_name(choice.api))
                }
                _ => String::new(),
            },
        ),
        _ => Default::default(),
    };

    View {
        badge: badge(launcher_version, account.dev_build).into(),
        version_id: prefs.game_version.clone(),
        version_name: version
            .map_or(prefs.game_version.clone(), |version| {
                version.name.to_string()
            })
            .to_uppercase(),
        versions: versions_list,
        running: snap.session.running,
        can_play: !snap.busy
            && snap.client_available
            && !snap.session.running
            && !files_running
            && beta_state != "checking",
        play_hint,
        progress,
        files_detail,
        files_running,
        files_failed,
        status_line: format!("{account_part} · {api_part} · {vsync_part}"),
        status_ok: snap.client_available && (signed_in || account.dev_build),
        beta_state,
        beta_text: if account.beta.offline {
            "Could not reach the beta server. Check your connection.".into()
        } else {
            "Rupture is not open for your account right now. Check again later.".into()
        },
        safe_mode: prefs.safe_mode,
        account_visible: account.available || account.dev_build,
        account_label,
        head: match &account.phase {
            Phase::SignedIn { head, .. } => head.clone(),
            _ => None,
        },
        accounts: account
            .accounts
            .iter()
            .map(|entry| (entry.uuid.clone(), entry.name.clone(), entry.active))
            .collect(),
        phase: match account.phase {
            Phase::SignedOut => "signed_out",
            Phase::Starting => "starting",
            Phase::Browser => "browser",
            Phase::Waiting { .. } => "waiting",
            Phase::Checking => "checking",
            Phase::SignedIn { .. } => "signed_in",
            Phase::Failed { .. } => "failed",
        },
        user_code,
        verification_uri,
        offline_only,
        dev_build: account.dev_build,
        crash: snap.session.crash.clone(),
        player_name: prefs.player_name.clone(),
        checker: prefs.checker,
        keep_open: prefs.keep_open,
        vsync: prefs.vertical_sync,
        graphics_api: prefs.graphics_api.map_or("", GraphicsApi::flag).into(),
        api_options: std::iter::once((String::new(), "Automatic".to_string()))
            .chain(
                GraphicsApi::offered()
                    .iter()
                    .map(|api| (api.flag().to_string(), api_name(*api).to_string())),
            )
            .collect(),
        start_server: prefs.start_server.clone().unwrap_or_default(),
        start_options: std::iter::once((String::new(), "Title screen".to_string()))
            .chain(
                snap.saved_servers
                    .iter()
                    .map(|server| (server.address.clone(), server.name.clone())),
            )
            .collect(),
        quick_state,
        quick_step,
        quick_done,
        quick_summary,
        quick_results,
        quick_choice,
        quick_can_undo: snap.quick_setup_can_undo,
        quick_ready: snap.client_available
            && (signed_in || account.dev_build)
            && snap.game_files_present,
        on_battery: snap.on_battery,
        quick_mode: mode_id(prefs.quick_setup_mode),
        messages,
    }
}

/// Decodes a `data:image/png;base64,` URL. shortcut: PNG only; other icon types show the letter tile instead.
pub fn decode_data_url(url: &str) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let data = url.strip_prefix("data:image/png;base64,")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    let image = mako_assets::decode_png(&bytes).ok()?;
    Some(SharedPixelBuffer::clone_from_slice(
        &image.rgba,
        image.width,
        image.height,
    ))
}

fn model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

fn choices(list: &[(String, String)]) -> ModelRc<Choice> {
    model(
        list.iter()
            .map(|(value, label)| Choice {
                value: value.into(),
                label: label.into(),
            })
            .collect(),
    )
}

pub fn apply(app: &AppWindow, view: &View, previous: &View) {
    let backend = app.global::<Backend>();
    let text = |value: &str| SharedString::from(value);
    backend.set_badge(text(&view.badge));
    backend.set_version_id(text(&view.version_id));
    backend.set_version_name(text(&view.version_name));
    if view.versions != previous.versions {
        backend.set_versions(model(
            view.versions
                .iter()
                .map(|(id, name, summary, available, installed)| VersionRow {
                    id: id.into(),
                    name: name.into(),
                    summary: summary.into(),
                    available: *available,
                    installed: *installed,
                })
                .collect(),
        ));
    }
    backend.set_running(view.running);
    backend.set_can_play(view.can_play);
    backend.set_play_hint(text(&view.play_hint));
    backend.set_progress(view.progress);
    backend.set_files_detail(text(&view.files_detail));
    backend.set_files_running(view.files_running);
    backend.set_files_failed(view.files_failed);
    backend.set_status_line(text(&view.status_line));
    backend.set_status_ok(view.status_ok);
    backend.set_beta_state(text(view.beta_state));
    backend.set_beta_text(text(&view.beta_text));
    backend.set_safe_mode(view.safe_mode);
    backend.set_account_visible(view.account_visible);
    backend.set_account_label(text(&view.account_label));
    if view.head != previous.head {
        let head = view.head.as_deref().and_then(decode_data_url);
        backend.set_has_head(head.is_some());
        backend.set_account_head(head.map(Image::from_rgba8).unwrap_or_default());
    }
    if view.accounts != previous.accounts {
        backend.set_accounts(model(
            view.accounts
                .iter()
                .map(|(uuid, name, active)| AccountRow {
                    uuid: uuid.into(),
                    name: name.into(),
                    active: *active,
                })
                .collect(),
        ));
    }
    backend.set_phase(text(view.phase));
    if view.phase == "signed_in" && previous.phase != "signed_in" {
        backend.set_sign_in_open(false);
    }
    backend.set_user_code(text(&view.user_code));
    backend.set_verification_uri(text(&view.verification_uri));
    backend.set_offline_only(view.offline_only);
    backend.set_dev_build(view.dev_build);
    if view.crash != previous.crash
        && let Some(name) = &view.crash
    {
        backend.set_crash_name(text(name));
        backend.set_crash_status(SharedString::new());
        backend.set_crash_open(true);
    }
    backend.set_player_name(text(&view.player_name));
    backend.set_checker(view.checker);
    backend.set_keep_open(view.keep_open);
    backend.set_vsync(view.vsync);
    backend.set_graphics_api(text(&view.graphics_api));
    if view.api_options != previous.api_options {
        backend.set_api_options(choices(&view.api_options));
    }
    backend.set_start_server(text(&view.start_server));
    let start_label = view
        .start_options
        .iter()
        .find(|(value, _)| *value == view.start_server)
        .map_or(view.start_server.as_str(), |(_, label)| label.as_str());
    backend.set_start_label(text(start_label));
    if view.start_options != previous.start_options {
        backend.set_start_options(choices(&view.start_options));
    }
    backend.set_quick_state(text(view.quick_state));
    backend.set_quick_step(text(&view.quick_step));
    backend.set_quick_done(view.quick_done);
    backend.set_quick_summary(text(&view.quick_summary));
    if view.quick_results != previous.quick_results {
        backend.set_quick_results(model(
            view.quick_results.iter().map(SharedString::from).collect(),
        ));
    }
    backend.set_quick_choice(text(&view.quick_choice));
    backend.set_quick_can_undo(view.quick_can_undo);
    backend.set_quick_ready(view.quick_ready);
    backend.set_on_battery(view.on_battery);
    backend.set_quick_mode(text(view.quick_mode));
    if let Some(message) = view
        .messages
        .iter()
        .find(|message| !previous.messages.contains(message))
    {
        backend.set_notice(text(message));
        backend.set_notice_error(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badges_follow_the_build() {
        assert_eq!(badge("0.1.28", false), "BETA");
        assert_eq!(badge("1.0.0-rc.1", false), "BETA");
        assert_eq!(badge("1.0.0", false), "");
        assert_eq!(badge("1.0.0", true), "DEV");
    }

    #[test]
    fn data_urls_decode_png_only() {
        assert!(decode_data_url("data:image/webp;base64,AAAA").is_none());
        assert!(decode_data_url("data:image/png;base64,!!").is_none());
    }

    #[test]
    fn exit_messages_name_the_cause() {
        let mut session = mako_launcher_core::process::Session {
            failed: true,
            exit_code: Some(MISSING_FILES_EXIT_CODE),
            ..Default::default()
        };
        assert!(exit_message(&session, true).is_some_and(|text| text.contains("missing")));
        session.exit_code = Some(3);
        assert!(exit_message(&session, true).is_some_and(|text| text.contains("code 3")));
        session.failed = false;
        assert_eq!(exit_message(&session, true), None);
        assert!(exit_message(&session, false).is_some());
    }
}
