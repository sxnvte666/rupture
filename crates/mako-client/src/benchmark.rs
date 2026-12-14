use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use mako_integrated_server::{GameMode, Saves};
use serde_json::json;

use crate::framestats::Summary;
use crate::game_options::SmoothLighting;
use crate::screenshot;
use crate::world_start::{Report, ms};
use mako_render::Screenshot;
use winit::event::{ElementState, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

pub const CANCEL_EXIT_CODE: i32 = 3;
const MAX_STEP_CHARS: usize = 80;
pub const OVERLAY_TITLE: &str = "Optimizing for your PC... please don't touch";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Cancel,
    Drop,
    Pass,
}

fn is_cancel(code: KeyCode, state: ElementState) -> bool {
    code == KeyCode::Escape && state == ElementState::Pressed
}

pub fn gate(event: &WindowEvent) -> Gate {
    match event {
        WindowEvent::KeyboardInput { event, .. } => match event.physical_key {
            PhysicalKey::Code(code) if is_cancel(code, event.state) => Gate::Cancel,
            _ => Gate::Drop,
        },
        WindowEvent::MouseInput { .. }
        | WindowEvent::MouseWheel { .. }
        | WindowEvent::CursorMoved { .. }
        | WindowEvent::CursorEntered { .. }
        | WindowEvent::CursorLeft { .. }
        | WindowEvent::ModifiersChanged(_)
        | WindowEvent::Ime(_)
        | WindowEvent::Touch(_)
        | WindowEvent::DroppedFile(_)
        | WindowEvent::HoveredFile(_)
        | WindowEvent::HoveredFileCancelled => Gate::Drop,
        _ => Gate::Pass,
    }
}

pub const SEED: i64 = 1_808_009;
pub const WORLD_NAME: &str = "Benchmark";
const DEFAULT_SECONDS: u64 = 60;
const DEFAULT_WARMUP: u64 = 10;
const DEFAULT_SIZE: (u32, u32) = (1280, 720);
const CREATED_MS: i64 = 0;
const MAX_FAR_CHUNKS: u16 = 10_000;
const MAX_SECONDS_WITHOUT_SIGN_IN: u64 = 30;

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub seconds: u64,
    pub warmup: u64,
    pub size: (u32, u32),
    pub fullscreen: bool,
    pub quick_setup: bool,
    pub step: Option<String>,
    pub backend: Option<String>,
    pub mobs: bool,
    pub far: Option<u16>,
    pub render_distance: Option<u8>,
    pub exact: Option<u8>,
    pub far_detail: Option<mako_render::FarDetail>,
    pub fancy_graphics: Option<bool>,
    pub smooth_lighting: Option<SmoothLighting>,
    pub result: Option<PathBuf>,
    pub view: Option<View>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub x: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub lift: f64,
}

impl View {
    fn parse(text: &str) -> Option<Self> {
        let parts: Vec<f64> = text
            .split(',')
            .map(|part| part.trim().parse::<f64>().ok().filter(|v| v.is_finite()))
            .collect::<Option<_>>()?;
        let [x, z, yaw, pitch, lift] = parts[..] else {
            return None;
        };
        let inside = |v: f64, limit: f64| v.abs() <= limit;
        (inside(x, 3.0e7)
            && inside(z, 3.0e7)
            && inside(pitch, 90.0)
            && (0.0..=200.0).contains(&lift))
        .then_some(Self {
            x,
            z,
            yaw: yaw as f32,
            pitch: pitch as f32,
            lift,
        })
    }
}

impl Settings {
    pub fn parse(
        value: impl Fn(&str) -> Option<String>,
        has: impl Fn(&str) -> bool,
    ) -> Result<Self> {
        let number = |flag: &str, default: u64| -> Result<u64> {
            value(flag).map_or(Ok(default), |v| {
                v.parse()
                    .with_context(|| format!("{flag} must be a whole number of seconds"))
            })
        };
        let seconds = number("--seconds", DEFAULT_SECONDS)?;
        if seconds == 0 {
            bail!("--seconds must be at least 1");
        }
        let size = match value("--size") {
            Some(size) => parse_size(&size).context("--size must look like 1280x720")?,
            None => DEFAULT_SIZE,
        };
        let far = value("--far")
            .map(|v| {
                v.parse::<u16>()
                    .ok()
                    .filter(|chunks| *chunks <= MAX_FAR_CHUNKS)
                    .with_context(|| {
                        format!("--far must be a number of chunks from 0 to {MAX_FAR_CHUNKS}")
                    })
            })
            .transpose()?;
        let chunks = |flag: &str, max: u8| -> Result<Option<u8>> {
            value(flag)
                .map(|v| {
                    v.parse::<u8>()
                        .ok()
                        .filter(|chunks| (2..=max).contains(chunks))
                        .with_context(|| {
                            format!("{flag} must be a number of chunks from 2 to {max}")
                        })
                })
                .transpose()
        };
        let far_detail = value("--far-detail")
            .map(|v| match v.as_str() {
                "low" => Ok(mako_render::FarDetail::Low),
                "high" => Ok(mako_render::FarDetail::High),
                _ => bail!("--far-detail must be low or high"),
            })
            .transpose()?;
        let fancy_graphics = value("--graphics")
            .map(|v| match v.as_str() {
                "fast" => Ok(false),
                "fancy" => Ok(true),
                _ => bail!("--graphics must be fast or fancy"),
            })
            .transpose()?;
        let view = value("--view")
            .map(|v| View::parse(&v).context("--view must look like x,z,yaw,pitch,lift"))
            .transpose()?;
        let smooth_lighting = value("--smooth-lighting")
            .map(|v| match v.as_str() {
                "off" => Ok(SmoothLighting::Off),
                "min" => Ok(SmoothLighting::Minimum),
                "max" => Ok(SmoothLighting::Maximum),
                _ => bail!("--smooth-lighting must be off, min or max"),
            })
            .transpose()?;
        let quick_setup = has("--quick-setup");
        Ok(Self {
            seconds,
            warmup: number("--warmup", DEFAULT_WARMUP)?,
            size,
            fullscreen: has("--fullscreen") || quick_setup,
            quick_setup,
            step: value("--step").map(|step| clean_step(&step)),
            backend: value("--backend"),
            mobs: !has("--no-mobs"),
            far,
            render_distance: chunks("--render-distance", 64)?,
            exact: chunks("--exact", 64)?,
            far_detail,
            fancy_graphics,
            smooth_lighting,
            result: value("--result").map(PathBuf::from),
            view,
        })
    }

    pub fn apply(&self, options: &mut crate::game_options::GameOptions) {
        // Measure what the hardware can do: the player's own frame limit (120 by default) would cap every run
        // at the same number. VSync is already off for benchmark runs (main.rs).
        options.max_fps = crate::game_options::UNLIMITED_FPS;
        if let Some(far) = self.far {
            options.far_distance = far;
        }
        if let Some(chunks) = self.render_distance {
            options.render_distance = chunks;
        }
        if let Some(chunks) = self.exact {
            options.exact_distance = chunks;
        }
        if let Some(detail) = self.far_detail {
            options.far_detail = detail;
        }
        if let Some(fancy) = self.fancy_graphics {
            options.fancy_graphics = fancy;
        }
        if let Some(smooth) = self.smooth_lighting {
            options.smooth_lighting = smooth;
        }
    }

    pub fn limit_without_sign_in(&mut self) {
        self.seconds = self.seconds.min(MAX_SECONDS_WITHOUT_SIGN_IN);
        self.warmup = self.warmup.min(MAX_SECONDS_WITHOUT_SIGN_IN - self.seconds);
    }
}

fn clean_step(step: &str) -> String {
    step.chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(MAX_STEP_CHARS)
        .collect()
}

fn parse_size(size: &str) -> Option<(u32, u32)> {
    let (w, h) = size.split_once('x')?;
    let size = (w.parse().ok()?, h.parse().ok()?);
    let valid = |n: u32| (320..=8192).contains(&n);
    (valid(size.0) && valid(size.1)).then_some(size)
}

pub fn saves_dir() -> Option<PathBuf> {
    crate::menu::config_dir().map(|dir| dir.join("benchmark").join("worlds"))
}

pub fn results_dir() -> Option<PathBuf> {
    crate::menu::config_dir().map(|dir| dir.join("benchmark").join("results"))
}

pub fn fresh_world() -> Result<(Saves, String)> {
    let root = saves_dir().context("no config folder for the benchmark world")?;
    fresh_world_in(&root)
}

fn fresh_world_in(root: &Path) -> Result<(Saves, String)> {
    let run = root.join(run_folder_name());
    let saves = Saves::new(Some(run.clone()));
    let (folder, _) = saves
        .create(WORLD_NAME, SEED, GameMode::Creative, CREATED_MS)
        .context("cannot create the benchmark world")?;
    remove_old_runs(root, &run);
    Ok((saves, folder))
}

fn run_folder_name() -> String {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    format!("run-{millis}-{}", std::process::id())
}

fn remove_old_runs(root: &Path, keep: &Path) {
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) => {
            log::warn!(
                "cannot list old benchmark worlds in {}: {error}",
                root.display()
            );
            return;
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path == keep {
            continue;
        }
        let removed = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        if let Err(error) = removed {
            log::warn!(
                "cannot remove old benchmark world {}: {error}",
                path.display()
            );
        }
    }
}

const RESULT_URL: &str = "https://bench.makoclient.com/v1/result";
const GIB: f64 = 1_073_741_824.0;

pub struct Run<'a> {
    pub settings: &'a Settings,
    pub adapter: &'a wgpu::AdapterInfo,
    pub present_mode: wgpu::PresentMode,
    pub size: (u32, u32),
    pub fullscreen: bool,
    pub refresh_millihertz: Option<u32>,
    pub render_distance: u8,
    pub far_distance: u16,
    pub far_detail: mako_render::FarDetail,
    pub fancy_graphics: bool,
    pub smooth_lighting: SmoothLighting,
    pub summary: &'a Summary,
    pub world: mako_render::world_renderer::WorldStats,
    pub far: mako_render::LodStats,
    pub start: Option<Report>,
}

pub fn report(run: &Run<'_>) -> serde_json::Value {
    json!({
        "tool": "mako-client --benchmark",
        "version": env!("MAKO_RELEASE_VERSION"),
        "build": option_env!("MAKO_BUILD_HASH").unwrap_or("unknown"),
        "unix_time": std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
        "scene": {
            "world_seed": SEED,
            "generator": 2,
            "position": "world spawn, looking south, level",
            "render_distance": run.render_distance,
            "far_distance": run.far_distance,
            "graphics": if run.fancy_graphics { "fancy" } else { "fast" },
            "far_detail": match run.far_detail {
                mako_render::FarDetail::Low => "low",
                mako_render::FarDetail::High => "high",
            },
            "smooth_lighting": run.smooth_lighting as u8,
            "mobs": run.settings.mobs,
            "warmup_seconds": run.settings.warmup,
            "measured_seconds": run.settings.seconds,
        },
        "gpu": {
            "name": run.adapter.name,
            "vendor_id": format!("{:#06x}", run.adapter.vendor),
            "device_type": format!("{:?}", run.adapter.device_type),
            "driver": format!("{} {}", run.adapter.driver, run.adapter.driver_info).trim().to_string(),
            "backend": format!("{:?}", run.adapter.backend),
        },
        "cpu": cpu_name(),
        "logical_cpus": std::thread::available_parallelism().map_or(0, |n| n.get()),
        "ram_gb": ram_bytes().map(gib),
        "refresh_hz": run.refresh_millihertz.map(hz_from_millihertz),
        "os": std::env::consts::OS,
        "present_mode": format!("{:?}", run.present_mode),
        "resolution": format!("{}x{}", run.size.0, run.size.1),
        "window": if run.fullscreen { "borderless fullscreen" } else { "window" },
        "world": {
            "sections": run.world.sections,
            "visible_sections": run.world.visible_sections,
            "culled_sections": run.world.culled_sections,
            "occluded_sections": run.world.occluded_sections,
            "draw_calls": run.world.draw_calls,
            "draw_api_calls": run.world.draw_api_calls,
            "drawn_quads": run.world.drawn_quads,
        },
        "far_terrain": {
            "resident_tiles": run.far.resident_tiles,
            "drawn_tiles": run.far.drawn_tiles,
            "drawn_triangles": run.far.drawn_triangles,
            "draw_calls": run.far.draw_calls,
            "gpu_bytes": run.far.gpu_bytes,
        },
        "world_start": start_json(run.start),
        "result": run.summary,
    })
}

fn start_json(start: Option<Report>) -> serde_json::Value {
    let Some(start) = start else {
        return serde_json::Value::Null;
    };
    let mut out = serde_json::Map::new();
    for (radius, at) in start.near {
        out.insert(format!("radius_{radius}_ms"), json!(at.map(ms)));
    }
    out.insert("front_ms".into(), json!(start.front.map(ms)));
    out.insert("terrain_ms".into(), json!(start.terrain.map(ms)));
    out.insert("far_95_ms".into(), json!(start.far_covered.map(ms)));
    out.insert("far_settled_ms".into(), json!(start.far_settled.map(ms)));
    out.insert(
        "load_frames".into(),
        start.load.map_or(serde_json::Value::Null, |load| {
            json!({
                "frames": load.frames,
                "median_ms": ms(load.median),
                "p99_ms": ms(load.p99),
                "worst_ms": ms(load.worst),
            })
        }),
    );
    serde_json::Value::Object(out)
}

fn start_line(start: &Report) -> String {
    let mut parts: Vec<String> = start
        .near
        .iter()
        .map(|&(radius, at)| match at {
            Some(at) => format!("radius {radius} ready after {:.0} ms", ms(at)),
            None => format!("radius {radius} not reached"),
        })
        .collect();
    parts.push(match start.front {
        Some(at) => format!("front view ready after {:.0} ms", ms(at)),
        None => "front view not ready".into(),
    });
    parts.push(match start.terrain {
        Some(at) => format!("full view ready after {:.0} ms", ms(at)),
        None => "full view not ready".into(),
    });
    if let Some(at) = start.far_covered {
        parts.push(format!("far terrain 95 % in view after {:.0} ms", ms(at)));
    }
    if let Some(at) = start.far_settled {
        parts.push(format!("far terrain settled after {:.0} ms", ms(at)));
    }
    if let Some(load) = start.load {
        parts.push(format!(
            "{} load frames: median {:.1} ms, 99th percentile {:.1} ms, worst {:.1} ms",
            load.frames,
            ms(load.median),
            ms(load.p99),
            ms(load.worst)
        ));
    }
    format!("world start: {}", parts.join(", "))
}

fn result_path(chosen: Option<&Path>, stamp: u64) -> Result<PathBuf> {
    if let Some(path) = chosen {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        return Ok(path.to_path_buf());
    }
    let dir = results_dir().context("no config folder for the benchmark results")?;
    std::fs::create_dir_all(&dir).context("cannot create the benchmark results folder")?;
    Ok(dir.join(format!("benchmark-{stamp}.json")))
}

pub fn save(run: &Run<'_>, shot: Option<&Screenshot>) -> Result<PathBuf> {
    let mut report = report(run);
    let stamp = report["unix_time"].as_u64().unwrap_or(0);
    let path = result_path(run.settings.result.as_deref(), stamp)?;
    if let Some(shot) = shot {
        let png = path.with_extension("png");
        match screenshot::write_png(&png, shot) {
            Ok(()) => {
                report["screenshot"] = json!(png.display().to_string());
                report["screenshot_varied_percent"] = json!(varied_percent(shot));
            }
            Err(error) => log::warn!("cannot save the benchmark screenshot: {error:#}"),
        }
    }
    write_json(&path, &report)?;
    Ok(path)
}

pub fn varied_percent(shot: &Screenshot) -> f64 {
    let (pixels, _) = shot.rgba.as_chunks::<4>();
    let Some(first) = pixels.first() else {
        return 0.0;
    };
    let (mut sampled, mut differing) = (0u64, 0u64);
    for pixel in pixels.iter().step_by(7) {
        sampled += 1;
        if pixel[..3] != first[..3] {
            differing += 1;
        }
    }
    differing as f64 * 100.0 / sampled as f64
}

pub fn save_error(message: &str, result: Option<&Path>) -> Result<PathBuf> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let path = result_path(result, stamp)?;
    let report = json!({
        "tool": "mako-client --benchmark",
        "unix_time": stamp,
        "error": message,
    });
    write_json(&path, &report)?;
    Ok(path)
}

pub fn upload(run: &Run<'_>) {
    if !crate::telemetry::analytics_allowed() {
        return;
    }
    let Some(body) = upload_body(run) else {
        log::warn!(
            "benchmark result not sent: the run has no GPU timing, full view time, RAM size or refresh rate"
        );
        return;
    };
    if crate::telemetry::post_json(RESULT_URL, body.to_string().into_bytes()) {
        println!("benchmark result sent");
    } else {
        log::warn!("benchmark result not sent: the server did not accept it");
    }
}

fn upload_body(run: &Run<'_>) -> Option<serde_json::Value> {
    let gpu_ms = run.summary.gpu.as_ref()?.avg_frame_ms;
    let load_s = ms(run.start.as_ref()?.terrain?) / 1000.0;
    let ram_gb = gib(ram_bytes()?);
    let refresh_hz = hz_from_millihertz(run.refresh_millihertz?);
    Some(json!({
        "client_version": env!("MAKO_RELEASE_VERSION"),
        "os": std::env::consts::OS,
        "cpu_name": crate::telemetry::cap(&cpu_name(), 128),
        "cpu_cores": std::thread::available_parallelism().map_or(0, |n| n.get()),
        "ram_gb": ram_gb,
        "gpu_name": crate::telemetry::cap(&run.adapter.name, 128),
        "gpu_driver": crate::telemetry::cap(
            format!("{} {}", run.adapter.driver, run.adapter.driver_info).trim(),
            64,
        ),
        "resolution": format!("{}x{}", run.size.0, run.size.1),
        "refresh_hz": refresh_hz,
        "runs": [{
            "label": "benchmark",
            "render_distance": run.render_distance,
            "fps_avg": run.summary.fps,
            "fps_1low": run.summary.low_1_percent_fps,
            "fps_01low": run.summary.low_01_percent_fps,
            "p99_ms": run.summary.p99_ms,
            "worst_ms": run.summary.worst_ms,
            "gpu_ms": gpu_ms,
            "load_s": load_s,
        }],
    }))
}

fn ram_bytes() -> Option<u64> {
    if cfg!(target_os = "linux") {
        let info = std::fs::read_to_string("/proc/meminfo").ok()?;
        let kib: u64 = info
            .lines()
            .find_map(|line| line.strip_prefix("MemTotal:"))?
            .split_whitespace()
            .next()?
            .parse()
            .ok()?;
        return Some(kib * 1024);
    }
    mako_sysmem::total_memory()
}

fn gib(bytes: u64) -> f64 {
    (bytes as f64 / GIB * 10.0).round() / 10.0
}

fn hz_from_millihertz(millihertz: u32) -> u32 {
    (millihertz + 500) / 1000
}

fn write_json(path: &Path, report: &serde_json::Value) -> Result<()> {
    let text =
        serde_json::to_string_pretty(report).context("cannot encode the benchmark result")?;
    std::fs::write(path, text).with_context(|| format!("cannot write {}", path.display()))
}

pub fn print(run: &Run<'_>, path: Option<&Path>) {
    let s = run.summary;
    println!(
        "Rupture benchmark ({} s after {} s warm-up)",
        run.settings.seconds, run.settings.warmup
    );
    println!(
        "GPU: {} ({:?}, driver {} {})",
        run.adapter.name, run.adapter.backend, run.adapter.driver, run.adapter.driver_info
    );
    println!("CPU: {}", cpu_name());
    println!(
        "{}x{} {}, present mode {:?}, render distance {}",
        run.size.0,
        run.size.1,
        if run.fullscreen {
            "borderless fullscreen"
        } else {
            "window"
        },
        run.present_mode,
        run.render_distance
    );
    println!(
        "terrain: {} sections, {} visible, {} occluded, {} quads in {} draws, {} draw calls",
        run.world.sections,
        run.world.visible_sections,
        run.world.occluded_sections,
        run.world.drawn_quads,
        run.world.draw_calls,
        run.world.draw_api_calls
    );
    if run.far_distance > 0 {
        println!(
            "far terrain {} chunks: {} of {} tiles, {} triangles in {} draw calls, {} KiB on the GPU",
            run.far_distance,
            run.far.drawn_tiles,
            run.far.resident_tiles,
            run.far.drawn_triangles,
            run.far.draw_calls,
            run.far.gpu_bytes / 1024
        );
    }
    if let Some(start) = &run.start {
        println!("{}", start_line(start));
    }
    println!(
        "average {:.0} FPS, 1 % low {:.0} FPS, 0.1 % low {:.0} FPS, p99 frame {:.3} ms, {:.0} presents per second",
        s.fps, s.low_1_percent_fps, s.low_01_percent_fps, s.p99_ms, s.presented_per_second
    );
    if let Some(gpu) = s.gpu.as_ref().filter(|gpu| gpu.frames > 0) {
        println!(
            "GPU time per frame ({}): avg {:.4} ms, worst {:.4} ms",
            gpu.mode, gpu.avg_frame_ms, gpu.max_frame_ms
        );
        for section in &gpu.sections {
            println!(
                "  {:<16} {:>8.4} ms {:>5.1} %",
                section.name, section.avg_ms, section.share_percent
            );
        }
    }
    match path {
        Some(path) => println!("result saved to {}", path.display()),
        None => println!("the result file could not be written"),
    }
}

fn cpu_name() -> String {
    if cfg!(target_os = "linux")
        && let Ok(info) = std::fs::read_to_string("/proc/cpuinfo")
        && let Some(name) = info
            .lines()
            .find_map(|line| line.strip_prefix("model name"))
            .and_then(|rest| rest.split_once(':'))
    {
        return name.1.trim().to_string();
    }
    std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_else(|_| "unknown".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(rgba: Vec<u8>) -> Screenshot {
        Screenshot {
            width: (rgba.len() / 4) as u32,
            height: 1,
            rgba,
        }
    }

    fn parsed(args: &[&str]) -> Settings {
        let value = |flag: &str| {
            args.iter()
                .position(|a| *a == flag)
                .and_then(|i| args.get(i + 1))
                .map(|v| (*v).to_string())
        };
        let has = |flag: &str| args.contains(&flag);
        Settings::parse(value, has).expect("valid flags")
    }

    #[test]
    fn quick_setup_forces_fullscreen_and_cleans_the_step_text() {
        let plain = parsed(&["--benchmark"]);
        assert!(!plain.quick_setup && !plain.fullscreen && plain.step.is_none());
        let quick = parsed(&[
            "--benchmark",
            "--quick-setup",
            "--step",
            "Testing Vulkan\u{1}é (1 of 2)",
        ]);
        assert!(quick.quick_setup && quick.fullscreen);
        assert_eq!(quick.step.as_deref(), Some("Testing Vulkan (1 of 2)"));
        let long = parsed(&["--benchmark", "--step", &"x".repeat(200)]);
        assert_eq!(long.step.map(|s| s.len()), Some(MAX_STEP_CHARS));
    }

    #[test]
    fn quick_setup_drops_input_and_only_escape_cancels() {
        assert!(is_cancel(KeyCode::Escape, ElementState::Pressed));
        assert!(!is_cancel(KeyCode::Escape, ElementState::Released));
        assert!(!is_cancel(KeyCode::KeyW, ElementState::Pressed));
        assert_eq!(
            gate(&WindowEvent::ModifiersChanged(Default::default())),
            Gate::Drop
        );
        assert_eq!(
            gate(&WindowEvent::DroppedFile(PathBuf::from("a"))),
            Gate::Drop
        );
        assert_eq!(gate(&WindowEvent::Focused(true)), Gate::Pass);
        assert_eq!(gate(&WindowEvent::CloseRequested), Gate::Pass);
        assert_eq!(
            gate(&WindowEvent::Resized(winit::dpi::PhysicalSize::new(1, 1))),
            Gate::Pass
        );
    }

    #[test]
    fn upload_units_match_the_worker() {
        assert_eq!(gib(3 * 1024 * 1024 * 1024), 3.0);
        assert_eq!(hz_from_millihertz(143_880), 144);
        assert_eq!(hz_from_millihertz(59_940), 60);
    }

    #[test]
    fn a_flat_frame_has_no_varied_pixels() {
        assert_eq!(varied_percent(&shot([9, 9, 9, 255].repeat(100))), 0.0);
    }

    #[test]
    fn a_frame_with_two_colours_reports_the_share_that_differs() {
        let mut rgba = [9, 9, 9, 255].repeat(70);
        rgba.extend([200, 0, 0, 255].repeat(70));
        let share = varied_percent(&shot(rgba));
        assert!((share - 50.0).abs() < 1.0, "{share}");
    }

    fn settings(args: &[&str]) -> Result<Settings> {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        Settings::parse(
            |flag| {
                args.iter()
                    .position(|a| a == flag)
                    .and_then(|i| args.get(i + 1))
                    .cloned()
            },
            |flag| args.iter().any(|a| a == flag),
        )
    }

    #[test]
    fn defaults_are_a_minute_at_720p_in_a_window() {
        let s = settings(&[]).unwrap();
        assert_eq!(s.seconds, 60);
        assert_eq!(s.warmup, 10);
        assert_eq!(s.size, (1280, 720));
        assert!(!s.fullscreen);
        assert_eq!(s.backend, None);
        assert!(s.mobs);
        assert_eq!(s.far, None);
    }

    #[test]
    fn world_start_times_name_each_radius() {
        let start = Report {
            near: [(8, Some(std::time::Duration::from_millis(500))), (12, None)],
            front: Some(std::time::Duration::from_millis(900)),
            terrain: None,
            load: None,
            far_covered: None,
            far_settled: None,
        };
        assert_eq!(
            start_line(&start),
            "world start: radius 8 ready after 500 ms, radius 12 not reached, front view ready after 900 ms, full view not ready"
        );
        let json = start_json(Some(start));
        assert_eq!(json["radius_8_ms"], json!(500.0));
        assert!(json["radius_12_ms"].is_null());
        assert_eq!(json["front_ms"], json!(900.0));
        assert!(json["load_frames"].is_null());
    }

    #[test]
    fn far_terrain_distance_can_be_set_for_a_run() {
        assert_eq!(settings(&["--far", "1024"]).unwrap().far, Some(1024));
        assert_eq!(settings(&["--far", "0"]).unwrap().far, Some(0));
        assert!(settings(&["--far", "10001"]).is_err());
        assert!(settings(&["--far", "far"]).is_err());
        assert_eq!(
            settings(&["--far-detail", "low"]).unwrap().far_detail,
            Some(mako_render::FarDetail::Low)
        );
        assert_eq!(settings(&[]).unwrap().far_detail, None);
        assert!(settings(&["--far-detail", "medium"]).is_err());
        assert_eq!(
            settings(&["--graphics", "fast"]).unwrap().fancy_graphics,
            Some(false)
        );
        assert!(settings(&["--graphics", "ugly"]).is_err());
    }

    #[test]
    fn distances_and_the_camera_can_be_set_for_a_run() {
        let s = settings(&[
            "--render-distance",
            "32",
            "--exact",
            "16",
            "--view",
            "100.5,-2000,90,-10,40",
        ])
        .unwrap();
        assert_eq!(s.render_distance, Some(32));
        assert_eq!(s.exact, Some(16));
        assert_eq!(
            s.view,
            Some(View {
                x: 100.5,
                z: -2000.0,
                yaw: 90.0,
                pitch: -10.0,
                lift: 40.0
            })
        );
        let defaults = settings(&[]).unwrap();
        assert_eq!(
            (defaults.render_distance, defaults.exact, defaults.view),
            (None, None, None)
        );
        assert!(settings(&["--render-distance", "65"]).is_err());
        assert!(settings(&["--exact", "1"]).is_err());
        assert!(settings(&["--view", "1,2,3,4"]).is_err());
        assert!(settings(&["--view", "1,2,3,95,0"]).is_err());
        assert!(settings(&["--view", "1,2,3,4,-1"]).is_err());
        assert!(settings(&["--view", "1,2,NaN,4,0"]).is_err());
    }

    #[test]
    fn flags_override_the_defaults() {
        let s = settings(&[
            "--seconds",
            "90",
            "--warmup",
            "5",
            "--size",
            "1920x1080",
            "--fullscreen",
            "--backend",
            "vulkan",
            "--no-mobs",
        ])
        .unwrap();
        assert_eq!(s.seconds, 90);
        assert_eq!(s.warmup, 5);
        assert_eq!(s.size, (1920, 1080));
        assert!(s.fullscreen);
        assert_eq!(s.backend.as_deref(), Some("vulkan"));
        assert!(!s.mobs);
    }

    #[test]
    fn quick_setup_flags_set_the_video_options_and_result_file() {
        let s = settings(&[
            "--render-distance",
            "8",
            "--graphics",
            "fast",
            "--smooth-lighting",
            "min",
            "--result",
            "out/run.json",
        ])
        .unwrap();
        let mut options = crate::game_options::GameOptions::default();
        s.apply(&mut options);
        assert_eq!(options.render_distance, 8);
        assert!(!options.fancy_graphics);
        assert_eq!(options.smooth_lighting, SmoothLighting::Minimum);
        assert_eq!(s.result.as_deref(), Some(Path::new("out/run.json")));
        let untouched = crate::game_options::GameOptions::default();
        let mut options = untouched.clone();
        settings(&[]).unwrap().apply(&mut options);
        assert_eq!(options.render_distance, untouched.render_distance);
        assert_eq!(options.max_fps, crate::game_options::UNLIMITED_FPS);
        assert!(settings(&["--render-distance", "1"]).is_err());
        assert!(settings(&["--render-distance", "65"]).is_err());
        assert!(settings(&["--graphics", "ultra"]).is_err());
        assert!(settings(&["--smooth-lighting", "2"]).is_err());
    }

    #[test]
    fn a_run_without_sign_in_is_short() {
        let mut long = settings(&["--seconds", "600", "--warmup", "60"]).unwrap();
        long.limit_without_sign_in();
        assert_eq!(long.seconds + long.warmup, MAX_SECONDS_WITHOUT_SIGN_IN);
        let mut quick = settings(&["--seconds", "4", "--warmup", "1"]).unwrap();
        quick.limit_without_sign_in();
        assert_eq!((quick.seconds, quick.warmup), (4, 1));
    }

    #[test]
    fn an_error_goes_to_the_chosen_result_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("run.json");
        assert_eq!(save_error("no adapter", Some(&path)).unwrap(), path);
        let report: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(report["error"], "no adapter");
    }

    #[test]
    fn tiny_or_broken_sizes_and_zero_seconds_are_refused() {
        assert!(settings(&["--size", "1x1"]).is_err());
        assert!(settings(&["--size", "wide"]).is_err());
        assert!(settings(&["--seconds", "0"]).is_err());
        assert!(settings(&["--seconds", "soon"]).is_err());
    }

    #[test]
    fn each_run_gets_its_own_world_and_the_old_one_is_removed() {
        let root = tempfile::tempdir().unwrap();
        let (first, first_folder) = fresh_world_in(root.path()).unwrap();
        let first_dir = first.dir(&first_folder).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
        let (second, second_folder) = fresh_world_in(root.path()).unwrap();
        let second_dir = second.dir(&second_folder).unwrap();
        assert_ne!(first_dir, second_dir);
        assert!(second_dir.exists());
        assert!(!first_dir.exists());
    }

    #[test]
    fn a_cleanup_failure_is_only_logged() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("not-a-folder");
        std::fs::write(&file, b"x").unwrap();
        remove_old_runs(&root.path().join("missing"), &root.path().join("run-keep"));
        remove_old_runs(&file, &root.path().join("run-keep"));
        assert!(file.exists());
    }
}
