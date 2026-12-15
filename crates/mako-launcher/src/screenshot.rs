use crate::{Page, new_app};
use anyhow::{Context, Result, anyhow};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, PhysicalSize, PlatformError, Rgb8Pixel};
use std::cell::Cell;
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

/// Screenshots are taken this long after the window opens, when every entrance animation has finished.
const SETTLED: Duration = Duration::from_secs(5);

struct Headless {
    window: Rc<MinimalSoftwareWindow>,
    /// A fake clock, so animations reach their end without waiting in real time.
    clock: Rc<Cell<Duration>>,
}

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.window.clone())
    }

    fn duration_since_start(&self) -> Duration {
        self.clock.get()
    }
}

pub fn run(out: &Path, page: Page, width: u32, height: u32) -> Result<()> {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let clock = Rc::new(Cell::new(Duration::ZERO));
    slint::platform::set_platform(Box::new(Headless {
        window: window.clone(),
        clock: clock.clone(),
    }))
    .map_err(|error| anyhow!("set the headless platform: {error}"))?;

    let app = new_app()?;
    sample(&app);
    app.set_page(page);
    app.show().context("show the headless window")?;
    window.set_size(PhysicalSize::new(width, height));
    slint::platform::update_timers_and_animations();
    clock.set(SETTLED);
    slint::platform::update_timers_and_animations();

    let mut pixels = vec![Rgb8Pixel::default(); width as usize * height as usize];
    window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, width as usize);
    });
    app.hide().context("hide the headless window")?;

    write_png(out, width, height, &pixels).with_context(|| format!("write {}", out.display()))
}

/// A signed-in player with one mod, so screenshots show real-looking pages without a backend.
fn sample(app: &crate::AppWindow) {
    use crate::ui::{AccountRow, Choice, ModRow, VersionRow};
    use slint::{ModelRc, VecModel};
    let backend = app.global::<crate::Backend>();
    let choice = |value: &str, label: &str| Choice {
        value: value.into(),
        label: label.into(),
    };
    backend.set_badge("BETA".into());
    backend.set_version_id("1.8.9".into());
    backend.set_version_name("MINECRAFT 1.8.9".into());
    backend.set_versions(ModelRc::new(VecModel::from(vec![VersionRow {
        id: "1.8.9".into(),
        name: "Minecraft 1.8.9".into(),
        summary: "Legacy PvP".into(),
        available: true,
        installed: true,
    }])));
    backend.set_can_play(true);
    backend.set_status_line("Signed in · Vulkan · V-sync on".into());
    backend.set_status_ok(true);
    backend.set_account_visible(true);
    backend.set_account_label("Player".into());
    backend.set_phase("signed_in".into());
    backend.set_accounts(ModelRc::new(VecModel::from(vec![AccountRow {
        uuid: "sample".into(),
        name: "Player".into(),
        active: true,
    }])));
    backend.set_start_options(ModelRc::new(VecModel::from(vec![choice(
        "",
        "Title screen",
    )])));
    backend.set_start_label("Title screen".into());
    backend.set_api_options(ModelRc::new(VecModel::from(vec![
        choice("", "Automatic"),
        choice("vulkan", "Vulkan"),
        choice("gl", "OpenGL"),
    ])));
    backend.set_graphics_api("vulkan".into());
    backend.set_vsync(true);
    backend.set_quick_ready(true);
    backend.set_mod_categories(ModelRc::new(VecModel::from(vec![
        "HUD".into(),
        "Utility".into(),
    ])));
    backend.set_mods(ModelRc::new(VecModel::from(vec![ModRow {
        id: "zoom".into(),
        name: "Zoom".into(),
        summary: "Hold a key to zoom in smoothly.".into(),
        author: "Peakstone".into(),
        tags: "UTILITY".into(),
        state: "Installed 1.0.0".into(),
        action: "remove".into(),
        local: false,
        icon: slint::Image::default(),
        has_icon: false,
        initial: "Z".into(),
    }])));
}

fn write_png(out: &Path, width: u32, height: u32, pixels: &[Rgb8Pixel]) -> Result<()> {
    if let Some(dir) = out.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let bytes: Vec<u8> = pixels
        .iter()
        .flat_map(|pixel| [pixel.r, pixel.g, pixel.b])
        .collect();
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(out)?), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&bytes)?;
    writer.finish()?;
    Ok(())
}
