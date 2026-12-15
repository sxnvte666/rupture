use std::io::Read;

use super::configuration::whole_body;
use super::hud::{check_len, read_opt_nbt, read_opt_plus_one, write_opt_nbt, write_opt_plus_one};
use super::nbt::{Nbt, read_network_nbt, write_network_nbt};
use super::play::{BlockPos, GlobalPos};
use super::slot::{
    PaintingVariantData, RegistryHolder, ResolvableProfile, Slot, read_list, read_opt, write_list,
    write_opt,
};
use crate::codec::{
    MAX_STRING_CHARS, read_bool, read_f32, read_f64, read_i8, read_i32, read_i64, read_string,
    read_u8, read_uuid, read_var_int, read_var_long, write_bool, write_f32, write_f64, write_i8,
    write_i32, write_i64, write_string, write_u8, write_uuid, write_var_int, write_var_long,
};
use crate::error::{Error, Result};
use crate::packet::Packet;

pub const MAX_METADATA_ENTRIES: usize = 256;

const METADATA_END: u8 = 0xff;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PositionSource {
    Block(BlockPos),
    Entity { entity_id: i32, eye_height: f32 },
}

impl PositionSource {
    fn read(r: &mut &[u8]) -> Result<Self> {
        match read_var_int(r)? {
            0 => Ok(Self::Block(BlockPos::from_packed(read_i64(r)?))),
            1 => Ok(Self::Entity {
                entity_id: read_var_int(r)?,
                eye_height: read_f32(r)?,
            }),
            value => Err(Error::InvalidAction {
                what: "vibration position source",
                value,
            }),
        }
    }

    fn write(self, out: &mut Vec<u8>) {
        match self {
            Self::Block(pos) => {
                write_var_int(out, 0);
                write_i64(out, pos.to_packed());
            }
            Self::Entity {
                entity_id,
                eye_height,
            } => {
                write_var_int(out, 1);
                write_var_int(out, entity_id);
                write_f32(out, eye_height);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ParticleData {
    None,
    BlockState(i32),
    Power(f32),
    Dust {
        color: i32,
        scale: f32,
    },
    DustColorTransition {
        from_color: i32,
        to_color: i32,
        scale: f32,
    },
    Spell {
        color: i32,
        power: f32,
    },
    Color(i32),
    SculkCharge(f32),
    Item(Box<Slot>),
    Vibration {
        source: PositionSource,
        ticks: i32,
    },
    Trail {
        target: [f64; 3],
        color: i32,
        duration: i32,
    },
    Shriek(i32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Particle {
    pub id: i32,
    pub data: ParticleData,
}

impl Particle {
    pub fn read(r: &mut &[u8]) -> Result<Self> {
        Self::read_depth(r, 0)
    }

    pub fn write(&self, out: &mut Vec<u8>) -> Result<()> {
        self.write_depth(out, 0)
    }

    fn read_depth(r: &mut &[u8], depth: usize) -> Result<Self> {
        let id = read_var_int(r)?;
        if id < 0 {
            return Err(Error::NegativeLength(i64::from(id)));
        }
        let data = match id {
            1 | 2 | 29 | 109 | 113 => ParticleData::BlockState(read_var_int(r)?),
            8 => ParticleData::Power(read_f32(r)?),
            14 => ParticleData::Dust {
                color: read_i32(r)?,
                scale: read_f32(r)?,
            },
            15 => ParticleData::DustColorTransition {
                from_color: read_i32(r)?,
                to_color: read_i32(r)?,
                scale: read_f32(r)?,
            },
            16 | 46 => ParticleData::Spell {
                color: read_i32(r)?,
                power: read_f32(r)?,
            },
            21 | 36 | 42 => ParticleData::Color(read_i32(r)?),
            38 => ParticleData::SculkCharge(read_f32(r)?),
            47 => ParticleData::Item(Box::new(Slot::read_depth(r, depth + 1)?)),
            48 => ParticleData::Vibration {
                source: PositionSource::read(r)?,
                ticks: read_var_int(r)?,
            },
            49 => ParticleData::Trail {
                target: [read_f64(r)?, read_f64(r)?, read_f64(r)?],
                color: read_i32(r)?,
                duration: read_var_int(r)?,
            },
            103 => ParticleData::Shriek(read_var_int(r)?),
            _ => ParticleData::None,
        };
        Ok(Self { id, data })
    }

    fn write_depth(&self, out: &mut Vec<u8>, depth: usize) -> Result<()> {
        if self.id < 0 {
            return Err(Error::NegativeLength(i64::from(self.id)));
        }
        let valid = match (self.id, &self.data) {
            (1 | 2 | 29 | 109 | 113, ParticleData::BlockState(_))
            | (8, ParticleData::Power(_))
            | (14, ParticleData::Dust { .. })
            | (15, ParticleData::DustColorTransition { .. })
            | (16 | 46, ParticleData::Spell { .. })
            | (21 | 36 | 42, ParticleData::Color(_))
            | (38, ParticleData::SculkCharge(_))
            | (47, ParticleData::Item(_))
            | (48, ParticleData::Vibration { .. })
            | (49, ParticleData::Trail { .. })
            | (103, ParticleData::Shriek(_)) => true,
            (
                1 | 2 | 8 | 14 | 15 | 16 | 21 | 29 | 36 | 38 | 42 | 46 | 47 | 48 | 49 | 103 | 109
                | 113,
                _,
            ) => false,
            (_, ParticleData::None) => true,
            _ => false,
        };
        if !valid {
            return Err(Error::InvalidAction {
                what: "particle data",
                value: self.id,
            });
        }
        write_var_int(out, self.id);
        match &self.data {
            ParticleData::None => Ok(()),
            ParticleData::BlockState(state) => {
                write_var_int(out, *state);
                Ok(())
            }
            ParticleData::Power(power) | ParticleData::SculkCharge(power) => {
                write_f32(out, *power);
                Ok(())
            }
            ParticleData::Dust { color, scale } => {
                write_i32(out, *color);
                write_f32(out, *scale);
                Ok(())
            }
            ParticleData::DustColorTransition {
                from_color,
                to_color,
                scale,
            } => {
                write_i32(out, *from_color);
                write_i32(out, *to_color);
                write_f32(out, *scale);
                Ok(())
            }
            ParticleData::Spell { color, power } => {
                write_i32(out, *color);
                write_f32(out, *power);
                Ok(())
            }
            ParticleData::Color(color) => {
                write_i32(out, *color);
                Ok(())
            }
            ParticleData::Item(slot) => slot.write_depth(out, depth + 1),
            ParticleData::Vibration { source, ticks } => {
                source.write(out);
                write_var_int(out, *ticks);
                Ok(())
            }
            ParticleData::Trail {
                target,
                color,
                duration,
            } => {
                for v in target {
                    write_f64(out, *v);
                }
                write_i32(out, *color);
                write_var_int(out, *duration);
                Ok(())
            }
            ParticleData::Shriek(delay) => {
                write_var_int(out, *delay);
                Ok(())
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum EntityDataValue {
    Byte(i8),
    Int(i32),
    Long(i64),
    Float(f32),
    String(String),
    Component(Box<Nbt>),
    OptionalComponent(Option<Box<Nbt>>),
    ItemStack(Box<Slot>),
    Boolean(bool),
    Rotations([f32; 3]),
    BlockPos(BlockPos),
    OptionalBlockPos(Option<BlockPos>),
    Direction(i32),
    OptionalUuid(Option<u128>),
    BlockState(i32),
    OptionalBlockState(Option<i32>),
    Particle(Box<Particle>),
    Particles(Vec<Particle>),
    VillagerData {
        kind: i32,
        profession: i32,
        level: i32,
    },
    OptionalUnsignedInt(Option<i32>),
    Pose(i32),
    CatVariant(i32),
    CowVariant(i32),
    WolfVariant(i32),
    WolfSoundVariant(i32),
    FrogVariant(i32),
    PigVariant(i32),
    ChickenVariant(i32),
    ZombieNautilusVariant(i32),
    OptionalGlobalPos(Option<Box<GlobalPos>>),
    PaintingVariant(Box<RegistryHolder<PaintingVariantData>>),
    SnifferState(i32),
    ArmadilloState(i32),
    CopperGolemState(i32),
    WeatheringCopperGolemState(i32),
    Vector3([f32; 3]),
    Quaternion([f32; 4]),
    ResolvableProfile(Box<ResolvableProfile>),
    HumanoidArm(i32),
}

impl EntityDataValue {
    pub const fn serializer_id(&self) -> i32 {
        match self {
            Self::Byte(_) => 0,
            Self::Int(_) => 1,
            Self::Long(_) => 2,
            Self::Float(_) => 3,
            Self::String(_) => 4,
            Self::Component(_) => 5,
            Self::OptionalComponent(_) => 6,
            Self::ItemStack(_) => 7,
            Self::Boolean(_) => 8,
            Self::Rotations(_) => 9,
            Self::BlockPos(_) => 10,
            Self::OptionalBlockPos(_) => 11,
            Self::Direction(_) => 12,
            Self::OptionalUuid(_) => 13,
            Self::BlockState(_) => 14,
            Self::OptionalBlockState(_) => 15,
            Self::Particle(_) => 16,
            Self::Particles(_) => 17,
            Self::VillagerData { .. } => 18,
            Self::OptionalUnsignedInt(_) => 19,
            Self::Pose(_) => 20,
            Self::CatVariant(_) => 21,
            Self::CowVariant(_) => 22,
            Self::WolfVariant(_) => 23,
            Self::WolfSoundVariant(_) => 24,
            Self::FrogVariant(_) => 25,
            Self::PigVariant(_) => 26,
            Self::ChickenVariant(_) => 27,
            Self::ZombieNautilusVariant(_) => 28,
            Self::OptionalGlobalPos(_) => 29,
            Self::PaintingVariant(_) => 30,
            Self::SnifferState(_) => 31,
            Self::ArmadilloState(_) => 32,
            Self::CopperGolemState(_) => 33,
            Self::WeatheringCopperGolemState(_) => 34,
            Self::Vector3(_) => 35,
            Self::Quaternion(_) => 36,
            Self::ResolvableProfile(_) => 37,
            Self::HumanoidArm(_) => 38,
        }
    }

    pub fn read(r: &mut &[u8]) -> Result<Self> {
        match read_var_int(r)? {
            0 => Ok(Self::Byte(read_i8(r)?)),
            1 => Ok(Self::Int(read_var_int(r)?)),
            2 => Ok(Self::Long(read_var_long(r)?)),
            3 => Ok(Self::Float(read_f32(r)?)),
            4 => Ok(Self::String(read_string(r, MAX_STRING_CHARS)?)),
            5 => Ok(Self::Component(Box::new(read_network_nbt(r)?))),
            6 => Ok(Self::OptionalComponent(read_opt_nbt(r)?.map(Box::new))),
            7 => Ok(Self::ItemStack(Box::new(Slot::read(r)?))),
            8 => Ok(Self::Boolean(read_bool(r)?)),
            9 => Ok(Self::Rotations([read_f32(r)?, read_f32(r)?, read_f32(r)?])),
            10 => Ok(Self::BlockPos(BlockPos::from_packed(read_i64(r)?))),
            11 => Ok(Self::OptionalBlockPos(read_opt(r, |s| {
                Ok(BlockPos::from_packed(read_i64(s)?))
            })?)),
            12 => Ok(Self::Direction(read_var_int(r)?)),
            13 => Ok(Self::OptionalUuid(read_opt(r, |s| read_uuid(s))?)),
            14 => Ok(Self::BlockState(read_var_int(r)?)),
            15 => Ok(Self::OptionalBlockState(read_opt_plus_one(r)?)),
            16 => Ok(Self::Particle(Box::new(Particle::read(r)?))),
            17 => Ok(Self::Particles(read_list(r, Particle::read)?)),
            18 => Ok(Self::VillagerData {
                kind: read_var_int(r)?,
                profession: read_var_int(r)?,
                level: read_var_int(r)?,
            }),
            19 => Ok(Self::OptionalUnsignedInt(read_opt_plus_one(r)?)),
            20 => Ok(Self::Pose(read_var_int(r)?)),
            21 => Ok(Self::CatVariant(read_var_int(r)?)),
            22 => Ok(Self::CowVariant(read_var_int(r)?)),
            23 => Ok(Self::WolfVariant(read_var_int(r)?)),
            24 => Ok(Self::WolfSoundVariant(read_var_int(r)?)),
            25 => Ok(Self::FrogVariant(read_var_int(r)?)),
            26 => Ok(Self::PigVariant(read_var_int(r)?)),
            27 => Ok(Self::ChickenVariant(read_var_int(r)?)),
            28 => Ok(Self::ZombieNautilusVariant(read_var_int(r)?)),
            29 => Ok(Self::OptionalGlobalPos(
                read_opt(r, GlobalPos::read)?.map(Box::new),
            )),
            30 => Ok(Self::PaintingVariant(Box::new(RegistryHolder::read_with(
                r,
                PaintingVariantData::read,
            )?))),
            31 => Ok(Self::SnifferState(read_var_int(r)?)),
            32 => Ok(Self::ArmadilloState(read_var_int(r)?)),
            33 => Ok(Self::CopperGolemState(read_var_int(r)?)),
            34 => Ok(Self::WeatheringCopperGolemState(read_var_int(r)?)),
            35 => Ok(Self::Vector3([read_f32(r)?, read_f32(r)?, read_f32(r)?])),
            36 => Ok(Self::Quaternion([
                read_f32(r)?,
                read_f32(r)?,
                read_f32(r)?,
                read_f32(r)?,
            ])),
            37 => Ok(Self::ResolvableProfile(Box::new(ResolvableProfile::read(
                r,
            )?))),
            38 => Ok(Self::HumanoidArm(read_var_int(r)?)),
            value => Err(Error::InvalidAction {
                what: "entity metadata type",
                value,
            }),
        }
    }

    pub fn write(&self, out: &mut Vec<u8>) -> Result<()> {
        write_var_int(out, self.serializer_id());
        match self {
            Self::Byte(v) => {
                write_i8(out, *v);
                Ok(())
            }
            Self::Int(v)
            | Self::Direction(v)
            | Self::BlockState(v)
            | Self::Pose(v)
            | Self::CatVariant(v)
            | Self::CowVariant(v)
            | Self::WolfVariant(v)
            | Self::WolfSoundVariant(v)
            | Self::FrogVariant(v)
            | Self::PigVariant(v)
            | Self::ChickenVariant(v)
            | Self::ZombieNautilusVariant(v)
            | Self::SnifferState(v)
            | Self::ArmadilloState(v)
            | Self::CopperGolemState(v)
            | Self::WeatheringCopperGolemState(v)
            | Self::HumanoidArm(v) => {
                write_var_int(out, *v);
                Ok(())
            }
            Self::Long(v) => {
                write_var_long(out, *v);
                Ok(())
            }
            Self::Float(v) => {
                write_f32(out, *v);
                Ok(())
            }
            Self::String(s) => write_string(out, s, MAX_STRING_CHARS),
            Self::Component(nbt) => write_network_nbt(out, nbt),
            Self::OptionalComponent(nbt) => write_opt_nbt(out, nbt.as_deref()),
            Self::ItemStack(slot) => slot.write(out),
            Self::Boolean(b) => {
                write_bool(out, *b);
                Ok(())
            }
            Self::Rotations(v) | Self::Vector3(v) => {
                for f in v {
                    write_f32(out, *f);
                }
                Ok(())
            }
            Self::BlockPos(pos) => {
                write_i64(out, pos.to_packed());
                Ok(())
            }
            Self::OptionalBlockPos(pos) => write_opt(out, pos.as_ref(), |p, o| {
                write_i64(o, p.to_packed());
                Ok(())
            }),
            Self::OptionalUuid(uuid) => write_opt(out, uuid.as_ref(), |&u, o| {
                write_uuid(o, u);
                Ok(())
            }),
            Self::Particle(p) => p.write(out),
            Self::Particles(list) => write_list(out, list, Particle::write),
            Self::VillagerData {
                kind,
                profession,
                level,
            } => {
                write_var_int(out, *kind);
                write_var_int(out, *profession);
                write_var_int(out, *level);
                Ok(())
            }
            Self::OptionalUnsignedInt(v) | Self::OptionalBlockState(v) => {
                write_opt_plus_one(out, *v)
            }
            Self::OptionalGlobalPos(pos) => write_opt(out, pos.as_deref(), GlobalPos::write),
            Self::PaintingVariant(holder) => holder.write_with(out, PaintingVariantData::write),
            Self::Quaternion(q) => {
                for f in q {
                    write_f32(out, *f);
                }
                Ok(())
            }
            Self::ResolvableProfile(p) => p.write(out),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct EntityDataEntry {
    pub index: u8,
    pub value: EntityDataValue,
}

pub mod clientbound {
    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    pub struct SetEntityData {
        pub entity_id: i32,
        pub entries: Vec<EntityDataEntry>,
    }

    impl Packet for SetEntityData {
        const ID: i32 = 0x61;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            check_len(self.entries.len(), MAX_METADATA_ENTRIES)?;
            write_var_int(out, self.entity_id);
            for entry in &self.entries {
                if entry.index == METADATA_END {
                    return Err(Error::InvalidAction {
                        what: "metadata index",
                        value: i32::from(METADATA_END),
                    });
                }
                write_u8(out, entry.index);
                entry.value.write(out)?;
            }
            write_u8(out, METADATA_END);
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let entity_id = read_var_int(s)?;
                let mut entries = Vec::new();
                loop {
                    let index = read_u8(s)?;
                    if index == METADATA_END {
                        break;
                    }
                    if entries.len() >= MAX_METADATA_ENTRIES {
                        return Err(Error::TooManyEntries {
                            len: entries.len() + 1,
                            max: MAX_METADATA_ENTRIES,
                        });
                    }
                    entries.push(EntityDataEntry {
                        index,
                        value: EntityDataValue::read(s)?,
                    });
                }
                Ok(Self { entity_id, entries })
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::slot::{DataComponent, PlayerSkinPatch, ProfileKind};
    use super::clientbound as cb;
    use super::*;

    fn round_trip<P: Packet + PartialEq + std::fmt::Debug>(packet: P) {
        let encoded = packet.encode().unwrap();
        assert_eq!(P::decode(&encoded).unwrap(), packet);
    }

    #[test]
    fn particle_list_longer_than_256_decodes() {
        round_trip(cb::SetEntityData {
            entity_id: 1,
            entries: vec![EntityDataEntry {
                index: 10,
                value: EntityDataValue::Particles(vec![
                    Particle {
                        id: 0,
                        data: ParticleData::None,
                    };
                    1000
                ]),
            }],
        });
    }

    #[test]
    fn all_particle_variants_and_39_metadata_serializers_round_trip() {
        let item_slot = Slot {
            count: 2,
            item_id: 50,
            added: vec![DataComponent::Enchantable(10)],
            removed: Vec::new(),
        };
        let particles = vec![
            Particle {
                id: 0,
                data: ParticleData::None,
            },
            Particle {
                id: 1,
                data: ParticleData::BlockState(120),
            },
            Particle {
                id: 8,
                data: ParticleData::Power(1.5),
            },
            Particle {
                id: 14,
                data: ParticleData::Dust {
                    color: -65536,
                    scale: 2.0,
                },
            },
            Particle {
                id: 15,
                data: ParticleData::DustColorTransition {
                    from_color: 0x00ff_0000,
                    to_color: 0x0000_00ff,
                    scale: 1.25,
                },
            },
            Particle {
                id: 16,
                data: ParticleData::Spell {
                    color: 0x0011_2233,
                    power: 0.75,
                },
            },
            Particle {
                id: 21,
                data: ParticleData::Color(0x7fff_0000),
            },
            Particle {
                id: 38,
                data: ParticleData::SculkCharge(0.5),
            },
            Particle {
                id: 47,
                data: ParticleData::Item(Box::new(item_slot.clone())),
            },
            Particle {
                id: 48,
                data: ParticleData::Vibration {
                    source: PositionSource::Block(BlockPos { x: 1, y: -60, z: 2 }),
                    ticks: 20,
                },
            },
            Particle {
                id: 48,
                data: ParticleData::Vibration {
                    source: PositionSource::Entity {
                        entity_id: 9,
                        eye_height: 1.62,
                    },
                    ticks: 10,
                },
            },
            Particle {
                id: 49,
                data: ParticleData::Trail {
                    target: [1.5, 65.0, -3.25],
                    color: 0x00ff_aa00,
                    duration: 12,
                },
            },
            Particle {
                id: 103,
                data: ParticleData::Shriek(5),
            },
        ];

        let values = [
            EntityDataValue::Byte(0x20),
            EntityDataValue::Int(300),
            EntityDataValue::Long(-9_999_999_999),
            EntityDataValue::Float(19.5),
            EntityDataValue::String("Custom".into()),
            EntityDataValue::Component(Box::new(Nbt::String("Hello".into()))),
            EntityDataValue::OptionalComponent(Some(Box::new(Nbt::String("Visible".into())))),
            EntityDataValue::ItemStack(Box::new(item_slot)),
            EntityDataValue::Boolean(true),
            EntityDataValue::Rotations([10.0, -20.0, 5.0]),
            EntityDataValue::BlockPos(BlockPos {
                x: -4,
                y: 64,
                z: 12,
            }),
            EntityDataValue::OptionalBlockPos(Some(BlockPos { x: 0, y: -64, z: 0 })),
            EntityDataValue::Direction(3),
            EntityDataValue::OptionalUuid(Some(0x1234_5678_9abc_def0_0000_1111_2222_3333)),
            EntityDataValue::BlockState(456),
            EntityDataValue::OptionalBlockState(Some(0)),
            EntityDataValue::Particle(Box::new(particles[3].clone())),
            EntityDataValue::Particles(particles),
            EntityDataValue::VillagerData {
                kind: 2,
                profession: 5,
                level: 4,
            },
            EntityDataValue::OptionalUnsignedInt(Some(42)),
            EntityDataValue::Pose(5),
            EntityDataValue::CatVariant(1),
            EntityDataValue::CowVariant(2),
            EntityDataValue::WolfVariant(3),
            EntityDataValue::WolfSoundVariant(4),
            EntityDataValue::FrogVariant(1),
            EntityDataValue::PigVariant(2),
            EntityDataValue::ChickenVariant(1),
            EntityDataValue::ZombieNautilusVariant(0),
            EntityDataValue::OptionalGlobalPos(Some(Box::new(GlobalPos {
                dimension: "minecraft:the_nether".into(),
                position: BlockPos { x: 8, y: 70, z: -8 }.to_packed(),
            }))),
            EntityDataValue::PaintingVariant(Box::new(RegistryHolder::Direct(Box::new(
                PaintingVariantData {
                    width: 4,
                    height: 3,
                    asset_id: "minecraft:donkey_kong".into(),
                    title: None,
                    author: Some(Nbt::String("Kristoffer".into())),
                },
            )))),
            EntityDataValue::SnifferState(2),
            EntityDataValue::ArmadilloState(1),
            EntityDataValue::CopperGolemState(3),
            EntityDataValue::WeatheringCopperGolemState(2),
            EntityDataValue::Vector3([1.0, 2.0, 3.0]),
            EntityDataValue::Quaternion([0.0, 0.707, 0.0, 0.707]),
            EntityDataValue::ResolvableProfile(Box::new(ResolvableProfile {
                profile: ProfileKind::Complete {
                    uuid: 0xabcd,
                    name: "Steve".into(),
                    properties: Vec::new(),
                },
                skin_patch: PlayerSkinPatch::default(),
            })),
            EntityDataValue::HumanoidArm(1),
        ];
        assert_eq!(values.len(), 39);
        let mut entries = Vec::with_capacity(values.len());
        for (i, val) in values.into_iter().enumerate() {
            assert_eq!(val.serializer_id(), i as i32);
            entries.push(EntityDataEntry {
                index: i as u8,
                value: val,
            });
        }
        round_trip(cb::SetEntityData {
            entity_id: 42,
            entries,
        });
        round_trip(cb::SetEntityData {
            entity_id: 42,
            entries: vec![
                EntityDataEntry {
                    index: 0,
                    value: EntityDataValue::OptionalComponent(None),
                },
                EntityDataEntry {
                    index: 1,
                    value: EntityDataValue::OptionalUnsignedInt(None),
                },
                EntityDataEntry {
                    index: 2,
                    value: EntityDataValue::OptionalBlockPos(None),
                },
                EntityDataEntry {
                    index: 3,
                    value: EntityDataValue::OptionalUuid(None),
                },
                EntityDataEntry {
                    index: 4,
                    value: EntityDataValue::OptionalGlobalPos(None),
                },
                EntityDataEntry {
                    index: 5,
                    value: EntityDataValue::OptionalBlockState(None),
                },
            ],
        });
        let mut absent = Vec::new();
        EntityDataValue::OptionalBlockState(None)
            .write(&mut absent)
            .unwrap();
        assert_eq!(absent, [15, 0]);
        let mut present = Vec::new();
        EntityDataValue::OptionalBlockState(Some(7))
            .write(&mut present)
            .unwrap();
        assert_eq!(present, [15, 8]);
        round_trip(cb::SetEntityData {
            entity_id: 99,
            entries: Vec::new(),
        });
    }

    #[test]
    fn metadata_terminator_and_error_guards_work() {
        let empty = cb::SetEntityData {
            entity_id: 7,
            entries: Vec::new(),
        };
        assert_eq!(empty.encode().unwrap(), vec![0x61, 7, 0xff]);

        let reserved_idx = cb::SetEntityData {
            entity_id: 7,
            entries: vec![EntityDataEntry {
                index: 0xff,
                value: EntityDataValue::Boolean(false),
            }],
        };
        assert!(reserved_idx.encode().is_err());

        let mut bad_type = vec![0x61u8, 1, 0];
        write_var_int(&mut bad_type, 99);
        assert!(matches!(
            cb::SetEntityData::decode(&bad_type),
            Err(Error::InvalidAction {
                what: "entity metadata type",
                value: 99
            })
        ));
    }
}
