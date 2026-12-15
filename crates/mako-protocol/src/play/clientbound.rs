use std::io::Read;

use mako_world::{BlockState, Column, ColumnPos, FixedPos, ItemStack};

use crate::chunk::{self, MAX_COLUMN_DATA};
use crate::codec::{
    MAX_STRING_CHARS, Position, read_bool, read_byte_array, read_f32, read_f64, read_i8, read_i16,
    read_i32, read_i64, read_position, read_remaining, read_string, read_u8, read_u16, read_uuid,
    read_var_int, write_bool, write_byte_array, write_f32, write_f64, write_i8, write_i16,
    write_i32, write_i64, write_position, write_string, write_u8, write_u16, write_uuid,
    write_var_int,
};
use crate::error::{Error, Result};
use crate::frame::MAX_DECOMPRESSED_LEN;
use crate::packet::Packet;
use crate::slot::{read_slot, write_slot};

pub const MAX_BULK_COLUMNS: usize = 1024;
pub const MAX_BLOCK_RECORDS: usize = 1 << 16;
pub const MAX_EXPLOSION_RECORDS: usize = MAX_DECOMPRESSED_LEN / 3;
pub const MAX_PLUGIN_DATA: usize = 1 << 20;
pub const MAX_WINDOW_SLOTS: usize = 256;
const MAX_CHANNEL_CHARS: usize = 20;
const MAX_PAINTING_TITLE_CHARS: usize = 13;
const MAX_LEVEL_TYPE_CHARS: usize = 16;

fn block_state_from_var_int(value: i32) -> Result<BlockState> {
    u16::try_from(value)
        .map(BlockState)
        .map_err(|_| Error::InvalidBlockState(value))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeepAlive {
    pub id: i32,
}

impl Packet for KeepAlive {
    const ID: i32 = 0x00;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.id);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            id: read_var_int(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinGame {
    pub entity_id: i32,
    pub gamemode: u8,
    pub dimension: i8,
    pub difficulty: u8,
    pub max_players: u8,
    pub level_type: String,
    pub reduced_debug_info: bool,
}

impl Packet for JoinGame {
    const ID: i32 = 0x01;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_i32(out, self.entity_id);
        write_u8(out, self.gamemode);
        write_i8(out, self.dimension);
        write_u8(out, self.difficulty);
        write_u8(out, self.max_players);
        write_string(out, &self.level_type, MAX_LEVEL_TYPE_CHARS)?;
        write_bool(out, self.reduced_debug_info);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_i32(r)?,
            gamemode: read_u8(r)?,
            dimension: read_i8(r)?,
            difficulty: read_u8(r)?,
            max_players: read_u8(r)?,
            level_type: read_string(r, MAX_LEVEL_TYPE_CHARS)?,
            reduced_debug_info: read_bool(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub json: String,
    pub position: i8,
}

impl Packet for ChatMessage {
    const ID: i32 = 0x02;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.json, MAX_STRING_CHARS)?;
        write_i8(out, self.position);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            json: read_string(r, MAX_STRING_CHARS)?,
            position: read_i8(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeUpdate {
    pub world_age: i64,
    pub time_of_day: i64,
}

impl Packet for TimeUpdate {
    const ID: i32 = 0x03;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_i64(out, self.world_age);
        write_i64(out, self.time_of_day);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            world_age: read_i64(r)?,
            time_of_day: read_i64(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpawnPosition {
    pub position: Position,
}

impl Packet for SpawnPosition {
    const ID: i32 = 0x05;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_position(out, self.position);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            position: read_position(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UpdateHealth {
    pub health: f32,
    pub food: i32,
    pub saturation: f32,
}

impl Packet for UpdateHealth {
    const ID: i32 = 0x06;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_f32(out, self.health);
        write_var_int(out, self.food);
        write_f32(out, self.saturation);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            health: read_f32(r)?,
            food: read_var_int(r)?,
            saturation: read_f32(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Respawn {
    pub dimension: i32,
    pub difficulty: u8,
    pub gamemode: u8,
    pub level_type: String,
}

impl Packet for Respawn {
    const ID: i32 = 0x07;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_i32(out, self.dimension);
        write_u8(out, self.difficulty);
        write_u8(out, self.gamemode);
        write_string(out, &self.level_type, MAX_LEVEL_TYPE_CHARS)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            dimension: read_i32(r)?,
            difficulty: read_u8(r)?,
            gamemode: read_u8(r)?,
            level_type: read_string(r, MAX_LEVEL_TYPE_CHARS)?,
        })
    }
}

pub const REL_X: u8 = 0x01;
pub const REL_Y: u8 = 0x02;
pub const REL_Z: u8 = 0x04;
pub const REL_YAW: u8 = 0x08;
pub const REL_PITCH: u8 = 0x10;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerPositionAndLook {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub flags: u8,
}

impl Packet for PlayerPositionAndLook {
    const ID: i32 = 0x08;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_f64(out, self.x);
        write_f64(out, self.y);
        write_f64(out, self.z);
        write_f32(out, self.yaw);
        write_f32(out, self.pitch);
        write_u8(out, self.flags);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            x: read_f64(r)?,
            y: read_f64(r)?,
            z: read_f64(r)?,
            yaw: read_f32(r)?,
            pitch: read_f32(r)?,
            flags: read_u8(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfirmTransaction {
    pub window_id: i8,
    pub action: i16,
    pub accepted: bool,
}

impl Packet for ConfirmTransaction {
    const ID: i32 = 0x32;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_i8(out, self.window_id);
        crate::codec::write_i16(out, self.action);
        write_bool(out, self.accepted);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            window_id: read_i8(r)?,
            action: crate::codec::read_i16(r)?,
            accepted: read_bool(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeldItemChange {
    pub slot: i8,
}

impl Packet for HeldItemChange {
    const ID: i32 = 0x09;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_i8(out, self.slot);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self { slot: read_i8(r)? })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetSlot {
    pub window_id: i8,
    pub slot: i16,
    pub item: Option<ItemStack>,
}

impl Packet for SetSlot {
    const ID: i32 = 0x2f;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_i8(out, self.window_id);
        write_i16(out, self.slot);
        write_slot(out, self.item.as_ref());
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            window_id: read_i8(r)?,
            slot: read_i16(r)?,
            item: read_slot(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityEquipment {
    pub entity_id: i32,
    pub slot: i16,
    pub item: Option<ItemStack>,
}

impl Packet for EntityEquipment {
    const ID: i32 = 0x04;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        write_i16(out, self.slot);
        write_slot(out, self.item.as_ref());
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            slot: read_i16(r)?,
            item: read_slot(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowItems {
    pub window_id: u8,
    pub items: Vec<Option<ItemStack>>,
}

impl Packet for WindowItems {
    const ID: i32 = 0x30;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        if self.items.len() > MAX_WINDOW_SLOTS {
            return Err(Error::TooManyEntries {
                len: self.items.len(),
                max: MAX_WINDOW_SLOTS,
            });
        }
        write_u8(out, self.window_id);
        write_i16(out, self.items.len() as i16);
        for item in &self.items {
            write_slot(out, item.as_ref());
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        let window_id = read_u8(r)?;
        let count = read_i16(r)?;
        let count = usize::try_from(count).map_err(|_| Error::NegativeLength(i64::from(count)))?;
        if count > MAX_WINDOW_SLOTS {
            return Err(Error::TooManyEntries {
                len: count,
                max: MAX_WINDOW_SLOTS,
            });
        }
        let mut items = Vec::with_capacity(count);
        for _ in 0..count {
            items.push(read_slot(r)?);
        }
        Ok(Self { window_id, items })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityEffect {
    pub entity_id: i32,
    pub effect_id: u8,
    pub amplifier: i8,
    pub duration: i32,
    pub hide_particles: bool,
}

impl Packet for EntityEffect {
    const ID: i32 = 0x1d;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        write_u8(out, self.effect_id);
        write_i8(out, self.amplifier);
        write_var_int(out, self.duration);
        write_bool(out, self.hide_particles);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            effect_id: read_u8(r)?,
            amplifier: read_i8(r)?,
            duration: read_var_int(r)?,
            hide_particles: read_bool(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoveEntityEffect {
    pub entity_id: i32,
    pub effect_id: u8,
}

impl Packet for RemoveEntityEffect {
    const ID: i32 = 0x1e;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        write_u8(out, self.effect_id);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            effect_id: read_u8(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkData {
    pub x: i32,
    pub z: i32,
    pub ground_up: bool,
    pub mask: u16,
    pub data: Vec<u8>,
}

impl ChunkData {
    pub fn pos(&self) -> ColumnPos {
        ColumnPos {
            x: self.x,
            z: self.z,
        }
    }

    pub fn is_unload(&self) -> bool {
        self.ground_up && self.mask == 0
    }

    pub fn column(&self, sky_light: bool) -> Result<Column> {
        chunk::decode_column(&self.data, self.mask, self.ground_up, sky_light)
    }

    /// The column to apply, tolerating a packet whose data is shorter than its mask says (some
    /// servers send these, e.g. as a bot check): a new column without its data loads as empty, an
    /// update without its data changes nothing (`None`). Other malformed data is still an error.
    pub fn column_or_empty(&self, sky_light: bool) -> Result<Option<Column>> {
        match self.column(sky_light) {
            Ok(column) => Ok(Some(column)),
            Err(crate::error::Error::ChunkDataLength { .. }) if self.ground_up => {
                Ok(Some(Column::empty()))
            }
            Err(crate::error::Error::ChunkDataLength { .. }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn from_column(pos: ColumnPos, column: &Column, ground_up: bool, sky_light: bool) -> Self {
        let (mask, data) = chunk::encode_column(column, ground_up, sky_light);
        Self {
            x: pos.x,
            z: pos.z,
            ground_up,
            mask,
            data,
        }
    }
}

impl Packet for ChunkData {
    const ID: i32 = 0x21;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_i32(out, self.x);
        write_i32(out, self.z);
        write_bool(out, self.ground_up);
        write_u16(out, self.mask);
        write_byte_array(out, &self.data, MAX_COLUMN_DATA)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            x: read_i32(r)?,
            z: read_i32(r)?,
            ground_up: read_bool(r)?,
            mask: read_u16(r)?,
            data: read_byte_array(r, MAX_COLUMN_DATA)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockRecord {
    pub x: u8,
    pub y: u8,
    pub z: u8,
    pub state: BlockState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultiBlockChange {
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub records: Vec<BlockRecord>,
}

impl Packet for MultiBlockChange {
    const ID: i32 = 0x22;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        if self.records.len() > MAX_BLOCK_RECORDS {
            return Err(Error::TooManyEntries {
                len: self.records.len(),
                max: MAX_BLOCK_RECORDS,
            });
        }
        write_i32(out, self.chunk_x);
        write_i32(out, self.chunk_z);
        write_var_int(out, self.records.len() as i32);
        for record in &self.records {
            write_u8(out, (record.x & 15) << 4 | (record.z & 15));
            write_u8(out, record.y);
            write_var_int(out, i32::from(record.state.0));
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        let chunk_x = read_i32(r)?;
        let chunk_z = read_i32(r)?;
        let count = read_var_int(r)?;
        let count = usize::try_from(count).map_err(|_| Error::NegativeLength(i64::from(count)))?;
        if count > MAX_BLOCK_RECORDS {
            return Err(Error::TooManyEntries {
                len: count,
                max: MAX_BLOCK_RECORDS,
            });
        }
        let mut records = Vec::with_capacity(count.min(256));
        for _ in 0..count {
            let horizontal = read_u8(r)?;
            let y = read_u8(r)?;
            let state = block_state_from_var_int(read_var_int(r)?)?;
            records.push(BlockRecord {
                x: horizontal >> 4,
                y,
                z: horizontal & 15,
                state,
            });
        }
        Ok(Self {
            chunk_x,
            chunk_z,
            records,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockChange {
    pub position: Position,
    pub state: BlockState,
}

impl Packet for BlockChange {
    const ID: i32 = 0x23;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_position(out, self.position);
        write_var_int(out, i32::from(self.state.0));
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            position: read_position(r)?,
            state: block_state_from_var_int(read_var_int(r)?)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockBreakAnimation {
    pub entity_id: i32,
    pub position: Position,
    pub stage: i8,
}

impl Packet for BlockBreakAnimation {
    const ID: i32 = 0x25;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        write_position(out, self.position);
        write_i8(out, self.stage);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            position: read_position(r)?,
            stage: read_i8(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BulkColumnMeta {
    pub x: i32,
    pub z: i32,
    pub mask: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapChunkBulk {
    pub sky_light: bool,
    pub metas: Vec<BulkColumnMeta>,
    pub data: Vec<u8>,
}

impl MapChunkBulk {
    pub fn columns(&self) -> Result<Vec<(ColumnPos, Column)>> {
        let mut cursor = &self.data[..];
        let mut columns = Vec::with_capacity(self.metas.len());
        for meta in &self.metas {
            let column = chunk::decode_column_from(&mut cursor, meta.mask, true, self.sky_light)?;
            columns.push((
                ColumnPos {
                    x: meta.x,
                    z: meta.z,
                },
                column,
            ));
        }
        if !cursor.is_empty() {
            return Err(Error::TrailingBytes(cursor.len()));
        }
        Ok(columns)
    }

    pub fn from_columns(sky_light: bool, columns: &[(ColumnPos, Column)]) -> Result<Self> {
        if columns.len() > MAX_BULK_COLUMNS {
            return Err(Error::TooManyEntries {
                len: columns.len(),
                max: MAX_BULK_COLUMNS,
            });
        }
        let mut metas = Vec::with_capacity(columns.len());
        let mut data = Vec::new();
        for (pos, column) in columns {
            let (mask, bytes) = chunk::encode_column(column, true, sky_light);
            metas.push(BulkColumnMeta {
                x: pos.x,
                z: pos.z,
                mask,
            });
            data.extend_from_slice(&bytes);
        }
        Ok(Self {
            sky_light,
            metas,
            data,
        })
    }
}

impl Packet for MapChunkBulk {
    const ID: i32 = 0x26;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        if self.metas.len() > MAX_BULK_COLUMNS {
            return Err(Error::TooManyEntries {
                len: self.metas.len(),
                max: MAX_BULK_COLUMNS,
            });
        }
        write_bool(out, self.sky_light);
        write_var_int(out, self.metas.len() as i32);
        for meta in &self.metas {
            write_i32(out, meta.x);
            write_i32(out, meta.z);
            write_u16(out, meta.mask);
        }
        out.extend_from_slice(&self.data);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        let sky_light = read_bool(r)?;
        let count = read_var_int(r)?;
        let count = usize::try_from(count).map_err(|_| Error::NegativeLength(i64::from(count)))?;
        if count > MAX_BULK_COLUMNS {
            return Err(Error::TooManyEntries {
                len: count,
                max: MAX_BULK_COLUMNS,
            });
        }
        let mut metas = Vec::with_capacity(count.min(64));
        for _ in 0..count {
            metas.push(BulkColumnMeta {
                x: read_i32(r)?,
                z: read_i32(r)?,
                mask: read_u16(r)?,
            });
        }
        let data = read_remaining(r, MAX_DECOMPRESSED_LEN)?;
        Ok(Self {
            sky_light,
            metas,
            data,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChangeGameState {
    pub reason: u8,
    pub value: f32,
}

impl Packet for ChangeGameState {
    const ID: i32 = 0x2b;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_u8(out, self.reason);
        write_f32(out, self.value);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            reason: read_u8(r)?,
            value: read_f32(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpawnGlobalEntity {
    pub entity_id: i32,
    pub kind: u8,
    pub pos: FixedPos,
}

impl Packet for SpawnGlobalEntity {
    const ID: i32 = 0x2c;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        write_u8(out, self.kind);
        write_fixed(out, self.pos);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            kind: read_u8(r)?,
            pos: read_fixed(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginMessage {
    pub channel: String,
    pub data: Vec<u8>,
}

impl Packet for PluginMessage {
    const ID: i32 = 0x3f;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.channel, MAX_CHANNEL_CHARS)?;
        if self.data.len() > MAX_PLUGIN_DATA {
            return Err(Error::ArrayTooLong {
                len: self.data.len(),
                max: MAX_PLUGIN_DATA,
            });
        }
        out.extend_from_slice(&self.data);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            channel: read_string(r, MAX_CHANNEL_CHARS)?,
            data: read_remaining(r, MAX_PLUGIN_DATA)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disconnect {
    pub reason: String,
}

impl Packet for Disconnect {
    const ID: i32 = 0x40;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.reason, MAX_STRING_CHARS)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            reason: read_string(r, MAX_STRING_CHARS)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetCompression {
    pub threshold: i32,
}

impl Packet for SetCompression {
    const ID: i32 = 0x46;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.threshold);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            threshold: read_var_int(r)?,
        })
    }
}

pub const MAX_METADATA: usize = 1 << 20;
pub const MAX_DESTROYED: usize = 1 << 16;

fn read_count<R: Read>(r: &mut R, max: usize) -> Result<usize> {
    let count = read_var_int(r)?;
    let count = usize::try_from(count).map_err(|_| Error::NegativeLength(i64::from(count)))?;
    if count > max {
        return Err(Error::TooManyEntries { len: count, max });
    }
    Ok(count)
}

fn read_fixed<R: Read>(r: &mut R) -> Result<FixedPos> {
    Ok(FixedPos {
        x: read_i32(r)?,
        y: read_i32(r)?,
        z: read_i32(r)?,
    })
}

fn write_fixed(out: &mut Vec<u8>, pos: FixedPos) {
    write_i32(out, pos.x);
    write_i32(out, pos.y);
    write_i32(out, pos.z);
}

fn read_velocity<R: Read>(r: &mut R) -> Result<[i16; 3]> {
    Ok([read_i16(r)?, read_i16(r)?, read_i16(r)?])
}

fn write_velocity(out: &mut Vec<u8>, v: [i16; 3]) {
    for c in v {
        write_i16(out, c);
    }
}

fn read_delta<R: Read>(r: &mut R) -> Result<[i8; 3]> {
    Ok([read_i8(r)?, read_i8(r)?, read_i8(r)?])
}

fn write_delta(out: &mut Vec<u8>, d: [i8; 3]) {
    for c in d {
        write_i8(out, c);
    }
}

const MAX_STATISTICS: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statistics {
    pub entries: Vec<(String, i32)>,
}

impl Packet for Statistics {
    const ID: i32 = 0x37;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        let count = self.entries.len();
        if count > MAX_STATISTICS {
            return Err(Error::TooManyEntries {
                len: count,
                max: MAX_STATISTICS,
            });
        }
        write_var_int(out, count as i32);
        for (key, value) in &self.entries {
            write_string(out, key, MAX_STRING_CHARS)?;
            write_var_int(out, *value);
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        let count = read_count(r, MAX_STATISTICS)?;
        let mut entries = Vec::with_capacity(count.min(256));
        for _ in 0..count {
            entries.push((read_string(r, MAX_STRING_CHARS)?, read_var_int(r)?));
        }
        Ok(Self { entries })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnPlayer {
    pub entity_id: i32,
    pub uuid: u128,
    pub pos: FixedPos,
    pub yaw: i8,
    pub pitch: i8,
    pub current_item: i16,
    pub metadata: Vec<u8>,
}

impl Packet for SpawnPlayer {
    const ID: i32 = 0x0c;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        write_uuid(out, self.uuid);
        write_fixed(out, self.pos);
        write_i8(out, self.yaw);
        write_i8(out, self.pitch);
        write_i16(out, self.current_item);
        out.extend_from_slice(&self.metadata);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            uuid: read_uuid(r)?,
            pos: read_fixed(r)?,
            yaw: read_i8(r)?,
            pitch: read_i8(r)?,
            current_item: read_i16(r)?,
            metadata: read_remaining(r, MAX_METADATA)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpawnObject {
    pub entity_id: i32,
    pub kind: u8,
    pub pos: FixedPos,
    pub pitch: i8,
    pub yaw: i8,
    pub data: i32,
    pub velocity: Option<[i16; 3]>,
}

impl Packet for SpawnObject {
    const ID: i32 = 0x0e;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        write_u8(out, self.kind);
        write_fixed(out, self.pos);
        write_i8(out, self.pitch);
        write_i8(out, self.yaw);
        write_i32(out, self.data);
        if self.data != 0 {
            write_velocity(out, self.velocity.unwrap_or_default());
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        let entity_id = read_var_int(r)?;
        let kind = read_u8(r)?;
        let pos = read_fixed(r)?;
        let pitch = read_i8(r)?;
        let yaw = read_i8(r)?;
        let data = read_i32(r)?;
        let velocity = if data != 0 {
            Some(read_velocity(r)?)
        } else {
            None
        };
        Ok(Self {
            entity_id,
            kind,
            pos,
            pitch,
            yaw,
            data,
            velocity,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttachEntity {
    pub entity_id: i32,
    pub vehicle_id: i32,
    pub leash: bool,
}

impl Packet for AttachEntity {
    const ID: i32 = 0x1b;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_i32(out, self.entity_id);
        write_i32(out, self.vehicle_id);
        write_bool(out, self.leash);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_i32(r)?,
            vehicle_id: read_i32(r)?,
            leash: read_bool(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnPainting {
    pub entity_id: i32,
    pub title: String,
    pub position: Position,
    pub direction: u8,
}

impl Packet for SpawnPainting {
    const ID: i32 = 0x10;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        write_string(out, &self.title, MAX_PAINTING_TITLE_CHARS)?;
        write_position(out, self.position);
        write_u8(out, self.direction);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            title: read_string(r, MAX_PAINTING_TITLE_CHARS)?,
            position: read_position(r)?,
            direction: read_u8(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpawnExperienceOrb {
    pub entity_id: i32,
    pub pos: FixedPos,
    pub count: i16,
}

impl Packet for SpawnExperienceOrb {
    const ID: i32 = 0x11;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        write_fixed(out, self.pos);
        write_i16(out, self.count);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            pos: read_fixed(r)?,
            count: read_i16(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnMob {
    pub entity_id: i32,
    pub kind: u8,
    pub pos: FixedPos,
    pub yaw: i8,
    pub pitch: i8,
    pub head_yaw: i8,
    pub velocity: [i16; 3],
    pub metadata: Vec<u8>,
}

impl Packet for SpawnMob {
    const ID: i32 = 0x0f;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        write_u8(out, self.kind);
        write_fixed(out, self.pos);
        write_i8(out, self.yaw);
        write_i8(out, self.pitch);
        write_i8(out, self.head_yaw);
        write_velocity(out, self.velocity);
        out.extend_from_slice(&self.metadata);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            kind: read_u8(r)?,
            pos: read_fixed(r)?,
            yaw: read_i8(r)?,
            pitch: read_i8(r)?,
            head_yaw: read_i8(r)?,
            velocity: read_velocity(r)?,
            metadata: read_remaining(r, MAX_METADATA)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityVelocity {
    pub entity_id: i32,
    pub velocity: [i16; 3],
}

impl Packet for EntityVelocity {
    const ID: i32 = 0x12;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        write_velocity(out, self.velocity);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            velocity: read_velocity(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestroyEntities {
    pub entity_ids: Vec<i32>,
}

impl Packet for DestroyEntities {
    const ID: i32 = 0x13;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        if self.entity_ids.len() > MAX_DESTROYED {
            return Err(Error::TooManyEntries {
                len: self.entity_ids.len(),
                max: MAX_DESTROYED,
            });
        }
        write_var_int(out, self.entity_ids.len() as i32);
        for &id in &self.entity_ids {
            write_var_int(out, id);
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        let count = read_count(r, MAX_DESTROYED)?;
        let mut entity_ids = Vec::with_capacity(count.min(1024));
        for _ in 0..count {
            entity_ids.push(read_var_int(r)?);
        }
        Ok(Self { entity_ids })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityRelativeMove {
    pub entity_id: i32,
    pub delta: [i8; 3],
    pub on_ground: bool,
}

impl Packet for EntityRelativeMove {
    const ID: i32 = 0x15;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        write_delta(out, self.delta);
        write_bool(out, self.on_ground);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            delta: read_delta(r)?,
            on_ground: read_bool(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityLook {
    pub entity_id: i32,
    pub yaw: i8,
    pub pitch: i8,
    pub on_ground: bool,
}

impl Packet for EntityLook {
    const ID: i32 = 0x16;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        write_i8(out, self.yaw);
        write_i8(out, self.pitch);
        write_bool(out, self.on_ground);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            yaw: read_i8(r)?,
            pitch: read_i8(r)?,
            on_ground: read_bool(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityLookAndRelativeMove {
    pub entity_id: i32,
    pub delta: [i8; 3],
    pub yaw: i8,
    pub pitch: i8,
    pub on_ground: bool,
}

impl Packet for EntityLookAndRelativeMove {
    const ID: i32 = 0x17;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        write_delta(out, self.delta);
        write_i8(out, self.yaw);
        write_i8(out, self.pitch);
        write_bool(out, self.on_ground);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            delta: read_delta(r)?,
            yaw: read_i8(r)?,
            pitch: read_i8(r)?,
            on_ground: read_bool(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityTeleport {
    pub entity_id: i32,
    pub pos: FixedPos,
    pub yaw: i8,
    pub pitch: i8,
    pub on_ground: bool,
}

impl Packet for EntityTeleport {
    const ID: i32 = 0x18;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        write_fixed(out, self.pos);
        write_i8(out, self.yaw);
        write_i8(out, self.pitch);
        write_bool(out, self.on_ground);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            pos: read_fixed(r)?,
            yaw: read_i8(r)?,
            pitch: read_i8(r)?,
            on_ground: read_bool(r)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityHeadLook {
    pub entity_id: i32,
    pub head_yaw: i8,
}

impl Packet for EntityHeadLook {
    const ID: i32 = 0x19;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.entity_id);
        write_i8(out, self.head_yaw);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            entity_id: read_var_int(r)?,
            head_yaw: read_i8(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Explosion {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub radius: f32,
    pub records: Vec<[i8; 3]>,
    pub player_motion: [f32; 3],
}

impl Explosion {
    pub fn affected_blocks(&self) -> impl Iterator<Item = (i32, i32, i32)> + '_ {
        let base_x = f64::from(self.x) as i32;
        let base_y = f64::from(self.y) as i32;
        let base_z = f64::from(self.z) as i32;
        self.records.iter().map(move |r| {
            (
                base_x.wrapping_add(i32::from(r[0])),
                base_y.wrapping_add(i32::from(r[1])),
                base_z.wrapping_add(i32::from(r[2])),
            )
        })
    }
}

impl Packet for Explosion {
    const ID: i32 = 0x27;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        if self.records.len() > MAX_EXPLOSION_RECORDS {
            return Err(Error::TooManyEntries {
                len: self.records.len(),
                max: MAX_EXPLOSION_RECORDS,
            });
        }
        write_f32(out, self.x);
        write_f32(out, self.y);
        write_f32(out, self.z);
        write_f32(out, self.radius);
        write_i32(out, self.records.len() as i32);
        for &record in &self.records {
            write_delta(out, record);
        }
        for c in self.player_motion {
            write_f32(out, c);
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        let x = read_f32(r)?;
        let y = read_f32(r)?;
        let z = read_f32(r)?;
        let radius = read_f32(r)?;
        let count = read_i32(r)?;
        let count = usize::try_from(count).map_err(|_| Error::NegativeLength(i64::from(count)))?;
        if count > MAX_EXPLOSION_RECORDS {
            return Err(Error::TooManyEntries {
                len: count,
                max: MAX_EXPLOSION_RECORDS,
            });
        }
        let mut records = Vec::with_capacity(count.min(1024));
        for _ in 0..count {
            records.push(read_delta(r)?);
        }
        Ok(Self {
            x,
            y,
            z,
            radius,
            records,
            player_motion: [read_f32(r)?, read_f32(r)?, read_f32(r)?],
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetExperience {
    pub bar: f32,
    pub level: i32,
    pub total: i32,
}

impl Packet for SetExperience {
    const ID: i32 = 0x1f;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_f32(out, self.bar);
        write_var_int(out, self.level);
        write_var_int(out, self.total);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            bar: read_f32(r)?,
            level: read_var_int(r)?,
            total: read_var_int(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourcePackSend {
    pub url: String,
    pub hash: String,
}

impl Packet for ResourcePackSend {
    const ID: i32 = 0x48;

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            url: read_string(r, 32767)?,
            hash: read_string(r, 40)?,
        })
    }

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.url, 32767)?;
        write_string(out, &self.hash, 40)
    }
}

pub const ABILITY_INVULNERABLE: u8 = 0x01;
pub const ABILITY_FLYING: u8 = 0x02;
pub const ABILITY_ALLOW_FLYING: u8 = 0x04;
pub const ABILITY_CREATIVE_MODE: u8 = 0x08;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerAbilities {
    pub flags: u8,
    pub fly_speed: f32,
    pub walk_speed: f32,
}

impl Packet for PlayerAbilities {
    const ID: i32 = 0x39;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_u8(out, self.flags);
        write_f32(out, self.fly_speed);
        write_f32(out, self.walk_speed);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        Ok(Self {
            flags: read_u8(r)?,
            fly_speed: read_f32(r)?,
            walk_speed: read_f32(r)?,
        })
    }
}

const MAX_PROPERTIES: usize = 1 << 16;
const MAX_MODIFIERS: usize = 1 << 16;
const MAX_PROPERTY_KEY_CHARS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AttributeModifier {
    pub uuid: u128,
    pub amount: f64,
    pub operation: i8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EntityProperty {
    pub key: String,
    pub value: f64,
    pub modifiers: Vec<AttributeModifier>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EntityProperties {
    pub entity_id: i32,
    pub properties: Vec<EntityProperty>,
}

impl Packet for EntityProperties {
    const ID: i32 = 0x20;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        if self.properties.len() > MAX_PROPERTIES {
            return Err(Error::TooManyEntries {
                len: self.properties.len(),
                max: MAX_PROPERTIES,
            });
        }
        write_var_int(out, self.entity_id);
        write_i32(out, self.properties.len() as i32);
        for property in &self.properties {
            if property.modifiers.len() > MAX_MODIFIERS {
                return Err(Error::TooManyEntries {
                    len: property.modifiers.len(),
                    max: MAX_MODIFIERS,
                });
            }
            write_string(out, &property.key, MAX_PROPERTY_KEY_CHARS)?;
            write_f64(out, property.value);
            write_var_int(out, property.modifiers.len() as i32);
            for modifier in &property.modifiers {
                write_uuid(out, modifier.uuid);
                write_f64(out, modifier.amount);
                write_i8(out, modifier.operation);
            }
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        let entity_id = read_var_int(r)?;
        let count = read_i32(r)?;
        let count = usize::try_from(count).map_err(|_| Error::TooManyEntries {
            len: 0,
            max: MAX_PROPERTIES,
        })?;
        if count > MAX_PROPERTIES {
            return Err(Error::TooManyEntries {
                len: count,
                max: MAX_PROPERTIES,
            });
        }
        let mut properties = Vec::with_capacity(count.min(16));
        for _ in 0..count {
            let key = read_string(r, MAX_PROPERTY_KEY_CHARS)?;
            let value = read_f64(r)?;
            let modifier_count =
                usize::try_from(read_var_int(r)?).map_err(|_| Error::TooManyEntries {
                    len: 0,
                    max: MAX_MODIFIERS,
                })?;
            if modifier_count > MAX_MODIFIERS {
                return Err(Error::TooManyEntries {
                    len: modifier_count,
                    max: MAX_MODIFIERS,
                });
            }
            let mut modifiers = Vec::with_capacity(modifier_count.min(16));
            for _ in 0..modifier_count {
                modifiers.push(AttributeModifier {
                    uuid: read_uuid(r)?,
                    amount: read_f64(r)?,
                    operation: read_i8(r)?,
                });
            }
            properties.push(EntityProperty {
                key,
                value,
                modifiers,
            });
        }
        Ok(Self {
            entity_id,
            properties,
        })
    }
}

pub const MAX_TAB_MATCHES: usize = 1 << 14;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabComplete {
    pub matches: Vec<String>,
}

impl Packet for TabComplete {
    const ID: i32 = 0x3a;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        if self.matches.len() > MAX_TAB_MATCHES {
            return Err(Error::TooManyEntries {
                len: self.matches.len(),
                max: MAX_TAB_MATCHES,
            });
        }
        write_var_int(out, self.matches.len() as i32);
        for m in &self.matches {
            write_string(out, m, MAX_STRING_CHARS)?;
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        let count = read_count(r, MAX_TAB_MATCHES)?;
        let mut matches = Vec::with_capacity(count.min(256));
        for _ in 0..count {
            matches.push(read_string(r, MAX_STRING_CHARS)?);
        }
        Ok(Self { matches })
    }
}
