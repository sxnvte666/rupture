use std::io::Read;

use super::configuration::whole_body;
use super::login::{ProfileProperty, read_properties_bounded, write_properties_bounded};
use super::nbt::{Nbt, read_network_nbt, write_network_nbt};
use super::play::BlockPos;
use super::{read_count, write_count};
use crate::codec::{
    MAX_STRING_CHARS, read_bool, read_byte_array, read_f32, read_f64, read_i8, read_i16, read_i32,
    read_i64, read_string, read_u8, read_uuid, read_var_int, write_bool, write_byte_array,
    write_f32, write_f64, write_i8, write_i16, write_i32, write_i64, write_string, write_u8,
    write_uuid, write_var_int,
};
use crate::error::{Error, Result};
use crate::packet::Packet;

pub const MAX_PLAYER_PROPERTIES: usize = 64;
pub const MAX_CHAT_KEY_BYTES: usize = 4096;
pub const MAX_CHANGED_SLOTS: usize = 128;
pub const MAX_HASHED_COMPONENTS: usize = 256;

const MAX_QUANTIZED: f64 = 32_766.0;
const ABS_MIN_VEC: f64 = 3.051_944_088_384_301e-5;
const ABS_MAX_VEC: f64 = 1.717_986_918_3e10;

fn bounded_count(r: &mut &[u8], max: usize) -> Result<usize> {
    let n = read_var_int(r)?;
    usize::try_from(n)
        .ok()
        .filter(|&v| v <= max)
        .ok_or(Error::TooManyEntries {
            len: n.max(0) as usize,
            max,
        })
}

fn check_len(len: usize, max: usize) -> Result<i32> {
    if len > max {
        return Err(Error::TooManyEntries { len, max });
    }
    Ok(len as i32)
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LpVec3(pub [f64; 3]);

impl LpVec3 {
    pub fn read(r: &mut &[u8]) -> Result<Self> {
        let a = read_u8(r)?;
        if a == 0 {
            return Ok(Self([0.0; 3]));
        }
        let b = read_u8(r)?;
        let c = read_i32(r)? as u32;
        let packed = (u64::from(c) << 16) | (u64::from(b) << 8) | u64::from(a);
        let mut scale = u64::from(a & 3);
        if a & 4 != 0 {
            let hi = read_var_int(r)?;
            let hi = u32::try_from(hi).map_err(|_| Error::NegativeLength(i64::from(hi)))?;
            scale |= u64::from(hi) << 2;
        }
        let unpack = |shift: u32| {
            let q = ((packed >> shift) & 0x7fff).min(32_766) as f64;
            ((q * 2.0) / MAX_QUANTIZED - 1.0) * (scale as f64)
        };
        Ok(Self([unpack(3), unpack(18), unpack(33)]))
    }

    pub fn write(self, out: &mut Vec<u8>) {
        let sanitize = |v: f64| {
            if v.is_nan() {
                0.0
            } else {
                v.clamp(-ABS_MAX_VEC, ABS_MAX_VEC)
            }
        };
        let [x, y, z] = self.0.map(sanitize);
        let max = x.abs().max(y.abs()).max(z.abs());
        if max < ABS_MIN_VEC {
            write_u8(out, 0);
            return;
        }
        let scale = max.ceil() as u64;
        let cont = scale > 3;
        let markers = if cont { (scale & 3) | 4 } else { scale };
        let scale_f = scale as f64;
        let pack = |v: f64| {
            ((v * 0.5 + 0.5) * MAX_QUANTIZED)
                .round()
                .clamp(0.0, MAX_QUANTIZED) as u64
        };
        let packed = markers
            | (pack(x / scale_f) << 3)
            | (pack(y / scale_f) << 18)
            | (pack(z / scale_f) << 33);
        write_u8(out, (packed & 0xff) as u8);
        write_u8(out, ((packed >> 8) & 0xff) as u8);
        write_i32(out, ((packed >> 16) & 0xffff_ffff) as u32 as i32);
        if cont {
            write_var_int(out, (scale >> 2) as i32);
        }
    }
}

pub mod clientbound {
    use super::*;

    pub const ACTION_ADD_PLAYER: u8 = 1 << 0;
    pub const ACTION_INITIALIZE_CHAT: u8 = 1 << 1;
    pub const ACTION_UPDATE_GAME_MODE: u8 = 1 << 2;
    pub const ACTION_UPDATE_LISTED: u8 = 1 << 3;
    pub const ACTION_UPDATE_LATENCY: u8 = 1 << 4;
    pub const ACTION_UPDATE_DISPLAY_NAME: u8 = 1 << 5;
    pub const ACTION_UPDATE_LIST_ORDER: u8 = 1 << 6;
    pub const ACTION_UPDATE_HAT: u8 = 1 << 7;

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct SpawnEntity {
        pub entity_id: i32,
        pub uuid: u128,
        pub kind: i32,
        pub position: [f64; 3],
        pub velocity: LpVec3,
        pub pitch: i8,
        pub yaw: i8,
        pub head_yaw: i8,
        pub data: i32,
    }

    impl Packet for SpawnEntity {
        const ID: i32 = 0x01;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity_id);
            write_uuid(out, self.uuid);
            write_var_int(out, self.kind);
            for v in self.position {
                write_f64(out, v);
            }
            self.velocity.write(out);
            write_i8(out, self.pitch);
            write_i8(out, self.yaw);
            write_i8(out, self.head_yaw);
            write_var_int(out, self.data);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    entity_id: read_var_int(s)?,
                    uuid: read_uuid(s)?,
                    kind: read_var_int(s)?,
                    position: [read_f64(s)?, read_f64(s)?, read_f64(s)?],
                    velocity: LpVec3::read(s)?,
                    pitch: read_i8(s)?,
                    yaw: read_i8(s)?,
                    head_yaw: read_i8(s)?,
                    data: read_var_int(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct AcknowledgeBlockChange {
        pub sequence: i32,
    }

    impl Packet for AcknowledgeBlockChange {
        const ID: i32 = 0x04;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.sequence);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    sequence: read_var_int(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct AttachEntity {
        pub entity_id: i32,
        pub holder_id: i32,
    }

    impl Packet for AttachEntity {
        const ID: i32 = 0x62;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_i32(out, self.entity_id);
            write_i32(out, self.holder_id);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    entity_id: read_i32(s)?,
                    holder_id: read_i32(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct CloseContainer {
        pub container_id: i32,
    }

    impl Packet for CloseContainer {
        const ID: i32 = 0x11;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.container_id);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    container_id: read_var_int(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct EntityEvent {
        pub entity_id: i32,
        pub status: i8,
    }

    impl Packet for EntityEvent {
        const ID: i32 = 0x22;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_i32(out, self.entity_id);
            write_i8(out, self.status);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    entity_id: read_i32(s)?,
                    status: read_i8(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct SyncEntityPosition {
        pub entity_id: i32,
        pub position: [f64; 3],
        pub motion: [f64; 3],
        pub yaw: f32,
        pub pitch: f32,
        pub on_ground: bool,
    }

    impl Packet for SyncEntityPosition {
        const ID: i32 = 0x23;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity_id);
            for v in self.position.into_iter().chain(self.motion) {
                write_f64(out, v);
            }
            write_f32(out, self.yaw);
            write_f32(out, self.pitch);
            write_bool(out, self.on_ground);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    entity_id: read_var_int(s)?,
                    position: [read_f64(s)?, read_f64(s)?, read_f64(s)?],
                    motion: [read_f64(s)?, read_f64(s)?, read_f64(s)?],
                    yaw: read_f32(s)?,
                    pitch: read_f32(s)?,
                    on_ground: read_bool(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct HurtAnimation {
        pub entity_id: i32,
        pub yaw: f32,
    }

    impl Packet for HurtAnimation {
        const ID: i32 = 0x29;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity_id);
            write_f32(out, self.yaw);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    entity_id: read_var_int(s)?,
                    yaw: read_f32(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct MoveEntityPos {
        pub entity_id: i32,
        pub dx: i16,
        pub dy: i16,
        pub dz: i16,
        pub on_ground: bool,
    }

    impl Packet for MoveEntityPos {
        const ID: i32 = 0x33;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity_id);
            write_i16(out, self.dx);
            write_i16(out, self.dy);
            write_i16(out, self.dz);
            write_bool(out, self.on_ground);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    entity_id: read_var_int(s)?,
                    dx: read_i16(s)?,
                    dy: read_i16(s)?,
                    dz: read_i16(s)?,
                    on_ground: read_bool(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct MoveEntityPosRot {
        pub entity_id: i32,
        pub dx: i16,
        pub dy: i16,
        pub dz: i16,
        pub yaw: i8,
        pub pitch: i8,
        pub on_ground: bool,
    }

    impl Packet for MoveEntityPosRot {
        const ID: i32 = 0x34;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity_id);
            write_i16(out, self.dx);
            write_i16(out, self.dy);
            write_i16(out, self.dz);
            write_i8(out, self.yaw);
            write_i8(out, self.pitch);
            write_bool(out, self.on_ground);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    entity_id: read_var_int(s)?,
                    dx: read_i16(s)?,
                    dy: read_i16(s)?,
                    dz: read_i16(s)?,
                    yaw: read_i8(s)?,
                    pitch: read_i8(s)?,
                    on_ground: read_bool(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct MoveEntityRot {
        pub entity_id: i32,
        pub yaw: i8,
        pub pitch: i8,
        pub on_ground: bool,
    }

    impl Packet for MoveEntityRot {
        const ID: i32 = 0x36;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity_id);
            write_i8(out, self.yaw);
            write_i8(out, self.pitch);
            write_bool(out, self.on_ground);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    entity_id: read_var_int(s)?,
                    yaw: read_i8(s)?,
                    pitch: read_i8(s)?,
                    on_ground: read_bool(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct MinecartStep {
        pub position: [f32; 3],
        pub velocity: [f32; 3],
        pub yaw: f32,
        pub pitch: f32,
        pub weight: f32,
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct MoveMinecart {
        pub entity_id: i32,
        pub steps: Vec<MinecartStep>,
    }

    impl Packet for MoveMinecart {
        const ID: i32 = 0x35;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity_id);
            write_count(out, self.steps.len())?;
            for step in &self.steps {
                for v in step.position.into_iter().chain(step.velocity) {
                    write_f32(out, v);
                }
                write_f32(out, step.yaw);
                write_f32(out, step.pitch);
                write_f32(out, step.weight);
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let entity_id = read_var_int(s)?;
                // Each step is nine floats.
                let count = read_count(s, 36)?;
                let mut steps = Vec::with_capacity(count.min(64));
                for _ in 0..count {
                    steps.push(MinecartStep {
                        position: [read_f32(s)?, read_f32(s)?, read_f32(s)?],
                        velocity: [read_f32(s)?, read_f32(s)?, read_f32(s)?],
                        yaw: read_f32(s)?,
                        pitch: read_f32(s)?,
                        weight: read_f32(s)?,
                    });
                }
                Ok(Self { entity_id, steps })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct OpenHorseScreen {
        pub container_id: i32,
        pub columns: i32,
        pub entity_id: i32,
    }

    impl Packet for OpenHorseScreen {
        const ID: i32 = 0x28;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.container_id);
            write_var_int(out, self.columns);
            write_i32(out, self.entity_id);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    container_id: read_var_int(s)?,
                    columns: read_var_int(s)?,
                    entity_id: read_i32(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct OpenScreen {
        pub container_id: i32,
        pub kind: i32,
        pub title: Nbt,
    }

    impl Packet for OpenScreen {
        const ID: i32 = 0x39;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.container_id);
            write_var_int(out, self.kind);
            write_network_nbt(out, &self.title)
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    container_id: read_var_int(s)?,
                    kind: read_var_int(s)?,
                    title: read_network_nbt(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct PlayerInfoRemove {
        pub players: Vec<u128>,
    }

    impl Packet for PlayerInfoRemove {
        const ID: i32 = 0x43;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_count(out, self.players.len())?;
            for &uuid in &self.players {
                write_uuid(out, uuid);
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                // Each entry starts with a 16 byte UUID.
                let count = read_count(s, 16)?;
                let mut players = Vec::with_capacity(count.min(256));
                for _ in 0..count {
                    players.push(read_uuid(s)?);
                }
                Ok(Self { players })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ChatSessionData {
        pub uuid: u128,
        pub expire_time: i64,
        pub key_bytes: Vec<u8>,
        pub key_signature: Vec<u8>,
    }

    #[derive(Debug, Clone, PartialEq, Default)]
    pub struct PlayerInfoEntry {
        pub uuid: u128,
        pub name: Option<String>,
        pub properties: Vec<ProfileProperty>,
        pub chat_session: Option<Option<ChatSessionData>>,
        pub game_mode: Option<i32>,
        pub listed: Option<bool>,
        pub latency: Option<i32>,
        pub display_name: Option<Option<Nbt>>,
        pub list_order: Option<i32>,
        pub show_hat: Option<bool>,
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct PlayerInfoUpdate {
        pub actions: u8,
        pub entries: Vec<PlayerInfoEntry>,
    }

    impl Packet for PlayerInfoUpdate {
        const ID: i32 = 0x44;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_u8(out, self.actions);
            write_count(out, self.entries.len())?;
            for entry in &self.entries {
                write_uuid(out, entry.uuid);
                if self.actions & ACTION_ADD_PLAYER != 0 {
                    let name = entry.name.as_deref().unwrap_or("");
                    write_string(out, name, 16)?;
                    write_properties_bounded(out, &entry.properties, MAX_PLAYER_PROPERTIES)?;
                }
                if self.actions & ACTION_INITIALIZE_CHAT != 0 {
                    let session = entry.chat_session.as_ref().and_then(|s| s.as_ref());
                    write_bool(out, session.is_some());
                    if let Some(chat) = session {
                        write_uuid(out, chat.uuid);
                        write_i64(out, chat.expire_time);
                        write_byte_array(out, &chat.key_bytes, MAX_CHAT_KEY_BYTES)?;
                        write_byte_array(out, &chat.key_signature, MAX_CHAT_KEY_BYTES)?;
                    }
                }
                if self.actions & ACTION_UPDATE_GAME_MODE != 0 {
                    write_var_int(out, entry.game_mode.unwrap_or(0));
                }
                if self.actions & ACTION_UPDATE_LISTED != 0 {
                    write_bool(out, entry.listed.unwrap_or(false));
                }
                if self.actions & ACTION_UPDATE_LATENCY != 0 {
                    write_var_int(out, entry.latency.unwrap_or(0));
                }
                if self.actions & ACTION_UPDATE_DISPLAY_NAME != 0 {
                    let name = entry.display_name.as_ref().and_then(|d| d.as_ref());
                    write_bool(out, name.is_some());
                    if let Some(tag) = name {
                        write_network_nbt(out, tag)?;
                    }
                }
                if self.actions & ACTION_UPDATE_LIST_ORDER != 0 {
                    write_var_int(out, entry.list_order.unwrap_or(0));
                }
                if self.actions & ACTION_UPDATE_HAT != 0 {
                    write_bool(out, entry.show_hat.unwrap_or(false));
                }
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let actions = read_u8(s)?;
                // Each entry starts with a 16 byte UUID.
                let count = read_count(s, 16)?;
                let mut entries = Vec::with_capacity(count.min(256));
                for _ in 0..count {
                    let uuid = read_uuid(s)?;
                    let mut entry = PlayerInfoEntry {
                        uuid,
                        ..PlayerInfoEntry::default()
                    };
                    if actions & ACTION_ADD_PLAYER != 0 {
                        entry.name = Some(read_string(s, 16)?);
                        entry.properties = read_properties_bounded(s, MAX_PLAYER_PROPERTIES)?;
                    }
                    if actions & ACTION_INITIALIZE_CHAT != 0 {
                        entry.chat_session = Some(if read_bool(s)? {
                            Some(ChatSessionData {
                                uuid: read_uuid(s)?,
                                expire_time: read_i64(s)?,
                                key_bytes: read_byte_array(s, MAX_CHAT_KEY_BYTES)?,
                                key_signature: read_byte_array(s, MAX_CHAT_KEY_BYTES)?,
                            })
                        } else {
                            None
                        });
                    }
                    if actions & ACTION_UPDATE_GAME_MODE != 0 {
                        entry.game_mode = Some(read_var_int(s)?);
                    }
                    if actions & ACTION_UPDATE_LISTED != 0 {
                        entry.listed = Some(read_bool(s)?);
                    }
                    if actions & ACTION_UPDATE_LATENCY != 0 {
                        entry.latency = Some(read_var_int(s)?);
                    }
                    if actions & ACTION_UPDATE_DISPLAY_NAME != 0 {
                        entry.display_name = Some(if read_bool(s)? {
                            Some(read_network_nbt(s)?)
                        } else {
                            None
                        });
                    }
                    if actions & ACTION_UPDATE_LIST_ORDER != 0 {
                        entry.list_order = Some(read_var_int(s)?);
                    }
                    if actions & ACTION_UPDATE_HAT != 0 {
                        entry.show_hat = Some(read_bool(s)?);
                    }
                    entries.push(entry);
                }
                Ok(Self { actions, entries })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct RemoveEntities {
        pub entity_ids: Vec<i32>,
    }

    impl Packet for RemoveEntities {
        const ID: i32 = 0x4b;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_count(out, self.entity_ids.len())?;
            for &id in &self.entity_ids {
                write_var_int(out, id);
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let count = read_count(s, 1)?;
                let mut entity_ids = Vec::with_capacity(count.min(1024));
                for _ in 0..count {
                    entity_ids.push(read_var_int(s)?);
                }
                Ok(Self { entity_ids })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct RemoveMobEffect {
        pub entity_id: i32,
        pub effect_id: i32,
    }

    impl Packet for RemoveMobEffect {
        const ID: i32 = 0x4c;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity_id);
            write_var_int(out, self.effect_id);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    entity_id: read_var_int(s)?,
                    effect_id: read_var_int(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct RotateHead {
        pub entity_id: i32,
        pub head_yaw: i8,
    }

    impl Packet for RotateHead {
        const ID: i32 = 0x51;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity_id);
            write_i8(out, self.head_yaw);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    entity_id: read_var_int(s)?,
                    head_yaw: read_i8(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct SetEntityMotion {
        pub entity_id: i32,
        pub velocity: LpVec3,
    }

    impl Packet for SetEntityMotion {
        const ID: i32 = 0x63;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity_id);
            self.velocity.write(out);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    entity_id: read_var_int(s)?,
                    velocity: LpVec3::read(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct SetPassengers {
        pub entity_id: i32,
        pub passengers: Vec<i32>,
    }

    impl Packet for SetPassengers {
        const ID: i32 = 0x69;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity_id);
            write_count(out, self.passengers.len())?;
            for &id in &self.passengers {
                write_var_int(out, id);
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let entity_id = read_var_int(s)?;
                let count = read_count(s, 1)?;
                let mut passengers = Vec::with_capacity(count.min(64));
                for _ in 0..count {
                    passengers.push(read_var_int(s)?);
                }
                Ok(Self {
                    entity_id,
                    passengers,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct TeleportEntity {
        pub entity_id: i32,
        pub position: [f64; 3],
        pub motion: [f64; 3],
        pub yaw: f32,
        pub pitch: f32,
        pub relative: u32,
        pub on_ground: bool,
    }

    impl Packet for TeleportEntity {
        const ID: i32 = 0x7b;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity_id);
            for v in self.position.into_iter().chain(self.motion) {
                write_f64(out, v);
            }
            write_f32(out, self.yaw);
            write_f32(out, self.pitch);
            write_i32(out, self.relative as i32);
            write_bool(out, self.on_ground);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    entity_id: read_var_int(s)?,
                    position: [read_f64(s)?, read_f64(s)?, read_f64(s)?],
                    motion: [read_f64(s)?, read_f64(s)?, read_f64(s)?],
                    yaw: read_f32(s)?,
                    pitch: read_f32(s)?,
                    relative: read_i32(s)? as u32,
                    on_ground: read_bool(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct AttributeModifier {
        pub id: String,
        pub amount: f64,
        pub operation: i8,
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct EntityAttribute {
        pub id: i32,
        pub base: f64,
        pub modifiers: Vec<AttributeModifier>,
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct UpdateAttributes {
        pub entity_id: i32,
        pub attributes: Vec<EntityAttribute>,
    }

    impl Packet for UpdateAttributes {
        const ID: i32 = 0x81;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity_id);
            write_count(out, self.attributes.len())?;
            for attr in &self.attributes {
                write_var_int(out, attr.id);
                write_f64(out, attr.base);
                write_count(out, attr.modifiers.len())?;
                for m in &attr.modifiers {
                    write_string(out, &m.id, MAX_STRING_CHARS)?;
                    write_f64(out, m.amount);
                    write_i8(out, m.operation);
                }
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let entity_id = read_var_int(s)?;
                // An attribute is at least an id, a double and a modifier count.
                let attr_count = read_count(s, 10)?;
                let mut attributes = Vec::with_capacity(attr_count.min(64));
                for _ in 0..attr_count {
                    let id = read_var_int(s)?;
                    let base = read_f64(s)?;
                    // A modifier is at least an id length, a double and an operation.
                    let mod_count = read_count(s, 10)?;
                    let mut modifiers = Vec::with_capacity(mod_count.min(64));
                    for _ in 0..mod_count {
                        modifiers.push(AttributeModifier {
                            id: read_string(s, MAX_STRING_CHARS)?,
                            amount: read_f64(s)?,
                            operation: read_i8(s)?,
                        });
                    }
                    attributes.push(EntityAttribute {
                        id,
                        base,
                        modifiers,
                    });
                }
                Ok(Self {
                    entity_id,
                    attributes,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct UpdateMobEffect {
        pub entity_id: i32,
        pub effect_id: i32,
        pub amplifier: i32,
        pub duration: i32,
        pub flags: u8,
    }

    impl Packet for UpdateMobEffect {
        const ID: i32 = 0x82;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity_id);
            write_var_int(out, self.effect_id);
            write_var_int(out, self.amplifier);
            write_var_int(out, self.duration);
            write_u8(out, self.flags);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    entity_id: read_var_int(s)?,
                    effect_id: read_var_int(s)?,
                    amplifier: read_var_int(s)?,
                    duration: read_var_int(s)?,
                    flags: read_u8(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct VehicleMove {
        pub position: [f64; 3],
        pub yaw: f32,
        pub pitch: f32,
    }

    impl Packet for VehicleMove {
        const ID: i32 = 0x37;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            for v in self.position {
                write_f64(out, v);
            }
            write_f32(out, self.yaw);
            write_f32(out, self.pitch);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    position: [read_f64(s)?, read_f64(s)?, read_f64(s)?],
                    yaw: read_f32(s)?,
                    pitch: read_f32(s)?,
                })
            })
        }
    }
}

pub mod serverbound {
    use super::*;

    pub const COMMAND_STOP_SLEEPING: i32 = 0;
    pub const COMMAND_START_SPRINTING: i32 = 1;
    pub const COMMAND_STOP_SPRINTING: i32 = 2;
    pub const COMMAND_START_RIDING_JUMP: i32 = 3;
    pub const COMMAND_STOP_RIDING_JUMP: i32 = 4;
    pub const COMMAND_OPEN_INVENTORY: i32 = 5;
    pub const COMMAND_START_FALL_FLYING: i32 = 6;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct HashedSlot {
        pub item_id: i32,
        pub item_count: i32,
        pub components: Vec<(i32, i32)>,
        pub remove_components: Vec<i32>,
    }

    impl HashedSlot {
        fn read_optional(r: &mut &[u8]) -> Result<Option<Self>> {
            if !read_bool(r)? {
                return Ok(None);
            }
            let item_id = read_var_int(r)?;
            let item_count = read_var_int(r)?;
            let add_count = bounded_count(r, MAX_HASHED_COMPONENTS)?;
            let mut components = Vec::with_capacity(add_count);
            for _ in 0..add_count {
                components.push((read_var_int(r)?, read_i32(r)?));
            }
            let rem_count = bounded_count(r, MAX_HASHED_COMPONENTS)?;
            let mut remove_components = Vec::with_capacity(rem_count);
            for _ in 0..rem_count {
                remove_components.push(read_var_int(r)?);
            }
            Ok(Some(Self {
                item_id,
                item_count,
                components,
                remove_components,
            }))
        }

        fn write_optional(slot: Option<&Self>, out: &mut Vec<u8>) -> Result<()> {
            write_bool(out, slot.is_some());
            let Some(slot) = slot else {
                return Ok(());
            };
            write_var_int(out, slot.item_id);
            write_var_int(out, slot.item_count);
            write_var_int(
                out,
                check_len(slot.components.len(), MAX_HASHED_COMPONENTS)?,
            );
            for &(kind, hash) in &slot.components {
                write_var_int(out, kind);
                write_i32(out, hash);
            }
            write_var_int(
                out,
                check_len(slot.remove_components.len(), MAX_HASHED_COMPONENTS)?,
            );
            for &kind in &slot.remove_components {
                write_var_int(out, kind);
            }
            Ok(())
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ContainerClick {
        pub container_id: i32,
        pub state_id: i32,
        pub slot: i16,
        pub button: i8,
        pub mode: i32,
        pub changed_slots: Vec<(i16, Option<HashedSlot>)>,
        pub cursor: Option<HashedSlot>,
    }

    impl Packet for ContainerClick {
        const ID: i32 = 0x11;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.container_id);
            write_var_int(out, self.state_id);
            write_i16(out, self.slot);
            write_i8(out, self.button);
            write_var_int(out, self.mode);
            write_var_int(out, check_len(self.changed_slots.len(), MAX_CHANGED_SLOTS)?);
            for (slot_idx, item) in &self.changed_slots {
                write_i16(out, *slot_idx);
                HashedSlot::write_optional(item.as_ref(), out)?;
            }
            HashedSlot::write_optional(self.cursor.as_ref(), out)
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let container_id = read_var_int(s)?;
                let state_id = read_var_int(s)?;
                let slot = read_i16(s)?;
                let button = read_i8(s)?;
                let mode = read_var_int(s)?;
                let count = bounded_count(s, MAX_CHANGED_SLOTS)?;
                let mut changed_slots = Vec::with_capacity(count);
                for _ in 0..count {
                    let loc = read_i16(s)?;
                    let item = HashedSlot::read_optional(s)?;
                    changed_slots.push((loc, item));
                }
                let cursor = HashedSlot::read_optional(s)?;
                Ok(Self {
                    container_id,
                    state_id,
                    slot,
                    button,
                    mode,
                    changed_slots,
                    cursor,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct CloseContainer {
        pub container_id: i32,
    }

    impl Packet for CloseContainer {
        const ID: i32 = 0x12;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.container_id);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    container_id: read_var_int(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum InteractKind {
        Interact { hand: i32 },
        Attack,
        InteractAt { x: f32, y: f32, z: f32, hand: i32 },
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct Interact {
        pub target: i32,
        pub kind: InteractKind,
        pub sneaking: bool,
    }

    impl Packet for Interact {
        const ID: i32 = 0x19;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.target);
            match self.kind {
                InteractKind::Interact { hand } => {
                    write_var_int(out, 0);
                    write_var_int(out, hand);
                }
                InteractKind::Attack => {
                    write_var_int(out, 1);
                }
                InteractKind::InteractAt { x, y, z, hand } => {
                    write_var_int(out, 2);
                    write_f32(out, x);
                    write_f32(out, y);
                    write_f32(out, z);
                    write_var_int(out, hand);
                }
            }
            write_bool(out, self.sneaking);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let target = read_var_int(s)?;
                let kind = match read_var_int(s)? {
                    0 => InteractKind::Interact {
                        hand: read_var_int(s)?,
                    },
                    1 => InteractKind::Attack,
                    2 => InteractKind::InteractAt {
                        x: read_f32(s)?,
                        y: read_f32(s)?,
                        z: read_f32(s)?,
                        hand: read_var_int(s)?,
                    },
                    other => return Err(Error::InvalidUseAction(other)),
                };
                Ok(Self {
                    target,
                    kind,
                    sneaking: read_bool(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct PlayerAction {
        pub status: i32,
        pub location: BlockPos,
        pub face: i8,
        pub sequence: i32,
    }

    impl Packet for PlayerAction {
        const ID: i32 = 0x28;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.status);
            write_i64(out, self.location.to_packed());
            write_i8(out, self.face);
            write_var_int(out, self.sequence);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    status: read_var_int(s)?,
                    location: BlockPos::from_packed(read_i64(s)?),
                    face: read_i8(s)?,
                    sequence: read_var_int(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct PlayerCommand {
        pub entity_id: i32,
        pub action: i32,
        pub jump_boost: i32,
    }

    impl Packet for PlayerCommand {
        const ID: i32 = 0x29;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity_id);
            write_var_int(out, self.action);
            write_var_int(out, self.jump_boost);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    entity_id: read_var_int(s)?,
                    action: read_var_int(s)?,
                    jump_boost: read_var_int(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct UseItemOn {
        pub hand: i32,
        pub location: BlockPos,
        pub direction: i32,
        pub cursor: [f32; 3],
        pub inside_block: bool,
        pub world_border_hit: bool,
        pub sequence: i32,
    }

    impl Packet for UseItemOn {
        const ID: i32 = 0x3f;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.hand);
            write_i64(out, self.location.to_packed());
            write_var_int(out, self.direction);
            for c in self.cursor {
                write_f32(out, c);
            }
            write_bool(out, self.inside_block);
            write_bool(out, self.world_border_hit);
            write_var_int(out, self.sequence);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    hand: read_var_int(s)?,
                    location: BlockPos::from_packed(read_i64(s)?),
                    direction: read_var_int(s)?,
                    cursor: [read_f32(s)?, read_f32(s)?, read_f32(s)?],
                    inside_block: read_bool(s)?,
                    world_border_hit: read_bool(s)?,
                    sequence: read_var_int(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct UseItem {
        pub hand: i32,
        pub sequence: i32,
        pub yaw: f32,
        pub pitch: f32,
    }

    impl Packet for UseItem {
        const ID: i32 = 0x40;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.hand);
            write_var_int(out, self.sequence);
            write_f32(out, self.yaw);
            write_f32(out, self.pitch);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    hand: read_var_int(s)?,
                    sequence: read_var_int(s)?,
                    yaw: read_f32(s)?,
                    pitch: read_f32(s)?,
                })
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::play::clientbound::{PlayPacket, decode};
    use super::clientbound as cb;
    use super::serverbound as sb;
    use super::*;

    #[test]
    fn tab_list_with_ten_thousand_players_decodes() {
        let actions = cb::ACTION_ADD_PLAYER | cb::ACTION_UPDATE_LISTED | cb::ACTION_UPDATE_LATENCY;
        let entries: Vec<cb::PlayerInfoEntry> = (0..10_000u128)
            .map(|i| cb::PlayerInfoEntry {
                uuid: i,
                name: Some(format!("p{i}")),
                listed: Some(true),
                latency: Some(20),
                ..cb::PlayerInfoEntry::default()
            })
            .collect();
        let packet = cb::PlayerInfoUpdate { actions, entries };
        let decoded = cb::PlayerInfoUpdate::decode(&packet.encode().unwrap()).unwrap();
        assert_eq!(decoded.entries.len(), 10_000);
        assert_eq!(decoded, packet);

        let remove = cb::PlayerInfoRemove {
            players: (0..10_000).collect(),
        };
        assert_eq!(
            cb::PlayerInfoRemove::decode(&remove.encode().unwrap()).unwrap(),
            remove
        );
    }

    #[test]
    fn tab_list_with_a_lying_length_fails_cleanly() {
        let mut raw = vec![cb::PlayerInfoUpdate::ID as u8, cb::ACTION_UPDATE_LISTED];
        write_var_int(&mut raw, i32::MAX);
        raw.extend_from_slice(&[0; 17]);
        assert!(matches!(
            cb::PlayerInfoUpdate::decode(&raw),
            Err(Error::TooManyEntries { max: 1, .. })
        ));
        let mut raw = vec![cb::PlayerInfoRemove::ID as u8];
        write_var_int(&mut raw, 2);
        raw.extend_from_slice(&[0; 16]);
        assert!(matches!(
            cb::PlayerInfoRemove::decode(&raw),
            Err(Error::TooManyEntries { len: 2, max: 1 })
        ));
    }

    #[test]
    fn big_entity_lists_decode() {
        let remove = cb::RemoveEntities {
            entity_ids: (0..100_000).collect(),
        };
        assert_eq!(
            cb::RemoveEntities::decode(&remove.encode().unwrap()).unwrap(),
            remove
        );
        let passengers = cb::SetPassengers {
            entity_id: 1,
            passengers: (2..3000).collect(),
        };
        assert_eq!(
            cb::SetPassengers::decode(&passengers.encode().unwrap()).unwrap(),
            passengers
        );
        let attributes = cb::UpdateAttributes {
            entity_id: 1,
            attributes: vec![cb::EntityAttribute {
                id: 3,
                base: 0.1,
                modifiers: (0..500)
                    .map(|i| cb::AttributeModifier {
                        id: format!("plugin:m{i}"),
                        amount: 0.5,
                        operation: 0,
                    })
                    .collect(),
            }],
        };
        assert_eq!(
            cb::UpdateAttributes::decode(&attributes.encode().unwrap()).unwrap(),
            attributes
        );
    }

    #[test]
    fn lp_vec3_handles_zero_small_large_and_nan() {
        let mut zero = Vec::new();
        LpVec3([0.0, 0.0, 0.0]).write(&mut zero);
        assert_eq!(zero, vec![0]);
        assert_eq!(
            LpVec3::read(&mut zero.as_slice()).unwrap(),
            LpVec3([0.0; 3])
        );

        let mut nan = Vec::new();
        LpVec3([f64::NAN, 0.0, 0.0]).write(&mut nan);
        assert_eq!(nan, vec![0]);

        let small = LpVec3([0.5, -1.0, 0.25]);
        let mut buf = Vec::new();
        small.write(&mut buf);
        assert_eq!(buf.len(), 6);
        let back = LpVec3::read(&mut buf.as_slice()).unwrap();
        for (a, b) in small.0.iter().zip(back.0) {
            assert!((a - b).abs() < 1e-4, "{a} vs {b}");
        }

        let large = LpVec3([10.5, -2.25, 0.0]);
        let mut lbuf = Vec::new();
        large.write(&mut lbuf);
        assert!(lbuf.len() > 6);
        let lback = LpVec3::read(&mut lbuf.as_slice()).unwrap();
        for (a, b) in large.0.iter().zip(lback.0) {
            assert!((a - b).abs() < 1e-3, "{a} vs {b}");
        }

        let bad_varint = [0x04, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0x0f];
        assert!(LpVec3::read(&mut bad_varint.as_slice()).is_err());
    }

    #[test]
    fn entity_and_player_packets_round_trip() {
        let spawn = cb::SpawnEntity {
            entity_id: 42,
            uuid: 0x0102_0304_0506_0708_090a_0b0c_0d0e_0f10,
            kind: 128,
            position: [10.5, -60.0, -4.25],
            velocity: LpVec3([0.0, 0.25, -0.5]),
            pitch: -12,
            yaw: 64,
            head_yaw: 64,
            data: 1,
        };
        let decoded = decode(&spawn.encode().unwrap()).unwrap();
        assert!(
            matches!(decoded, PlayPacket::SpawnEntity(ref s) if s.entity_id == 42 && s.pitch == -12 && s.yaw == 64)
        );

        let ack = cb::AcknowledgeBlockChange { sequence: 19 };
        assert_eq!(
            decode(&ack.encode().unwrap()).unwrap(),
            PlayPacket::AcknowledgeBlockChange(ack)
        );
        let close = cb::CloseContainer { container_id: 3 };
        assert_eq!(
            decode(&close.encode().unwrap()).unwrap(),
            PlayPacket::CloseContainer(close)
        );
        let event = cb::EntityEvent {
            entity_id: 42,
            status: 2,
        };
        assert_eq!(
            decode(&event.encode().unwrap()).unwrap(),
            PlayPacket::EntityEvent(event)
        );
        let sync = cb::SyncEntityPosition {
            entity_id: 42,
            position: [1.0, 2.0, 3.0],
            motion: [0.1, 0.0, -0.1],
            yaw: 90.0,
            pitch: 15.0,
            on_ground: false,
        };
        assert_eq!(
            decode(&sync.encode().unwrap()).unwrap(),
            PlayPacket::SyncEntityPosition(sync)
        );
        let hurt = cb::HurtAnimation {
            entity_id: 42,
            yaw: 45.0,
        };
        assert_eq!(
            decode(&hurt.encode().unwrap()).unwrap(),
            PlayPacket::HurtAnimation(hurt)
        );
        let mpos = cb::MoveEntityPos {
            entity_id: 42,
            dx: 4096,
            dy: -512,
            dz: 128,
            on_ground: true,
        };
        assert_eq!(
            decode(&mpos.encode().unwrap()).unwrap(),
            PlayPacket::MoveEntityPos(mpos)
        );
        let mposrot = cb::MoveEntityPosRot {
            entity_id: 42,
            dx: 100,
            dy: 0,
            dz: -100,
            yaw: 32,
            pitch: -16,
            on_ground: true,
        };
        assert_eq!(
            decode(&mposrot.encode().unwrap()).unwrap(),
            PlayPacket::MoveEntityPosRot(mposrot)
        );
        let mrot = cb::MoveEntityRot {
            entity_id: 42,
            yaw: 127,
            pitch: -128,
            on_ground: false,
        };
        assert_eq!(
            decode(&mrot.encode().unwrap()).unwrap(),
            PlayPacket::MoveEntityRot(mrot)
        );
        let screen = cb::OpenScreen {
            container_id: 2,
            kind: 2,
            title: Nbt::String("Chest".into()),
        };
        assert_eq!(
            decode(&screen.encode().unwrap()).unwrap(),
            PlayPacket::OpenScreen(screen)
        );
        let remove = cb::RemoveEntities {
            entity_ids: vec![42, 43],
        };
        assert_eq!(
            decode(&remove.encode().unwrap()).unwrap(),
            PlayPacket::RemoveEntities(remove)
        );
        let rem_eff = cb::RemoveMobEffect {
            entity_id: 42,
            effect_id: 1,
        };
        assert_eq!(
            decode(&rem_eff.encode().unwrap()).unwrap(),
            PlayPacket::RemoveMobEffect(rem_eff)
        );
        let head = cb::RotateHead {
            entity_id: 42,
            head_yaw: -64,
        };
        assert_eq!(
            decode(&head.encode().unwrap()).unwrap(),
            PlayPacket::RotateHead(head)
        );
        let motion = cb::SetEntityMotion {
            entity_id: 42,
            velocity: LpVec3([0.0, 0.42, 0.0]),
        };
        assert!(matches!(
            decode(&motion.encode().unwrap()).unwrap(),
            PlayPacket::SetEntityMotion(m) if m.entity_id == 42 && (m.velocity.0[1] - 0.42).abs() < 1e-3
        ));
        let passengers = cb::SetPassengers {
            entity_id: 42,
            passengers: vec![99, 100],
        };
        assert_eq!(
            decode(&passengers.encode().unwrap()).unwrap(),
            PlayPacket::SetPassengers(passengers)
        );
        let tp = cb::TeleportEntity {
            entity_id: 42,
            position: [5.0, 64.0, -5.0],
            motion: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            relative: 0b111,
            on_ground: true,
        };
        assert_eq!(
            decode(&tp.encode().unwrap()).unwrap(),
            PlayPacket::TeleportEntity(tp)
        );
        let attrs = cb::UpdateAttributes {
            entity_id: 42,
            attributes: vec![cb::EntityAttribute {
                id: 22,
                base: 0.1,
                modifiers: vec![cb::AttributeModifier {
                    id: "minecraft:sprinting".into(),
                    amount: 0.3,
                    operation: 2,
                }],
            }],
        };
        assert_eq!(
            decode(&attrs.encode().unwrap()).unwrap(),
            PlayPacket::UpdateAttributes(attrs)
        );
        let eff = cb::UpdateMobEffect {
            entity_id: 42,
            effect_id: 1,
            amplifier: 1,
            duration: 600,
            flags: 0x06,
        };
        assert_eq!(
            decode(&eff.encode().unwrap()).unwrap(),
            PlayPacket::UpdateMobEffect(eff)
        );
    }

    #[test]
    fn player_info_update_handles_all_flags_and_real_list_order_bytes() {
        let info = cb::PlayerInfoUpdate {
            actions: cb::ACTION_ADD_PLAYER
                | cb::ACTION_INITIALIZE_CHAT
                | cb::ACTION_UPDATE_GAME_MODE
                | cb::ACTION_UPDATE_LISTED
                | cb::ACTION_UPDATE_LATENCY
                | cb::ACTION_UPDATE_DISPLAY_NAME
                | cb::ACTION_UPDATE_LIST_ORDER
                | cb::ACTION_UPDATE_HAT,
            entries: vec![cb::PlayerInfoEntry {
                uuid: 7,
                name: Some("Alex".into()),
                properties: vec![ProfileProperty {
                    name: "textures".into(),
                    value: "abc".into(),
                    signature: Some("sig".into()),
                }],
                chat_session: Some(None),
                game_mode: Some(1),
                listed: Some(true),
                latency: Some(25),
                display_name: Some(Some(Nbt::String("Alex VIP".into()))),
                list_order: Some(5),
                show_hat: Some(true),
            }],
        };
        assert_eq!(
            decode(&info.encode().unwrap()).unwrap(),
            PlayPacket::PlayerInfoUpdate(info)
        );

        let wire_list_order = [
            0x44, 64, 1, 203, 169, 246, 238, 217, 134, 76, 40, 144, 100, 113, 219, 69, 183, 255,
            63, 145, 141, 6,
        ];
        let parsed = decode(&wire_list_order).unwrap();
        assert!(matches!(
            parsed,
            PlayPacket::PlayerInfoUpdate(ref p)
                if p.actions == cb::ACTION_UPDATE_LIST_ORDER && p.entries[0].list_order.is_some()
        ));

        let rem = cb::PlayerInfoRemove {
            players: vec![7, 8],
        };
        assert_eq!(
            decode(&rem.encode().unwrap()).unwrap(),
            PlayPacket::PlayerInfoRemove(rem)
        );
    }

    #[test]
    fn serverbound_interaction_and_container_packets_round_trip_and_reject_oversize() {
        let click = sb::ContainerClick {
            container_id: 0,
            state_id: 5,
            slot: 36,
            button: 0,
            mode: 0,
            changed_slots: vec![(
                36,
                Some(sb::HashedSlot {
                    item_id: 1,
                    item_count: 64,
                    components: vec![(3, -12345)],
                    remove_components: vec![9],
                }),
            )],
            cursor: None,
        };
        assert_eq!(
            sb::ContainerClick::decode(&click.encode().unwrap()).unwrap(),
            click
        );
        let close = sb::CloseContainer { container_id: 2 };
        assert_eq!(
            sb::CloseContainer::decode(&close.encode().unwrap()).unwrap(),
            close
        );
        for kind in [
            sb::InteractKind::Interact { hand: 0 },
            sb::InteractKind::Attack,
            sb::InteractKind::InteractAt {
                x: 0.1,
                y: 1.5,
                z: -0.2,
                hand: 1,
            },
        ] {
            let interact = sb::Interact {
                target: 77,
                kind,
                sneaking: true,
            };
            assert_eq!(
                sb::Interact::decode(&interact.encode().unwrap()).unwrap(),
                interact
            );
        }
        let dig = sb::PlayerAction {
            status: 0,
            location: BlockPos {
                x: -10,
                y: 64,
                z: 20,
            },
            face: 1,
            sequence: 3,
        };
        assert_eq!(
            sb::PlayerAction::decode(&dig.encode().unwrap()).unwrap(),
            dig
        );
        let cmd = sb::PlayerCommand {
            entity_id: 7,
            action: sb::COMMAND_START_SPRINTING,
            jump_boost: 0,
        };
        assert_eq!(
            sb::PlayerCommand::decode(&cmd.encode().unwrap()).unwrap(),
            cmd
        );
        let place = sb::UseItemOn {
            hand: 0,
            location: BlockPos { x: 1, y: -60, z: 2 },
            direction: 1,
            cursor: [0.5, 1.0, 0.5],
            inside_block: false,
            world_border_hit: false,
            sequence: 4,
        };
        assert_eq!(
            sb::UseItemOn::decode(&place.encode().unwrap()).unwrap(),
            place
        );
        let use_item = sb::UseItem {
            hand: 0,
            sequence: 5,
            yaw: 90.0,
            pitch: 0.0,
        };
        assert_eq!(
            sb::UseItem::decode(&use_item.encode().unwrap()).unwrap(),
            use_item
        );

        let mut too_many = vec![cb::RemoveEntities::ID as u8];
        write_var_int(&mut too_many, i32::MAX);
        assert!(matches!(
            decode(&too_many),
            Err(Error::TooManyEntries { .. })
        ));
    }

    #[test]
    fn attach_entity_decodes_byte_exact() {
        // entityId 42, holder -1 (detached)
        let bytes = [0x62, 0x00, 0x00, 0x00, 0x2a, 0xff, 0xff, 0xff, 0xff];
        let decoded = decode(&bytes).unwrap();
        assert!(
            matches!(decoded, PlayPacket::AttachEntity(a) if a.entity_id == 42 && a.holder_id == -1)
        );

        let packet = cb::AttachEntity {
            entity_id: 7,
            holder_id: 3,
        };
        assert_eq!(
            cb::AttachEntity::decode(&packet.encode().unwrap()).unwrap(),
            packet
        );

        assert!(decode(&bytes[..6]).is_err());
        let mut trailing = bytes.to_vec();
        trailing.push(0);
        assert!(decode(&trailing).is_err());
    }

    #[test]
    fn move_minecart_decodes_byte_exact() {
        let mut bytes = vec![0x35, 0x2a, 0x01];
        for f in [1.5f32, -2.0, 64.25, 0.0, 0.5, -1.0, 90.0, -45.0, 0.75] {
            bytes.extend(f.to_be_bytes());
        }
        let decoded = decode(&bytes).unwrap();
        assert!(matches!(
            decoded,
            PlayPacket::MoveMinecart(ref m)
                if m.entity_id == 42
                    && m.steps.len() == 1
                    && m.steps[0].position == [1.5, -2.0, 64.25]
                    && m.steps[0].velocity == [0.0, 0.5, -1.0]
                    && m.steps[0].yaw == 90.0
                    && m.steps[0].pitch == -45.0
                    && m.steps[0].weight == 0.75
        ));
        if let PlayPacket::MoveMinecart(m) = decoded {
            assert_eq!(m.encode().unwrap(), bytes);
        }

        let empty = vec![0x35, 0x2a, 0x00];
        assert!(matches!(
            decode(&empty).unwrap(),
            PlayPacket::MoveMinecart(ref m) if m.steps.is_empty()
        ));

        let mut over = vec![0x35, 0x2a];
        write_var_int(&mut over, i32::MAX);
        assert!(matches!(decode(&over), Err(Error::TooManyEntries { .. })));

        assert!(decode(&bytes[..bytes.len() - 1]).is_err());
    }

    #[test]
    fn open_horse_screen_decodes_byte_exact() {
        // containerId 5, columns 3, entityId 1000
        let bytes = [0x28, 0x05, 0x03, 0x00, 0x00, 0x03, 0xe8];
        let decoded = decode(&bytes).unwrap();
        assert!(
            matches!(decoded, PlayPacket::OpenHorseScreen(s) if s.container_id == 5 && s.columns == 3 && s.entity_id == 1000)
        );

        assert!(decode(&bytes[..4]).is_err());
    }

    #[test]
    fn vehicle_move_decodes_byte_exact() {
        let mut bytes = vec![0x37];
        for d in [1.5f64, 64.0, -2.5] {
            bytes.extend(d.to_be_bytes());
        }
        bytes.extend(90.0f32.to_be_bytes());
        bytes.extend((-45.0f32).to_be_bytes());
        let decoded = decode(&bytes).unwrap();
        assert!(
            matches!(decoded, PlayPacket::VehicleMove(v) if v.position == [1.5, 64.0, -2.5] && v.yaw == 90.0 && v.pitch == -45.0)
        );

        let packet = cb::VehicleMove {
            position: [0.25, -8.0, 128.5],
            yaw: -179.0,
            pitch: 12.5,
        };
        assert_eq!(
            cb::VehicleMove::decode(&packet.encode().unwrap()).unwrap(),
            packet
        );

        assert!(decode(&bytes[..bytes.len() - 3]).is_err());
    }
}
