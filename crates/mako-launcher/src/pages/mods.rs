use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use mako_launcher_core::peakstone;
use mako_peakstone::mods::{Catalog, ModView, Reach};
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};

use super::Ctx;
use crate::view::decode_data_url;
use crate::{AppWindow, Backend, ModRow, state};

#[derive(Default)]
struct Mods {
    game_version: String,
    list: Vec<ModView>,
    icons: HashMap<String, SharedPixelBuffer<Rgba8Pixel>>,
}

type Shared = Arc<Mutex<Mods>>;

pub fn init(app: &AppWindow, ctx: &Ctx) {
    let mods = Shared::default();
    let backend = app.global::<Backend>();
    backend.on_load_mods({
        let (ctx, mods) = (ctx.clone(), mods.clone());
        move || {
            ctx.ui(|app| app.global::<Backend>().set_mods_loading(true));
            let mods = mods.clone();
            ctx.spawn(move |ctx| load(ctx, &mods));
        }
    });
    backend.on_filter_mods({
        let mods = mods.clone();
        let app = app.as_weak();
        move || {
            if let Some(app) = app.upgrade() {
                show(&app, &mods);
            }
        }
    });
    backend.on_mod_action({
        let (ctx, mods) = (ctx.clone(), mods.clone());
        move |id, action, local| {
            let (id, action, mods) = (id.to_string(), action.to_string(), mods.clone());
            ctx.ui({
                let id = id.clone();
                move |app| app.global::<Backend>().set_mod_busy(id.into())
            });
            ctx.spawn(move |ctx| {
                let version = game_version(ctx)?;
                let result = match action.as_str() {
                    "remove" => peakstone::remove(&id, local, &version),
                    _ => peakstone::install(&id, &version).map(|_| ()),
                };
                ctx.ui(|app| app.global::<Backend>().set_mod_busy("".into()));
                result?;
                load(ctx, &mods)
            });
        }
    });
    backend.on_add_own_mod({
        let (ctx, mods) = (ctx.clone(), mods.clone());
        move || {
            let mods = mods.clone();
            ctx.spawn(move |ctx| {
                let Some(path) = rfd::FileDialog::new()
                    .set_title("Add your own mod")
                    .add_filter("Mako mod", &["mpk"])
                    .pick_file()
                else {
                    return Ok(());
                };
                let bytes = std::fs::read(&path)
                    .with_context(|| format!("Could not read {}", path.display()))?;
                let name = peakstone::add_local(bytes, &game_version(ctx)?)?;
                ctx.notice(format!("Added {name}."), false);
                load(ctx, &mods)
            });
        }
    });
}

fn game_version(ctx: &Ctx) -> Result<String> {
    Ok(state::lock(&ctx.shared)?.preferences.game_version.clone())
}

fn load(ctx: &Ctx, mods: &Shared) -> Result<()> {
    let version = game_version(ctx)?;
    let result = peakstone::catalog(&version);
    let note = match &result {
        Ok(catalog) => note(catalog),
        Err(error) => format!("{error:#}"),
    };
    let list = result.map(all_mods).unwrap_or_default();
    let wanted: Vec<(String, bool)> = {
        let mut state = mods
            .lock()
            .map_err(|_| anyhow::anyhow!("Mods are unavailable."))?;
        if state.game_version != version {
            state.icons.clear();
            state.game_version.clone_from(&version);
        }
        state.list = list;
        state
            .list
            .iter()
            .filter(|item| item.has_icon && !state.icons.contains_key(&item.id))
            .map(|item| (item.id.clone(), item.local))
            .collect()
    };
    refresh(ctx, mods, note.clone());
    // Icons come one by one from the network; the list shows letter tiles until they arrive.
    for (id, local) in wanted {
        let Some(icon) =
            peakstone::icon(&id, local, &version).and_then(|url| decode_data_url(&url))
        else {
            continue;
        };
        if let Ok(mut state) = mods.lock() {
            state.icons.insert(id, icon);
        }
    }
    refresh(ctx, mods, note);
    Ok(())
}

fn refresh(ctx: &Ctx, mods: &Shared, note: String) {
    let mods = mods.clone();
    ctx.ui(move |app| {
        let backend = app.global::<Backend>();
        backend.set_mods_loading(false);
        backend.set_mods_note(note.into());
        show(app, &mods);
    });
}

fn note(catalog: &Catalog) -> String {
    if catalog.reach == Reach::Unavailable {
        return "Peakstone is offline. Your own mods still work.".into();
    }
    if catalog.catalog.is_empty() && catalog.installed.is_empty() {
        return catalog
            .message
            .clone()
            .unwrap_or_else(|| "No mods yet.".into());
    }
    catalog.message.clone().unwrap_or_default()
}

/// The catalog plus installed mods it does not list (the player's own, or ones taken off the catalog).
fn all_mods(catalog: Catalog) -> Vec<ModView> {
    let mut list = catalog.catalog;
    let extra: Vec<ModView> = catalog
        .installed
        .into_iter()
        .filter(|own| own.local || !list.iter().any(|entry| entry.id == own.id))
        .collect();
    list.extend(extra);
    list
}

fn action(item: &ModView) -> &'static str {
    match (&item.installed, &item.version) {
        _ if item.local => "remove",
        (None, Some(_)) => "install",
        (None, None) => "none",
        (Some(installed), Some(newest)) if installed != newest => "update",
        _ => "remove",
    }
}

fn state_text(item: &ModView) -> String {
    match (&item.installed, action(item)) {
        (installed, _) if item.local => format!("Your mod {}", installed.as_deref().unwrap_or(""))
            .trim()
            .into(),
        (None, _) => String::new(),
        (Some(installed), "update") => format!(
            "Installed {installed}, update to {}",
            item.version.as_deref().unwrap_or("")
        ),
        (Some(installed), _) => format!("Installed {installed}"),
    }
}

fn matches(item: &ModView, query: &str, filter: &str) -> bool {
    let text = [&item.name, &item.summary, &item.author, &item.id]
        .into_iter()
        .chain(&item.categories)
        .map(|part| part.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    let found = query
        .to_lowercase()
        .split_whitespace()
        .all(|word| text.contains(word));
    let shown = match filter {
        "all" => true,
        "installed" => item.installed.is_some() || item.local,
        category => item
            .categories
            .iter()
            .any(|own| own.eq_ignore_ascii_case(category)),
    };
    found && shown
}

fn show(app: &AppWindow, mods: &Shared) {
    let Ok(state) = mods.lock() else {
        return;
    };
    let backend = app.global::<Backend>();
    let (query, filter) = (backend.get_mod_query(), backend.get_mod_filter());
    let mut categories: Vec<String> = Vec::new();
    for category in state.list.iter().flat_map(|item| &item.categories) {
        if !categories
            .iter()
            .any(|known| known.eq_ignore_ascii_case(category))
        {
            categories.push(category.clone());
        }
    }
    categories.sort_by_key(|category| category.to_lowercase());
    let rows: Vec<ModRow> = state
        .list
        .iter()
        .filter(|item| matches(item, &query, &filter))
        .map(|item| {
            let icon = state.icons.get(&item.id).cloned();
            ModRow {
                id: item.id.as_str().into(),
                name: item.name.as_str().into(),
                summary: item.summary.as_str().into(),
                author: item.author.as_str().into(),
                tags: item
                    .categories
                    .first()
                    .map(|category| category.to_uppercase())
                    .unwrap_or_default()
                    .into(),
                state: state_text(item).into(),
                action: action(item).into(),
                local: item.local,
                has_icon: icon.is_some(),
                icon: icon.map(Image::from_rgba8).unwrap_or_default(),
                initial: item
                    .name
                    .chars()
                    .next()
                    .map(|first| first.to_uppercase().to_string())
                    .unwrap_or_default()
                    .into(),
            }
        })
        .collect();
    backend.set_mod_categories(ModelRc::new(VecModel::from(
        categories.into_iter().map(Into::into).collect::<Vec<_>>(),
    )));
    backend.set_mods(ModelRc::new(VecModel::from(rows)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(installed: Option<&str>, version: Option<&str>, local: bool) -> ModView {
        ModView {
            id: "zoom".into(),
            name: "Zoom".into(),
            summary: "Hold a key to zoom in.".into(),
            author: "someone".into(),
            categories: vec!["Utility".into()],
            permissions: Vec::new(),
            version: version.map(Into::into),
            installed: installed.map(Into::into),
            local,
            has_icon: false,
        }
    }

    #[test]
    fn actions_follow_the_installed_version() {
        assert_eq!(action(&item(None, Some("1.0"), false)), "install");
        assert_eq!(action(&item(None, None, false)), "none");
        assert_eq!(action(&item(Some("1.0"), Some("1.1"), false)), "update");
        assert_eq!(action(&item(Some("1.1"), Some("1.1"), false)), "remove");
        assert_eq!(action(&item(Some("0.1"), None, true)), "remove");
        assert_eq!(
            state_text(&item(Some("1.0"), Some("1.1"), false)),
            "Installed 1.0, update to 1.1"
        );
        assert_eq!(state_text(&item(Some("0.1"), None, true)), "Your mod 0.1");
    }

    #[test]
    fn search_and_filters() {
        let zoom = item(Some("1.0"), Some("1.0"), false);
        assert!(matches(&zoom, "ZOOM key", "all"));
        assert!(!matches(&zoom, "sprint", "all"));
        assert!(matches(&zoom, "", "installed"));
        assert!(matches(&zoom, "", "utility"));
        assert!(!matches(&zoom, "", "HUD"));
        assert!(!matches(&item(None, Some("1.0"), false), "", "installed"));
    }
}
