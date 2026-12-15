//! The Mods page: third-party mods from the Peakstone catalog and mods the player adds from their own disk. Built-in
//! mods are not listed here; they live in the game (Right Shift). The game reads the same folders.

use anyhow::{Context, Result};
use base64::Engine;
use mako_peakstone::http::{Http, base_urls};
use mako_peakstone::mods::{self, Catalog, Folders, image_mime};

const USER_AGENT: &str = concat!("MakoLauncher/", env!("CARGO_PKG_VERSION"));

pub fn folders() -> Result<Folders> {
    let root = mako_mods::config_dir().context("Could not find the Mako config folder.")?;
    Ok(Folders::at(&root.join("peakstone")))
}

fn http() -> Result<Http> {
    Http::new(USER_AGENT).map_err(|e| anyhow::anyhow!("Could not start the download client: {e}"))
}

pub fn catalog(game_version: &str) -> Result<Catalog> {
    let bases = base_urls();
    let bases: Vec<&str> = bases.iter().map(String::as_str).collect();
    Ok(mods::load(&folders()?, &http()?, &bases, game_version)?)
}

pub fn install(id: &str, game_version: &str) -> Result<String> {
    Ok(mods::install(&folders()?, &http()?, id, game_version)?)
}

pub fn add_local(bytes: Vec<u8>, game_version: &str) -> Result<String> {
    Ok(mods::add_local(&folders()?, bytes, game_version)?)
}

pub fn remove(id: &str, local: bool, game_version: &str) -> Result<()> {
    Ok(mods::remove(&folders()?, id, local, game_version)?)
}

pub fn icon(id: &str, local: bool, game_version: &str) -> Option<String> {
    let bytes = mods::icon(&folders().ok()?, &http().ok()?, id, local, game_version)?;
    let mime = image_mime(&bytes)?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Some(format!("data:{mime};base64,{encoded}"))
}
