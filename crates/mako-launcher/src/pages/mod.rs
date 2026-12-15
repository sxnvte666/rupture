mod mods;
mod play;
mod settings;

pub use play::client_running;

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use anyhow::Result;
use mako_launcher_core::account::Phase;
use mako_launcher_core::download::Progress;
use slint::ComponentHandle;

use crate::state::{self, Shared};
use crate::view::{self, View};
use crate::{AppWindow, Backend, Page};

/// How often the poll thread refreshes the view when nothing pokes it. It only touches the UI when something changed.
const POLL: Duration = Duration::from_millis(400);

const ALL: [(&str, Page); 3] = [
    ("play", Page::Play),
    ("mods", Page::Mods),
    ("settings", Page::Settings),
];

pub fn names() -> Vec<&'static str> {
    ALL.iter().map(|(name, _)| *name).collect()
}

pub fn by_name(name: &str) -> Option<Page> {
    ALL.iter()
        .find(|(page_name, _)| *page_name == name)
        .map(|(_, page)| *page)
}

/// What every action needs: the launcher state, the window and a way to ask for a refresh.
#[derive(Clone)]
pub struct Ctx {
    pub shared: Shared,
    pub app: slint::Weak<AppWindow>,
    pub version: &'static str,
    poke: Sender<()>,
}

impl Ctx {
    pub fn refresh(&self) {
        let _ = self.poke.send(());
    }

    /// Runs `work` on the UI thread, if the window still exists.
    pub fn ui(&self, work: impl FnOnce(&AppWindow) + Send + 'static) {
        let _ = self.app.upgrade_in_event_loop(move |app| work(&app));
    }

    pub fn notice(&self, message: String, error: bool) {
        self.ui(move |app| {
            let backend = app.global::<Backend>();
            backend.set_notice(message.into());
            backend.set_notice_error(error);
        });
    }

    /// Runs `work` on its own thread, shows its error and refreshes the view after.
    pub fn spawn(&self, work: impl FnOnce(&Ctx) -> Result<()> + Send + 'static) {
        let ctx = self.clone();
        std::thread::spawn(move || {
            if let Err(error) = work(&ctx) {
                ctx.notice(format!("{error:#}"), true);
            }
            ctx.refresh();
        });
    }
}

pub fn init(app: &AppWindow, shared: Shared, version: &'static str) {
    let (poke, pokes) = mpsc::channel();
    let ctx = Ctx {
        shared,
        app: app.as_weak(),
        version,
        poke,
    };
    let backend = app.global::<Backend>();
    backend.on_dismiss_notice({
        let ctx = ctx.clone();
        move || ctx.ui(|app| app.global::<Backend>().set_notice("".into()))
    });
    play::init(app, &ctx);
    settings::init(app, &ctx);
    mods::init(app, &ctx);
    let poller = ctx.clone();
    std::thread::spawn(move || poll(&poller, &pokes));
}

/// Builds a fresh view now and then, or when an action asks, and hands it to the UI only when it changed.
fn poll(ctx: &Ctx, pokes: &Receiver<()>) {
    let mut last = View::default();
    loop {
        let snapshot = state::lock(&ctx.shared).and_then(|mut launcher| launcher.snapshot());
        match snapshot {
            Ok(snapshot) => {
                resume_launch(ctx, &snapshot);
                let next = view::build(&snapshot, ctx.version);
                if next != last {
                    let previous = std::mem::replace(&mut last, next.clone());
                    ctx.ui(move |app| view::apply(app, &next, &previous));
                }
            }
            Err(error) => eprintln!("Cannot read the launcher state: {error:#}"),
        }
        match pokes.recv_timeout(POLL) {
            Ok(()) => while pokes.try_recv().is_ok() {},
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Play waits for sign-in or the game files; start the game once they are ready, or give up when they failed.
fn resume_launch(ctx: &Ctx, snapshot: &state::Snapshot) {
    let Ok(mut launcher) = state::lock(&ctx.shared) else {
        return;
    };
    let mut start = false;
    if launcher.launch_after_sign_in {
        match snapshot.account.phase {
            Phase::SignedIn { .. } => {
                launcher.launch_after_sign_in = false;
                start = true;
            }
            Phase::SignedOut | Phase::Failed { .. } => launcher.launch_after_sign_in = false,
            _ => {}
        }
    }
    if launcher.launch_after_files {
        match snapshot.download {
            Progress::Finished(_) => {
                launcher.launch_after_files = false;
                start = true;
            }
            Progress::Failed { .. } | Progress::Cancelled => launcher.launch_after_files = false,
            _ => {}
        }
    }
    drop(launcher);
    if start {
        ctx.spawn(play::play);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_finds_its_page() {
        for (name, page) in ALL {
            assert_eq!(by_name(name), Some(page));
        }
        assert_eq!(by_name("packs"), None);
    }
}
