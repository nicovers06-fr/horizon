// game-module-visibility: pub(crate)
//! Server-owned block state for alternate solo front ends. No prediction.
use horizon_protocol::{
    buf::Reader,
    chunk::{BIOMES, Paletted, Section, storage_get},
    packets::play::{BlockUpdate, LevelChunkWithLight, SectionBlocksUpdate},
    registry::ceil_log2,
};
use std::collections::BTreeMap;

struct Column {
    states: Vec<i32>,
    biomes: Vec<i32>,
}

pub struct SoloReplica {
    min_section: i32,
    sections: usize,
    biome_bits: u8,
    biome_count: usize,
    state_count: usize,
    columns: BTreeMap<[i32; 2], Column>,
}

impl SoloReplica {
    pub(super) fn new(
        min_y: i32,
        height: i32,
        biomes: usize,
        state_count: usize,
    ) -> Result<Self, String> {
        if min_y % 16 != 0
            || height % 16 != 0
            || !(16..=4096).contains(&height)
            || min_y.checked_add(height).is_none()
            || state_count == 0
            || state_count > i32::MAX as usize
            || biomes == 0
        {
            return Err("invalid solo dimension or registries".into());
        }
        Ok(Self {
            min_section: min_y / 16,
            sections: (height / 16) as usize,
            biome_bits: ceil_log2(biomes),
            biome_count: biomes,
            state_count,
            columns: BTreeMap::new(),
        })
    }

    /// None means not loaded or out of bounds, not air.
    pub fn block(&self, pos: [i32; 3]) -> Option<i32> {
        let (key, index) = self.index(pos)?;
        self.columns.get(&key)?.states.get(index).copied()
    }

    /// The quart cell as sent by the local server; no interpolated biome blend.
    pub fn biome(&self, pos: [i32; 3]) -> Option<i32> {
        let (key, index) = self.index(pos)?;
        let [x, y, z] = pos.map(|v| v.rem_euclid(16) as usize / 4);
        self.columns
            .get(&key)?
            .biomes
            .get(index / 4096 * BIOMES + y * 16 + z * 4 + x)
            .copied()
    }

    fn index(&self, [x, y, z]: [i32; 3]) -> Option<([i32; 2], usize)> {
        let section = usize::try_from(y.div_euclid(16).checked_sub(self.min_section)?).ok()?;
        if section >= self.sections {
            return None;
        }
        let [lx, ly, lz] = [x, y, z].map(|v| v.rem_euclid(16) as usize);
        Some((
            [x.div_euclid(16), z.div_euclid(16)],
            section * 4096 + ly * 256 + lz * 16 + lx,
        ))
    }

    fn validate(&self, id: i32) -> Result<i32, String> {
        if id >= 0 && (id as usize) < self.state_count {
            Ok(id)
        } else {
            Err(format!("unknown solo block state {id}"))
        }
    }

    pub(super) fn load(&mut self, packet: &LevelChunkWithLight) -> Result<(), String> {
        // Decode before publishing. Any invalid id, palette, or trailing byte
        // leaves the previous column intact rather than replacing it with air.
        let mut reader = Reader::new(&packet.chunk.buffer);
        let mut column = Column {
            states: Vec::with_capacity(self.sections * 4096),
            biomes: Vec::with_capacity(self.sections * BIOMES),
        };
        for _ in 0..self.sections {
            let section = Section::read(&mut reader, ceil_log2(self.state_count), self.biome_bits)
                .map_err(|e| e.to_string())?;
            for index in 0..4096 {
                column
                    .states
                    .push(self.validate(palette_value(&section.states, index)?)?);
            }
            for index in 0..BIOMES {
                let biome = palette_value(&section.biomes, index)?;
                if biome < 0 || biome as usize >= self.biome_count {
                    return Err(format!("invalid solo biome {biome}"));
                }
                column.biomes.push(biome);
            }
        }
        if reader.remaining() != 0 {
            return Err("trailing bytes in solo chunk".into());
        }
        self.columns.insert([packet.x, packet.z], column);
        Ok(())
    }

    fn set(&mut self, pos: [i32; 3], value: i32) {
        if let Some((key, index)) = self.index(pos)
            && let Some(column) = self.columns.get_mut(&key)
        {
            column.states[index] = value;
        }
    }

    pub(super) fn change(&mut self, update: &BlockUpdate) -> Result<(), String> {
        let id = self.validate(update.state)?;
        self.set(update.pos, id);
        Ok(())
    }

    pub(super) fn change_section(&mut self, update: &SectionBlocksUpdate) -> Result<(), String> {
        // Stage the complete batch before changing the replica.
        let [x, y, z] = update.section.map(|v| v.checked_mul(16));
        let base = [
            x.ok_or("solo section x overflow")?,
            y.ok_or("solo section y overflow")?,
            z.ok_or("solo section z overflow")?,
        ];
        let pending: Result<Vec<_>, String> = update
            .changes
            .iter()
            .map(|&word| {
                let value = i32::try_from(word >> 12).map_err(|_| "invalid solo section state")?;
                let offsets = [
                    ((word >> 8) & 15) as i32,
                    (word & 15) as i32,
                    ((word >> 4) & 15) as i32,
                ];
                let pos = std::array::from_fn(|i| base[i] + offsets[i]);
                Ok((pos, self.validate(value)?))
            })
            .collect();
        for (pos, state) in pending? {
            self.set(pos, state);
        }
        Ok(())
    }

    pub(super) fn forget(&mut self, pos: [i32; 2]) {
        self.columns.remove(&pos);
    }
}

fn palette_value(p: &Paletted, index: usize) -> Result<i32, String> {
    if p.bits == 0 {
        return p
            .palette
            .first()
            .copied()
            .ok_or_else(|| "missing solo singleton".into());
    }
    let raw = storage_get(&p.data, p.bits, index);
    if p.palette.is_empty() {
        i32::try_from(raw).map_err(|_| "invalid solo global value".into())
    } else {
        p.palette
            .get(raw as usize)
            .copied()
            .ok_or_else(|| "invalid solo palette index".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_protocol::{
        buf::Writer,
        chunk::{ChunkData, LightData, Strategy},
    };

    fn column(a: i32, b: i32) -> LevelChunkWithLight {
        let one = |id| Paletted {
            bits: 0,
            palette: vec![id],
            data: Vec::new(),
        };
        let mut w = Writer::new();
        for (i, id) in [a, b].into_iter().enumerate() {
            let mut biomes = [0; BIOMES];
            biomes[1 + 16 * i] = 1;
            Section {
                non_empty: 0,
                fluids: 0,
                states: one(id),
                biomes: Paletted::from_values(&biomes, Strategy::Biomes, 1),
            }
            .write(&mut w);
        }
        LevelChunkWithLight {
            x: -1,
            z: 2,
            chunk: ChunkData {
                buffer: w.data,
                heightmaps: vec![],
                block_entities: vec![],
            },
            light: LightData {
                sky_mask: vec![],
                block_mask: vec![],
                empty_sky_mask: vec![],
                empty_block_mask: vec![],
                sky: vec![],
                block: vec![],
            },
        }
    }

    #[test]
    fn loaded_negative_coordinates_follow_authoritative_updates_and_unload() {
        let mut v = SoloReplica::new(-16, 32, 2, 3).unwrap();
        let bottom = [-15, -13, 34];
        assert_eq!(v.block(bottom), None);
        v.load(&column(0, 1)).unwrap();
        assert_eq!(v.block(bottom), Some(0));
        assert_eq!(v.biome([-11, -16, 32]), Some(1));
        assert_eq!(v.biome([-11, 0, 32]), Some(0));
        assert_eq!(v.biome([-11, 4, 32]), Some(1));
        assert_eq!(v.block([-15, 3, 34]), Some(1));
        assert_eq!(v.block([-17, -13, 34]), None);
        v.change(&BlockUpdate {
            pos: bottom,
            state: 2,
        })
        .unwrap();
        assert_eq!(v.block(bottom), Some(2));
        // local x=1,z=2,y=3; the second bad entry must reject the entire batch.
        let good = (1 << 12) | 0x123;
        assert!(
            v.change_section(&SectionBlocksUpdate {
                section: [-1, -1, 2],
                changes: vec![good, 99 << 12]
            })
            .is_err()
        );
        assert_eq!(v.block(bottom), Some(2));
        v.change_section(&SectionBlocksUpdate {
            section: [-1, -1, 2],
            changes: vec![good],
        })
        .unwrap();
        assert_eq!(v.block(bottom), Some(1));
        assert!(v.load(&column(0, 99)).is_err());
        assert_eq!(v.block(bottom), Some(1));
        v.forget([-1, 2]);
        assert_eq!(v.block(bottom), None);
    }
}
