use std::env;
use std::error::Error;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

const COMMANDS: &[&str] = &[
    "get_state",
    "save_preferences",
    "launch_client",
    "join_server",
    "saved_servers",
    "add_server",
    "edit_server",
    "remove_server",
    "ping_server",
    "version_art",
    "mod_catalog",
    "install_mod",
    "add_own_mod",
    "remove_mod",
    "mod_icon",
    "pack_search",
    "install_pack",
    "remove_pack",
    "pack_icon",
    "sign_in",
    "cancel_sign_in",
    "sign_out",
    "switch_account",
    "remove_account",
    "recheck_beta",
    "stop_client",
    "read_client_log",
    "read_crash_report",
    "open_crash_report",
    "ensure_game_files",
    "download_version",
    "cancel_download",
    "import_detect",
    "import_preview",
    "import_apply",
    "import_undo",
    "import_hint",
    "import_hint_mark",
    "start_quick_setup",
    "cancel_quick_setup",
    "undo_quick_setup",
];
const CHILD_MARKER: &str = "MAKO_LAUNCHER_BUILD_CHILD";
const BUILD_ENV: &[&str] = &[
    "MAKO_UPDATE_ENDPOINT",
    "MAKO_UPDATE_PUBKEY",
    "MAKO_MSA_CLIENT_ID",
];

fn main() -> Result<(), Box<dyn Error>> {
    for name in BUILD_ENV {
        println!("cargo:rerun-if-env-changed={name}");
    }
    if let Some(out_dir) = out_dir_needing_relative_path() {
        return build_with_relative_out_dir(&out_dir);
    }
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))?;
    Ok(())
}

// GNU windres passes include directories to its preprocessor unquoted, so it fails when
// OUT_DIR contains a space. Rerun this script with OUT_DIR relative to the package and map
// the printed paths back to the absolute OUT_DIR.
fn out_dir_needing_relative_path() -> Option<PathBuf> {
    let windows_gnu = env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows")
        && env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|target_env| target_env == "gnu");
    if !windows_gnu || env::var_os(CHILD_MARKER).is_some() {
        return None;
    }
    let out_dir = PathBuf::from(env::var_os("OUT_DIR")?);
    out_dir
        .to_str()
        .is_some_and(|path| path.contains(char::is_whitespace))
        .then_some(out_dir)
}

fn build_with_relative_out_dir(out_dir: &Path) -> Result<(), Box<dyn Error>> {
    let package_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").ok_or("CARGO_MANIFEST_DIR is not set")?);
    let relative = relative_path(&package_dir, out_dir)
        .ok_or("OUT_DIR and the package are on different drives")?;
    let relative_text = relative.to_str().ok_or("OUT_DIR is not valid UTF-8")?;
    if relative_text.contains(char::is_whitespace) {
        return Err(format!(
            "windres cannot build from {}; use a CARGO_TARGET_DIR without spaces",
            out_dir.display()
        )
        .into());
    }
    let absolute_text = out_dir.to_str().ok_or("OUT_DIR is not valid UTF-8")?;
    let output = Command::new(env::current_exe()?)
        .current_dir(&package_dir)
        .env("OUT_DIR", &relative)
        .env(CHILD_MARKER, "1")
        .output()?;
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        println!("{}", line.replace(relative_text, absolute_text));
    }
    if !output.status.success() {
        return Err(format!("launcher build script failed with {}", output.status).into());
    }
    Ok(())
}

fn relative_path(base: &Path, target: &Path) -> Option<PathBuf> {
    let base: Vec<Component> = base.components().collect();
    let target: Vec<Component> = target.components().collect();
    if base.first() != target.first() {
        return None;
    }
    let shared = base.iter().zip(&target).take_while(|(a, b)| a == b).count();
    let mut relative = PathBuf::new();
    for _ in shared..base.len() {
        relative.push("..");
    }
    for component in &target[shared..] {
        relative.push(component);
    }
    Some(relative)
}
