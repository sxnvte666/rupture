use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, Stream, StreamConfig};
use crossbeam_queue::ArrayQueue;

use crate::catalog::Catalog;
use crate::category::{Category, Volumes};
use crate::core::{Command, Core, PlayRequest, SoundFiles};
use crate::mixer::{Listener, MAX_VOICES, Mixer};
use crate::music::MusicContext;

const CATALOG_PATH: &str = "minecraft/sounds.json";
const WORKER_TICK: Duration = Duration::from_millis(10);
const SCRATCH_VALUES: usize = 16_384;

enum Request {
    Play(PlayRequest),
    Music(Option<MusicContext>),
    Record {
        event: String,
        at: [i32; 3],
    },
    StopRecord([i32; 3]),
    StopAllRecords,
    StopSound {
        category: Option<Category>,
        name: Option<String>,
    },
}

#[derive(Default)]
pub(crate) struct SharedListener {
    values: [AtomicU64; 4],
}

impl SharedListener {
    fn store(&self, listener: Listener) {
        let values = [listener.x, listener.y, listener.z, f64::from(listener.yaw)];
        for (slot, value) in self.values.iter().zip(values) {
            slot.store(value.to_bits(), Ordering::Relaxed);
        }
    }

    fn load(&self) -> Listener {
        let get = |i: usize| f64::from_bits(self.values[i].load(Ordering::Relaxed));
        Listener {
            x: get(0),
            y: get(1),
            z: get(2),
            yaw: get(3) as f32,
        }
    }
}

pub struct Audio {
    requests: Option<Sender<Request>>,
    listener: Arc<SharedListener>,
    volumes: Arc<Volumes>,
    active: Arc<AtomicBool>,
}

impl Audio {
    pub fn silent(volumes: Arc<Volumes>) -> Self {
        Self {
            requests: None,
            listener: Arc::default(),
            volumes,
            active: Arc::default(),
        }
    }

    pub fn start<F: SoundFiles>(files: F, volumes: Arc<Volumes>) -> Self {
        let mut catalog = Catalog::default();
        let mut loaded = false;
        for layer in files.read_layers(CATALOG_PATH) {
            match catalog.overlay(&layer) {
                Ok(()) => loaded = true,
                Err(error) => log::warn!("skipping sound list: {error}"),
            }
        }
        if !loaded {
            log::warn!("audio disabled: no sound list in the Minecraft assets");
            return Self::silent(volumes);
        }
        let listener = Arc::new(SharedListener::default());
        let active = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let worker_volumes = volumes.clone();
        let worker_listener = listener.clone();
        let worker_active = active.clone();
        let spawned = std::thread::Builder::new()
            .name("mako-audio".into())
            .spawn(move || {
                worker(
                    files,
                    catalog,
                    worker_volumes,
                    worker_listener,
                    worker_active,
                    rx,
                );
            });
        if let Err(error) = spawned {
            log::warn!("audio disabled: {error}");
            return Self::silent(volumes);
        }
        Self {
            requests: Some(tx),
            listener,
            volumes,
            active,
        }
    }

    pub fn volumes(&self) -> &Arc<Volumes> {
        &self.volumes
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    pub fn set_listener(&self, listener: Listener) {
        self.listener.store(listener);
    }

    pub fn play(&self, event: &str, at: Option<[f64; 3]>, volume: f32, pitch: f32) {
        self.send(Request::Play(PlayRequest {
            event: event.to_string(),
            at,
            volume,
            pitch,
            category: None,
            seed: None,
            range: None,
        }));
    }

    pub fn play_request(&self, request: PlayRequest) {
        self.send(Request::Play(request));
    }

    pub fn stop_sound(&self, category: Option<Category>, name: Option<&str>) {
        self.send(Request::StopSound {
            category,
            name: name.map(|name| name.to_string()),
        });
    }

    pub fn play_record(&self, event: &str, at: [i32; 3]) {
        self.send(Request::Record {
            event: event.to_string(),
            at,
        });
    }

    pub fn stop_record(&self, at: [i32; 3]) {
        self.send(Request::StopRecord(at));
    }

    pub fn stop_all_records(&self) {
        self.send(Request::StopAllRecords);
    }

    pub fn set_music(&self, context: Option<MusicContext>) {
        self.send(Request::Music(context));
    }

    fn send(&self, request: Request) {
        if let Some(tx) = &self.requests {
            let _ = tx.send(request);
        }
    }
}

pub(crate) struct Output {
    stream: Stream,
    pub(crate) rate: u32,
}

pub(crate) fn open_output(
    commands: Arc<ArrayQueue<Command>>,
    volumes: Arc<Volumes>,
    listener: Arc<SharedListener>,
) -> Result<Output, String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "no output device".to_string())?;
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    let format = config.sample_format();
    let config: StreamConfig = config.into();
    let rate = config.sample_rate;
    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, config, commands, volumes, listener),
        SampleFormat::I16 => build::<i16>(&device, config, commands, volumes, listener),
        SampleFormat::U16 => build::<u16>(&device, config, commands, volumes, listener),
        SampleFormat::I32 => build::<i32>(&device, config, commands, volumes, listener),
        other => Err(format!("unsupported sample format {other}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(Output { stream, rate })
}

fn build<T>(
    device: &cpal::Device,
    config: StreamConfig,
    commands: Arc<ArrayQueue<Command>>,
    volumes: Arc<Volumes>,
    listener: Arc<SharedListener>,
) -> Result<Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = usize::from(config.channels);
    let mut mixer = Mixer::new(config.sample_rate, volumes);
    let mut scratch = vec![0.0f32; SCRATCH_VALUES];
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _| {
                while let Some(command) = commands.pop() {
                    match command {
                        Command::Play(voice) => {
                            mixer.add(voice);
                        }
                        Command::Stop(category, name) => {
                            mixer.stop_matching(category, name.as_deref());
                        }
                    }
                }
                mixer.set_listener(listener.load());
                for chunk in data.chunks_mut(scratch.len()) {
                    let part = &mut scratch[..chunk.len()];
                    mixer.render(part, channels);
                    for (out, value) in chunk.iter_mut().zip(part.iter()) {
                        *out = T::from_sample(*value);
                    }
                }
            },
            |error| log::warn!("audio stream: {error}"),
            None,
        )
        .map_err(|e| e.to_string())
}

fn worker<F: SoundFiles>(
    files: F,
    catalog: Catalog,
    volumes: Arc<Volumes>,
    listener: Arc<SharedListener>,
    active: Arc<AtomicBool>,
    requests: Receiver<Request>,
) {
    let commands = Arc::new(ArrayQueue::new(MAX_VOICES * 2));
    let output = match open_output(commands.clone(), volumes.clone(), listener) {
        Ok(output) => output,
        Err(error) => {
            log::warn!("audio disabled: {error}");
            return;
        }
    };
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0x9E37_79B9, |d| d.as_nanos() as u64);
    let mut core = Core::new(files, catalog, volumes, commands, output.rate, seed);
    let started = Instant::now();
    active.store(true, Ordering::Relaxed);
    log::info!("audio output at {} Hz", output.rate);
    loop {
        match requests.recv_timeout(WORKER_TICK) {
            Ok(Request::Play(request)) => core.play(&request),
            Ok(Request::Music(context)) => {
                core.set_music(context, started.elapsed().as_secs_f64());
            }
            Ok(Request::Record { event, at }) => core.play_record(&event, at),
            Ok(Request::StopRecord(at)) => core.stop_record(at),
            Ok(Request::StopAllRecords) => core.stop_all_records(),
            Ok(Request::StopSound { category, name }) => {
                core.stop_sound(category, name.as_deref());
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        core.tick(started.elapsed().as_secs_f64());
    }
    active.store(false, Ordering::Relaxed);
    drop(output.stream);
}
