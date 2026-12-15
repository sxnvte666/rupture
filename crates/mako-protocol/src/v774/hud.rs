use std::io::Read;

use super::configuration::whole_body;
use super::nbt::{Nbt, read_network_nbt, write_network_nbt};
use super::play::BlockPos;
use super::{read_count, write_count};
use crate::codec::{
    MAX_STRING_CHARS, read_bool, read_byte_array, read_f32, read_f64, read_i8, read_i32, read_i64,
    read_string, read_u8, read_uuid, read_var_int, read_var_long, write_bool, write_byte_array,
    write_f32, write_f64, write_i8, write_i32, write_i64, write_string, write_u8, write_uuid,
    write_var_int, write_var_long,
};
use crate::error::{Error, Result};
use crate::packet::Packet;

pub const SIGNATURE_LEN: usize = 256;
pub const MAX_FILTER_MASK_LONGS: usize = 1024;
pub const MAX_PREVIOUS_MESSAGES: usize = 20;
pub const MAX_ARGUMENT_SIGNATURES: usize = 64;
pub const MAX_CHAT_PARAMS: usize = 16;
pub const MAX_SERVER_ICON_BYTES: usize = 1 << 20;
pub const MAX_CHAT_KEY_BYTES: usize = 4096;
pub const MAX_CHAT_MESSAGE_CHARS: usize = 256;

pub(super) fn bounded_count(r: &mut &[u8], max: usize) -> Result<usize> {
    let n = read_var_int(r)?;
    usize::try_from(n)
        .ok()
        .filter(|&v| v <= max)
        .ok_or(Error::TooManyEntries {
            len: n.max(0) as usize,
            max,
        })
}

pub(super) fn check_len(len: usize, max: usize) -> Result<i32> {
    if len > max {
        return Err(Error::TooManyEntries { len, max });
    }
    Ok(len as i32)
}

fn read_fixed_bytes<const N: usize>(r: &mut &[u8]) -> Result<[u8; N]> {
    let mut buf = [0u8; N];
    r.read_exact(&mut buf)?;
    Ok(buf)
}

pub(super) fn read_opt_nbt(r: &mut &[u8]) -> Result<Option<Nbt>> {
    if read_bool(r)? {
        read_network_nbt(r).map(Some)
    } else {
        Ok(None)
    }
}

pub(super) fn write_opt_nbt(out: &mut Vec<u8>, value: Option<&Nbt>) -> Result<()> {
    write_bool(out, value.is_some());
    if let Some(nbt) = value {
        write_network_nbt(out, nbt)?;
    }
    Ok(())
}

pub(super) fn read_opt_plus_one(r: &mut &[u8]) -> Result<Option<i32>> {
    let raw = read_var_int(r)?;
    if raw < 0 {
        return Err(Error::NegativeLength(i64::from(raw)));
    }
    Ok((raw > 0).then_some(raw - 1))
}

pub(super) fn write_opt_plus_one(out: &mut Vec<u8>, value: Option<i32>) -> Result<()> {
    match value {
        None => write_var_int(out, 0),
        Some(id) => {
            if id < 0 {
                return Err(Error::NegativeLength(i64::from(id)));
            }
            let wire = id.checked_add(1).ok_or(Error::TooManyEntries {
                len: usize::MAX,
                max: i32::MAX as usize,
            })?;
            write_var_int(out, wire);
        }
    }
    Ok(())
}

pub(super) fn write_plus_one(out: &mut Vec<u8>, id: i32) -> Result<()> {
    write_opt_plus_one(out, Some(id))
}

#[derive(Debug, Clone, PartialEq)]
pub enum NumberFormat {
    Blank,
    Styled(Nbt),
    Fixed(Nbt),
}

impl NumberFormat {
    pub fn read(r: &mut &[u8]) -> Result<Self> {
        match read_var_int(r)? {
            0 => Ok(Self::Blank),
            1 => Ok(Self::Styled(read_network_nbt(r)?)),
            2 => Ok(Self::Fixed(read_network_nbt(r)?)),
            value => Err(Error::InvalidAction {
                what: "number format",
                value,
            }),
        }
    }

    pub fn write(&self, out: &mut Vec<u8>) -> Result<()> {
        match self {
            Self::Blank => write_var_int(out, 0),
            Self::Styled(style) => {
                write_var_int(out, 1);
                write_network_nbt(out, style)?;
            }
            Self::Fixed(value) => {
                write_var_int(out, 2);
                write_network_nbt(out, value)?;
            }
        }
        Ok(())
    }
}

pub fn read_optional_number_format(r: &mut &[u8]) -> Result<Option<NumberFormat>> {
    if read_bool(r)? {
        NumberFormat::read(r).map(Some)
    } else {
        Ok(None)
    }
}

pub fn write_optional_number_format(out: &mut Vec<u8>, value: Option<&NumberFormat>) -> Result<()> {
    write_bool(out, value.is_some());
    if let Some(fmt) = value {
        fmt.write(out)?;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChatDecoration {
    pub translation_key: String,
    pub parameters: Vec<i32>,
    pub style: Nbt,
}

impl ChatDecoration {
    pub fn read(r: &mut &[u8]) -> Result<Self> {
        let translation_key = read_string(r, MAX_STRING_CHARS)?;
        let count = bounded_count(r, MAX_CHAT_PARAMS)?;
        let mut parameters = Vec::with_capacity(count);
        for _ in 0..count {
            parameters.push(read_var_int(r)?);
        }
        let style = read_network_nbt(r)?;
        Ok(Self {
            translation_key,
            parameters,
            style,
        })
    }

    pub fn write(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.translation_key, MAX_STRING_CHARS)?;
        write_var_int(out, check_len(self.parameters.len(), MAX_CHAT_PARAMS)?);
        for &p in &self.parameters {
            write_var_int(out, p);
        }
        write_network_nbt(out, &self.style)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DirectChatType {
    pub chat: ChatDecoration,
    pub narration: ChatDecoration,
}

impl DirectChatType {
    pub fn read(r: &mut &[u8]) -> Result<Self> {
        Ok(Self {
            chat: ChatDecoration::read(r)?,
            narration: ChatDecoration::read(r)?,
        })
    }

    pub fn write(&self, out: &mut Vec<u8>) -> Result<()> {
        self.chat.write(out)?;
        self.narration.write(out)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ChatTypeHolder {
    Registry(i32),
    Direct(Box<DirectChatType>),
}

impl ChatTypeHolder {
    pub fn read(r: &mut &[u8]) -> Result<Self> {
        match read_opt_plus_one(r)? {
            Some(id) => Ok(Self::Registry(id)),
            None => Ok(Self::Direct(Box::new(DirectChatType::read(r)?))),
        }
    }

    pub fn write(&self, out: &mut Vec<u8>) -> Result<()> {
        match self {
            Self::Registry(id) => write_plus_one(out, *id),
            Self::Direct(direct) => {
                write_var_int(out, 0);
                direct.write(out)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChatTypeBound {
    pub chat_type: ChatTypeHolder,
    pub name: Nbt,
    pub target_name: Option<Nbt>,
}

impl ChatTypeBound {
    pub fn read(r: &mut &[u8]) -> Result<Self> {
        Ok(Self {
            chat_type: ChatTypeHolder::read(r)?,
            name: read_network_nbt(r)?,
            target_name: read_opt_nbt(r)?,
        })
    }

    pub fn write(&self, out: &mut Vec<u8>) -> Result<()> {
        self.chat_type.write(out)?;
        write_network_nbt(out, &self.name)?;
        write_opt_nbt(out, self.target_name.as_ref())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackedSignature {
    Id(i32),
    Full(Box<[u8; SIGNATURE_LEN]>),
}

impl PackedSignature {
    pub fn read(r: &mut &[u8]) -> Result<Self> {
        match read_opt_plus_one(r)? {
            Some(id) => Ok(Self::Id(id)),
            None => Ok(Self::Full(Box::new(read_fixed_bytes::<SIGNATURE_LEN>(r)?))),
        }
    }

    pub fn write(&self, out: &mut Vec<u8>) -> Result<()> {
        match self {
            Self::Id(id) => write_plus_one(out, *id),
            Self::Full(sig) => {
                write_var_int(out, 0);
                out.extend_from_slice(&sig[..]);
                Ok(())
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterMask {
    PassThrough,
    FullyFiltered,
    PartiallyFiltered(Vec<i64>),
}

impl FilterMask {
    pub fn read(r: &mut &[u8]) -> Result<Self> {
        match read_var_int(r)? {
            0 => Ok(Self::PassThrough),
            1 => Ok(Self::FullyFiltered),
            2 => {
                let count = bounded_count(r, MAX_FILTER_MASK_LONGS)?;
                let mut mask = Vec::with_capacity(count);
                for _ in 0..count {
                    mask.push(read_i64(r)?);
                }
                Ok(Self::PartiallyFiltered(mask))
            }
            value => Err(Error::InvalidAction {
                what: "filter mask",
                value,
            }),
        }
    }

    pub fn write(&self, out: &mut Vec<u8>) -> Result<()> {
        match self {
            Self::PassThrough => write_var_int(out, 0),
            Self::FullyFiltered => write_var_int(out, 1),
            Self::PartiallyFiltered(mask) => {
                write_var_int(out, 2);
                write_var_int(out, check_len(mask.len(), MAX_FILTER_MASK_LONGS)?);
                for &word in mask {
                    write_i64(out, word);
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CustomSound {
    pub name: String,
    pub fixed_range: Option<f32>,
}

impl CustomSound {
    pub fn read(r: &mut &[u8]) -> Result<Self> {
        let name = read_string(r, MAX_STRING_CHARS)?;
        let fixed_range = if read_bool(r)? {
            Some(read_f32(r)?)
        } else {
            None
        };
        Ok(Self { name, fixed_range })
    }

    pub fn write(&self, out: &mut Vec<u8>) -> Result<()> {
        write_string(out, &self.name, MAX_STRING_CHARS)?;
        write_bool(out, self.fixed_range.is_some());
        if let Some(range) = self.fixed_range {
            write_f32(out, range);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SoundHolder {
    Registry(i32),
    Direct(CustomSound),
}

impl SoundHolder {
    pub fn read(r: &mut &[u8]) -> Result<Self> {
        match read_opt_plus_one(r)? {
            Some(id) => Ok(Self::Registry(id)),
            None => Ok(Self::Direct(CustomSound::read(r)?)),
        }
    }

    pub fn write(&self, out: &mut Vec<u8>) -> Result<()> {
        match self {
            Self::Registry(id) => write_plus_one(out, *id),
            Self::Direct(sound) => {
                write_var_int(out, 0);
                sound.write(out)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LastSeenUpdate {
    pub offset: i32,
    pub acknowledged: [u8; 3],
    pub checksum: u8,
}

impl LastSeenUpdate {
    pub fn read(r: &mut &[u8]) -> Result<Self> {
        Ok(Self {
            offset: read_var_int(r)?,
            acknowledged: read_fixed_bytes::<3>(r)?,
            checksum: read_u8(r)?,
        })
    }

    pub fn write(self, out: &mut Vec<u8>) {
        write_var_int(out, self.offset);
        out.extend_from_slice(&self.acknowledged);
        write_u8(out, self.checksum);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArgumentSignature {
    pub name: String,
    pub signature: Box<[u8; SIGNATURE_LEN]>,
}

pub mod clientbound {
    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Animate {
        pub entity_id: i32,
        pub animation: u8,
    }

    impl Packet for Animate {
        const ID: i32 = 0x02;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity_id);
            write_u8(out, self.animation);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    entity_id: read_var_int(s)?,
                    animation: read_u8(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct BlockDestruction {
        pub entity_id: i32,
        pub location: BlockPos,
        pub stage: i8,
    }

    impl Packet for BlockDestruction {
        const ID: i32 = 0x05;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity_id);
            write_i64(out, self.location.to_packed());
            write_i8(out, self.stage);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    entity_id: read_var_int(s)?,
                    location: BlockPos::from_packed(read_i64(s)?),
                    stage: read_i8(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct BlockEvent {
        pub location: BlockPos,
        pub b0: u8,
        pub b1: u8,
        pub block_id: i32,
    }

    impl Packet for BlockEvent {
        const ID: i32 = 0x07;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_i64(out, self.location.to_packed());
            write_u8(out, self.b0);
            write_u8(out, self.b1);
            write_var_int(out, self.block_id);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    location: BlockPos::from_packed(read_i64(s)?),
                    b0: read_u8(s)?,
                    b1: read_u8(s)?,
                    block_id: read_var_int(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub enum BossBarAction {
        Add {
            title: Nbt,
            health: f32,
            color: i32,
            dividers: i32,
            flags: u8,
        },
        Remove,
        UpdateHealth(f32),
        UpdateTitle(Nbt),
        UpdateStyle {
            color: i32,
            dividers: i32,
        },
        UpdateFlags(u8),
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct BossEvent {
        pub uuid: u128,
        pub action: BossBarAction,
    }

    impl Packet for BossEvent {
        const ID: i32 = 0x09;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_uuid(out, self.uuid);
            match &self.action {
                BossBarAction::Add {
                    title,
                    health,
                    color,
                    dividers,
                    flags,
                } => {
                    write_var_int(out, 0);
                    write_network_nbt(out, title)?;
                    write_f32(out, *health);
                    write_var_int(out, *color);
                    write_var_int(out, *dividers);
                    write_u8(out, *flags);
                }
                BossBarAction::Remove => write_var_int(out, 1),
                BossBarAction::UpdateHealth(health) => {
                    write_var_int(out, 2);
                    write_f32(out, *health);
                }
                BossBarAction::UpdateTitle(title) => {
                    write_var_int(out, 3);
                    write_network_nbt(out, title)?;
                }
                BossBarAction::UpdateStyle { color, dividers } => {
                    write_var_int(out, 4);
                    write_var_int(out, *color);
                    write_var_int(out, *dividers);
                }
                BossBarAction::UpdateFlags(flags) => {
                    write_var_int(out, 5);
                    write_u8(out, *flags);
                }
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let uuid = read_uuid(s)?;
                let action = match read_var_int(s)? {
                    0 => BossBarAction::Add {
                        title: read_network_nbt(s)?,
                        health: read_f32(s)?,
                        color: read_var_int(s)?,
                        dividers: read_var_int(s)?,
                        flags: read_u8(s)?,
                    },
                    1 => BossBarAction::Remove,
                    2 => BossBarAction::UpdateHealth(read_f32(s)?),
                    3 => BossBarAction::UpdateTitle(read_network_nbt(s)?),
                    4 => BossBarAction::UpdateStyle {
                        color: read_var_int(s)?,
                        dividers: read_var_int(s)?,
                    },
                    5 => BossBarAction::UpdateFlags(read_u8(s)?),
                    value => {
                        return Err(Error::InvalidAction {
                            what: "boss bar action",
                            value,
                        });
                    }
                };
                Ok(Self { uuid, action })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ChangeDifficulty {
        pub difficulty: i32,
        pub locked: bool,
    }

    impl Packet for ChangeDifficulty {
        const ID: i32 = 0x0a;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.difficulty);
            write_bool(out, self.locked);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    difficulty: read_var_int(s)?,
                    locked: read_bool(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ClearTitles {
        pub reset_times: bool,
    }

    impl Packet for ClearTitles {
        const ID: i32 = 0x0e;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_bool(out, self.reset_times);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    reset_times: read_bool(s)?,
                })
            })
        }
    }

    pub const CHAT_SUGGESTION_ADD: i32 = 0;
    pub const CHAT_SUGGESTION_REMOVE: i32 = 1;
    pub const CHAT_SUGGESTION_SET: i32 = 2;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ChatSuggestions {
        pub action: i32,
        pub entries: Vec<String>,
    }

    impl Packet for ChatSuggestions {
        const ID: i32 = 0x17;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            if !(CHAT_SUGGESTION_ADD..=CHAT_SUGGESTION_SET).contains(&self.action) {
                return Err(Error::InvalidAction {
                    what: "chat suggestion action",
                    value: self.action,
                });
            }
            write_var_int(out, self.action);
            write_count(out, self.entries.len())?;
            for entry in &self.entries {
                write_string(out, entry, MAX_STRING_CHARS)?;
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let action = read_var_int(s)?;
                if !(CHAT_SUGGESTION_ADD..=CHAT_SUGGESTION_SET).contains(&action) {
                    return Err(Error::InvalidAction {
                        what: "chat suggestion action",
                        value: action,
                    });
                }
                let count = read_count(s, 1)?;
                let mut entries = Vec::with_capacity(count.min(256));
                for _ in 0..count {
                    entries.push(read_string(s, MAX_STRING_CHARS)?);
                }
                Ok(Self { action, entries })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct CompletionMatch {
        pub text: String,
        pub tooltip: Option<Nbt>,
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct CommandCompletions {
        pub transaction_id: i32,
        pub start: i32,
        pub length: i32,
        pub matches: Vec<CompletionMatch>,
    }

    impl Packet for CommandCompletions {
        const ID: i32 = 0x0f;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.transaction_id);
            write_var_int(out, self.start);
            write_var_int(out, self.length);
            write_count(out, self.matches.len())?;
            for completion in &self.matches {
                write_string(out, &completion.text, MAX_STRING_CHARS)?;
                write_opt_nbt(out, completion.tooltip.as_ref())?;
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let transaction_id = read_var_int(s)?;
                let start = read_var_int(s)?;
                let length = read_var_int(s)?;
                // Each match is at least a text length and a tooltip flag.
                let count = read_count(s, 2)?;
                let mut matches = Vec::with_capacity(count.min(256));
                for _ in 0..count {
                    matches.push(CompletionMatch {
                        text: read_string(s, MAX_STRING_CHARS)?,
                        tooltip: read_opt_nbt(s)?,
                    });
                }
                Ok(Self {
                    transaction_id,
                    start,
                    length,
                    matches,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct DamageEvent {
        pub entity_id: i32,
        pub source_type_id: i32,
        pub source_cause_id: Option<i32>,
        pub source_direct_id: Option<i32>,
        pub source_position: Option<[f64; 3]>,
    }

    impl Packet for DamageEvent {
        const ID: i32 = 0x19;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.entity_id);
            write_var_int(out, self.source_type_id);
            write_opt_plus_one(out, self.source_cause_id)?;
            write_opt_plus_one(out, self.source_direct_id)?;
            write_bool(out, self.source_position.is_some());
            if let Some(pos) = self.source_position {
                for v in pos {
                    write_f64(out, v);
                }
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let entity_id = read_var_int(s)?;
                let source_type_id = read_var_int(s)?;
                let source_cause_id = read_opt_plus_one(s)?;
                let source_direct_id = read_opt_plus_one(s)?;
                let source_position = if read_bool(s)? {
                    Some([read_f64(s)?, read_f64(s)?, read_f64(s)?])
                } else {
                    None
                };
                Ok(Self {
                    entity_id,
                    source_type_id,
                    source_cause_id,
                    source_direct_id,
                    source_position,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct DeleteChat {
        pub signature: PackedSignature,
    }

    impl Packet for DeleteChat {
        const ID: i32 = 0x1f;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            self.signature.write(out)
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    signature: PackedSignature::read(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct DisguisedChat {
        pub message: Nbt,
        pub chat_type: ChatTypeBound,
    }

    impl Packet for DisguisedChat {
        const ID: i32 = 0x21;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_network_nbt(out, &self.message)?;
            self.chat_type.write(out)
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    message: read_network_nbt(s)?,
                    chat_type: ChatTypeBound::read(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct InitializeBorder {
        pub center_x: f64,
        pub center_z: f64,
        pub old_diameter: f64,
        pub new_diameter: f64,
        pub lerp_time: i64,
        pub portal_teleport_boundary: i32,
        pub warning_blocks: i32,
        pub warning_time: i32,
    }

    impl Packet for InitializeBorder {
        const ID: i32 = 0x2a;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_f64(out, self.center_x);
            write_f64(out, self.center_z);
            write_f64(out, self.old_diameter);
            write_f64(out, self.new_diameter);
            write_var_long(out, self.lerp_time);
            write_var_int(out, self.portal_teleport_boundary);
            write_var_int(out, self.warning_blocks);
            write_var_int(out, self.warning_time);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    center_x: read_f64(s)?,
                    center_z: read_f64(s)?,
                    old_diameter: read_f64(s)?,
                    new_diameter: read_f64(s)?,
                    lerp_time: read_var_long(s)?,
                    portal_teleport_boundary: read_var_int(s)?,
                    warning_blocks: read_var_int(s)?,
                    warning_time: read_var_int(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct LevelEvent {
        pub event: i32,
        pub location: BlockPos,
        pub data: i32,
        pub global: bool,
    }

    impl Packet for LevelEvent {
        const ID: i32 = 0x2d;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_i32(out, self.event);
            write_i64(out, self.location.to_packed());
            write_i32(out, self.data);
            write_bool(out, self.global);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    event: read_i32(s)?,
                    location: BlockPos::from_packed(read_i64(s)?),
                    data: read_i32(s)?,
                    global: read_bool(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct PongResponse {
        pub payload: i64,
    }

    impl Packet for PongResponse {
        const ID: i32 = 0x3c;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_i64(out, self.payload);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    payload: read_i64(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct PlayerChat {
        pub global_index: i32,
        pub sender: u128,
        pub index: i32,
        pub signature: Option<Box<[u8; SIGNATURE_LEN]>>,
        pub plain_message: String,
        pub timestamp: i64,
        pub salt: i64,
        pub previous_messages: Vec<PackedSignature>,
        pub unsigned_content: Option<Nbt>,
        pub filter_mask: FilterMask,
        pub chat_type: ChatTypeBound,
    }

    impl PlayerChat {
        pub fn plain_text(&self) -> String {
            self.unsigned_content
                .as_ref()
                .map_or_else(|| self.plain_message.clone(), Nbt::plain_text)
        }
    }

    impl Packet for PlayerChat {
        const ID: i32 = 0x3f;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.global_index);
            write_uuid(out, self.sender);
            write_var_int(out, self.index);
            write_bool(out, self.signature.is_some());
            if let Some(sig) = &self.signature {
                out.extend_from_slice(&sig[..]);
            }
            write_string(out, &self.plain_message, MAX_CHAT_MESSAGE_CHARS)?;
            write_i64(out, self.timestamp);
            write_i64(out, self.salt);
            write_var_int(
                out,
                check_len(self.previous_messages.len(), MAX_PREVIOUS_MESSAGES)?,
            );
            for prev in &self.previous_messages {
                prev.write(out)?;
            }
            write_opt_nbt(out, self.unsigned_content.as_ref())?;
            self.filter_mask.write(out)?;
            self.chat_type.write(out)
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let global_index = read_var_int(s)?;
                let sender = read_uuid(s)?;
                let index = read_var_int(s)?;
                let signature = if read_bool(s)? {
                    Some(Box::new(read_fixed_bytes::<SIGNATURE_LEN>(s)?))
                } else {
                    None
                };
                let plain_message = read_string(s, MAX_CHAT_MESSAGE_CHARS)?;
                let timestamp = read_i64(s)?;
                let salt = read_i64(s)?;
                let prev_count = bounded_count(s, MAX_PREVIOUS_MESSAGES)?;
                let mut previous_messages = Vec::with_capacity(prev_count);
                for _ in 0..prev_count {
                    previous_messages.push(PackedSignature::read(s)?);
                }
                let unsigned_content = read_opt_nbt(s)?;
                let filter_mask = FilterMask::read(s)?;
                let chat_type = ChatTypeBound::read(s)?;
                Ok(Self {
                    global_index,
                    sender,
                    index,
                    signature,
                    plain_message,
                    timestamp,
                    salt,
                    previous_messages,
                    unsigned_content,
                    filter_mask,
                    chat_type,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct PlayerCombatKill {
        pub player_id: i32,
        pub message: Nbt,
    }

    impl Packet for PlayerCombatKill {
        const ID: i32 = 0x42;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.player_id);
            write_network_nbt(out, &self.message)
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    player_id: read_var_int(s)?,
                    message: read_network_nbt(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct PlayerRotation {
        pub yaw: f32,
        pub relative_yaw: bool,
        pub pitch: f32,
        pub relative_pitch: bool,
    }

    impl Packet for PlayerRotation {
        const ID: i32 = 0x47;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_f32(out, self.yaw);
            write_bool(out, self.relative_yaw);
            write_f32(out, self.pitch);
            write_bool(out, self.relative_pitch);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    yaw: read_f32(s)?,
                    relative_yaw: read_bool(s)?,
                    pitch: read_f32(s)?,
                    relative_pitch: read_bool(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ResetScore {
        pub owner: String,
        pub objective: Option<String>,
    }

    impl Packet for ResetScore {
        const ID: i32 = 0x4d;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_string(out, &self.owner, MAX_STRING_CHARS)?;
            write_bool(out, self.objective.is_some());
            if let Some(objective) = &self.objective {
                write_string(out, objective, MAX_STRING_CHARS)?;
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let owner = read_string(s, MAX_STRING_CHARS)?;
                let objective = if read_bool(s)? {
                    Some(read_string(s, MAX_STRING_CHARS)?)
                } else {
                    None
                };
                Ok(Self { owner, objective })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct ServerData {
        pub motd: Nbt,
        pub icon: Option<Vec<u8>>,
    }

    impl Packet for ServerData {
        const ID: i32 = 0x54;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_network_nbt(out, &self.motd)?;
            write_bool(out, self.icon.is_some());
            if let Some(icon) = &self.icon {
                write_byte_array(out, icon, MAX_SERVER_ICON_BYTES)?;
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let motd = read_network_nbt(s)?;
                let icon = if read_bool(s)? {
                    Some(read_byte_array(s, MAX_SERVER_ICON_BYTES)?)
                } else {
                    None
                };
                Ok(Self { motd, icon })
            })
        }
    }

    macro_rules! nbt_packet {
        ($name:ident, $id:expr, $field:ident) => {
            #[derive(Debug, Clone, PartialEq)]
            pub struct $name {
                pub $field: Nbt,
            }

            impl Packet for $name {
                const ID: i32 = $id;

                fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
                    write_network_nbt(out, &self.$field)
                }

                fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
                    whole_body(r, |s| {
                        Ok(Self {
                            $field: read_network_nbt(s)?,
                        })
                    })
                }
            }
        };
    }

    nbt_packet!(SetActionBarText, 0x55, text);
    nbt_packet!(SetSubtitleText, 0x6e, text);
    nbt_packet!(SetTitleText, 0x70, text);

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct SetBorderCenter {
        pub x: f64,
        pub z: f64,
    }

    impl Packet for SetBorderCenter {
        const ID: i32 = 0x56;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_f64(out, self.x);
            write_f64(out, self.z);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    x: read_f64(s)?,
                    z: read_f64(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct SetBorderLerpSize {
        pub old_diameter: f64,
        pub new_diameter: f64,
        pub lerp_time: i64,
    }

    impl Packet for SetBorderLerpSize {
        const ID: i32 = 0x57;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_f64(out, self.old_diameter);
            write_f64(out, self.new_diameter);
            write_var_long(out, self.lerp_time);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    old_diameter: read_f64(s)?,
                    new_diameter: read_f64(s)?,
                    lerp_time: read_var_long(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct SetBorderSize {
        pub diameter: f64,
    }

    impl Packet for SetBorderSize {
        const ID: i32 = 0x58;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_f64(out, self.diameter);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    diameter: read_f64(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct SetBorderWarningDelay {
        pub warning_time: i32,
    }

    impl Packet for SetBorderWarningDelay {
        const ID: i32 = 0x59;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.warning_time);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    warning_time: read_var_int(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct SetBorderWarningDistance {
        pub warning_blocks: i32,
    }

    impl Packet for SetBorderWarningDistance {
        const ID: i32 = 0x5a;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.warning_blocks);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    warning_blocks: read_var_int(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct SetCamera {
        pub camera_id: i32,
    }

    impl Packet for SetCamera {
        const ID: i32 = 0x5b;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.camera_id);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    camera_id: read_var_int(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct SetDisplayObjective {
        pub slot: i32,
        pub objective: String,
    }

    impl Packet for SetDisplayObjective {
        const ID: i32 = 0x60;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.slot);
            write_string(out, &self.objective, MAX_STRING_CHARS)
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    slot: read_var_int(s)?,
                    objective: read_string(s, MAX_STRING_CHARS)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub enum ObjectiveAction {
        Create {
            display_name: Nbt,
            render_type: i32,
            number_format: Option<NumberFormat>,
        },
        Remove,
        Update {
            display_name: Nbt,
            render_type: i32,
            number_format: Option<NumberFormat>,
        },
    }

    fn read_objective_fields(r: &mut &[u8]) -> Result<(Nbt, i32, Option<NumberFormat>)> {
        Ok((
            read_network_nbt(r)?,
            read_var_int(r)?,
            read_optional_number_format(r)?,
        ))
    }

    fn write_objective_fields(
        out: &mut Vec<u8>,
        action: i8,
        display_name: &Nbt,
        render_type: i32,
        number_format: Option<&NumberFormat>,
    ) -> Result<()> {
        write_i8(out, action);
        write_network_nbt(out, display_name)?;
        write_var_int(out, render_type);
        write_optional_number_format(out, number_format)
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct SetObjective {
        pub name: String,
        pub action: ObjectiveAction,
    }

    impl Packet for SetObjective {
        const ID: i32 = 0x68;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_string(out, &self.name, MAX_STRING_CHARS)?;
            match &self.action {
                ObjectiveAction::Create {
                    display_name,
                    render_type,
                    number_format,
                } => write_objective_fields(
                    out,
                    0,
                    display_name,
                    *render_type,
                    number_format.as_ref(),
                ),
                ObjectiveAction::Remove => {
                    write_i8(out, 1);
                    Ok(())
                }
                ObjectiveAction::Update {
                    display_name,
                    render_type,
                    number_format,
                } => write_objective_fields(
                    out,
                    2,
                    display_name,
                    *render_type,
                    number_format.as_ref(),
                ),
            }
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let name = read_string(s, MAX_STRING_CHARS)?;
                let action = match read_i8(s)? {
                    0 => {
                        let (display_name, render_type, number_format) = read_objective_fields(s)?;
                        ObjectiveAction::Create {
                            display_name,
                            render_type,
                            number_format,
                        }
                    }
                    1 => ObjectiveAction::Remove,
                    2 => {
                        let (display_name, render_type, number_format) = read_objective_fields(s)?;
                        ObjectiveAction::Update {
                            display_name,
                            render_type,
                            number_format,
                        }
                    }
                    value => {
                        return Err(Error::InvalidAction {
                            what: "objective action",
                            value: i32::from(value),
                        });
                    }
                };
                Ok(Self { name, action })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct TeamParameters {
        pub display_name: Nbt,
        pub flags: u8,
        pub name_tag_visibility: i32,
        pub collision_rule: i32,
        pub color: i32,
        pub prefix: Nbt,
        pub suffix: Nbt,
    }

    impl TeamParameters {
        fn read(r: &mut &[u8]) -> Result<Self> {
            Ok(Self {
                display_name: read_network_nbt(r)?,
                flags: read_u8(r)?,
                name_tag_visibility: read_var_int(r)?,
                collision_rule: read_var_int(r)?,
                color: read_var_int(r)?,
                prefix: read_network_nbt(r)?,
                suffix: read_network_nbt(r)?,
            })
        }

        fn write(&self, out: &mut Vec<u8>) -> Result<()> {
            write_network_nbt(out, &self.display_name)?;
            write_u8(out, self.flags);
            write_var_int(out, self.name_tag_visibility);
            write_var_int(out, self.collision_rule);
            write_var_int(out, self.color);
            write_network_nbt(out, &self.prefix)?;
            write_network_nbt(out, &self.suffix)
        }
    }

    fn read_team_players(r: &mut &[u8]) -> Result<Vec<String>> {
        let count = read_count(r, 1)?;
        let mut players = Vec::with_capacity(count.min(64));
        for _ in 0..count {
            players.push(read_string(r, MAX_STRING_CHARS)?);
        }
        Ok(players)
    }

    fn write_team_players(out: &mut Vec<u8>, players: &[String]) -> Result<()> {
        write_count(out, players.len())?;
        for player in players {
            write_string(out, player, MAX_STRING_CHARS)?;
        }
        Ok(())
    }

    #[derive(Debug, Clone, PartialEq)]
    pub enum TeamAction {
        Create {
            parameters: Box<TeamParameters>,
            players: Vec<String>,
        },
        Remove,
        Update(Box<TeamParameters>),
        AddPlayers(Vec<String>),
        RemovePlayers(Vec<String>),
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct SetPlayerTeam {
        pub name: String,
        pub action: TeamAction,
    }

    impl Packet for SetPlayerTeam {
        const ID: i32 = 0x6b;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_string(out, &self.name, MAX_STRING_CHARS)?;
            match &self.action {
                TeamAction::Create {
                    parameters,
                    players,
                } => {
                    write_i8(out, 0);
                    parameters.write(out)?;
                    write_team_players(out, players)?;
                }
                TeamAction::Remove => write_i8(out, 1),
                TeamAction::Update(parameters) => {
                    write_i8(out, 2);
                    parameters.write(out)?;
                }
                TeamAction::AddPlayers(players) => {
                    write_i8(out, 3);
                    write_team_players(out, players)?;
                }
                TeamAction::RemovePlayers(players) => {
                    write_i8(out, 4);
                    write_team_players(out, players)?;
                }
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let name = read_string(s, MAX_STRING_CHARS)?;
                let action = match read_i8(s)? {
                    0 => TeamAction::Create {
                        parameters: Box::new(TeamParameters::read(s)?),
                        players: read_team_players(s)?,
                    },
                    1 => TeamAction::Remove,
                    2 => TeamAction::Update(Box::new(TeamParameters::read(s)?)),
                    3 => TeamAction::AddPlayers(read_team_players(s)?),
                    4 => TeamAction::RemovePlayers(read_team_players(s)?),
                    value => {
                        return Err(Error::InvalidAction {
                            what: "team action",
                            value: i32::from(value),
                        });
                    }
                };
                Ok(Self { name, action })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct SetScore {
        pub owner: String,
        pub objective: String,
        pub score: i32,
        pub display: Option<Nbt>,
        pub number_format: Option<NumberFormat>,
    }

    impl Packet for SetScore {
        const ID: i32 = 0x6c;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_string(out, &self.owner, MAX_STRING_CHARS)?;
            write_string(out, &self.objective, MAX_STRING_CHARS)?;
            write_var_int(out, self.score);
            write_opt_nbt(out, self.display.as_ref())?;
            write_optional_number_format(out, self.number_format.as_ref())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    owner: read_string(s, MAX_STRING_CHARS)?,
                    objective: read_string(s, MAX_STRING_CHARS)?,
                    score: read_var_int(s)?,
                    display: read_opt_nbt(s)?,
                    number_format: read_optional_number_format(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct SetTitlesAnimation {
        pub fade_in: i32,
        pub stay: i32,
        pub fade_out: i32,
    }

    impl Packet for SetTitlesAnimation {
        const ID: i32 = 0x71;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_i32(out, self.fade_in);
            write_i32(out, self.stay);
            write_i32(out, self.fade_out);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    fade_in: read_i32(s)?,
                    stay: read_i32(s)?,
                    fade_out: read_i32(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct SoundEntity {
        pub sound: SoundHolder,
        pub source: i32,
        pub entity_id: i32,
        pub volume: f32,
        pub pitch: f32,
        pub seed: i64,
    }

    impl Packet for SoundEntity {
        const ID: i32 = 0x72;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            self.sound.write(out)?;
            write_var_int(out, self.source);
            write_var_int(out, self.entity_id);
            write_f32(out, self.volume);
            write_f32(out, self.pitch);
            write_i64(out, self.seed);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    sound: SoundHolder::read(s)?,
                    source: read_var_int(s)?,
                    entity_id: read_var_int(s)?,
                    volume: read_f32(s)?,
                    pitch: read_f32(s)?,
                    seed: read_i64(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct Sound {
        pub sound: SoundHolder,
        pub source: i32,
        pub x: i32,
        pub y: i32,
        pub z: i32,
        pub volume: f32,
        pub pitch: f32,
        pub seed: i64,
    }

    impl Packet for Sound {
        const ID: i32 = 0x73;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            self.sound.write(out)?;
            write_var_int(out, self.source);
            write_i32(out, self.x);
            write_i32(out, self.y);
            write_i32(out, self.z);
            write_f32(out, self.volume);
            write_f32(out, self.pitch);
            write_i64(out, self.seed);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    sound: SoundHolder::read(s)?,
                    source: read_var_int(s)?,
                    x: read_i32(s)?,
                    y: read_i32(s)?,
                    z: read_i32(s)?,
                    volume: read_f32(s)?,
                    pitch: read_f32(s)?,
                    seed: read_i64(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct StatisticEntry {
        pub category_id: i32,
        pub statistic_id: i32,
        pub value: i32,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Statistics {
        pub entries: Vec<StatisticEntry>,
    }

    impl Packet for Statistics {
        const ID: i32 = 0x03;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_count(out, self.entries.len())?;
            for entry in &self.entries {
                write_var_int(out, entry.category_id);
                write_var_int(out, entry.statistic_id);
                write_var_int(out, entry.value);
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                // Each entry is three VarInts.
                let count = read_count(s, 3)?;
                let mut entries = Vec::with_capacity(count.min(1024));
                for _ in 0..count {
                    entries.push(StatisticEntry {
                        category_id: read_var_int(s)?,
                        statistic_id: read_var_int(s)?,
                        value: read_var_int(s)?,
                    });
                }
                Ok(Self { entries })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct StopSound {
        pub source: Option<i32>,
        pub sound: Option<String>,
    }

    impl Packet for StopSound {
        const ID: i32 = 0x75;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            let flags = u8::from(self.source.is_some()) | (u8::from(self.sound.is_some()) << 1);
            write_u8(out, flags);
            if let Some(source) = self.source {
                write_var_int(out, source);
            }
            if let Some(sound) = &self.sound {
                write_string(out, sound, MAX_STRING_CHARS)?;
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let flags = read_u8(s)?;
                let source = if flags & 1 != 0 {
                    Some(read_var_int(s)?)
                } else {
                    None
                };
                let sound = if flags & 2 != 0 {
                    Some(read_string(s, MAX_STRING_CHARS)?)
                } else {
                    None
                };
                Ok(Self { source, sound })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct TabList {
        pub header: Nbt,
        pub footer: Nbt,
    }

    impl Packet for TabList {
        const ID: i32 = 0x78;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_network_nbt(out, &self.header)?;
            write_network_nbt(out, &self.footer)
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    header: read_network_nbt(s)?,
                    footer: read_network_nbt(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct TakeItemEntity {
        pub item_entity_id: i32,
        pub collector_id: i32,
        pub amount: i32,
    }

    impl Packet for TakeItemEntity {
        const ID: i32 = 0x7a;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.item_entity_id);
            write_var_int(out, self.collector_id);
            write_var_int(out, self.amount);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    item_entity_id: read_var_int(s)?,
                    collector_id: read_var_int(s)?,
                    amount: read_var_int(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct TickingState {
        pub tick_rate: f32,
        pub is_frozen: bool,
    }

    impl Packet for TickingState {
        const ID: i32 = 0x7d;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_f32(out, self.tick_rate);
            write_bool(out, self.is_frozen);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    tick_rate: read_f32(s)?,
                    is_frozen: read_bool(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct TickingStep {
        pub steps: i32,
    }

    impl Packet for TickingStep {
        const ID: i32 = 0x7e;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.steps);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    steps: read_var_int(s)?,
                })
            })
        }
    }
}

pub mod serverbound {
    use super::super::configuration::serverbound::ClientInformation as ConfigClientInfo;
    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ChatAck {
        pub offset: i32,
    }

    impl Packet for ChatAck {
        const ID: i32 = 0x05;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.offset);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    offset: read_var_int(s)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct TabComplete {
        pub transaction_id: i32,
        pub text: String,
    }

    impl Packet for TabComplete {
        const ID: i32 = 0x0e;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, self.transaction_id);
            write_string(out, &self.text, MAX_STRING_CHARS)?;
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    transaction_id: read_var_int(s)?,
                    text: read_string(s, MAX_STRING_CHARS)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ChatCommandSigned {
        pub command: String,
        pub timestamp: i64,
        pub salt: i64,
        pub argument_signatures: Vec<ArgumentSignature>,
        pub last_seen: LastSeenUpdate,
    }

    impl Packet for ChatCommandSigned {
        const ID: i32 = 0x07;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_string(out, &self.command, MAX_CHAT_MESSAGE_CHARS)?;
            write_i64(out, self.timestamp);
            write_i64(out, self.salt);
            write_var_int(
                out,
                check_len(self.argument_signatures.len(), MAX_ARGUMENT_SIGNATURES)?,
            );
            for arg in &self.argument_signatures {
                write_string(out, &arg.name, MAX_STRING_CHARS)?;
                out.extend_from_slice(&arg.signature[..]);
            }
            self.last_seen.write(out);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let command = read_string(s, MAX_CHAT_MESSAGE_CHARS)?;
                let timestamp = read_i64(s)?;
                let salt = read_i64(s)?;
                let count = bounded_count(s, MAX_ARGUMENT_SIGNATURES)?;
                let mut argument_signatures = Vec::with_capacity(count);
                for _ in 0..count {
                    argument_signatures.push(ArgumentSignature {
                        name: read_string(s, MAX_STRING_CHARS)?,
                        signature: Box::new(read_fixed_bytes::<SIGNATURE_LEN>(s)?),
                    });
                }
                let last_seen = LastSeenUpdate::read(s)?;
                Ok(Self {
                    command,
                    timestamp,
                    salt,
                    argument_signatures,
                    last_seen,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ChatMessage {
        pub message: String,
        pub timestamp: i64,
        pub salt: i64,
        pub signature: Option<Box<[u8; SIGNATURE_LEN]>>,
        pub last_seen: LastSeenUpdate,
    }

    impl Packet for ChatMessage {
        const ID: i32 = 0x08;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_string(out, &self.message, MAX_CHAT_MESSAGE_CHARS)?;
            write_i64(out, self.timestamp);
            write_i64(out, self.salt);
            write_bool(out, self.signature.is_some());
            if let Some(sig) = &self.signature {
                out.extend_from_slice(&sig[..]);
            }
            self.last_seen.write(out);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let message = read_string(s, MAX_CHAT_MESSAGE_CHARS)?;
                let timestamp = read_i64(s)?;
                let salt = read_i64(s)?;
                let signature = if read_bool(s)? {
                    Some(Box::new(read_fixed_bytes::<SIGNATURE_LEN>(s)?))
                } else {
                    None
                };
                let last_seen = LastSeenUpdate::read(s)?;
                Ok(Self {
                    message,
                    timestamp,
                    salt,
                    signature,
                    last_seen,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ChatSessionUpdate {
        pub session_id: u128,
        pub expires_at: i64,
        pub public_key: Vec<u8>,
        pub key_signature: Vec<u8>,
    }

    impl Packet for ChatSessionUpdate {
        const ID: i32 = 0x09;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_uuid(out, self.session_id);
            write_i64(out, self.expires_at);
            write_byte_array(out, &self.public_key, MAX_CHAT_KEY_BYTES)?;
            write_byte_array(out, &self.key_signature, MAX_CHAT_KEY_BYTES)
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    session_id: read_uuid(s)?,
                    expires_at: read_i64(s)?,
                    public_key: read_byte_array(s, MAX_CHAT_KEY_BYTES)?,
                    key_signature: read_byte_array(s, MAX_CHAT_KEY_BYTES)?,
                })
            })
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ClientInformation(pub ConfigClientInfo);

    impl Packet for ClientInformation {
        const ID: i32 = 0x0d;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            self.0.write_fields(out)
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| ConfigClientInfo::read_fields(s)).map(Self)
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct PingRequest {
        pub payload: i64,
    }

    impl Packet for PingRequest {
        const ID: i32 = 0x25;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_i64(out, self.payload);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                Ok(Self {
                    payload: read_i64(s)?,
                })
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::clientbound as cb;
    use super::serverbound as sb;
    use super::*;

    #[test]
    fn team_with_ten_thousand_members_decodes() {
        let players: Vec<String> = (0..10_000).map(|i| format!("player{i}")).collect();
        let packet = cb::SetPlayerTeam {
            name: "lobby".into(),
            action: cb::TeamAction::AddPlayers(players),
        };
        let decoded = cb::SetPlayerTeam::decode(&packet.encode().unwrap()).unwrap();
        assert!(matches!(&decoded.action, cb::TeamAction::AddPlayers(p) if p.len() == 10_000));
        assert_eq!(decoded, packet);

        let mut lying = vec![cb::SetPlayerTeam::ID as u8];
        write_string(&mut lying, "t", MAX_STRING_CHARS).unwrap();
        write_i8(&mut lying, 3);
        write_var_int(&mut lying, i32::MAX);
        lying.extend_from_slice(&[1, b'a', 1, b'b']);
        assert!(matches!(
            cb::SetPlayerTeam::decode(&lying),
            Err(Error::TooManyEntries { max: 4, .. })
        ));
    }

    #[test]
    fn big_suggestion_completion_and_statistics_lists_decode() {
        let entries: Vec<String> = (0..6000).map(|i| format!("name{i}")).collect();
        round_trip(cb::ChatSuggestions {
            action: cb::CHAT_SUGGESTION_ADD,
            entries: entries.clone(),
        });
        round_trip(cb::CommandCompletions {
            transaction_id: 1,
            start: 0,
            length: 0,
            matches: entries
                .into_iter()
                .map(|text| cb::CompletionMatch {
                    text,
                    tooltip: None,
                })
                .collect(),
        });
        round_trip(cb::Statistics {
            entries: (0..70_000)
                .map(|i| cb::StatisticEntry {
                    category_id: 1,
                    statistic_id: i,
                    value: i,
                })
                .collect(),
        });
    }

    fn round_trip<P: Packet + PartialEq + std::fmt::Debug>(packet: P) {
        let encoded = packet.encode().unwrap();
        assert_eq!(P::decode(&encoded).unwrap(), packet);
    }

    fn text(s: &str) -> Nbt {
        Nbt::String(s.into())
    }

    #[test]
    fn boss_bar_all_actions_round_trip() {
        let uuid = 0x0102_0304_0506_0708_090a_0b0c_0d0e_0f10;
        for action in [
            cb::BossBarAction::Add {
                title: text("Wither"),
                health: 0.75,
                color: 5,
                dividers: 2,
                flags: 0x05,
            },
            cb::BossBarAction::Remove,
            cb::BossBarAction::UpdateHealth(0.25),
            cb::BossBarAction::UpdateTitle(text("Phase 2")),
            cb::BossBarAction::UpdateStyle {
                color: 2,
                dividers: 4,
            },
            cb::BossBarAction::UpdateFlags(0x03),
        ] {
            round_trip(cb::BossEvent { uuid, action });
        }
    }

    #[test]
    fn scoreboard_and_team_packets_round_trip() {
        round_trip(cb::SetDisplayObjective {
            slot: 1,
            objective: "sidebar".into(),
        });

        for format in [
            None,
            Some(NumberFormat::Blank),
            Some(NumberFormat::Styled(Nbt::Compound(vec![(
                "color".into(),
                text("gold"),
            )]))),
            Some(NumberFormat::Fixed(text("PTS"))),
        ] {
            round_trip(cb::SetObjective {
                name: "obj".into(),
                action: cb::ObjectiveAction::Create {
                    display_name: text("Score"),
                    render_type: 0,
                    number_format: format.clone(),
                },
            });
            round_trip(cb::SetObjective {
                name: "obj".into(),
                action: cb::ObjectiveAction::Update {
                    display_name: text("Score 2"),
                    render_type: 1,
                    number_format: format.clone(),
                },
            });
            round_trip(cb::SetScore {
                owner: "PlayerOne".into(),
                objective: "obj".into(),
                score: 42,
                display: Some(text("P1")),
                number_format: format,
            });
        }
        round_trip(cb::SetObjective {
            name: "obj".into(),
            action: cb::ObjectiveAction::Remove,
        });
        round_trip(cb::ResetScore {
            owner: "PlayerOne".into(),
            objective: None,
        });
        round_trip(cb::ResetScore {
            owner: "PlayerOne".into(),
            objective: Some("obj".into()),
        });

        let params = cb::TeamParameters {
            display_name: text("Red"),
            flags: 0x03,
            name_tag_visibility: 2,
            collision_rule: 1,
            color: 12,
            prefix: text("[R] "),
            suffix: text(" *"),
        };
        round_trip(cb::SetPlayerTeam {
            name: "red".into(),
            action: cb::TeamAction::Create {
                parameters: Box::new(params.clone()),
                players: vec!["Alex".into(), "Steve".into()],
            },
        });
        round_trip(cb::SetPlayerTeam {
            name: "red".into(),
            action: cb::TeamAction::Update(Box::new(params)),
        });
        round_trip(cb::SetPlayerTeam {
            name: "red".into(),
            action: cb::TeamAction::AddPlayers(vec!["Notch".into()]),
        });
        round_trip(cb::SetPlayerTeam {
            name: "red".into(),
            action: cb::TeamAction::RemovePlayers(vec!["Steve".into()]),
        });
        round_trip(cb::SetPlayerTeam {
            name: "red".into(),
            action: cb::TeamAction::Remove,
        });

        let mut raw = Vec::new();
        raw.push(0x6b);
        write_string(&mut raw, "blue", MAX_STRING_CHARS).unwrap();
        write_i8(&mut raw, 0);
        write_network_nbt(&mut raw, &text("Blue")).unwrap();
        write_u8(&mut raw, 1);
        write_var_int(&mut raw, 0);
        write_var_int(&mut raw, 1);
        write_var_int(&mut raw, 21);
        write_network_nbt(&mut raw, &text("")).unwrap();
        write_network_nbt(&mut raw, &text("")).unwrap();
        write_var_int(&mut raw, 0);
        let decoded = cb::SetPlayerTeam::decode(&raw).unwrap();
        assert!(matches!(
            decoded.action,
            cb::TeamAction::Create { ref parameters, ref players }
            if parameters.flags == 1 && parameters.color == 21 && players.is_empty()
        ));
    }

    #[test]
    fn chat_packets_round_trip() {
        let sig = Box::new([0x5a; SIGNATURE_LEN]);
        let direct_chat = ChatTypeHolder::Direct(Box::new(DirectChatType {
            chat: ChatDecoration {
                translation_key: "chat.type.text".into(),
                parameters: vec![1, 0],
                style: Nbt::Compound(Vec::new()),
            },
            narration: ChatDecoration {
                translation_key: "chat.type.text.narrate".into(),
                parameters: vec![1, 0],
                style: Nbt::Compound(Vec::new()),
            },
        }));

        for (filter_mask, chat_type, unsigned_content, signature) in [
            (
                FilterMask::PassThrough,
                ChatTypeHolder::Registry(0),
                None,
                None,
            ),
            (
                FilterMask::FullyFiltered,
                direct_chat.clone(),
                Some(text("formatted")),
                Some(sig.clone()),
            ),
            (
                FilterMask::PartiallyFiltered(vec![0b1010, -1]),
                ChatTypeHolder::Registry(3),
                Some(Nbt::Compound(vec![("text".into(), text("hello"))])),
                Some(sig.clone()),
            ),
        ] {
            let chat = cb::PlayerChat {
                global_index: 9,
                sender: 0xaaaa_bbbb_cccc_dddd_eeee_ffff_1111_2222,
                index: 4,
                signature,
                plain_message: "hi there".into(),
                timestamp: 1_700_000_000_000,
                salt: -42,
                previous_messages: vec![PackedSignature::Id(2), PackedSignature::Full(sig.clone())],
                unsigned_content,
                filter_mask,
                chat_type: ChatTypeBound {
                    chat_type,
                    name: text("Alex"),
                    target_name: Some(text("Steve")),
                },
            };
            round_trip(chat);
        }

        let plain = cb::PlayerChat {
            global_index: 0,
            sender: 1,
            index: 0,
            signature: None,
            plain_message: "raw msg".into(),
            timestamp: 0,
            salt: 0,
            previous_messages: Vec::new(),
            unsigned_content: None,
            filter_mask: FilterMask::PassThrough,
            chat_type: ChatTypeBound {
                chat_type: ChatTypeHolder::Registry(0),
                name: text("Alex"),
                target_name: None,
            },
        };
        assert_eq!(plain.plain_text(), "raw msg");

        round_trip(cb::DisguisedChat {
            message: text("announcement"),
            chat_type: ChatTypeBound {
                chat_type: direct_chat,
                name: text("Server"),
                target_name: None,
            },
        });
        round_trip(cb::DeleteChat {
            signature: PackedSignature::Id(7),
        });
        round_trip(cb::DeleteChat {
            signature: PackedSignature::Full(sig.clone()),
        });

        round_trip(sb::ChatAck { offset: 5 });
        round_trip(sb::ChatMessage {
            message: "gg".into(),
            timestamp: 1234,
            salt: 5678,
            signature: Some(sig.clone()),
            last_seen: LastSeenUpdate {
                offset: 3,
                acknowledged: [0x1f, 0x00, 0x04],
                checksum: 0xab,
            },
        });
        round_trip(sb::ChatCommandSigned {
            command: "msg Alex hi".into(),
            timestamp: 9999,
            salt: -1,
            argument_signatures: vec![ArgumentSignature {
                name: "message".into(),
                signature: sig,
            }],
            last_seen: LastSeenUpdate::default(),
        });
        round_trip(sb::ChatSessionUpdate {
            session_id: 0x1234,
            expires_at: 1_800_000_000_000,
            public_key: vec![1, 2, 3],
            key_signature: vec![4, 5, 6, 7],
        });
    }

    #[test]
    fn sound_border_title_ticking_and_misc_packets_round_trip() {
        round_trip(cb::Sound {
            sound: SoundHolder::Registry(14),
            source: 7,
            x: 100,
            y: 512,
            z: -24,
            volume: 1.0,
            pitch: 1.2,
            seed: -999,
        });
        round_trip(cb::SoundEntity {
            sound: SoundHolder::Direct(CustomSound {
                name: "minecraft:custom.hit".into(),
                fixed_range: Some(16.0),
            }),
            source: 10,
            entity_id: 77,
            volume: 0.8,
            pitch: 0.9,
            seed: 42,
        });

        let custom_sound_wire = [
            0x73u8, 0, 14, b'm', b'i', b'n', b'e', b'c', b'r', b'a', b'f', b't', b':', b't', b'e',
            b's', b't', 0, 8, 0, 0, 0, 16, 0, 0, 0, 32, 0, 0, 0, 48, 0x3f, 0x80, 0, 0, 0x3f, 0x80,
            0, 0, 0, 0, 0, 0, 0, 0, 0, 99,
        ];
        let parsed = cb::Sound::decode(&custom_sound_wire).unwrap();
        assert_eq!(parsed.source, 8);
        assert_eq!((parsed.x, parsed.y, parsed.z), (16, 32, 48));
        assert_eq!(parsed.seed, 99);
        assert_eq!(parsed.encode().unwrap(), custom_sound_wire);

        for (source, sound) in [
            (None, None),
            (Some(1), None),
            (None, Some("minecraft:music.game".into())),
            (Some(4), Some("minecraft:block.anvil.land".into())),
        ] {
            round_trip(cb::StopSound { source, sound });
        }

        round_trip(cb::InitializeBorder {
            center_x: 10.5,
            center_z: -20.5,
            old_diameter: 1000.0,
            new_diameter: 200.0,
            lerp_time: 5_000_000_000,
            portal_teleport_boundary: 29_999_984,
            warning_blocks: 10,
            warning_time: 30,
        });
        round_trip(cb::SetBorderCenter { x: 1.0, z: -2.0 });
        round_trip(cb::SetBorderLerpSize {
            old_diameter: 500.0,
            new_diameter: 100.0,
            lerp_time: 4_000_000_000,
        });
        round_trip(cb::SetBorderSize { diameter: 250.0 });
        round_trip(cb::SetBorderWarningDelay { warning_time: 12 });
        round_trip(cb::SetBorderWarningDistance { warning_blocks: 8 });

        round_trip(cb::Animate {
            entity_id: 5,
            animation: 3,
        });
        round_trip(cb::BlockDestruction {
            entity_id: 9,
            location: BlockPos {
                x: -12,
                y: 64,
                z: 88,
            },
            stage: 6,
        });
        round_trip(cb::BlockEvent {
            location: BlockPos { x: 1, y: 2, z: 3 },
            b0: 1,
            b1: 4,
            block_id: 91,
        });
        round_trip(cb::ChangeDifficulty {
            difficulty: 2,
            locked: true,
        });
        round_trip(cb::ClearTitles { reset_times: true });
        round_trip(cb::DamageEvent {
            entity_id: 15,
            source_type_id: 4,
            source_cause_id: Some(0),
            source_direct_id: None,
            source_position: Some([1.5, 64.0, -3.5]),
        });
        round_trip(cb::DamageEvent {
            entity_id: 15,
            source_type_id: 1,
            source_cause_id: None,
            source_direct_id: Some(12),
            source_position: None,
        });
        round_trip(cb::LevelEvent {
            event: 2001,
            location: BlockPos {
                x: -5,
                y: 70,
                z: 10,
            },
            data: 42,
            global: false,
        });
        round_trip(cb::PongResponse { payload: 0x55aa });
        round_trip(cb::PlayerCombatKill {
            player_id: 1,
            message: text("You died"),
        });
        round_trip(cb::PlayerRotation {
            yaw: 90.0,
            relative_yaw: true,
            pitch: -45.0,
            relative_pitch: false,
        });
        round_trip(cb::ServerData {
            motd: text("Mako PvP"),
            icon: Some(vec![0x89, 0x50, 0x4e, 0x47]),
        });
        round_trip(cb::ServerData {
            motd: text("Plain"),
            icon: None,
        });
        round_trip(cb::SetActionBarText { text: text("AB") });
        round_trip(cb::SetSubtitleText { text: text("Sub") });
        round_trip(cb::SetTitleText {
            text: text("Title"),
        });
        round_trip(cb::SetTitlesAnimation {
            fade_in: 5,
            stay: 40,
            fade_out: 10,
        });
        round_trip(cb::SetCamera { camera_id: 33 });
        round_trip(cb::TabList {
            header: text("Header"),
            footer: text("Footer"),
        });
        round_trip(cb::TakeItemEntity {
            item_entity_id: 101,
            collector_id: 1,
            amount: 16,
        });
        round_trip(cb::TickingState {
            tick_rate: 20.0,
            is_frozen: false,
        });
        round_trip(cb::TickingStep { steps: 10 });

        round_trip(sb::ClientInformation(Default::default()));
        round_trip(sb::PingRequest { payload: -77 });
    }

    #[test]
    fn malformed_and_oversized_hud_packets_fail() {
        let mut bad_boss = vec![cb::BossEvent::ID as u8];
        bad_boss.extend_from_slice(&[0u8; 16]);
        write_var_int(&mut bad_boss, 9);
        assert!(matches!(
            cb::BossEvent::decode(&bad_boss),
            Err(Error::InvalidAction {
                what: "boss bar action",
                value: 9
            })
        ));

        let mut bad_obj = vec![cb::SetObjective::ID as u8];
        write_string(&mut bad_obj, "o", MAX_STRING_CHARS).unwrap();
        write_i8(&mut bad_obj, 7);
        assert!(matches!(
            cb::SetObjective::decode(&bad_obj),
            Err(Error::InvalidAction {
                what: "objective action",
                value: 7
            })
        ));

        let mut bad_team = vec![cb::SetPlayerTeam::ID as u8];
        write_string(&mut bad_team, "t", MAX_STRING_CHARS).unwrap();
        write_i8(&mut bad_team, 3);
        write_var_int(&mut bad_team, i32::MAX);
        assert!(matches!(
            cb::SetPlayerTeam::decode(&bad_team),
            Err(Error::TooManyEntries { .. })
        ));

        let mut bad_sound = vec![cb::Sound::ID as u8];
        write_var_int(&mut bad_sound, -1);
        assert!(matches!(
            cb::Sound::decode(&bad_sound),
            Err(Error::NegativeLength(-1))
        ));

        let bad_damage = cb::DamageEvent {
            entity_id: 1,
            source_type_id: 0,
            source_cause_id: Some(-2),
            source_direct_id: None,
            source_position: None,
        };
        assert!(matches!(
            bad_damage.encode(),
            Err(Error::NegativeLength(-2))
        ));
    }

    #[test]
    fn statistics_decodes_byte_exact() {
        // count 1, entry: category 7, statistic 3, value 42
        let bytes = [0x03, 0x01, 0x07, 0x03, 0x2a];
        let decoded = cb::Statistics::decode(&bytes).unwrap();
        assert_eq!(
            decoded.entries,
            vec![cb::StatisticEntry {
                category_id: 7,
                statistic_id: 3,
                value: 42,
            }]
        );
        assert_eq!(decoded.encode().unwrap(), bytes);

        let empty = cb::Statistics { entries: vec![] };
        assert_eq!(
            cb::Statistics::decode(&empty.encode().unwrap()).unwrap(),
            empty
        );

        let mut over = vec![0x03];
        write_var_int(&mut over, i32::MAX);
        assert!(matches!(
            cb::Statistics::decode(&over),
            Err(Error::TooManyEntries { .. })
        ));

        assert!(cb::Statistics::decode(&bytes[..bytes.len() - 1]).is_err());
    }

    #[test]
    fn command_completions_decodes_byte_exact() {
        // transaction 5, start 6, length 10, two matches
        let mut bytes = vec![0x0f, 0x05, 0x06, 0x0a, 0x02];
        bytes.push(0x05);
        bytes.extend(b"spawn");
        bytes.push(0x00); // no tooltip
        bytes.push(0x0a);
        bytes.extend(b"spawnpoint");
        bytes.push(0x01); // tooltip present
        bytes.extend([
            0x0a, 0x08, 0x00, 0x04, b't', b'e', b'x', b't', 0x00, 0x03, b't', b'i', b'p', 0x00,
        ]);
        let decoded = cb::CommandCompletions::decode(&bytes).unwrap();
        assert_eq!(decoded.transaction_id, 5);
        assert_eq!(decoded.start, 6);
        assert_eq!(decoded.length, 10);
        assert_eq!(decoded.matches.len(), 2);
        assert_eq!(decoded.matches[0].text, "spawn");
        assert_eq!(decoded.matches[0].tooltip, None);
        assert_eq!(decoded.matches[1].text, "spawnpoint");
        assert_eq!(
            decoded.matches[1].tooltip,
            Some(Nbt::Compound(vec![(
                "text".into(),
                Nbt::String("tip".into())
            )]))
        );
        assert_eq!(decoded.encode().unwrap(), bytes);

        let mut over = vec![0x0f, 0x05, 0x06, 0x0a];
        write_var_int(&mut over, i32::MAX);
        assert!(matches!(
            cb::CommandCompletions::decode(&over),
            Err(Error::TooManyEntries { .. })
        ));

        assert!(cb::CommandCompletions::decode(&bytes[..bytes.len() - 1]).is_err());
    }

    #[test]
    fn chat_suggestions_decodes_byte_exact() {
        // action 2 (set), entries "a" and "bb"
        let bytes = [0x17, 0x02, 0x02, 0x01, b'a', 0x02, b'b', b'b'];
        let decoded = cb::ChatSuggestions::decode(&bytes).unwrap();
        assert_eq!(decoded.action, cb::CHAT_SUGGESTION_SET);
        assert_eq!(decoded.entries, vec!["a".to_string(), "bb".to_string()]);
        assert_eq!(decoded.encode().unwrap(), bytes);

        for action in [cb::CHAT_SUGGESTION_ADD, cb::CHAT_SUGGESTION_REMOVE] {
            let packet = cb::ChatSuggestions {
                action,
                entries: vec!["x".into()],
            };
            assert_eq!(
                cb::ChatSuggestions::decode(&packet.encode().unwrap()).unwrap(),
                packet
            );
        }

        let mut bad_action = vec![0x17, 0x05, 0x00];
        assert!(cb::ChatSuggestions::decode(&bad_action).is_err());
        let bad_encode = cb::ChatSuggestions {
            action: 7,
            entries: vec![],
        };
        assert!(bad_encode.encode().is_err());

        let mut over = vec![0x17, 0x00];
        write_var_int(&mut over, i32::MAX);
        assert!(matches!(
            cb::ChatSuggestions::decode(&over),
            Err(Error::TooManyEntries { .. })
        ));

        bad_action.pop();
        assert!(cb::ChatSuggestions::decode(&bad_action).is_err());
    }

    #[test]
    fn tab_complete_round_trip() {
        let packet = sb::TabComplete {
            transaction_id: 5,
            text: "/give @a minecraft:di".into(),
        };
        let encoded = packet.encode().unwrap();
        let mut expected = vec![0x0e, 0x05, 0x15];
        expected.extend(b"/give @a minecraft:di");
        assert_eq!(encoded, expected);
        assert_eq!(sb::TabComplete::decode(&encoded).unwrap(), packet);

        assert!(sb::TabComplete::decode(&encoded[..encoded.len() - 1]).is_err());
    }
}
