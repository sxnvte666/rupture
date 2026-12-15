#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod pages;
mod screenshot;
mod state;
mod view;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Context, Result, bail};
use mako_launcher_core::single_instance::{self, Outcome};
use slint::{CloseRequestResponse, ComponentHandle};

#[allow(clippy::unwrap_used, clippy::expect_used)]
mod ui {
    slint::include_modules!();
}

use ui::{AppWindow, Backend, ImportRow, ModRow, Page};

const VERSION: &str = env!("CARGO_PKG_VERSION");

struct ScreenshotArgs {
    out: PathBuf,
    page: Page,
    width: u32,
    height: u32,
}

fn main() -> Result<()> {
    match parse_args(std::env::args().skip(1))? {
        Some(args) => screenshot::run(&args.out, args.page, args.width, args.height),
        None => run_window(),
    }
}

fn run_window() -> Result<()> {
    // A second launcher asks the first to show its window, then exits.
    let window: Arc<OnceLock<slint::Weak<AppWindow>>> = Arc::default();
    let shown = window.clone();
    let outcome = single_instance::acquire(move |_| {
        if let Some(app) = shown.get() {
            let _ = app.upgrade_in_event_loop(|app| {
                let _ = app.show();
                app.window().set_minimized(false);
            });
        }
    });
    let _primary = match outcome {
        Ok(Outcome::Second) => return Ok(()),
        Ok(Outcome::First(primary)) => Some(primary),
        Err(error) => {
            eprintln!("Running without the single-instance check: {error}");
            None
        }
    };

    let folders = state::Folders::for_user()?;
    let shared: state::Shared = Arc::new(Mutex::new(state::Launcher::load(&folders)?));
    let app = new_app()?;
    let _ = window.set(app.as_weak());
    pages::init(&app, shared.clone(), VERSION);
    {
        let accounts = state::lock(&shared)?.accounts.clone();
        std::thread::spawn(move || accounts.warm_session());
    }

    // Closing while the game runs only hides the window: the game still asks the launcher for its session.
    let quit = {
        let (shared, app) = (shared, app.as_weak());
        move || {
            if pages::client_running(&shared) {
                if let Some(app) = app.upgrade() {
                    let _ = app.hide();
                }
                let shared = shared.clone();
                std::thread::spawn(move || {
                    while pages::client_running(&shared) {
                        std::thread::sleep(std::time::Duration::from_millis(500));
                    }
                    let _ = slint::quit_event_loop();
                });
            } else {
                let _ = slint::quit_event_loop();
            }
        }
    };
    app.global::<Backend>().on_quit(quit.clone());
    app.window().on_close_requested(move || {
        quit();
        CloseRequestResponse::HideWindow
    });
    app.show().context("show the launcher window")?;
    slint::run_event_loop_until_quit().context("run the launcher window")
}

fn new_app() -> Result<AppWindow> {
    let app = AppWindow::new().context("create the launcher window")?;
    app.global::<Backend>().set_launcher_version(VERSION.into());
    Ok(app)
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Option<ScreenshotArgs>> {
    let mut out = None;
    let mut page = Page::Play;
    let mut size = (1280, 800);
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--screenshot" => out = Some(PathBuf::from(value()?)),
            "--page" => {
                let name = value()?;
                page = pages::by_name(&name).with_context(|| {
                    format!(
                        "unknown page {name}, use one of {}",
                        pages::names().join(", ")
                    )
                })?;
            }
            "--size" => size = parse_size(&value()?)?,
            _ => bail!("unknown argument {arg}"),
        }
    }
    Ok(out.map(|out| ScreenshotArgs {
        out,
        page,
        width: size.0,
        height: size.1,
    }))
}

fn parse_size(text: &str) -> Result<(u32, u32)> {
    let (width, height) = text
        .split_once('x')
        .with_context(|| format!("size {text} is not WIDTHxHEIGHT"))?;
    let width: u32 = width.parse().context("size width")?;
    let height: u32 = height.parse().context("size height")?;
    if !(1..=8192).contains(&width) || !(1..=8192).contains(&height) {
        bail!("size {text} is out of range");
    }
    Ok((width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Result<Option<ScreenshotArgs>> {
        parse_args(list.iter().map(|arg| (*arg).to_owned()))
    }

    #[test]
    fn no_arguments_open_the_window() {
        assert!(matches!(args(&[]), Ok(None)));
    }

    #[test]
    fn screenshot_arguments() {
        let parsed = args(&[
            "--screenshot",
            "out.png",
            "--page",
            "mods",
            "--size",
            "1440x900",
        ]);
        let Ok(Some(parsed)) = parsed else {
            panic!("screenshot arguments were not parsed");
        };
        assert_eq!(parsed.out, PathBuf::from("out.png"));
        assert_eq!(parsed.page, Page::Mods);
        assert_eq!((parsed.width, parsed.height), (1440, 900));
    }

    #[test]
    fn bad_arguments_fail() {
        assert!(args(&["--page", "packs"]).is_err());
        assert!(args(&["--size", "12x"]).is_err());
        assert!(args(&["--size", "0x10"]).is_err());
        assert!(args(&["--screenshot"]).is_err());
        assert!(args(&["--other"]).is_err());
    }
}
