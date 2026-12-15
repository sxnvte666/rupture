use std::io::{BufReader, Write};
use std::net::{Shutdown, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use rustc_hash::FxHashSet;

use mako_world::scoreboard::{ObjectiveMode, TeamAction};
use mako_world::{
    BlockState, Column, ColumnPos, Entity, EntityKind, FixedPos, ItemStack, MetaValue,
    OBJECT_ARMOR_STAND, PlayerListUpdate, SKIN_PARTS_ALL, SLOT_HELD, Worn, painting_motive,
};

use crate::chunk::has_sky_light;
use crate::codec::write_string;
use crate::crypto::{self, CipherReader, CipherWriter};
use crate::error::{Error, Result};
use crate::frame::{FrameCodec, FrameScratch};
use crate::packet::{
    EncryptionRequest, EncryptionResponse, Handshake, LoginDisconnect, LoginStart, LoginSuccess,
    NextState, PROTOCOL_VERSION, Packet, SetCompression as LoginSetCompression, packet_id,
};
use crate::play::clientbound::{
    ABILITY_ALLOW_FLYING, ABILITY_CREATIVE_MODE, ABILITY_FLYING, ABILITY_INVULNERABLE,
    EntityProperty, JoinGame, Respawn,
};
use crate::play::players::{
    METADATA_ABSORPTION, METADATA_AIR, METADATA_SCORE, METADATA_SKIN_PARTS, metadata_byte,
    metadata_entries, metadata_flags, metadata_float, metadata_int, metadata_short,
};
use crate::play::server_ui::{TitleAction, boss_metadata};
use crate::play::serverbound::{self, ClientSettings};
use crate::play::{ClientPacket, ClientboundPacket};
use crate::recording::{RecordSink, Recorder, RecordingError};
use crate::status;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const LOGIN_TIMEOUT: Duration = Duration::from_secs(30);
const PLAY_READ_TIMEOUT: Duration = Duration::from_secs(30);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_LOGIN_PACKETS: usize = 16;
pub const BRAND_CHANNEL: &str = "MC|Brand";
pub const BRAND: &str = "vanilla";
const VIEW_DISTANCE: i8 = 8;

const LIGHTNING_KIND: u8 = 1;
const MOB_ENDER_DRAGON: u8 = 63;
const MOB_WITHER: u8 = 64;
const MOB_ARMOR_STAND: u8 = 30;
const MAX_BOSSES: usize = 64;
const CHAT_ACTION_BAR: i8 = 2;

#[derive(Debug, Clone)]
pub enum ServerEvent {
    ResourcePack(crate::play::clientbound::ResourcePackSend),
    Statistics(Vec<(String, i32)>),
    Joined {
        entity_id: i32,
        gamemode: u8,
        dimension: i8,
        difficulty: u8,
        max_players: u8,
        level_type: String,
        reduced_debug: bool,
    },
    PositionAndLook {
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        flags: u8,
    },
    ChunkLoaded(ColumnPos, Box<Column>),
    ChunkUpdated(ColumnPos, Box<Column>),
    ChunkUnloaded(ColumnPos),
    BlockChanged {
        x: i32,
        y: i32,
        z: i32,
        state: BlockState,
    },
    BlockBreakStage {
        id: i32,
        position: [i32; 3],
        stage: i8,
    },
    Chat(String, i8),
    Health {
        health: f32,
        food: i32,
        saturation: f32,
    },
    TimeUpdate {
        world_age: i64,
        time_of_day: i64,
    },
    Respawn {
        dimension: i32,
        difficulty: u8,
        gamemode: u8,
        level_type: String,
    },
    SpawnPosition {
        x: i32,
        y: i32,
        z: i32,
    },
    HeldItemChange(i8),
    SetSlot {
        window_id: i8,
        slot: i16,
        item: Option<ItemStack>,
    },
    WindowItems {
        window_id: u8,
        items: Vec<Option<ItemStack>>,
    },
    EntityEffect {
        id: i32,
        effect: u8,
        amplifier: i8,
        duration: i32,
    },
    EffectRemoved {
        id: i32,
        effect: u8,
    },
    Transaction {
        window_id: i8,
        action: i16,
        accepted: bool,
    },
    WindowOpened {
        window_id: u8,
        window_type: String,
        title: String,
        slot_count: u8,
    },
    WindowClosed(u8),
    WindowProperty {
        window_id: u8,
        property: i16,
        value: i16,
    },
    GameState {
        reason: u8,
        value: f32,
    },
    Attributes {
        id: i32,
        properties: Vec<EntityProperty>,
    },
    ItemCollected {
        collected: i32,
        collector: i32,
    },
    Difficulty(u8),
    SignEditor {
        position: [i32; 3],
    },
    Map(crate::play::misc::Map),
    Bed {
        entity_id: i32,
        position: [i32; 3],
    },
    Camera(i32),
    WorldBorder(crate::play::misc::WorldBorder),
    EntityAttached {
        id: i32,
        vehicle: i32,
        leash: bool,
    },
    LightningSpawned {
        id: i32,
        pos: FixedPos,
    },
    PluginMessage {
        channel: String,
        data: Vec<u8>,
    },
    EntitySpawned {
        id: i32,
        entity: Box<Entity>,
    },
    EntityMoved {
        id: i32,
        delta: [i8; 3],
        on_ground: bool,
    },
    EntityLooked {
        id: i32,
        yaw: i8,
        pitch: i8,
        on_ground: bool,
    },
    EntityTeleported {
        id: i32,
        pos: FixedPos,
        yaw: i8,
        pitch: i8,
        on_ground: bool,
    },
    EntityHeadLook {
        id: i32,
        head_yaw: i8,
    },
    EntityVelocity {
        id: i32,
        velocity: [i16; 3],
    },
    EntitiesDestroyed(Vec<i32>),
    EntityFlags {
        id: i32,
        flags: u8,
    },
    EntityMeta {
        id: i32,
        entries: Vec<(u8, MetaValue)>,
    },
    EntitySkinParts {
        id: i32,
        parts: u8,
    },
    EntityAir {
        id: i32,
        air: i16,
    },
    EntityAbsorption {
        id: i32,
        absorption: f32,
    },
    EntityEquipment {
        id: i32,
        slot: i16,
        item: Option<ItemStack>,
    },
    EntityScore {
        id: i32,
        score: i32,
    },
    Sound {
        name: String,
        position: [f64; 3],
        volume: f32,
        pitch: f32,
    },
    WorldEffect {
        id: i32,
        position: [i32; 3],
        data: i32,
    },
    BlockEntity {
        position: [i32; 3],
        action: u8,
        data: Option<crate::nbt::Nbt>,
    },
    SignText {
        position: [i32; 3],
        lines: [String; 4],
    },
    BlockAction {
        position: [i32; 3],
        byte1: u8,
        byte2: u8,
        block: i32,
    },
    EntityAnimation {
        id: i32,
        animation: u8,
    },
    EntityStatus {
        id: i32,
        status: i8,
    },
    PlayerList(PlayerListUpdate),
    Abilities {
        invulnerable: bool,
        flying: bool,
        allow_flying: bool,
        creative_mode: bool,
        fly_speed: f32,
        walk_speed: f32,
    },
    Experience {
        bar: f32,
        level: i32,
        total: i32,
    },
    Particle(crate::play::particle::Particle),
    Explosion {
        radius: f32,
        center: [f32; 3],
        blocks: Vec<(i32, i32, i32)>,
        player_motion: [f32; 3],
    },
    Objective {
        name: String,
        mode: ObjectiveMode,
    },
    Score {
        owner: String,
        objective: String,
        value: Option<i32>,
    },
    DisplayObjective {
        slot: i8,
        objective: String,
    },
    Team {
        name: String,
        action: TeamAction,
    },
    TabHeaderFooter {
        header: String,
        footer: String,
    },
    TabComplete(Vec<String>),
    Title(TitleAction),
    ActionBar(String),
    BossData {
        id: i32,
        name: Option<String>,
        health: Option<f32>,
    },
    Disconnected(String),
}

enum Outgoing {
    Packet(Vec<u8>),
    Compression(i32),
    Shutdown,
}

struct Shared {
    skipped: AtomicU64,
    closing: AtomicBool,
    joined: AtomicBool,
    settings: Mutex<ClientSettingsConfig>,
    record_pending: AtomicBool,
    record_swap: Mutex<Option<Recorder>>,
    sink_generation: AtomicU64,
    sink: Mutex<Option<RecordSink>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientConfig {
    pub view_distance: i8,
    pub read_timeout: Duration,
    pub record_to: Option<PathBuf>,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            view_distance: VIEW_DISTANCE,
            read_timeout: PLAY_READ_TIMEOUT,
            record_to: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientSettingsConfig {
    pub locale: String,
    pub view_distance: i8,
    pub chat_mode: u8,
    pub chat_colors: bool,
    pub skin_parts: u8,
}

impl Default for ClientSettingsConfig {
    fn default() -> Self {
        Self {
            locale: "en_US".into(),
            view_distance: VIEW_DISTANCE,
            chat_mode: 0,
            chat_colors: true,
            skin_parts: SKIN_PARTS_ALL,
        }
    }
}

impl ClientSettingsConfig {
    fn sanitized(mut self) -> Self {
        self.locale = truncate_locale(&self.locale);
        self.chat_mode = self.chat_mode.min(2);
        self.skin_parts &= 0x7f;
        self
    }
}

impl From<ClientSettingsConfig> for ClientSettings {
    fn from(settings: ClientSettingsConfig) -> Self {
        let settings = settings.sanitized();
        Self {
            locale: settings.locale,
            view_distance: settings.view_distance,
            chat_mode: settings.chat_mode as i8,
            chat_colors: settings.chat_colors,
            skin_parts: settings.skin_parts,
        }
    }
}

fn truncate_locale(locale: &str) -> String {
    let mut units = 0;
    let mut end = 0;
    for (index, ch) in locale.char_indices() {
        let width = ch.len_utf16();
        if units + width > serverbound::MAX_LOCALE_CHARS {
            break;
        }
        units += width;
        end = index + ch.len_utf8();
    }
    locale[..end].to_owned()
}

impl Shared {
    fn settings(&self) -> MutexGuard<'_, ClientSettingsConfig> {
        self.settings.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn hand_recorder(&self, recorder: Option<Recorder>) {
        *self.sink.lock().unwrap_or_else(PoisonError::into_inner) =
            recorder.as_ref().map(Recorder::sink);
        self.sink_generation.fetch_add(1, Ordering::Release);
        *self
            .record_swap
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = recorder;
        self.record_pending.store(true, Ordering::Release);
    }

    fn current_sink(&self) -> Option<RecordSink> {
        self.sink
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn take_recorder(&self) -> Option<Option<Recorder>> {
        if !self.record_pending.swap(false, Ordering::Acquire) {
            return None;
        }
        Some(
            self.record_swap
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take(),
        )
    }
}

pub struct Connection {
    events: Receiver<ServerEvent>,
    outgoing: Sender<Outgoing>,
    shared: Arc<Shared>,
    stream: TcpStream,
    reader: Option<JoinHandle<()>>,
    writer: Option<JoinHandle<()>>,
    uuid: String,
    username: String,
    recording: Option<PathBuf>,
}

impl Connection {
    pub fn events(&self) -> &Receiver<ServerEvent> {
        &self.events
    }

    pub fn try_recv(&self) -> std::result::Result<ServerEvent, TryRecvError> {
        self.events.try_recv()
    }

    pub fn recv_timeout(
        &self,
        timeout: Duration,
    ) -> std::result::Result<ServerEvent, RecvTimeoutError> {
        self.events.recv_timeout(timeout)
    }

    pub fn send(&self, packet: ClientPacket) -> Result<()> {
        let payload = packet.encode()?;
        self.outgoing
            .send(Outgoing::Packet(payload))
            .map_err(|_| Error::ConnectionClosed)
    }

    pub fn set_view_distance(&self, chunks: i8) -> Result<()> {
        let mut settings = self.shared.settings().clone();
        settings.view_distance = chunks;
        self.set_client_settings(settings)
    }

    pub fn set_client_settings(&self, settings: ClientSettingsConfig) -> Result<()> {
        let settings = settings.sanitized();
        let mut current = self.shared.settings();
        if *current == settings {
            return Ok(());
        }
        *current = settings.clone();
        drop(current);
        if !self.shared.joined.load(Ordering::SeqCst) {
            return Ok(());
        }
        self.send(ClientPacket::ClientSettings(settings.into()))
    }

    pub fn skipped_packets(&self) -> u64 {
        self.shared.skipped.load(Ordering::Relaxed)
    }

    pub fn uuid(&self) -> &str {
        &self.uuid
    }

    pub fn recording_path(&self) -> Option<&Path> {
        self.recording.as_deref()
    }

    pub fn start_recording(&mut self, path: &Path) -> std::result::Result<(), RecordingError> {
        let recorder = Recorder::create(path)?;
        self.recording = Some(recorder.path().to_path_buf());
        self.shared.hand_recorder(Some(recorder));
        Ok(())
    }

    pub fn stop_recording(&mut self) -> Option<PathBuf> {
        let path = self.recording.take()?;
        self.shared.hand_recorder(None);
        Some(path)
    }

    pub fn username(&self) -> &str {
        &self.username
    }

    pub fn close(&mut self) {
        self.shared.closing.store(true, Ordering::Release);
        let _ = self.outgoing.send(Outgoing::Shutdown);
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
        let _ = self.stream.shutdown(Shutdown::Both);
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.close();
    }
}

pub type SessionJoin<'a> = &'a dyn Fn(&str) -> std::result::Result<(), String>;

pub type Reader = CipherReader<BufReader<TcpStream>>;
pub type Writer = CipherWriter<TcpStream>;

pub fn connect_offline(host: &str, port: u16, username: &str) -> Result<Connection> {
    connect(host, port, username, None, ClientConfig::default())
}

pub fn connect_online(
    host: &str,
    port: u16,
    username: &str,
    join: SessionJoin<'_>,
) -> Result<Connection> {
    connect(host, port, username, Some(join), ClientConfig::default())
}

pub fn connect_offline_with(
    host: &str,
    port: u16,
    username: &str,
    config: ClientConfig,
) -> Result<Connection> {
    connect(host, port, username, None, config)
}

pub fn connect_online_with(
    host: &str,
    port: u16,
    username: &str,
    join: SessionJoin<'_>,
    config: ClientConfig,
) -> Result<Connection> {
    connect(host, port, username, Some(join), config)
}

fn encrypt_login(
    payload: &[u8],
    join: Option<SessionJoin<'_>>,
    reader: &mut Reader,
    writer: &mut Writer,
    codec: &FrameCodec,
) -> Result<()> {
    let Some(join) = join else {
        return Err(Error::EncryptionRequired);
    };
    if reader.is_encrypted() {
        return Err(Error::EncryptionRepeated);
    }
    let request = EncryptionRequest::decode(payload)?;
    start_encryption(
        &request.server_id,
        &request.public_key,
        &request.verify_token,
        Some(join),
        reader,
        writer,
        codec,
    )
}

pub(crate) fn start_encryption(
    server_id: &str,
    public_key: &[u8],
    verify_token: &[u8],
    join: Option<SessionJoin<'_>>,
    reader: &mut Reader,
    writer: &mut Writer,
    codec: &FrameCodec,
) -> Result<()> {
    let secret = crypto::shared_secret()?;
    let response = EncryptionResponse {
        shared_secret: crypto::encrypt_for_server(public_key, &secret)?,
        verify_token: crypto::encrypt_for_server(public_key, verify_token)?,
    };
    if let Some(join) = join {
        let hash = crypto::server_hash(server_id, &secret, public_key);
        join(&hash).map_err(Error::SessionJoin)?;
    }
    status::send(writer, codec, &response)?;
    writer.enable(&secret);
    reader.enable(&secret);
    Ok(())
}

fn connect(
    host: &str,
    port: u16,
    username: &str,
    join: Option<SessionJoin<'_>>,
    config: ClientConfig,
) -> Result<Connection> {
    let stream = status::connect(host, port, CONNECT_TIMEOUT)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(LOGIN_TIMEOUT))?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT))?;

    let mut reader = CipherReader::new(BufReader::with_capacity(64 * 1024, stream.try_clone()?));
    let mut login_stream = CipherWriter::new(stream.try_clone()?);
    let mut codec = FrameCodec::new();

    status::send(
        &mut login_stream,
        &codec,
        &Handshake {
            protocol_version: PROTOCOL_VERSION,
            server_address: host.to_owned(),
            server_port: port,
            next_state: NextState::Login,
        },
    )?;
    status::send(
        &mut login_stream,
        &codec,
        &LoginStart {
            name: username.to_owned(),
        },
    )?;

    let mut success = None;
    for _ in 0..MAX_LOGIN_PACKETS {
        let payload = codec.read_frame(&mut reader)?;
        match packet_id(&payload)? {
            LoginDisconnect::ID => {
                return Err(Error::LoginDisconnected(
                    LoginDisconnect::decode(&payload)?.reason,
                ));
            }
            EncryptionRequest::ID => {
                encrypt_login(&payload, join, &mut reader, &mut login_stream, &codec)?;
            }
            LoginSetCompression::ID => {
                codec.set_compression(LoginSetCompression::decode(&payload)?.threshold);
            }
            LoginSuccess::ID => {
                success = Some(LoginSuccess::decode(&payload)?);
                break;
            }
            other => {
                return Err(Error::UnexpectedPacket {
                    expected: LoginSuccess::ID,
                    got: other,
                });
            }
        }
    }
    let success = success.ok_or(Error::LoginTooLong)?;

    stream.set_read_timeout(Some(config.read_timeout))?;

    let recorder = config.record_to.as_deref().and_then(open_recorder);
    let recording = recorder.as_ref().map(|r| r.path().to_path_buf());

    let shared = Arc::new(Shared {
        skipped: AtomicU64::new(0),
        closing: AtomicBool::new(false),
        joined: AtomicBool::new(false),
        settings: Mutex::new(ClientSettingsConfig {
            view_distance: config.view_distance,
            ..ClientSettingsConfig::default()
        }),
        record_pending: AtomicBool::new(false),
        record_swap: Mutex::new(None),
        sink_generation: AtomicU64::new(0),
        sink: Mutex::new(recorder.as_ref().map(Recorder::sink)),
    });
    let (event_tx, event_rx) = mpsc::channel();
    let (out_tx, out_rx) = mpsc::channel();

    let writer = std::thread::Builder::new()
        .name("mako-net-write".into())
        .spawn({
            let stream = login_stream;
            let shared = Arc::clone(&shared);
            move || write_loop(stream, codec, out_rx, shared)
        })?;

    let reader_thread = std::thread::Builder::new()
        .name("mako-net-read".into())
        .spawn({
            let mut ctx = ReadLoop {
                reader,
                codec,
                out: out_tx.clone(),
                events: event_tx,
                shared: Arc::clone(&shared),
                dimension: 0,
                bosses: FxHashSet::default(),
                recorder,
                world_start: WorldStart::default(),
                read_scratch: FrameScratch::new(),
            };
            move || ctx.run()
        })?;

    Ok(Connection {
        events: event_rx,
        outgoing: out_tx,
        shared,
        stream,
        reader: Some(reader_thread),
        writer: Some(writer),
        recording,
        uuid: success.uuid,
        username: success.name,
    })
}

fn open_recorder(path: &Path) -> Option<Recorder> {
    Recorder::create(path).ok()
}

fn error_reason(error: &Error) -> String {
    match error {
        Error::Io(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
            ) =>
        {
            "Timed out".into()
        }
        other => other.to_string(),
    }
}

const WRITE_BATCH_BYTES: usize = 16 * 1024;

fn write_loop(
    mut stream: Writer,
    mut codec: FrameCodec,
    rx: Receiver<Outgoing>,
    shared: Arc<Shared>,
) {
    let mut buf = Vec::with_capacity(4096);
    let mut scratch = FrameScratch::new();
    let mut sink = None;
    let mut seen = None;
    while let Ok(first) = rx.recv() {
        buf.clear();
        let mut stop = false;
        let mut next = Some(first);
        while let Some(message) = next.take() {
            match message {
                Outgoing::Packet(payload) => {
                    let generation = shared.sink_generation.load(Ordering::Acquire);
                    if seen != Some(generation) {
                        seen = Some(generation);
                        sink = shared.current_sink();
                    }
                    if let Some(sink) = &sink {
                        sink.record_outgoing(&payload);
                    }
                    let start = buf.len();
                    if codec.encode_with(&payload, &mut buf, &mut scratch).is_err() {
                        buf.truncate(start);
                    }
                    if buf.len() < WRITE_BATCH_BYTES {
                        next = rx.try_recv().ok();
                    }
                }
                Outgoing::Compression(threshold) => {
                    if !buf.is_empty() && stream.write_all(&buf).is_err() {
                        stop = true;
                        break;
                    }
                    buf.clear();
                    codec.set_compression(threshold);
                    next = rx.try_recv().ok();
                }
                Outgoing::Shutdown => {
                    stop = true;
                    break;
                }
            }
        }
        if !buf.is_empty() && stream.write_all(&buf).is_err() {
            break;
        }
        if stop {
            break;
        }
    }
    let _ = stream.get_ref().shutdown(Shutdown::Both);
}

struct ReadLoop {
    reader: Reader,
    codec: FrameCodec,
    out: Sender<Outgoing>,
    events: Sender<ServerEvent>,
    shared: Arc<Shared>,
    dimension: i32,
    bosses: FxHashSet<i32>,
    recorder: Option<Recorder>,
    world_start: WorldStart,
    read_scratch: FrameScratch,
}

#[derive(Default)]
struct WorldStart {
    join: Option<Vec<u8>>,
    respawn: Option<Vec<u8>>,
}

impl WorldStart {
    fn note(&mut self, payload: &[u8]) {
        match payload.first().map(|&id| i32::from(id)) {
            Some(JoinGame::ID) => {
                self.join = Some(payload.to_vec());
                self.respawn = None;
            }
            Some(Respawn::ID) => self.respawn = Some(payload.to_vec()),
            _ => {}
        }
    }

    fn replay_into(&self, recorder: &Recorder) {
        for payload in [&self.join, &self.respawn].into_iter().flatten() {
            recorder.record(payload);
        }
    }
}

impl ReadLoop {
    fn run(&mut self) {
        let reason = match self.pump() {
            Ok(reason) => reason,
            Err(e) => Some(error_reason(&e)),
        };
        if let Some(reason) = reason
            && !self.shared.closing.load(Ordering::Acquire)
        {
            let _ = self.events.send(ServerEvent::Disconnected(reason));
        }
        let _ = self.out.send(Outgoing::Shutdown);
    }

    fn pump(&mut self) -> Result<Option<String>> {
        loop {
            self.codec
                .read_frame_into(&mut self.reader, &mut self.read_scratch)?;
            let payload = self.read_scratch.payload();
            if let Some(next) = self.shared.take_recorder() {
                if let Some(recorder) = &next {
                    self.world_start.replay_into(recorder);
                }
                self.recorder = next;
            }
            self.world_start.note(payload);
            if let Some(recorder) = &self.recorder {
                recorder.record(payload);
            }
            let packet = ClientboundPacket::decode(payload)?;
            if let Some(reason) = self.handle(packet)? {
                return Ok(Some(reason));
            }
        }
    }

    fn emit(&self, event: ServerEvent) -> Result<()> {
        self.events.send(event).map_err(|_| Error::ConnectionClosed)
    }

    fn queue<P: Packet>(&self, packet: &P) -> Result<()> {
        self.out
            .send(Outgoing::Packet(packet.encode()?))
            .map_err(|_| Error::ConnectionClosed)
    }

    fn handle(&mut self, packet: ClientboundPacket) -> Result<Option<String>> {
        match packet {
            ClientboundPacket::KeepAlive(p) => self.queue(&serverbound::KeepAlive { id: p.id })?,
            ClientboundPacket::JoinGame(p) => {
                self.dimension = i32::from(p.dimension);
                self.shared.joined.store(true, Ordering::SeqCst);
                let settings = self.shared.settings().clone();
                self.queue(&ClientSettings::from(settings))?;
                self.queue(&brand_message()?)?;
                self.emit(ServerEvent::Joined {
                    entity_id: p.entity_id,
                    gamemode: p.gamemode,
                    dimension: p.dimension,
                    difficulty: p.difficulty,
                    max_players: p.max_players,
                    level_type: p.level_type,
                    reduced_debug: p.reduced_debug_info,
                })?;
            }
            ClientboundPacket::Chat(p) if p.position == CHAT_ACTION_BAR => {
                self.emit(ServerEvent::ActionBar(p.json))?;
            }
            ClientboundPacket::Chat(p) => self.emit(ServerEvent::Chat(p.json, p.position))?,
            ClientboundPacket::TimeUpdate(p) => self.emit(ServerEvent::TimeUpdate {
                world_age: p.world_age,
                time_of_day: p.time_of_day,
            })?,
            ClientboundPacket::SpawnPosition(p) => self.emit(ServerEvent::SpawnPosition {
                x: p.position.x,
                y: p.position.y,
                z: p.position.z,
            })?,
            ClientboundPacket::UpdateHealth(p) => self.emit(ServerEvent::Health {
                health: p.health,
                food: p.food,
                saturation: p.saturation,
            })?,
            ClientboundPacket::Respawn(p) => {
                self.dimension = p.dimension;
                self.emit(ServerEvent::Respawn {
                    dimension: p.dimension,
                    difficulty: p.difficulty,
                    gamemode: p.gamemode,
                    level_type: p.level_type,
                })?;
            }
            ClientboundPacket::PlayerPositionAndLook(p) => {
                self.emit(ServerEvent::PositionAndLook {
                    x: p.x,
                    y: p.y,
                    z: p.z,
                    yaw: p.yaw,
                    pitch: p.pitch,
                    flags: p.flags,
                })?;
            }
            ClientboundPacket::HeldItemChange(p) => {
                self.emit(ServerEvent::HeldItemChange(p.slot))?;
            }
            ClientboundPacket::SetSlot(p) => self.emit(ServerEvent::SetSlot {
                window_id: p.window_id,
                slot: p.slot,
                item: p.item,
            })?,
            ClientboundPacket::WindowItems(p) => self.emit(ServerEvent::WindowItems {
                window_id: p.window_id,
                items: p.items,
            })?,
            ClientboundPacket::EntityEffect(p) => self.emit(ServerEvent::EntityEffect {
                id: p.entity_id,
                effect: p.effect_id,
                amplifier: p.amplifier,
                duration: p.duration,
            })?,
            ClientboundPacket::RemoveEntityEffect(p) => self.emit(ServerEvent::EffectRemoved {
                id: p.entity_id,
                effect: p.effect_id,
            })?,
            ClientboundPacket::ConfirmTransaction(p) => self.emit(ServerEvent::Transaction {
                window_id: p.window_id,
                action: p.action,
                accepted: p.accepted,
            })?,
            ClientboundPacket::OpenWindow(p) => self.emit(ServerEvent::WindowOpened {
                window_id: p.window_id,
                window_type: p.window_type,
                title: p.title,
                slot_count: p.slot_count,
            })?,
            ClientboundPacket::CloseWindow(p) => {
                self.emit(ServerEvent::WindowClosed(p.window_id))?
            }
            ClientboundPacket::WindowProperty(p) => self.emit(ServerEvent::WindowProperty {
                window_id: p.window_id,
                property: p.property,
                value: p.value,
            })?,
            ClientboundPacket::ChunkData(p) => {
                let pos = p.pos();
                if p.is_unload() {
                    self.emit(ServerEvent::ChunkUnloaded(pos))?;
                } else {
                    match p.column_or_empty(has_sky_light(self.dimension))? {
                        Some(column) if p.ground_up => {
                            self.emit(ServerEvent::ChunkLoaded(pos, Box::new(column)))?;
                        }
                        Some(column) => {
                            self.emit(ServerEvent::ChunkUpdated(pos, Box::new(column)))?;
                        }
                        None => {}
                    }
                }
            }
            ClientboundPacket::MapChunkBulk(p) => {
                for (pos, column) in p.columns()? {
                    self.emit(ServerEvent::ChunkLoaded(pos, Box::new(column)))?;
                }
            }
            ClientboundPacket::MultiBlockChange(p) => {
                let base_x = p.chunk_x.wrapping_mul(16);
                let base_z = p.chunk_z.wrapping_mul(16);
                for record in p.records {
                    self.emit(ServerEvent::BlockChanged {
                        x: base_x.wrapping_add(i32::from(record.x)),
                        y: i32::from(record.y),
                        z: base_z.wrapping_add(i32::from(record.z)),
                        state: record.state,
                    })?;
                }
            }
            ClientboundPacket::BlockChange(p) => self.emit(ServerEvent::BlockChanged {
                x: p.position.x,
                y: p.position.y,
                z: p.position.z,
                state: p.state,
            })?,
            ClientboundPacket::BlockBreakAnimation(p) => {
                self.emit(ServerEvent::BlockBreakStage {
                    id: p.entity_id,
                    position: [p.position.x, p.position.y, p.position.z],
                    stage: p.stage,
                })?
            }
            ClientboundPacket::ChangeGameState(p) => self.emit(ServerEvent::GameState {
                reason: p.reason,
                value: p.value,
            })?,
            ClientboundPacket::EntityProperties(p) => self.emit(ServerEvent::Attributes {
                id: p.entity_id,
                properties: p.properties,
            })?,
            ClientboundPacket::CollectItem(p) => self.emit(ServerEvent::ItemCollected {
                collected: p.collected_id,
                collector: p.collector_id,
            })?,
            ClientboundPacket::ServerDifficulty(p) => {
                self.emit(ServerEvent::Difficulty(p.difficulty))?
            }
            ClientboundPacket::EntityIdle(_)
            | ClientboundPacket::CombatEvent(_)
            | ClientboundPacket::UpdateEntityNbt(_) => {}
            ClientboundPacket::UseBed(p) => self.emit(ServerEvent::Bed {
                entity_id: p.entity_id,
                position: [p.position.x, p.position.y, p.position.z],
            })?,
            ClientboundPacket::Map(p) => self.emit(ServerEvent::Map(p))?,
            ClientboundPacket::SignEditorOpen(p) => self.emit(ServerEvent::SignEditor {
                position: [p.position.x, p.position.y, p.position.z],
            })?,
            ClientboundPacket::Camera(p) => self.emit(ServerEvent::Camera(p.entity_id))?,
            ClientboundPacket::WorldBorder(p) => self.emit(ServerEvent::WorldBorder(p))?,
            ClientboundPacket::AttachEntity(p) => self.emit(ServerEvent::EntityAttached {
                id: p.entity_id,
                vehicle: p.vehicle_id,
                leash: p.leash,
            })?,
            ClientboundPacket::SpawnGlobalEntity(p) => {
                if p.kind == LIGHTNING_KIND {
                    self.emit(ServerEvent::LightningSpawned {
                        id: p.entity_id,
                        pos: p.pos,
                    })?;
                }
            }
            ClientboundPacket::PluginMessage(p) => self.emit(ServerEvent::PluginMessage {
                channel: p.channel,
                data: p.data,
            })?,
            ClientboundPacket::Disconnect(p) => return Ok(Some(p.reason)),
            ClientboundPacket::SetCompression(p) => {
                self.codec.set_compression(p.threshold);
                self.out
                    .send(Outgoing::Compression(p.threshold))
                    .map_err(|_| Error::ConnectionClosed)?;
            }
            ClientboundPacket::SpawnPlayer(p) => {
                let mut entity =
                    Entity::new(EntityKind::Player { uuid: p.uuid }, p.pos, p.yaw, p.pitch);
                entity.flags = metadata_flags(&p.metadata).ok().flatten().unwrap_or(0);
                entity.skin_parts = metadata_byte(&p.metadata, METADATA_SKIN_PARTS)
                    .ok()
                    .flatten()
                    .unwrap_or(0);
                if let Ok(item) = u16::try_from(p.current_item)
                    && item > 0
                {
                    entity.equipment[SLOT_HELD] = Some(Worn::plain(item));
                }
                self.emit(ServerEvent::EntitySpawned {
                    id: p.entity_id,
                    entity: Box::new(entity),
                })?;
                if let Ok(entries) = metadata_entries(&p.metadata)
                    && !entries.is_empty()
                {
                    self.emit(ServerEvent::EntityMeta {
                        id: p.entity_id,
                        entries,
                    })?;
                }
            }
            ClientboundPacket::SpawnObject(p) => {
                let mut entity = Entity::new(
                    EntityKind::Object {
                        kind: p.kind,
                        data: p.data,
                    },
                    p.pos,
                    p.yaw,
                    p.pitch,
                );
                entity.velocity = p.velocity.unwrap_or_default();
                self.emit(ServerEvent::EntitySpawned {
                    id: p.entity_id,
                    entity: Box::new(entity),
                })?;
            }
            ClientboundPacket::SpawnPainting(p) => {
                if let Some(motive) = painting_motive(&p.title) {
                    let pos = FixedPos {
                        x: p.position.x * 32,
                        y: p.position.y * 32,
                        z: p.position.z * 32,
                    };
                    self.emit(ServerEvent::EntitySpawned {
                        id: p.entity_id,
                        entity: Box::new(Entity::new(
                            EntityKind::Painting {
                                motive,
                                direction: p.direction & 3,
                            },
                            pos,
                            0,
                            0,
                        )),
                    })?;
                }
            }
            ClientboundPacket::SpawnExperienceOrb(p) => self.emit(ServerEvent::EntitySpawned {
                id: p.entity_id,
                entity: Box::new(Entity::new(
                    EntityKind::XpOrb { count: p.count },
                    p.pos,
                    0,
                    0,
                )),
            })?,
            ClientboundPacket::SpawnMob(p) => {
                let mut entity = Entity::new(spawned_mob_kind(p.kind), p.pos, p.yaw, p.pitch);
                entity.head_yaw = p.head_yaw;
                entity.flags = metadata_flags(&p.metadata).ok().flatten().unwrap_or(0);
                self.emit(ServerEvent::EntitySpawned {
                    id: p.entity_id,
                    entity: Box::new(entity),
                })?;
                if let Ok(entries) = metadata_entries(&p.metadata)
                    && !entries.is_empty()
                {
                    self.emit(ServerEvent::EntityMeta {
                        id: p.entity_id,
                        entries,
                    })?;
                }
                if matches!(p.kind, MOB_ENDER_DRAGON | MOB_WITHER)
                    && (self.bosses.len() < MAX_BOSSES || self.bosses.contains(&p.entity_id))
                {
                    self.bosses.insert(p.entity_id);
                    let boss = boss_metadata(&p.metadata).unwrap_or_default();
                    self.emit(ServerEvent::BossData {
                        id: p.entity_id,
                        name: boss.name,
                        health: boss.health,
                    })?;
                }
            }
            ClientboundPacket::EntityVelocity(p) => self.emit(ServerEvent::EntityVelocity {
                id: p.entity_id,
                velocity: p.velocity,
            })?,
            ClientboundPacket::DestroyEntities(p) => {
                for id in &p.entity_ids {
                    self.bosses.remove(id);
                }
                self.emit(ServerEvent::EntitiesDestroyed(p.entity_ids))?;
            }
            ClientboundPacket::EntityRelativeMove(p) => self.emit(ServerEvent::EntityMoved {
                id: p.entity_id,
                delta: p.delta,
                on_ground: p.on_ground,
            })?,
            ClientboundPacket::EntityLook(p) => self.emit(ServerEvent::EntityLooked {
                id: p.entity_id,
                yaw: p.yaw,
                pitch: p.pitch,
                on_ground: p.on_ground,
            })?,
            ClientboundPacket::EntityLookAndRelativeMove(p) => {
                self.emit(ServerEvent::EntityMoved {
                    id: p.entity_id,
                    delta: p.delta,
                    on_ground: p.on_ground,
                })?;
                self.emit(ServerEvent::EntityLooked {
                    id: p.entity_id,
                    yaw: p.yaw,
                    pitch: p.pitch,
                    on_ground: p.on_ground,
                })?;
            }
            ClientboundPacket::EntityTeleport(p) => self.emit(ServerEvent::EntityTeleported {
                id: p.entity_id,
                pos: p.pos,
                yaw: p.yaw,
                pitch: p.pitch,
                on_ground: p.on_ground,
            })?,
            ClientboundPacket::EntityEquipment(p) => self.emit(ServerEvent::EntityEquipment {
                id: p.entity_id,
                slot: p.slot,
                item: p.item,
            })?,
            ClientboundPacket::EntityHeadLook(p) => self.emit(ServerEvent::EntityHeadLook {
                id: p.entity_id,
                head_yaw: p.head_yaw,
            })?,
            ClientboundPacket::Particle(p) => self.emit(ServerEvent::Particle(p))?,
            ClientboundPacket::Explosion(p) => self.emit(ServerEvent::Explosion {
                radius: p.radius,
                center: [p.x, p.y, p.z],
                blocks: p.affected_blocks().collect(),
                player_motion: p.player_motion,
            })?,
            ClientboundPacket::SetExperience(p) => self.emit(ServerEvent::Experience {
                bar: p.bar,
                level: p.level,
                total: p.total,
            })?,
            ClientboundPacket::PlayerListItem(p) => self.emit(ServerEvent::PlayerList(p.update))?,
            ClientboundPacket::PlayerAbilities(p) => self.emit(ServerEvent::Abilities {
                invulnerable: p.flags & ABILITY_INVULNERABLE != 0,
                flying: p.flags & ABILITY_FLYING != 0,
                allow_flying: p.flags & ABILITY_ALLOW_FLYING != 0,
                creative_mode: p.flags & ABILITY_CREATIVE_MODE != 0,
                fly_speed: p.fly_speed,
                walk_speed: p.walk_speed,
            })?,
            ClientboundPacket::Animation(p) => self.emit(ServerEvent::EntityAnimation {
                id: p.entity_id,
                animation: p.animation,
            })?,
            ClientboundPacket::EntityStatus(p) => self.emit(ServerEvent::EntityStatus {
                id: p.entity_id,
                status: p.status,
            })?,
            ClientboundPacket::EntityMetadata(p) => {
                if self.bosses.contains(&p.entity_id)
                    && let Ok(boss) = boss_metadata(&p.metadata)
                    && (boss.name.is_some() || boss.health.is_some())
                {
                    self.emit(ServerEvent::BossData {
                        id: p.entity_id,
                        name: boss.name,
                        health: boss.health,
                    })?;
                }
                if let Ok(Some(flags)) = metadata_flags(&p.metadata) {
                    self.emit(ServerEvent::EntityFlags {
                        id: p.entity_id,
                        flags,
                    })?;
                }
                if let Ok(Some(parts)) = metadata_byte(&p.metadata, METADATA_SKIN_PARTS) {
                    self.emit(ServerEvent::EntitySkinParts {
                        id: p.entity_id,
                        parts,
                    })?;
                }
                if let Ok(Some(air)) = metadata_short(&p.metadata, METADATA_AIR) {
                    self.emit(ServerEvent::EntityAir {
                        id: p.entity_id,
                        air,
                    })?;
                }
                if let Ok(Some(absorption)) = metadata_float(&p.metadata, METADATA_ABSORPTION) {
                    self.emit(ServerEvent::EntityAbsorption {
                        id: p.entity_id,
                        absorption,
                    })?;
                }
                if let Ok(Some(score)) = metadata_int(&p.metadata, METADATA_SCORE) {
                    self.emit(ServerEvent::EntityScore {
                        id: p.entity_id,
                        score,
                    })?;
                }
                if let Ok(entries) = metadata_entries(&p.metadata)
                    && !entries.is_empty()
                {
                    self.emit(ServerEvent::EntityMeta {
                        id: p.entity_id,
                        entries,
                    })?;
                }
            }
            ClientboundPacket::SoundEffect(p) => {
                let position = p.position();
                let pitch = p.pitch_factor();
                self.emit(ServerEvent::Sound {
                    name: p.name,
                    position,
                    volume: p.volume,
                    pitch,
                })?;
            }
            ClientboundPacket::WorldEffect(p) => self.emit(ServerEvent::WorldEffect {
                id: p.id,
                position: [p.position.x, p.position.y, p.position.z],
                data: p.data,
            })?,
            ClientboundPacket::UpdateBlockEntity(p) => self.emit(ServerEvent::BlockEntity {
                position: [p.position.x, p.position.y, p.position.z],
                action: p.action,
                data: p.data,
            })?,
            ClientboundPacket::UpdateSign(p) => self.emit(ServerEvent::SignText {
                position: [p.position.x, p.position.y, p.position.z],
                lines: p.lines,
            })?,
            ClientboundPacket::BlockAction(p) => self.emit(ServerEvent::BlockAction {
                position: [p.position.x, p.position.y, p.position.z],
                byte1: p.byte1,
                byte2: p.byte2,
                block: p.block,
            })?,
            ClientboundPacket::ScoreboardObjective(p) => self.emit(ServerEvent::Objective {
                name: p.name,
                mode: p.mode,
            })?,
            ClientboundPacket::UpdateScore(p) => self.emit(ServerEvent::Score {
                owner: p.owner,
                objective: p.objective,
                value: p.value,
            })?,
            ClientboundPacket::DisplayScoreboard(p) => {
                self.emit(ServerEvent::DisplayObjective {
                    slot: p.slot,
                    objective: p.objective,
                })?;
            }
            ClientboundPacket::Teams(p) => self.emit(ServerEvent::Team {
                name: p.name,
                action: p.action,
            })?,
            ClientboundPacket::PlayerListHeaderFooter(p) => {
                self.emit(ServerEvent::TabHeaderFooter {
                    header: p.header,
                    footer: p.footer,
                })?;
            }
            ClientboundPacket::ResourcePackSend(p) => self.emit(ServerEvent::ResourcePack(p))?,
            ClientboundPacket::TabComplete(p) => self.emit(ServerEvent::TabComplete(p.matches))?,
            ClientboundPacket::Title(p) => self.emit(ServerEvent::Title(p.action))?,
            ClientboundPacket::Statistics(p) => self.emit(ServerEvent::Statistics(p.entries))?,
            ClientboundPacket::Unknown(_) => {
                self.shared.skipped.fetch_add(1, Ordering::Relaxed);
            }
        }
        Ok(None)
    }
}

fn spawned_mob_kind(kind: u8) -> EntityKind {
    if kind == MOB_ARMOR_STAND {
        EntityKind::Object {
            kind: OBJECT_ARMOR_STAND,
            data: 0,
        }
    } else {
        EntityKind::Mob { kind }
    }
}

pub fn brand_message() -> Result<serverbound::PluginMessage> {
    let mut data = Vec::new();
    write_string(&mut data, BRAND, 255)?;
    Ok(serverbound::PluginMessage {
        channel: BRAND_CHANNEL.to_owned(),
        data,
    })
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use mako_world::Section;

    use super::*;
    use crate::codec::{Position, read_string};
    use crate::play::clientbound as cb;
    use crate::play::players::{Animation, EntityMetadata, EntityStatus, PlayerListItem};

    const WAIT: Duration = Duration::from_secs(5);

    #[test]
    fn a_recording_started_mid_session_begins_with_the_world_start() {
        let mut start = WorldStart::default();
        start.note(&[0x07, 1]);
        start.note(&[0x01, 9]);
        start.note(&[0x21, 5]);
        start.note(&[0x07, 2]);
        let path = std::env::temp_dir()
            .join(format!("mako-world-start-{}", std::process::id()))
            .join("a.makorec");
        let recorder = Recorder::create(&path).unwrap();
        start.replay_into(&recorder);
        recorder.record(&[0x21, 6]);
        drop(recorder);
        let file = std::fs::File::open(&path).unwrap();
        let mut reader = crate::recording::RecordingReader::new(file).unwrap();
        let mut payloads = Vec::new();
        while let Some(record) = reader.next_record().unwrap() {
            payloads.push(record.payload);
        }
        assert_eq!(payloads, [vec![0x01, 9], vec![0x07, 2], vec![0x21, 6]]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn armor_stands_spawned_as_mobs_become_armor_stand_objects() {
        assert_eq!(
            spawned_mob_kind(MOB_ARMOR_STAND),
            EntityKind::Object {
                kind: OBJECT_ARMOR_STAND,
                data: 0
            }
        );
        assert_eq!(spawned_mob_kind(53), EntityKind::Mob { kind: 53 });
    }

    #[test]
    fn a_socket_timeout_reads_as_timed_out() {
        let timeout = Error::Io(std::io::Error::from(std::io::ErrorKind::TimedOut));
        assert_eq!(error_reason(&timeout), "Timed out");
        let reset = Error::Io(std::io::Error::from(std::io::ErrorKind::ConnectionReset));
        assert!(error_reason(&reset).starts_with("io error"));
    }

    struct ServerSide {
        stream: CipherWriter<TcpStream>,
        reader: CipherReader<BufReader<TcpStream>>,
        codec: FrameCodec,
    }

    impl ServerSide {
        fn accept(listener: &TcpListener) -> Self {
            let (stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(WAIT)).unwrap();
            let reader = CipherReader::new(BufReader::new(stream.try_clone().unwrap()));
            Self {
                stream: CipherWriter::new(stream),
                reader,
                codec: FrameCodec::new(),
            }
        }

        fn read(&mut self) -> Vec<u8> {
            self.codec.read_frame(&mut self.reader).unwrap()
        }

        fn expect_silence(&mut self) {
            std::thread::sleep(Duration::from_millis(200));
            self.stream.get_ref().set_nonblocking(true).unwrap();
            let read = self.codec.read_frame(&mut self.reader);
            self.stream.get_ref().set_nonblocking(false).unwrap();
            assert!(read.is_err());
        }

        fn send<P: Packet>(&mut self, packet: &P) {
            self.codec
                .write_frame(&mut self.stream, &packet.encode().unwrap())
                .unwrap();
        }

        fn send_raw(&mut self, frame: &[u8]) {
            self.codec.write_frame(&mut self.stream, frame).unwrap();
        }

        fn finish(&mut self) {
            let _ = self.stream.get_ref().shutdown(Shutdown::Write);
            let mut sink = Vec::new();
            let _ = std::io::Read::read_to_end(&mut self.reader, &mut sink);
        }

        fn login(&mut self) {
            let handshake = Handshake::decode(&self.read()).unwrap();
            assert_eq!(handshake.protocol_version, 47);
            assert_eq!(handshake.next_state, NextState::Login);
            let start = LoginStart::decode(&self.read()).unwrap();
            assert_eq!(start.name, "Tester");
        }

        fn login_with_compression(&mut self) {
            self.login();
            self.login_compressed_success();
        }

        fn login_compressed_success(&mut self) {
            self.send(&LoginSetCompression { threshold: 256 });
            self.codec.set_compression(256);
            self.send(&LoginSuccess {
                uuid: "11111111-2222-3333-4444-555555555555".into(),
                name: "Tester".into(),
            });
        }
    }

    fn listener() -> (TcpListener, u16) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        (listener, port)
    }

    fn terrain_column(seed: u16) -> Column {
        let mut column = Column::empty();
        for index in [0usize, 4, 15] {
            let mut section = Section::empty();
            for y in 0..16 {
                for z in 0..16 {
                    for x in 0..16 {
                        let id = (x as u16 + y as u16 * 3 + z as u16 * 5 + seed) % 150 + 1;
                        section.set(x, y, z, BlockState::new(id, (x % 16) as u8));
                    }
                }
            }
            column.sections[index] = Some(section);
        }
        column
    }

    fn expect_event(conn: &Connection) -> ServerEvent {
        conn.recv_timeout(WAIT).unwrap()
    }

    fn expect_chat(conn: &Connection, text: &str) {
        let ServerEvent::Chat(message, _) = expect_event(conn) else {
            panic!("expected Chat");
        };
        assert_eq!(message, text);
    }

    fn client_settings(view_distance: i8) -> ClientSettings {
        ClientSettingsConfig {
            view_distance,
            ..ClientSettingsConfig::default()
        }
        .into()
    }

    fn join_game() -> cb::JoinGame {
        cb::JoinGame {
            entity_id: 1,
            gamemode: 0,
            dimension: 0,
            difficulty: 0,
            max_players: 10,
            level_type: "default".into(),
            reduced_debug_info: false,
        }
    }

    #[test]
    fn join_sends_settings_then_the_vanilla_brand_and_nothing_else() {
        let (listener, port) = listener();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login_with_compression();
            s.send(&cb::JoinGame {
                entity_id: 1,
                gamemode: 0,
                dimension: 0,
                difficulty: 1,
                max_players: 20,
                level_type: "default".into(),
                reduced_debug_info: false,
            });
            let settings = s.read();
            let brand = s.read();
            s.finish();
            (settings, brand)
        });
        let conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        assert!(matches!(expect_event(&conn), ServerEvent::Joined { .. }));
        let (settings, brand) = server.join().unwrap();
        assert_eq!(settings[0], 0x15);
        assert_eq!(brand, brand_message().unwrap().encode().unwrap());
        let mut expected = vec![0x17, 8];
        expected.extend_from_slice(b"MC|Brand");
        expected.push(7);
        expected.extend_from_slice(b"vanilla");
        assert_eq!(brand, expected);
    }

    #[test]
    fn view_distance_is_sent_on_join_and_after_a_change() {
        let (listener, port) = listener();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login_with_compression();
            s.send(&cb::JoinGame {
                entity_id: 1,
                gamemode: 0,
                dimension: 0,
                difficulty: 1,
                max_players: 20,
                level_type: "default".into(),
                reduced_debug_info: false,
            });
            let first = ClientSettings::decode(&s.read()).unwrap();
            let _brand = s.read();
            let second = ClientSettings::decode(&s.read()).unwrap();
            s.finish();
            (first, second)
        });
        let conn = connect_offline_with(
            "127.0.0.1",
            port,
            "Tester",
            ClientConfig {
                view_distance: 5,
                ..ClientConfig::default()
            },
        )
        .unwrap();
        assert!(matches!(expect_event(&conn), ServerEvent::Joined { .. }));
        conn.set_view_distance(14).unwrap();
        let (first, second) = server.join().unwrap();
        assert_eq!(first, client_settings(5));
        assert_eq!(second, client_settings(14));
    }

    #[test]
    fn player_abilities_are_received_and_sent() {
        let (listener, port) = listener();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login_with_compression();
            s.send(&cb::JoinGame {
                entity_id: 1,
                gamemode: 0,
                dimension: 0,
                difficulty: 1,
                max_players: 20,
                level_type: "default".into(),
                reduced_debug_info: false,
            });
            s.send(&cb::PlayerAbilities {
                flags: cb::ABILITY_INVULNERABLE
                    | cb::ABILITY_ALLOW_FLYING
                    | cb::ABILITY_CREATIVE_MODE,
                fly_speed: 0.1,
                walk_speed: 0.2,
            });
            let _settings = s.read();
            let _brand = s.read();
            let sent = s.read();
            s.finish();
            sent
        });
        let conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        assert!(matches!(expect_event(&conn), ServerEvent::Joined { .. }));
        let ServerEvent::Abilities {
            invulnerable,
            flying,
            allow_flying,
            creative_mode,
            fly_speed,
            walk_speed,
        } = expect_event(&conn)
        else {
            panic!("expected Abilities");
        };
        assert!(invulnerable && !flying && allow_flying && creative_mode);
        assert_eq!((fly_speed, walk_speed), (0.1, 0.2));
        conn.send(ClientPacket::PlayerAbilities(
            serverbound::PlayerAbilities {
                flags: cb::ABILITY_FLYING | cb::ABILITY_ALLOW_FLYING | cb::ABILITY_CREATIVE_MODE,
                fly_speed: 0.1,
                walk_speed: 0.2,
            },
        ))
        .unwrap();
        assert_eq!(
            server.join().unwrap(),
            vec![0x13, 0x0e, 0x3d, 0xcc, 0xcc, 0xcd, 0x3e, 0x4c, 0xcc, 0xcd]
        );
    }

    #[test]
    fn transactions_and_teleports_are_left_to_the_main_thread_in_arrival_order() {
        let (listener, port) = listener();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login_with_compression();
            s.send(&join_game());
            let transaction = |action, accepted| cb::ConfirmTransaction {
                window_id: 0,
                action,
                accepted,
            };
            s.send(&transaction(0, false));
            s.send(&cb::PlayerPositionAndLook {
                x: 0.5,
                y: 64.0,
                z: 0.5,
                yaw: 90.0,
                pitch: 0.0,
                flags: 0,
            });
            s.send(&cb::ConfirmTransaction {
                window_id: 3,
                action: 7,
                accepted: false,
            });
            let sent: Vec<Vec<u8>> = (0..2).map(|_| s.read()).collect();
            s.expect_silence();
            s.finish();
            sent
        });
        let conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        let mut events = Vec::new();
        while events.len() < 4 {
            match conn.recv_timeout(WAIT).unwrap() {
                ServerEvent::Joined { .. } => events.push("joined".to_string()),
                ServerEvent::Transaction {
                    window_id, action, ..
                } => events.push(format!("transaction {window_id} {action}")),
                ServerEvent::PositionAndLook { yaw, .. } => events.push(format!("teleport {yaw}")),
                _ => {}
            }
        }
        let sent = server.join().unwrap();
        drop(conn);
        assert_eq!(sent[0][0], 0x15);
        assert_eq!(sent[1][0], 0x17);
        assert_eq!(
            events,
            [
                "joined",
                "transaction 0 0",
                "teleport 90",
                "transaction 3 7"
            ]
        );
    }

    #[test]
    fn client_settings_configured_before_join_are_sent_once() {
        let (listener, port) = listener();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login_with_compression();
            s.send(&cb::ChatMessage {
                json: "configure".into(),
                position: 0,
            });
            s.expect_silence();
            s.send(&join_game());
            let settings = ClientSettings::decode(&s.read()).unwrap();
            let _brand = s.read();
            s.finish();
            settings
        });
        let conn = connect_offline_with(
            "127.0.0.1",
            port,
            "Tester",
            ClientConfig {
                view_distance: 5,
                ..ClientConfig::default()
            },
        )
        .unwrap();
        expect_chat(&conn, "configure");
        conn.set_view_distance(9).unwrap();
        conn.set_client_settings(ClientSettingsConfig {
            locale: "cs_CZ".into(),
            view_distance: 12,
            chat_mode: 1,
            chat_colors: false,
            skin_parts: 0x05,
        })
        .unwrap();
        assert!(matches!(expect_event(&conn), ServerEvent::Joined { .. }));
        assert_eq!(
            server.join().unwrap(),
            ClientSettings {
                locale: "cs_CZ".into(),
                view_distance: 12,
                chat_mode: 1,
                chat_colors: false,
                skin_parts: 0x05,
            }
        );
    }

    #[test]
    fn client_settings_resend_only_on_change() {
        let (listener, port) = listener();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login_with_compression();
            s.send(&join_game());
            let first = ClientSettings::decode(&s.read()).unwrap();
            let _brand = s.read();
            s.expect_silence();
            s.send(&cb::ChatMessage {
                json: "step1".into(),
                position: 0,
            });
            let second = ClientSettings::decode(&s.read()).unwrap();
            s.expect_silence();
            s.send(&cb::ChatMessage {
                json: "step2".into(),
                position: 0,
            });
            let third = ClientSettings::decode(&s.read()).unwrap();
            s.expect_silence();
            s.send(&cb::ChatMessage {
                json: "step3".into(),
                position: 0,
            });
            s.finish();
            (first, second, third)
        });
        let conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        assert!(matches!(expect_event(&conn), ServerEvent::Joined { .. }));
        conn.set_client_settings(ClientSettingsConfig::default())
            .unwrap();
        expect_chat(&conn, "step1");
        conn.set_client_settings(ClientSettingsConfig {
            chat_colors: false,
            ..ClientSettingsConfig::default()
        })
        .unwrap();
        conn.set_view_distance(8).unwrap();
        expect_chat(&conn, "step2");
        conn.set_view_distance(14).unwrap();
        conn.set_client_settings(ClientSettingsConfig {
            view_distance: 14,
            chat_colors: false,
            ..ClientSettingsConfig::default()
        })
        .unwrap();
        expect_chat(&conn, "step3");
        let (first, second, third) = server.join().unwrap();
        assert_eq!(first, client_settings(8));
        assert_eq!(
            second,
            ClientSettings {
                chat_colors: false,
                ..client_settings(8)
            }
        );
        assert_eq!(
            third,
            ClientSettings {
                view_distance: 14,
                chat_colors: false,
                ..client_settings(8)
            }
        );
    }

    #[test]
    fn client_settings_are_sanitized_before_sending() {
        let (listener, port) = listener();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login_with_compression();
            s.send(&join_game());
            let _first = ClientSettings::decode(&s.read()).unwrap();
            let _brand = s.read();
            let second = ClientSettings::decode(&s.read()).unwrap();
            s.finish();
            second
        });
        let conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        assert!(matches!(expect_event(&conn), ServerEvent::Joined { .. }));
        conn.set_client_settings(ClientSettingsConfig {
            locale: "cs_CZ_with_a_long_suffix".into(),
            view_distance: 12,
            chat_mode: 9,
            chat_colors: false,
            skin_parts: 0xff,
        })
        .unwrap();
        assert_eq!(
            server.join().unwrap(),
            ClientSettings {
                locale: "cs_CZ_w".into(),
                view_distance: 12,
                chat_mode: 2,
                chat_colors: false,
                skin_parts: 0x7f,
            }
        );
    }

    #[test]
    fn locale_truncation_counts_utf16_units() {
        assert_eq!(truncate_locale("en_US"), "en_US");
        assert_eq!(truncate_locale("cs_CZ_with_a_long_suffix"), "cs_CZ_w");
        assert_eq!(truncate_locale("aaaaa\u{1F4A1}"), "aaaaa\u{1F4A1}");
        assert_eq!(truncate_locale("aaaaaa\u{1F4A1}b"), "aaaaaa");
    }

    #[test]
    fn full_session_against_fake_server() {
        let (listener, port) = listener();
        let chunk_column = terrain_column(1);
        let bulk_a = terrain_column(2);
        let bulk_b = terrain_column(3);

        let server = std::thread::spawn({
            let chunk_column = chunk_column.clone();
            let bulk_a = bulk_a.clone();
            let bulk_b = bulk_b.clone();
            move || {
                let mut s = ServerSide::accept(&listener);
                s.login_with_compression();
                s.send(&cb::JoinGame {
                    entity_id: 42,
                    gamemode: 0,
                    dimension: 0,
                    difficulty: 2,
                    max_players: 20,
                    level_type: "default".into(),
                    reduced_debug_info: false,
                });
                s.send(&cb::KeepAlive { id: 123_456 });
                s.send(&cb::ChunkData::from_column(
                    ColumnPos { x: 2, z: -3 },
                    &chunk_column,
                    true,
                    true,
                ));
                s.send(
                    &cb::MapChunkBulk::from_columns(
                        true,
                        &[
                            (ColumnPos { x: -1, z: 0 }, bulk_a),
                            (ColumnPos { x: -1, z: 1 }, bulk_b),
                        ],
                    )
                    .unwrap(),
                );
                s.codec
                    .write_frame(&mut s.stream, &[0x4a, 9, 9, 9])
                    .unwrap();
                s.send(&cb::BlockChange {
                    position: Position {
                        x: -17,
                        y: 70,
                        z: 33,
                    },
                    state: BlockState::new(41, 0),
                });
                s.send(&cb::MultiBlockChange {
                    chunk_x: -2,
                    chunk_z: 5,
                    records: vec![cb::BlockRecord {
                        x: 3,
                        y: 12,
                        z: 9,
                        state: BlockState::new(7, 1),
                    }],
                });
                s.send(&cb::ChunkData {
                    x: 2,
                    z: -3,
                    ground_up: true,
                    mask: 0,
                    data: Vec::new(),
                });
                s.send(&cb::PlayerPositionAndLook {
                    x: 1.5,
                    y: 70.0,
                    z: -8.0,
                    yaw: 45.0,
                    pitch: 10.0,
                    flags: cb::REL_X | cb::REL_PITCH,
                });

                let mut received = Vec::new();
                for _ in 0..5 {
                    received.push(s.read());
                }
                s.send(&cb::Disconnect {
                    reason: "{\"text\":\"done\"}".into(),
                });
                s.finish();
                received
            }
        });

        let conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        assert_eq!(conn.username(), "Tester");
        assert_eq!(conn.uuid(), "11111111-2222-3333-4444-555555555555");

        let ServerEvent::Joined {
            entity_id,
            dimension,
            max_players,
            level_type,
            ..
        } = expect_event(&conn)
        else {
            panic!("expected Joined");
        };
        assert_eq!((entity_id, dimension, max_players), (42, 0, 20));
        assert_eq!(level_type, "default");

        let ServerEvent::ChunkLoaded(pos, column) = expect_event(&conn) else {
            panic!("expected ChunkLoaded");
        };
        assert_eq!(pos, ColumnPos { x: 2, z: -3 });
        for (index, x, y, z) in [(0, 0, 0, 0), (4, 15, 15, 15), (15, 7, 8, 9), (4, 0, 15, 0)] {
            assert_eq!(
                column.sections[index].as_ref().unwrap().get(x, y, z),
                chunk_column.sections[index].as_ref().unwrap().get(x, y, z)
            );
        }
        assert!(column.sections[1].is_none());

        for (expected_pos, expected) in [
            (ColumnPos { x: -1, z: 0 }, &bulk_a),
            (ColumnPos { x: -1, z: 1 }, &bulk_b),
        ] {
            let ServerEvent::ChunkLoaded(pos, column) = expect_event(&conn) else {
                panic!("expected bulk ChunkLoaded");
            };
            assert_eq!(pos, expected_pos);
            assert_eq!(
                column.sections[15].as_ref().unwrap().get(3, 4, 5),
                expected.sections[15].as_ref().unwrap().get(3, 4, 5)
            );
        }

        let ServerEvent::BlockChanged { x, y, z, state } = expect_event(&conn) else {
            panic!("expected BlockChanged");
        };
        assert_eq!((x, y, z, state), (-17, 70, 33, BlockState::new(41, 0)));

        let ServerEvent::BlockChanged { x, y, z, state } = expect_event(&conn) else {
            panic!("expected multi BlockChanged");
        };
        assert_eq!((x, y, z, state), (-29, 12, 89, BlockState::new(7, 1)));

        let ServerEvent::ChunkUnloaded(pos) = expect_event(&conn) else {
            panic!("expected ChunkUnloaded");
        };
        assert_eq!(pos, ColumnPos { x: 2, z: -3 });

        let ServerEvent::PositionAndLook {
            x,
            y,
            z,
            yaw,
            pitch,
            flags,
        } = expect_event(&conn)
        else {
            panic!("expected PositionAndLook");
        };
        assert_eq!((x, y, z, yaw, pitch), (1.5, 70.0, -8.0, 45.0, 10.0));
        assert_eq!(flags, 0x11);
        assert_eq!(conn.skipped_packets(), 1);

        conn.send(ClientPacket::Chat(serverbound::Chat {
            message: "hello".into(),
        }))
        .unwrap();
        conn.send(ClientPacket::TabComplete(serverbound::TabComplete {
            text: "/give Not".into(),
            looked_at_block: Some(Position { x: 1, y: 64, z: -2 }),
        }))
        .unwrap();

        let ServerEvent::Disconnected(reason) = expect_event(&conn) else {
            panic!("expected Disconnected");
        };
        assert_eq!(reason, "{\"text\":\"done\"}");

        let received = server.join().unwrap();
        let brand = serverbound::PluginMessage::decode(&received[1]).unwrap();
        assert_eq!(brand.channel, "MC|Brand");
        assert_eq!(read_string(&mut &brand.data[..], 255).unwrap(), BRAND);
        let settings = ClientSettings::decode(&received[0]).unwrap();
        assert_eq!(
            settings,
            ClientSettings {
                locale: "en_US".into(),
                view_distance: 8,
                chat_mode: 0,
                chat_colors: true,
                skin_parts: 0x7f,
            }
        );
        assert_eq!(
            serverbound::KeepAlive::decode(&received[2]).unwrap().id,
            123_456
        );
        assert_eq!(
            serverbound::Chat::decode(&received[3]).unwrap().message,
            "hello"
        );
        assert_eq!(
            serverbound::TabComplete::decode(&received[4]).unwrap(),
            serverbound::TabComplete {
                text: "/give Not".into(),
                looked_at_block: Some(Position { x: 1, y: 64, z: -2 }),
            }
        );
    }

    #[test]
    fn teleports_reach_the_main_thread_unresolved() {
        let (listener, port) = listener();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login_with_compression();
            s.send(&join_game());
            s.read();
            s.read();
            s.send(&cb::PlayerPositionAndLook {
                x: 0.5,
                y: 1.0,
                z: -0.5,
                yaw: 10.0,
                pitch: 0.0,
                flags: cb::REL_X | cb::REL_Y | cb::REL_Z | cb::REL_YAW,
            });
            s.expect_silence();
            s.send(&cb::Disconnect { reason: "x".into() });
            s.finish();
        });

        let conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        assert!(matches!(expect_event(&conn), ServerEvent::Joined { .. }));
        let ServerEvent::PositionAndLook {
            x,
            y,
            z,
            yaw,
            flags,
            ..
        } = expect_event(&conn)
        else {
            panic!("expected PositionAndLook");
        };
        assert_eq!((x, y, z, yaw), (0.5, 1.0, -0.5, 10.0));
        assert_eq!(flags, cb::REL_X | cb::REL_Y | cb::REL_Z | cb::REL_YAW);
        server.join().unwrap();
    }

    #[test]
    fn entity_packets_become_ordered_events() {
        let (listener, port) = listener();
        let pos = FixedPos {
            x: 32,
            y: 64 * 32,
            z: -32,
        };
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login_with_compression();
            s.send(&cb::JoinGame {
                entity_id: 1,
                gamemode: 0,
                dimension: 0,
                difficulty: 0,
                max_players: 10,
                level_type: "default".into(),
                reduced_debug_info: false,
            });
            s.send(&PlayerListItem {
                update: PlayerListUpdate::Add(vec![mako_world::PlayerInfo {
                    uuid: 7,
                    name: "Other".into(),
                    properties: Vec::new(),
                    gamemode: 0,
                    ping: 20,
                    display_name: None,
                    textures: None,
                }]),
            });
            s.send(&cb::SpawnPlayer {
                entity_id: 2,
                uuid: 7,
                pos,
                yaw: 64,
                pitch: 0,
                current_item: 0,
                metadata: vec![0x00, 0x02, 0x7f],
            });
            s.send(&EntityMetadata {
                entity_id: 2,
                metadata: vec![0x00, 0x00, 0x7f],
            });
            s.send(&EntityMetadata {
                entity_id: 2,
                metadata: vec![0xaa, 0x7f],
            });
            s.send(&Animation {
                entity_id: 2,
                animation: 0,
            });
            s.send(&EntityStatus {
                entity_id: 2,
                status: 2,
            });
            s.send(&cb::EntityEquipment {
                entity_id: 2,
                slot: 4,
                item: Some(ItemStack::new(310, 1, 0)),
            });
            s.send(&cb::EntityLookAndRelativeMove {
                entity_id: 2,
                delta: [1, 0, -1],
                yaw: 32,
                pitch: 16,
                on_ground: true,
            });
            s.send(&cb::EntityVelocity {
                entity_id: 1,
                velocity: [3200, 2880, 0],
            });
            s.send(&cb::Explosion {
                x: 0.5,
                y: 64.5,
                z: 0.5,
                radius: 2.0,
                records: vec![[0, -1, 0]],
                player_motion: [0.25, 0.0, 0.0],
            });
            s.send(&cb::DestroyEntities {
                entity_ids: vec![2],
            });
            s.send(&cb::Disconnect { reason: "x".into() });
            s.finish();
        });

        let conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        assert!(matches!(expect_event(&conn), ServerEvent::Joined { .. }));
        let ServerEvent::PlayerList(PlayerListUpdate::Add(players)) = expect_event(&conn) else {
            panic!("expected PlayerList");
        };
        assert_eq!((players[0].uuid, players[0].name.as_str()), (7, "Other"));
        let ServerEvent::EntitySpawned { id: 2, entity } = expect_event(&conn) else {
            panic!("expected EntitySpawned");
        };
        assert_eq!(entity.kind, EntityKind::Player { uuid: 7 });
        assert_eq!((entity.pos, entity.yaw), (pos, 64));
        assert!(entity.is_sneaking());
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::EntityMeta { id: 2, .. }
        ));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::EntityFlags { id: 2, flags: 0 }
        ));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::EntityMeta { id: 2, .. }
        ));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::EntityAnimation {
                id: 2,
                animation: 0
            }
        ));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::EntityStatus { id: 2, status: 2 }
        ));
        let ServerEvent::EntityEquipment {
            id: 2,
            slot: 4,
            item: Some(helmet),
        } = expect_event(&conn)
        else {
            panic!("expected EntityEquipment");
        };
        assert_eq!(helmet.item, 310);
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::EntityMoved {
                id: 2,
                delta: [1, 0, -1],
                on_ground: true
            }
        ));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::EntityLooked {
                id: 2,
                yaw: 32,
                pitch: 16,
                on_ground: true
            }
        ));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::EntityVelocity {
                id: 1,
                velocity: [3200, 2880, 0]
            }
        ));
        let ServerEvent::Explosion {
            center,
            radius,
            blocks,
            player_motion,
        } = expect_event(&conn)
        else {
            panic!("expected Explosion");
        };
        assert_eq!(center, [0.5, 64.5, 0.5]);
        assert_eq!(radius, 2.0);
        assert_eq!(blocks, vec![(0, 63, 0)]);
        assert_eq!(player_motion, [0.25, 0.0, 0.0]);
        let ServerEvent::EntitiesDestroyed(ids) = expect_event(&conn) else {
            panic!("expected EntitiesDestroyed");
        };
        assert_eq!(ids, vec![2]);
        assert!(matches!(expect_event(&conn), ServerEvent::Disconnected(_)));
        server.join().unwrap();
    }

    #[test]
    fn lightning_and_weather_packets_become_events() {
        let (listener, port) = listener();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login_with_compression();
            s.send(&cb::ChangeGameState {
                reason: 7,
                value: 0.5,
            });
            s.send(&cb::SpawnGlobalEntity {
                entity_id: 9,
                kind: 2,
                pos: FixedPos { x: 0, y: 0, z: 0 },
            });
            s.send(&cb::SpawnGlobalEntity {
                entity_id: 10,
                kind: 1,
                pos: FixedPos {
                    x: 64,
                    y: 70 * 32,
                    z: -32,
                },
            });
            s.send(&cb::Disconnect { reason: "x".into() });
            s.finish();
        });

        let conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::GameState {
                reason: 7,
                value: 0.5
            }
        ));
        let ServerEvent::LightningSpawned { id: 10, pos } = expect_event(&conn) else {
            panic!("expected LightningSpawned");
        };
        assert_eq!(pos.to_blocks(), (2.0, 70.0, -1.0));
        assert!(matches!(expect_event(&conn), ServerEvent::Disconnected(_)));
        server.join().unwrap();
    }

    #[test]
    fn hand_encoded_lobby_packets_become_holograms_giants_and_map_walls() {
        let (listener, port) = listener();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login_with_compression();
            let stand = [
                0x0e, 21, 78, 0, 0, 0, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ];
            s.send_raw(&stand);
            s.send_raw(&[
                0x1c, 21, 0x00, 0x20, 0x82, 5, b'L', b'o', b'b', b'b', b'y', 0x03, 1, 0x0a, 0x11,
                0x7f,
            ]);
            s.send_raw(&[
                0x0f, 22, 53, 0, 0, 0, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x00,
                0x20, 0x7f,
            ]);
            s.send_raw(&[0x04, 22, 0, 0, 0x01, 0x0b, 1, 0, 0, 0x00]);
            s.send_raw(&[
                0x0e, 23, 71, 0, 0, 0, 32, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0,
                0,
            ]);
            s.send_raw(&[0x1c, 23, 0xa8, 0x01, 0x66, 1, 0, 7, 0x00, 0x09, 0, 0x7f]);
            let mut full = vec![
                0x34, 7, 0, 1, 0x12, 4, 0xfc, 128, 128, 0, 0, 0x80, 0x80, 0x01,
            ];
            full.extend(std::iter::repeat_n(30u8, 128 * 128));
            s.send_raw(&full);
            s.send_raw(&[0x34, 7, 0, 0, 2, 1, 5, 3, 2, 34, 35]);
            s.finish();
        });

        let conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        let mut entities = mako_world::Entities::default();
        let mut maps = Vec::new();
        loop {
            match expect_event(&conn) {
                ServerEvent::EntitySpawned { id, entity } => {
                    entities.spawn(id, *entity);
                }
                ServerEvent::EntityFlags { id, flags } => entities.set_flags(id, flags),
                ServerEvent::EntityMeta { id, entries } => {
                    for (index, value) in entries {
                        entities.apply_meta(id, index, value);
                    }
                }
                ServerEvent::EntityEquipment { id, slot, item } => {
                    entities.set_equipment(
                        id,
                        slot,
                        item.as_ref().map(mako_world::Worn::from_stack),
                    );
                }
                ServerEvent::Map(map) => maps.push(map),
                ServerEvent::Disconnected(_) => break,
                _ => {}
            }
        }
        server.join().unwrap();

        let stand = entities.get(21).unwrap();
        assert_eq!(
            stand.kind,
            EntityKind::Object {
                kind: mako_world::OBJECT_ARMOR_STAND,
                data: 0
            }
        );
        assert!(stand.is_invisible());
        assert_eq!(entities.custom_name(21), Some("Lobby"));
        assert_eq!(stand.meta_int(3), 1);
        assert_eq!(stand.meta_int(10), 0x11);

        let giant = entities.get(22).unwrap();
        assert_eq!(giant.kind, EntityKind::Mob { kind: 53 });
        assert!(giant.is_invisible());
        assert_eq!(giant.equipment[0].as_ref().map(|worn| worn.item), Some(267));

        let frame = entities.get(23).unwrap();
        assert_eq!(
            frame.kind,
            EntityKind::Object {
                kind: mako_world::OBJECT_ITEM_FRAME,
                data: 2
            }
        );
        let held = frame.equipment[0].as_ref().unwrap();
        assert_eq!((held.item, held.damage), (358, 7));

        assert_eq!(maps.len(), 2);
        let first = maps[0].patch.as_ref().unwrap();
        assert_eq!(
            (first.columns, first.rows, first.data.len()),
            (128, 128, 16384)
        );
        assert_eq!((maps[0].icons[0].x, maps[0].icons[0].z), (4, -4));
        let second = maps[1].patch.as_ref().unwrap();
        assert_eq!(
            (second.columns, second.rows, second.x, second.z),
            (2, 1, 5, 3)
        );
        assert_eq!(second.data, vec![34, 35]);
    }

    #[test]
    fn server_ui_packets_become_events() {
        use crate::play::server_ui as ui;
        let (listener, port) = listener();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login_with_compression();
            s.send(&cb::ChatMessage {
                json: "{\"text\":\"bar\"}".into(),
                position: 2,
            });
            s.send(&cb::ChatMessage {
                json: "{\"text\":\"system\"}".into(),
                position: 1,
            });
            s.send(&ui::ScoreboardObjective {
                name: "side".into(),
                mode: ObjectiveMode::Remove,
            });
            s.send(&ui::UpdateScore {
                owner: "a".into(),
                objective: "side".into(),
                value: Some(-3),
            });
            s.send(&ui::DisplayScoreboard {
                slot: 1,
                objective: "side".into(),
            });
            s.send(&ui::Teams {
                name: "t".into(),
                action: TeamAction::Remove,
            });
            s.send(&ui::PlayerListHeaderFooter {
                header: "h".into(),
                footer: "f".into(),
            });
            s.send(&cb::TabComplete {
                matches: vec!["/gamemode".into(), "/give".into()],
            });
            s.send(&ui::Title {
                action: TitleAction::Reset,
            });
            let mut metadata = vec![0x66];
            metadata.extend_from_slice(&75.0f32.to_be_bytes());
            metadata.push(0x7f);
            s.send(&cb::SpawnMob {
                entity_id: 9,
                kind: 64,
                pos: FixedPos { x: 0, y: 0, z: 0 },
                yaw: 0,
                pitch: 0,
                head_yaw: 0,
                velocity: [0; 3],
                metadata: metadata.clone(),
            });
            s.send(&cb::SpawnMob {
                entity_id: 10,
                kind: 54,
                pos: FixedPos { x: 0, y: 0, z: 0 },
                yaw: 0,
                pitch: 0,
                head_yaw: 0,
                velocity: [0; 3],
                metadata: metadata.clone(),
            });
            s.send(&EntityMetadata {
                entity_id: 10,
                metadata: metadata.clone(),
            });
            let mut named = vec![0x82, 2, b'H', b'i'];
            named.push(0x7f);
            s.send(&EntityMetadata {
                entity_id: 9,
                metadata: named,
            });
            s.finish();
        });

        let conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        let ServerEvent::ActionBar(bar) = expect_event(&conn) else {
            panic!("expected ActionBar");
        };
        assert_eq!(bar, "{\"text\":\"bar\"}");
        let ServerEvent::Chat(system, position) = expect_event(&conn) else {
            panic!("expected Chat");
        };
        assert_eq!(system, "{\"text\":\"system\"}");
        assert_eq!(position, 1);
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::Objective {
                mode: ObjectiveMode::Remove,
                ..
            }
        ));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::Score {
                value: Some(-3),
                ..
            }
        ));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::DisplayObjective { slot: 1, .. }
        ));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::Team {
                action: TeamAction::Remove,
                ..
            }
        ));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::TabHeaderFooter { .. }
        ));
        let ServerEvent::TabComplete(matches) = expect_event(&conn) else {
            panic!("expected TabComplete");
        };
        assert_eq!(matches, vec!["/gamemode", "/give"]);
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::Title(TitleAction::Reset)
        ));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::EntitySpawned { id: 9, .. }
        ));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::EntityMeta { id: 9, .. }
        ));
        let ServerEvent::BossData { id, name, health } = expect_event(&conn) else {
            panic!("expected BossData");
        };
        assert_eq!((id, name, health), (9, None, Some(75.0)));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::EntitySpawned { id: 10, .. }
        ));
        for _ in 0..2 {
            assert!(matches!(
                expect_event(&conn),
                ServerEvent::EntityMeta { id: 10, .. }
            ));
        }
        let ServerEvent::BossData { id, name, health } = expect_event(&conn) else {
            panic!("expected BossData");
        };
        assert_eq!((id, name.as_deref(), health), (9, Some("Hi"), None));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::EntityMeta { id: 9, .. }
        ));
        assert!(matches!(expect_event(&conn), ServerEvent::Disconnected(_)));
        server.join().unwrap();
    }

    #[test]
    fn spawned_objects_keep_their_velocity() {
        let (listener, port) = listener();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login_with_compression();
            s.send(&cb::SpawnObject {
                entity_id: 20,
                kind: 60,
                pos: FixedPos {
                    x: 32,
                    y: 2080,
                    z: -16,
                },
                pitch: -10,
                yaw: 64,
                data: 8,
                velocity: Some([12000, 1600, -400]),
            });
            s.send(&cb::SpawnObject {
                entity_id: 21,
                kind: 61,
                pos: FixedPos {
                    x: 0,
                    y: 2080,
                    z: 0,
                },
                pitch: 0,
                yaw: 0,
                data: 0,
                velocity: None,
            });
            s.send(&cb::EntityVelocity {
                entity_id: 21,
                velocity: [4000, 800, 0],
            });
            s.finish();
        });

        let conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        let ServerEvent::EntitySpawned { id: 20, entity } = expect_event(&conn) else {
            panic!("expected the arrow");
        };
        assert_eq!(entity.kind, EntityKind::Object { kind: 60, data: 8 });
        assert_eq!(entity.velocity, [12000, 1600, -400]);
        assert_eq!((entity.yaw, entity.pitch), (64, -10));
        let ServerEvent::EntitySpawned { id: 21, entity } = expect_event(&conn) else {
            panic!("expected the snowball");
        };
        assert_eq!(entity.velocity, [0; 3]);
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::EntityVelocity {
                id: 21,
                velocity: [4000, 800, 0]
            }
        ));
        assert!(matches!(expect_event(&conn), ServerEvent::Disconnected(_)));
        server.join().unwrap();
    }

    #[test]
    fn nether_chunk_has_no_sky_light() {
        let (listener, port) = listener();
        let column = terrain_column(9);
        let server = std::thread::spawn({
            let column = column.clone();
            move || {
                let mut s = ServerSide::accept(&listener);
                s.login_with_compression();
                s.send(&cb::JoinGame {
                    entity_id: 1,
                    gamemode: 0,
                    dimension: -1,
                    difficulty: 0,
                    max_players: 10,
                    level_type: "default".into(),
                    reduced_debug_info: false,
                });
                s.send(&cb::ChunkData::from_column(
                    ColumnPos { x: 0, z: 0 },
                    &column,
                    true,
                    false,
                ));
                s.send(&cb::ChunkData::from_column(
                    ColumnPos { x: 1, z: 0 },
                    &column,
                    true,
                    true,
                ));
                s.finish();
            }
        });

        let conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        assert!(matches!(expect_event(&conn), ServerEvent::Joined { .. }));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::ChunkLoaded(ColumnPos { x: 0, z: 0 }, _)
        ));
        let ServerEvent::Disconnected(reason) = expect_event(&conn) else {
            panic!("sky light data in the nether must be rejected");
        };
        assert!(reason.contains("trailing"));
        server.join().unwrap();
    }

    #[test]
    fn respawn_switches_chunk_format() {
        let (listener, port) = listener();
        let column = terrain_column(4);
        let server = std::thread::spawn({
            let column = column.clone();
            move || {
                let mut s = ServerSide::accept(&listener);
                s.login_with_compression();
                s.send(&cb::JoinGame {
                    entity_id: 1,
                    gamemode: 0,
                    dimension: -1,
                    difficulty: 0,
                    max_players: 10,
                    level_type: "default".into(),
                    reduced_debug_info: false,
                });
                s.send(&cb::Respawn {
                    dimension: 0,
                    difficulty: 0,
                    gamemode: 0,
                    level_type: "default".into(),
                });
                s.send(&cb::ChunkData::from_column(
                    ColumnPos { x: 2, z: 0 },
                    &column,
                    true,
                    true,
                ));
                s.send(&cb::ChunkData::from_column(
                    ColumnPos { x: 3, z: 0 },
                    &column,
                    false,
                    true,
                ));
                s.send(&cb::Disconnect { reason: "x".into() });
                s.finish();
            }
        });

        let conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        assert!(matches!(expect_event(&conn), ServerEvent::Joined { .. }));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::Respawn { dimension: 0, .. }
        ));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::ChunkLoaded(ColumnPos { x: 2, z: 0 }, _)
        ));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::ChunkUpdated(ColumnPos { x: 3, z: 0 }, _)
        ));
        assert!(matches!(expect_event(&conn), ServerEvent::Disconnected(_)));
        server.join().unwrap();
    }

    #[test]
    fn encryption_request_is_an_error() {
        let (listener, port) = listener();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login();
            s.send(&EncryptionRequest {
                server_id: String::new(),
                public_key: vec![1, 2, 3],
                verify_token: vec![4, 5, 6, 7],
            });
            s.finish();
        });
        let err = connect_offline("127.0.0.1", port, "Tester").err().unwrap();
        assert!(matches!(err, Error::EncryptionRequired));
        server.join().unwrap();
    }

    fn server_key() -> (rsa::PrivateKey, Vec<u8>) {
        use rsa::pkcs8::EncodePublicKey;
        let private = rsa::PrivateKey::new(&mut getrandom::SysRng, 1024).unwrap();
        let der = private.to_public_key().to_public_key_der().unwrap();
        (private, der.as_bytes().to_vec())
    }

    #[test]
    fn online_login_joins_the_session_and_encrypts_both_directions() {
        let (listener, port) = listener();
        let (private, public_key) = server_key();
        let server = std::thread::spawn({
            let public_key = public_key.clone();
            move || {
                let mut s = ServerSide::accept(&listener);
                s.login();
                s.send(&EncryptionRequest {
                    server_id: String::new(),
                    public_key: public_key.clone(),
                    verify_token: vec![4, 5, 6, 7],
                });
                let response = EncryptionResponse::decode(&s.read()).unwrap();
                let secret: [u8; 16] = private
                    .pkcs1v15_decrypt(&response.shared_secret)
                    .unwrap()
                    .try_into()
                    .unwrap();
                assert_eq!(
                    private.pkcs1v15_decrypt(&response.verify_token).unwrap(),
                    [4, 5, 6, 7]
                );
                s.stream.enable(&secret);
                s.reader.enable(&secret);
                s.login_compressed_success();
                s.send(&cb::JoinGame {
                    entity_id: 9,
                    gamemode: 0,
                    dimension: 0,
                    difficulty: 0,
                    max_players: 10,
                    level_type: "default".into(),
                    reduced_debug_info: false,
                });
                s.send(&cb::KeepAlive { id: 77 });
                let _settings = s.read();
                let brand = s.read();
                let keep_alive = serverbound::KeepAlive::decode(&s.read()).unwrap();
                s.send(&cb::Disconnect { reason: "x".into() });
                s.finish();
                (
                    crypto::server_hash("", &secret, &public_key),
                    brand,
                    keep_alive.id,
                )
            }
        });

        let joined = Mutex::new(Vec::new());
        let join = |hash: &str| {
            joined.lock().unwrap().push(hash.to_string());
            Ok(())
        };
        let conn = connect_online("127.0.0.1", port, "Tester", &join).unwrap();
        assert_eq!(conn.uuid(), "11111111-2222-3333-4444-555555555555");
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::Joined { entity_id: 9, .. }
        ));
        assert!(matches!(expect_event(&conn), ServerEvent::Disconnected(_)));
        let (expected_hash, brand, keep_alive) = server.join().unwrap();
        assert_eq!(*joined.lock().unwrap(), [expected_hash]);
        assert_eq!(
            serverbound::PluginMessage::decode(&brand).unwrap().channel,
            "MC|Brand"
        );
        assert_eq!(keep_alive, 77);
    }

    #[test]
    fn failed_session_join_stops_the_login() {
        let (listener, port) = listener();
        let (_, public_key) = server_key();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login();
            s.send(&EncryptionRequest {
                server_id: "abc".into(),
                public_key,
                verify_token: vec![1],
            });
            let mut rest = Vec::new();
            let _ = std::io::Read::read_to_end(&mut s.reader, &mut rest);
            rest
        });
        let join = |_: &str| Err("Invalid token".to_string());
        let err = connect_online("127.0.0.1", port, "Tester", &join)
            .err()
            .unwrap();
        assert!(matches!(err, Error::SessionJoin(ref m) if m == "Invalid token"));
        assert!(server.join().unwrap().is_empty());
    }

    #[test]
    fn bad_key_or_repeated_request_is_rejected_before_joining() {
        for repeated in [false, true] {
            let (listener, port) = listener();
            let (private, public_key) = server_key();
            let server = std::thread::spawn(move || {
                let mut s = ServerSide::accept(&listener);
                s.login();
                let key = if repeated {
                    public_key.clone()
                } else {
                    vec![0x30, 0x03, 1, 2, 3]
                };
                s.send(&EncryptionRequest {
                    server_id: String::new(),
                    public_key: key,
                    verify_token: vec![1],
                });
                if repeated {
                    let response = EncryptionResponse::decode(&s.read()).unwrap();
                    let secret: [u8; 16] = private
                        .pkcs1v15_decrypt(&response.shared_secret)
                        .unwrap()
                        .try_into()
                        .unwrap();
                    s.stream.enable(&secret);
                    s.send(&EncryptionRequest {
                        server_id: String::new(),
                        public_key,
                        verify_token: vec![1],
                    });
                }
                s.finish();
            });
            let calls = Mutex::new(0);
            let join = |_: &str| {
                *calls.lock().unwrap() += 1;
                Ok(())
            };
            let err = connect_online("127.0.0.1", port, "Tester", &join)
                .err()
                .unwrap();
            if repeated {
                assert!(matches!(err, Error::EncryptionRepeated));
                assert_eq!(*calls.lock().unwrap(), 1);
            } else {
                assert!(matches!(err, Error::InvalidPublicKey));
                assert_eq!(*calls.lock().unwrap(), 0);
            }
            server.join().unwrap();
        }
    }

    #[test]
    fn login_disconnect_is_an_error() {
        let (listener, port) = listener();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login();
            s.send(&LoginDisconnect {
                reason: "{\"text\":\"banned\"}".into(),
            });
            s.finish();
        });
        let err = connect_offline("127.0.0.1", port, "Tester").err().unwrap();
        assert!(matches!(err, Error::LoginDisconnected(ref r) if r.contains("banned")));
        server.join().unwrap();
    }

    #[test]
    fn a_chunk_without_its_data_loads_empty_and_keeps_the_session() {
        let (listener, port) = listener();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login_with_compression();
            s.send(&cb::JoinGame {
                entity_id: 1,
                gamemode: 0,
                dimension: 0,
                difficulty: 0,
                max_players: 10,
                level_type: "default".into(),
                reduced_debug_info: false,
            });
            s.send(&cb::ChunkData {
                x: 0,
                z: 0,
                ground_up: true,
                mask: 0xffff,
                data: vec![0; 100],
            });
            s.finish();
        });
        let conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        assert!(matches!(expect_event(&conn), ServerEvent::Joined { .. }));
        match expect_event(&conn) {
            ServerEvent::ChunkLoaded(_, column) => {
                assert!(column.sections.iter().all(Option::is_none));
            }
            other => panic!("expected an empty column, got {other:?}"),
        }
        assert!(matches!(expect_event(&conn), ServerEvent::Disconnected(_)));
        server.join().unwrap();
    }

    #[test]
    fn close_stops_the_threads() {
        let (listener, port) = listener();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login_with_compression();
            s.send(&cb::JoinGame {
                entity_id: 1,
                gamemode: 0,
                dimension: 0,
                difficulty: 0,
                max_players: 10,
                level_type: "default".into(),
                reduced_debug_info: false,
            });
            let mut sink = Vec::new();
            let _ = std::io::Read::read_to_end(&mut s.reader, &mut sink);
        });
        let mut conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        assert!(matches!(expect_event(&conn), ServerEvent::Joined { .. }));
        conn.close();
        assert!(
            conn.send(ClientPacket::Animation(serverbound::Animation))
                .is_err()
        );
        assert!(matches!(
            conn.try_recv(),
            Err(TryRecvError::Disconnected | TryRecvError::Empty)
        ));
        server.join().unwrap();
    }

    #[test]
    fn bed_map_sign_editor_camera_and_border_packets_become_events() {
        use crate::play::misc::{
            Camera, Map, MapIcon, MapPatch, SignEditorOpen, UseBed, WorldBorder,
        };

        let (listener, port) = listener();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login_with_compression();
            s.send(&cb::JoinGame {
                entity_id: 1,
                gamemode: 0,
                dimension: 0,
                difficulty: 0,
                max_players: 10,
                level_type: "default".into(),
                reduced_debug_info: false,
            });
            s.send(&UseBed {
                entity_id: 7,
                position: Position { x: 1, y: 64, z: -2 },
            });
            s.send(&Map {
                item_damage: 3,
                scale: 1,
                icons: vec![MapIcon {
                    direction_and_type: 0x31,
                    x: -4,
                    z: 5,
                }],
                patch: Some(MapPatch {
                    columns: 2,
                    rows: 1,
                    x: 10,
                    z: 20,
                    data: vec![4, 5],
                }),
            });
            s.send(&SignEditorOpen {
                position: Position { x: 3, y: 65, z: 4 },
            });
            s.send(&Camera { entity_id: 9 });
            s.send(&WorldBorder::SetSize { diameter: 40.0 });
            s.finish();
        });
        let conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        assert!(matches!(expect_event(&conn), ServerEvent::Joined { .. }));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::Bed {
                entity_id: 7,
                position: [1, 64, -2]
            }
        ));
        let ServerEvent::Map(map) = expect_event(&conn) else {
            panic!("expected Map");
        };
        assert_eq!((map.item_damage, map.scale, map.icons.len()), (3, 1, 1));
        assert_eq!(map.patch.unwrap().data, vec![4, 5]);
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::SignEditor {
                position: [3, 65, 4]
            }
        ));
        assert!(matches!(expect_event(&conn), ServerEvent::Camera(9)));
        assert!(matches!(
            expect_event(&conn),
            ServerEvent::WorldBorder(WorldBorder::SetSize { diameter }) if diameter == 40.0
        ));
        server.join().unwrap();
    }

    #[test]
    fn resource_pack_request_and_status_cross_a_play_connection() {
        use serverbound::{ResourcePackResult, ResourcePackStatus};

        let (listener, port) = listener();
        let request = cb::ResourcePackSend {
            url: "http://127.0.0.1/pack.zip".into(),
            hash: "0123456789abcdef0123456789abcdef01234567".into(),
        };
        let sent = request.clone();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login_with_compression();
            s.send(&cb::JoinGame {
                entity_id: 1,
                gamemode: 0,
                dimension: 0,
                difficulty: 0,
                max_players: 10,
                level_type: "default".into(),
                reduced_debug_info: false,
            });
            s.send(&sent);
            let _settings = s.read();
            let _brand = s.read();
            let first = ResourcePackStatus::decode(&s.read()).unwrap();
            let second = ResourcePackStatus::decode(&s.read()).unwrap();
            (first, second)
        });
        let conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        assert!(matches!(expect_event(&conn), ServerEvent::Joined { .. }));
        let ServerEvent::ResourcePack(received) = expect_event(&conn) else {
            panic!("expected resource pack request");
        };
        assert_eq!(received, request);
        let expected = [
            ResourcePackResult::Accepted,
            ResourcePackResult::SuccessfullyLoaded,
        ]
        .map(|status| ResourcePackStatus {
            hash: received.hash.clone(),
            status,
        });
        for status in &expected {
            conn.send(ClientPacket::ResourcePackStatus(status.clone()))
                .unwrap();
        }
        let (first, second) = server.join().unwrap();
        assert_eq!([first, second], expected);
    }

    #[test]
    fn sound_packets_become_events() {
        let (listener, port) = listener();
        let server = std::thread::spawn(move || {
            let mut s = ServerSide::accept(&listener);
            s.login_with_compression();
            s.send(&cb::JoinGame {
                entity_id: 1,
                gamemode: 0,
                dimension: 0,
                difficulty: 0,
                max_players: 10,
                level_type: "default".into(),
                reduced_debug_info: false,
            });
            s.send(&crate::play::sound::SoundEffect {
                name: "random.click".into(),
                x: 80,
                y: 512,
                z: -8,
                volume: 0.5,
                pitch: 63,
            });
            s.send(&crate::play::sound::WorldEffect {
                id: 2001,
                position: crate::codec::Position { x: 1, y: 70, z: -2 },
                data: 4,
                relative_volume_disabled: false,
            });
            s.send(&crate::play::clientbound::BlockBreakAnimation {
                entity_id: 9,
                position: crate::codec::Position { x: 3, y: 64, z: -4 },
                stage: 6,
            });
            s.send(&crate::play::tiles::BlockAction {
                position: crate::codec::Position { x: 3, y: 64, z: -4 },
                byte1: 1,
                byte2: 2,
                block: 54,
            });
            s.send(&crate::play::tiles::UpdateSign {
                position: crate::codec::Position { x: 1, y: 2, z: 3 },
                lines: ["\"a\"".into(), String::new(), String::new(), String::new()],
            });
            s.send(&crate::play::tiles::UpdateBlockEntity {
                position: crate::codec::Position { x: 1, y: 2, z: 3 },
                action: 4,
                data: Some(crate::nbt::Nbt::Compound(vec![(
                    "Rot".into(),
                    crate::nbt::Nbt::Byte(3),
                )])),
            });
            s.finish();
        });
        let conn = connect_offline("127.0.0.1", port, "Tester").unwrap();
        assert!(matches!(expect_event(&conn), ServerEvent::Joined { .. }));
        let ServerEvent::Sound {
            name,
            position,
            volume,
            pitch,
        } = expect_event(&conn)
        else {
            panic!("expected Sound");
        };
        assert_eq!(name, "random.click");
        assert_eq!(position, [10.0, 64.0, -1.0]);
        assert_eq!((volume, pitch), (0.5, 1.0));
        let ServerEvent::WorldEffect { id, position, data } = expect_event(&conn) else {
            panic!("expected WorldEffect");
        };
        assert_eq!((id, position, data), (2001, [1, 70, -2], 4));
        let ServerEvent::BlockBreakStage {
            id,
            position,
            stage,
        } = expect_event(&conn)
        else {
            panic!("expected BlockBreakStage");
        };
        assert_eq!((id, position, stage), (9, [3, 64, -4], 6));
        let ServerEvent::BlockAction {
            position,
            byte1,
            byte2,
            block,
        } = expect_event(&conn)
        else {
            panic!("expected BlockAction");
        };
        assert_eq!((position, byte1, byte2, block), ([3, 64, -4], 1, 2, 54));
        let ServerEvent::SignText { position, lines } = expect_event(&conn) else {
            panic!("expected SignText");
        };
        assert_eq!((position, lines[0].as_str()), ([1, 2, 3], "\"a\""));
        let ServerEvent::BlockEntity {
            position,
            action,
            data,
        } = expect_event(&conn)
        else {
            panic!("expected BlockEntity");
        };
        assert_eq!((position, action), ([1, 2, 3], 4));
        assert_eq!(data.and_then(|d| d.int("Rot")), Some(3));
        server.join().unwrap();
    }
}
