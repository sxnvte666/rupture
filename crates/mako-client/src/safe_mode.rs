use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

const SAFE_OPTIONS_FILE: &str = "options-safe-mode.txt";

static ACTIVE: AtomicBool = AtomicBool::new(false);

pub const NOTICE: [&str; 7] = [
    "Safe mode",
    "Rupture crashed twice in a row.",
    "All mods are turned off.",
    "Graphics are back to default.",
    "Nothing was deleted.",
    "To turn them back on, open Rupture",
    "Launcher and press Turn them back on.",
];

pub fn enter() {
    ACTIVE.store(true, Ordering::Relaxed);
}

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

pub fn options_save_path(path: Option<PathBuf>) -> Option<PathBuf> {
    redirect(active(), path)
}

fn redirect(safe: bool, path: Option<PathBuf>) -> Option<PathBuf> {
    match path {
        Some(path) if safe => Some(path.with_file_name(SAFE_OPTIONS_FILE)),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_mode_saves_options_beside_the_real_file() {
        let real = PathBuf::from("config").join("options.txt");
        assert_eq!(redirect(false, Some(real.clone())), Some(real.clone()));
        assert_eq!(
            redirect(true, Some(real)),
            Some(PathBuf::from("config").join(SAFE_OPTIONS_FILE))
        );
        assert_eq!(redirect(true, None), None);
    }
}
