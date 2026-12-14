//! Developer-only read model for one server-owned section; no writes to the
//! imported save, no optimistic edits, and no demo fallback on bad packets.
use crate::{chunk_mesh, preview_registry, region_preview::Patch};
use anyhow::{Context, Result, ensure};
use horizon_protocol::{
    buf::Reader,
    chunk::{Paletted, Section, storage_get},
    connection::{Connection, Pipe},
    packets::play::{self, Clientbound},
    registry::ceil_log2,
};
use horizon_world::registry::BlockRegistry;

struct Replica<'a> {
    registry: &'a BlockRegistry,
    section: [i32; 3],
    min_section: i32,
    section_count: usize,
    biome_bits: u8,
    patch: Option<Patch>,
}

impl Replica<'_> {
    fn apply(&mut self, packet: Clientbound) -> Result<bool> {
        let [x, y, z] = self.section;
        match packet {
            Clientbound::LevelChunkWithLight(packet) if [packet.x, packet.z] == [x, z] => {
                let index = usize::try_from(
                    y.checked_sub(self.min_section)
                        .context("section overflow")?,
                )?;
                ensure!(
                    (1..=64).contains(&self.section_count)
                        && index < self.section_count
                        && self.biome_bits <= 32,
                    "invalid negotiated dimension bounds"
                );
                let block_bits = ceil_log2(self.registry.len());
                let mut reader = Reader::new(&packet.chunk.buffer);
                let mut selected = None;
                for i in 0..self.section_count {
                    let section = Section::read(&mut reader, block_bits, self.biome_bits)?;
                    if i == index {
                        selected = Some(section.states);
                    }
                }
                ensure!(reader.remaining() == 0, "unexpected trailing section data");
                let palette = selected.context("missing requested section")?;
                let cells = (0..4096)
                    .map(|i| preview_registry::server_material(self.registry, state(&palette, i)?))
                    .collect::<Result<Vec<_>>>()?;
                self.patch = Some(Patch::from_server_section(cells)?);
                Ok(true)
            }
            Clientbound::BlockUpdate(packet)
                if packet.pos.map(|component| component.div_euclid(16)) == self.section =>
            {
                let Some(patch) = &mut self.patch else {
                    return Ok(false);
                };
                let value = preview_registry::server_material(self.registry, packet.state)?;
                patch
                    .apply_server_block(packet.pos.map(|component| component.rem_euclid(16)), value)
            }
            Clientbound::ForgetLevelChunk(packet) if packet.pos == [x, z] => {
                Ok(self.patch.take().is_some())
            }
            // An acknowledgement retires inputs, but does not mutate terrain.
            _ => Ok(false),
        }
    }

    fn mesh(&self) -> Vec<u8> {
        let Some(patch) = &self.patch else {
            return Vec::new();
        };
        chunk_mesh::Cache::default().mesh(0..=15, 0..=15, 0..=15, crate::world::BLOCK, |p| {
            patch.get(p)
        })
    }
}

/// Like Paletted::get, but never silently falls back to wire state zero.
fn state(container: &Paletted, i: usize) -> Result<i32> {
    if container.bits == 0 {
        return container
            .palette
            .first()
            .copied()
            .context("missing singleton state");
    }
    let raw = storage_get(&container.data, container.bits, i);
    if container.palette.is_empty() {
        return Ok(i32::try_from(raw)?);
    }
    container
        .palette
        .get(raw as usize)
        .copied()
        .context("invalid palette index")
}

/// A protocol fixture, not a live integrated server. Its registry deliberately
/// puts stone at zero and air at one to catch numeric preview-ID confusion.
pub(crate) fn check() -> Result<()> {
    use horizon_core::nbt::Tag;
    use horizon_protocol::chunk::{ChunkData, LightData};

    let descriptor = |name| Tag::compound([("id", Tag::String(name))]);
    let registry = BlockRegistry::from_nbt(&Tag::compound([
        ("DataVersion", Tag::Int(horizon_core::version::DATA_VERSION)),
        (
            "states",
            Tag::List(vec![
                descriptor("minecraft:stone".into()),
                descriptor("minecraft:air".into()),
                descriptor("minecraft:diamond_block".into()),
            ]),
        ),
        (
            "defaults",
            Tag::compound([
                ("minecraft:stone", Tag::Int(0)),
                ("minecraft:air", Tag::Int(1)),
                ("minecraft:diamond_block", Tag::Int(2)),
            ]),
        ),
    ]))?;
    let mut replica = Replica {
        registry: &registry,
        section: [-2, -3, 1],
        min_section: -4,
        section_count: 2,
        biome_bits: 1,
        patch: None,
    };
    let (a, b) = Pipe::pair();
    let mut source = Connection::local(a);
    let mut receiver = Connection::local(b);
    receiver
        .reader
        .set_read_timeout(Some(std::time::Duration::from_secs(2)))?;
    fn via(
        sender: &mut Connection,
        receiver: &mut Connection,
        packet: Clientbound,
    ) -> Result<Clientbound> {
        sender.send(&packet.try_encode()?)?;
        let (id, body) = receiver.recv()?;
        Ok(Clientbound::decode(id, &body)?)
    }
    let mut apply = |replica: &mut Replica<'_>, packet| -> Result<_> {
        replica.apply(via(&mut source, &mut receiver, packet)?)
    };
    let pos = [-30, -45, 19];
    let update = |state| Clientbound::BlockUpdate(play::BlockUpdate { pos, state });
    ensure!(
        !apply(&mut replica, update(0))?,
        "update created an unloaded section"
    );
    let section = |id| Section {
        non_empty: if id == 1 { 0 } else { 4096 },
        fluids: 0,
        states: Paletted {
            bits: 0,
            palette: vec![id],
            data: vec![],
        },
        biomes: Paletted {
            bits: 0,
            palette: vec![0],
            data: vec![],
        },
    };
    let snapshot = Clientbound::LevelChunkWithLight(play::LevelChunkWithLight {
        x: -2,
        z: 1,
        chunk: ChunkData {
            heightmaps: vec![],
            buffer: ChunkData::from_sections(&[section(0), section(1)]),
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
    });
    ensure!(
        apply(&mut replica, snapshot)?,
        "server section did not load"
    );
    ensure!(
        apply(&mut replica, update(0))?,
        "server stone update ignored"
    );
    ensure!(
        replica.patch.as_ref().and_then(|p| p.get([2, 3, 3])) == Some(3),
        "wrong local stone coordinate or material"
    );
    ensure!(
        replica
            .patch
            .as_ref()
            .and_then(|p| p.get([1, 3, 3]))
            .is_none(),
        "read the wrong dimension section"
    );
    let mesh = replica.mesh();
    ensure!(
        !mesh.is_empty(),
        "server stone did not produce visible geometry"
    );
    ensure!(
        !apply(
            &mut replica,
            Clientbound::BlockChangedAck(play::BlockChangedAck { sequence: 17 })
        )?,
        "ack changed the terrain"
    );
    ensure!(
        apply(&mut replica, update(2)).is_err(),
        "unsupported block hidden or approximated"
    );
    ensure!(
        replica.mesh() == mesh,
        "rejected update mutated the terrain"
    );
    ensure!(
        apply(&mut replica, update(1))? && replica.mesh().is_empty(),
        "server air did not remove geometry"
    );
    ensure!(
        apply(
            &mut replica,
            Clientbound::ForgetLevelChunk(play::ForgetLevelChunk { pos: [-2, 1] })
        )?,
        "forget did not unload section"
    );
    ensure!(
        !apply(&mut replica, update(0))?,
        "old update repopulated forgotten section"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn wire_updates_render_only_supported_server_states_in_the_loaded_section() {
        super::check().unwrap();
    }
}
