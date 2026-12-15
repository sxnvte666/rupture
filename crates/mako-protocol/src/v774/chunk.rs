use std::io::Read;

use super::configuration::whole_body;
use super::nbt::{Nbt, read_optional_network_nbt, write_network_nbt};
use super::{read_count, write_count};
use crate::codec::{
    read_i16, read_i32, read_i64, read_u8, read_var_int, write_i16, write_i32, write_i64, write_u8,
    write_var_int,
};
use crate::error::{Error, Result};
use crate::packet::Packet;

pub const SECTION_BLOCKS: usize = 4096;
pub const SECTION_BIOMES: usize = 64;
pub const LIGHT_ARRAY_BYTES: usize = 2048;
pub const MAX_SECTIONS: usize = 4064 / 16;
const MAX_HEIGHTMAPS: usize = 16;
const MAX_HEIGHTMAP_LONGS: usize = 1024;
const MAX_CHUNK_BYTES: usize = 2 * 1024 * 1024;
const MAX_BIOME_DATA_BYTES: usize = 1 << 20;
const MAX_LIGHT_MASK_LONGS: usize = 64;
const MAX_LIGHT_ARRAYS: usize = MAX_SECTIONS + 2;
const MAX_PALETTE: usize = 4096;
const MAX_BITS: u8 = 32;

fn count(r: &mut &[u8], max: usize) -> Result<usize> {
    let n = read_var_int(r)?;
    usize::try_from(n)
        .ok()
        .filter(|&n| n <= max)
        .ok_or(Error::TooManyEntries {
            len: usize::try_from(n).unwrap_or(usize::MAX),
            max,
        })
}

fn read_longs(r: &mut &[u8], max: usize) -> Result<Vec<i64>> {
    let n = count(r, max)?;
    (0..n).map(|_| read_i64(r)).collect()
}

fn write_longs(out: &mut Vec<u8>, longs: &[i64]) {
    write_var_int(out, longs.len() as i32);
    for &v in longs {
        write_i64(out, v);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Palette {
    Single(i32),
    Indirect(Vec<i32>),
    Direct,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PalettedContainer {
    pub bits: u8,
    pub palette: Palette,
    pub data: Vec<i64>,
    entries: usize,
}

impl PalettedContainer {
    pub fn read(r: &mut &[u8], entries: usize, direct_from: u8) -> Result<Self> {
        let bits = read_u8(r)?;
        if bits > MAX_BITS {
            return Err(Error::InvalidChunk("palette bits"));
        }
        if bits == 0 {
            return Ok(Self {
                bits,
                palette: Palette::Single(read_var_int(r)?),
                data: Vec::new(),
                entries,
            });
        }
        let palette = if bits < direct_from {
            let n = count(r, MAX_PALETTE)?;
            Palette::Indirect((0..n).map(|_| read_var_int(r)).collect::<Result<_>>()?)
        } else {
            Palette::Direct
        };
        let per_long = 64 / usize::from(bits);
        let longs = entries.div_ceil(per_long);
        let data = (0..longs).map(|_| read_i64(r)).collect::<Result<_>>()?;
        Ok(Self {
            bits,
            palette,
            data,
            entries,
        })
    }

    pub fn write(&self, out: &mut Vec<u8>) {
        write_u8(out, self.bits);
        match &self.palette {
            Palette::Single(id) => write_var_int(out, *id),
            Palette::Indirect(ids) => {
                write_var_int(out, ids.len() as i32);
                for &id in ids {
                    write_var_int(out, id);
                }
            }
            Palette::Direct => {}
        }
        for &v in &self.data {
            write_i64(out, v);
        }
    }

    pub fn get(&self, index: usize) -> Option<i32> {
        if index >= self.entries {
            return None;
        }
        let raw = match self.palette {
            Palette::Single(id) => return Some(id),
            _ => {
                let bits = usize::from(self.bits);
                let per_long = 64 / bits;
                let long = *self.data.get(index / per_long)? as u64;
                let shift = (index % per_long) * bits;
                let mask = if bits == 64 {
                    u64::MAX
                } else {
                    (1u64 << bits) - 1
                };
                ((long >> shift) & mask) as i32
            }
        };
        match &self.palette {
            Palette::Indirect(ids) => ids.get(usize::try_from(raw).ok()?).copied(),
            _ => Some(raw),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkSection {
    pub block_count: i16,
    pub blocks: PalettedContainer,
    pub biomes: PalettedContainer,
}

impl ChunkSection {
    pub fn block(&self, x: usize, y: usize, z: usize) -> Option<i32> {
        if x >= 16 || y >= 16 || z >= 16 {
            return None;
        }
        self.blocks.get((y << 8) | (z << 4) | x)
    }
}

pub fn read_sections(data: &[u8], sections: usize) -> Result<Vec<ChunkSection>> {
    if sections > MAX_SECTIONS {
        return Err(Error::InvalidChunk("too many sections"));
    }
    let mut r = data;
    let mut out = Vec::with_capacity(sections);
    for _ in 0..sections {
        out.push(ChunkSection {
            block_count: read_i16(&mut r)?,
            blocks: PalettedContainer::read(&mut r, SECTION_BLOCKS, 9)?,
            biomes: PalettedContainer::read(&mut r, SECTION_BIOMES, 4)?,
        });
    }
    if !r.is_empty() {
        return Err(Error::TrailingBytes(r.len()));
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlockEntity {
    pub x: u8,
    pub z: u8,
    pub y: i16,
    pub kind: i32,
    pub data: Option<Nbt>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LightData {
    pub sky_mask: Vec<i64>,
    pub block_mask: Vec<i64>,
    pub empty_sky_mask: Vec<i64>,
    pub empty_block_mask: Vec<i64>,
    pub sky: Vec<Vec<u8>>,
    pub block: Vec<Vec<u8>>,
}

impl LightData {
    pub(super) fn read(r: &mut &[u8]) -> Result<Self> {
        let sky_mask = read_longs(r, MAX_LIGHT_MASK_LONGS)?;
        let block_mask = read_longs(r, MAX_LIGHT_MASK_LONGS)?;
        let empty_sky_mask = read_longs(r, MAX_LIGHT_MASK_LONGS)?;
        let empty_block_mask = read_longs(r, MAX_LIGHT_MASK_LONGS)?;
        let arrays = |r: &mut &[u8]| -> Result<Vec<Vec<u8>>> {
            let n = count(r, MAX_LIGHT_ARRAYS)?;
            (0..n)
                .map(|_| {
                    if count(r, LIGHT_ARRAY_BYTES)? != LIGHT_ARRAY_BYTES {
                        return Err(Error::InvalidChunk("light array size"));
                    }
                    let (head, tail) = r.split_at(LIGHT_ARRAY_BYTES.min(r.len()));
                    if head.len() != LIGHT_ARRAY_BYTES {
                        return Err(Error::UnexpectedEof);
                    }
                    *r = tail;
                    Ok(head.to_vec())
                })
                .collect()
        };
        let sky = arrays(r)?;
        let block = arrays(r)?;
        Ok(Self {
            sky_mask,
            block_mask,
            empty_sky_mask,
            empty_block_mask,
            sky,
            block,
        })
    }

    pub(super) fn write(&self, out: &mut Vec<u8>) {
        for mask in [
            &self.sky_mask,
            &self.block_mask,
            &self.empty_sky_mask,
            &self.empty_block_mask,
        ] {
            write_longs(out, mask);
        }
        for arrays in [&self.sky, &self.block] {
            write_var_int(out, arrays.len() as i32);
            for array in arrays {
                write_var_int(out, array.len() as i32);
                out.extend_from_slice(array);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChunkData {
    pub x: i32,
    pub z: i32,
    pub heightmaps: Vec<(i32, Vec<i64>)>,
    pub data: Vec<u8>,
    pub block_entities: Vec<BlockEntity>,
    pub light: LightData,
}

impl ChunkData {
    pub fn sections(&self, count: usize) -> Result<Vec<ChunkSection>> {
        read_sections(&self.data, count)
    }
}

impl Packet for ChunkData {
    const ID: i32 = 0x2c;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_i32(out, self.x);
        write_i32(out, self.z);
        write_var_int(out, self.heightmaps.len() as i32);
        for (kind, longs) in &self.heightmaps {
            write_var_int(out, *kind);
            write_longs(out, longs);
        }
        write_var_int(out, self.data.len() as i32);
        out.extend_from_slice(&self.data);
        write_count(out, self.block_entities.len())?;
        for e in &self.block_entities {
            write_u8(out, (e.x << 4) | (e.z & 15));
            write_i16(out, e.y);
            write_var_int(out, e.kind);
            match &e.data {
                Some(tag) => write_network_nbt(out, tag)?,
                None => write_u8(out, 0),
            }
        }
        self.light.write(out);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        whole_body(r, |s| {
            let x = read_i32(s)?;
            let z = read_i32(s)?;
            let n = count(s, MAX_HEIGHTMAPS)?;
            let heightmaps = (0..n)
                .map(|_| Ok((read_var_int(s)?, read_longs(s, MAX_HEIGHTMAP_LONGS)?)))
                .collect::<Result<_>>()?;
            let len = count(s, MAX_CHUNK_BYTES)?;
            if s.len() < len {
                return Err(Error::UnexpectedEof);
            }
            let (data, rest) = s.split_at(len);
            *s = rest;
            let data = data.to_vec();
            // A block entity is at least its packed xz, y, type and an empty tag.
            let n = read_count(s, 5)?;
            let mut block_entities = Vec::with_capacity(n.min(64));
            for _ in 0..n {
                let packed = read_u8(s)?;
                block_entities.push(BlockEntity {
                    x: packed >> 4,
                    z: packed & 15,
                    y: read_i16(s)?,
                    kind: read_var_int(s)?,
                    data: read_optional_network_nbt(s)?,
                });
            }
            Ok(Self {
                x,
                z,
                heightmaps,
                data,
                block_entities,
                light: LightData::read(s)?,
            })
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnloadChunk {
    pub x: i32,
    pub z: i32,
}

impl Packet for UnloadChunk {
    const ID: i32 = 0x25;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_i32(out, self.z);
        write_i32(out, self.x);
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        whole_body(r, |s| {
            let z = read_i32(s)?;
            Ok(Self { x: read_i32(s)?, z })
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkBiomeData {
    pub x: i32,
    pub z: i32,
    pub biomes: Vec<PalettedContainer>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkBiomes {
    pub chunks: Vec<ChunkBiomeData>,
}

impl Packet for ChunkBiomes {
    const ID: i32 = 0x0d;

    fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
        write_count(out, self.chunks.len())?;
        for chunk in &self.chunks {
            write_i32(out, chunk.z);
            write_i32(out, chunk.x);
            let mut data = Vec::new();
            for container in &chunk.biomes {
                container.write(&mut data);
            }
            if data.len() > MAX_BIOME_DATA_BYTES {
                return Err(Error::TooManyEntries {
                    len: data.len(),
                    max: MAX_BIOME_DATA_BYTES,
                });
            }
            write_var_int(out, data.len() as i32);
            out.extend_from_slice(&data);
        }
        Ok(())
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
        whole_body(r, |s| {
            // A chunk is at least its two coordinates and a data length.
            let n = read_count(s, 9)?;
            let mut chunks = Vec::with_capacity(n.min(256));
            for _ in 0..n {
                let z = read_i32(s)?;
                let x = read_i32(s)?;
                let len = count(s, MAX_BIOME_DATA_BYTES)?;
                if s.len() < len {
                    return Err(Error::UnexpectedEof);
                }
                let (mut data, rest) = s.split_at(len);
                *s = rest;
                let mut biomes = Vec::new();
                while !data.is_empty() {
                    if biomes.len() >= MAX_SECTIONS {
                        return Err(Error::TooManyEntries {
                            len: biomes.len() + 1,
                            max: MAX_SECTIONS,
                        });
                    }
                    biomes.push(PalettedContainer::read(&mut data, SECTION_BIOMES, 4)?);
                }
                chunks.push(ChunkBiomeData { x, z, biomes });
            }
            Ok(Self { chunks })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(values: &[i32], bits: u8) -> Vec<i64> {
        let per_long = 64 / usize::from(bits);
        let mut out = vec![0u64; values.len().div_ceil(per_long)];
        for (i, &v) in values.iter().enumerate() {
            out[i / per_long] |= (v as u64) << ((i % per_long) * usize::from(bits));
        }
        out.into_iter().map(|v| v as i64).collect()
    }

    fn flat_section() -> ChunkSection {
        let mut ids = vec![0; SECTION_BLOCKS];
        for (layer, id) in [(0, 1), (1, 2), (2, 2), (3, 3)] {
            for i in 0..256 {
                ids[layer * 256 + i] = id;
            }
        }
        ChunkSection {
            block_count: 1024,
            blocks: PalettedContainer {
                bits: 4,
                palette: Palette::Indirect(vec![0, 85, 10, 9]),
                data: pack(&ids, 4),
                entries: SECTION_BLOCKS,
            },
            biomes: PalettedContainer {
                bits: 0,
                palette: Palette::Single(40),
                data: Vec::new(),
                entries: SECTION_BIOMES,
            },
        }
    }

    #[test]
    fn sections_read_single_indirect_and_direct_palettes() {
        let flat = flat_section();
        let air = ChunkSection {
            block_count: 0,
            blocks: PalettedContainer {
                bits: 0,
                palette: Palette::Single(0),
                data: Vec::new(),
                entries: SECTION_BLOCKS,
            },
            biomes: flat.biomes.clone(),
        };
        let direct_ids: Vec<i32> = (0..SECTION_BLOCKS as i32).map(|i| i * 7 % 30000).collect();
        let direct = ChunkSection {
            block_count: 4095,
            blocks: PalettedContainer {
                bits: 15,
                palette: Palette::Direct,
                data: pack(&direct_ids, 15),
                entries: SECTION_BLOCKS,
            },
            biomes: flat.biomes.clone(),
        };
        let mut data = Vec::new();
        for s in [&flat, &air, &direct] {
            write_i16(&mut data, s.block_count);
            s.blocks.write(&mut data);
            s.biomes.write(&mut data);
        }
        let read = read_sections(&data, 3).unwrap();
        assert_eq!(read, vec![flat.clone(), air, direct]);
        assert_eq!(read[0].block(0, 0, 0), Some(85));
        assert_eq!(read[0].block(15, 2, 15), Some(10));
        assert_eq!(read[0].block(3, 3, 9), Some(9));
        assert_eq!(read[0].block(3, 4, 9), Some(0));
        assert_eq!(read[1].block(7, 7, 7), Some(0));
        assert_eq!(read[2].blocks.get(4095), Some(direct_ids[4095]));
        assert_eq!(read[0].block(16, 0, 0), None);
        assert!(read_sections(&data, 2).is_err());
        assert!(read_sections(&data, 4).is_err());
    }

    #[test]
    fn chunk_packets_round_trip_and_reject_bad_sizes() {
        let mut data = Vec::new();
        let flat = flat_section();
        write_i16(&mut data, flat.block_count);
        flat.blocks.write(&mut data);
        flat.biomes.write(&mut data);
        let chunk = ChunkData {
            x: -3,
            z: 5,
            heightmaps: vec![(1, vec![7; 37])],
            data,
            block_entities: vec![BlockEntity {
                x: 15,
                z: 2,
                y: -60,
                kind: 7,
                data: None,
            }],
            light: LightData {
                sky_mask: vec![0b110],
                sky: vec![vec![0xff; LIGHT_ARRAY_BYTES]; 2],
                ..LightData::default()
            },
        };
        let bytes = chunk.encode().unwrap();
        let back = ChunkData::decode(&bytes).unwrap();
        assert_eq!(back, chunk);
        assert_eq!(back.sections(1).unwrap()[0].block(0, 3, 0), Some(9));
        let unload = UnloadChunk { x: 4, z: -9 };
        let unload_bytes = unload.encode().unwrap();
        assert_eq!(unload_bytes, vec![0x25, 0xff, 0xff, 0xff, 0xf7, 0, 0, 0, 4]);
        assert_eq!(UnloadChunk::decode(&unload_bytes).unwrap(), unload);

        let mut bad = vec![0x2c];
        write_i32(&mut bad, 0);
        write_i32(&mut bad, 0);
        write_var_int(&mut bad, 0);
        write_var_int(&mut bad, i32::MAX);
        assert!(matches!(
            ChunkData::decode(&bad),
            Err(Error::TooManyEntries { .. })
        ));
        let mut crowded = chunk.clone();
        crowded.block_entities = (0..100_000)
            .map(|i| BlockEntity {
                x: (i % 16) as u8,
                z: (i / 16 % 16) as u8,
                y: (i / 256) as i16,
                kind: 7,
                data: None,
            })
            .collect();
        assert_eq!(
            ChunkData::decode(&crowded.encode().unwrap()).unwrap(),
            crowded
        );
        let mut lying = vec![0x2c];
        write_i32(&mut lying, 0);
        write_i32(&mut lying, 0);
        write_var_int(&mut lying, 0);
        write_var_int(&mut lying, 0);
        write_var_int(&mut lying, i32::MAX);
        lying.extend_from_slice(&[0; 10]);
        assert!(matches!(
            ChunkData::decode(&lying),
            Err(Error::TooManyEntries { max: 2, .. })
        ));
        let mut short_light = chunk.clone();
        short_light.light.sky = vec![vec![0; 10]];
        assert!(ChunkData::decode(&short_light.encode().unwrap()).is_err());
        let mut bits = Vec::new();
        write_i16(&mut bits, 0);
        write_u8(&mut bits, 40);
        assert!(read_sections(&bits, 1).is_err());
    }

    #[test]
    fn chunk_biomes_read_paletted_sections_and_reject_bad_sizes() {
        let flat = flat_section();
        let values: Vec<i32> = (0..SECTION_BIOMES as i32).map(|i| i % 3).collect();
        let biomes = vec![
            flat.biomes.clone(),
            PalettedContainer {
                bits: 2,
                palette: Palette::Indirect(vec![1, 40, 7]),
                data: pack(&values, 2),
                entries: SECTION_BIOMES,
            },
        ];
        let packet = ChunkBiomes {
            chunks: vec![
                ChunkBiomeData {
                    x: -2,
                    z: 7,
                    biomes: biomes.clone(),
                },
                ChunkBiomeData {
                    x: 0,
                    z: 0,
                    biomes: Vec::new(),
                },
            ],
        };
        let bytes = packet.encode().unwrap();
        assert_eq!(ChunkBiomes::decode(&bytes).unwrap(), packet);

        let mut too_many = vec![ChunkBiomes::ID as u8];
        write_var_int(&mut too_many, i32::MAX);
        assert!(matches!(
            ChunkBiomes::decode(&too_many),
            Err(Error::TooManyEntries { .. })
        ));
        let many = ChunkBiomes {
            chunks: (0..2000)
                .map(|x| ChunkBiomeData {
                    x,
                    z: 0,
                    biomes: Vec::new(),
                })
                .collect(),
        };
        assert_eq!(ChunkBiomes::decode(&many.encode().unwrap()).unwrap(), many);
        let mut huge_data = vec![ChunkBiomes::ID as u8];
        write_var_int(&mut huge_data, 1);
        write_i32(&mut huge_data, 0);
        write_i32(&mut huge_data, 0);
        write_var_int(&mut huge_data, i32::MAX);
        assert!(matches!(
            ChunkBiomes::decode(&huge_data),
            Err(Error::TooManyEntries { .. })
        ));
        let mut garbage = vec![ChunkBiomes::ID as u8];
        write_var_int(&mut garbage, 1);
        write_i32(&mut garbage, 0);
        write_i32(&mut garbage, 0);
        write_var_int(&mut garbage, 1);
        garbage.push(0);
        assert!(ChunkBiomes::decode(&garbage).is_err());
    }
}
