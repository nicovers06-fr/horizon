// game-module-visibility: pub
//! Shared frontend session for Android touch and OpenXR. The server owns edits.
use super::embedded_solo::{SoloEngine, SoloSession};
pub use super::solo_replica::SoloReplica;
use horizon_client::{
    Result,
    net::{Event, Session},
};
use horizon_protocol::{
    packets::{
        Empty,
        play::{self, Clientbound as C, Serverbound as S, block_input, relative},
    },
    registry::{Builtin, Dynamic},
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SoloPose {
    pub feet: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
}

impl SoloPose {
    fn corrected(self, packet: &play::PlayerPosition) -> Result<Self> {
        let rel = |bit, base, value| {
            if packet.relatives & bit != 0 {
                base + value
            } else {
                value
            }
        };
        let rotation = |bit, base: f32, value| {
            if packet.relatives & bit != 0 {
                base + value
            } else {
                value
            }
        };
        let [x, y, z] = packet.position;
        let pose = Self {
            feet: [
                rel(relative::X, self.feet[0], x),
                rel(relative::Y, self.feet[1], y),
                rel(relative::Z, self.feet[2], z),
            ],
            yaw: rotation(relative::Y_ROT, self.yaw, packet.yaw),
            pitch: rotation(relative::X_ROT, self.pitch, packet.pitch).clamp(-90.0, 90.0),
        };
        if !pose.valid() {
            return Err("invalid solo player position".into());
        }
        Ok(pose)
    }

    fn valid(self) -> bool {
        self.feet
            .iter()
            .all(|v| v.is_finite() && v.abs() <= 33_554_431.0)
            && self.yaw.is_finite()
            && self.pitch.is_finite()
    }
}

/// A ray hit in world coordinates, produced by either controller or touch.
pub struct SoloHit {
    pub block: [i32; 3],
    pub face: [i32; 3],
    pub point: [f64; 3],
}

/// Owns the client before the server, so a dropped host disconnects first.
pub struct SoloPlay {
    client: Option<Session>,
    server: SoloSession,
    registries: Option<Arc<Dynamic>>,
    replica: Option<SoloReplica>,
    pose: Option<SoloPose>,
    state_count: usize,
    builtin: Builtin,
    hotbar: [Option<i32>; 9],
    selected: usize,
    sequence: i32,
    ack: Option<i32>,
    correction: u64,
    loaded_sent: bool,
}

impl SoloEngine {
    pub fn open_play(&self, player: &str) -> Result<SoloPlay> {
        Ok(SoloPlay {
            client: None,
            server: self.open(player)?,
            registries: None,
            replica: None,
            pose: None,
            state_count: self.block_registry().len(),
            builtin: self.builtin_registries()?,
            hotbar: [None; 9],
            selected: 0,
            sequence: 0,
            ack: None,
            correction: 0,
            loaded_sent: false,
        })
    }
}

impl SoloPlay {
    /// Drain a frozen turn, retaining receipt credits until their events apply.
    /// Call once per frame to drive progress, before consuming input.
    pub fn poll(&mut self) -> Result<()> {
        if self.client.is_none() {
            self.client = self.server.poll_ready()?.map(|(client, _)| client);
        }
        if let Some(client) = &self.client {
            for receipt in client.poll() {
                let (event, _lease) = receipt.into_parts();
                self.event(event)?;
            }
        }
        // The server gates interactions until it hears PlayerLoaded, just as
        // it does for the desktop client. Wait for the authoritative spawn
        // section, and queue this before the host can send input.
        if !self.loaded_sent && self.playable() {
            self.send(S::PlayerLoaded(Empty));
            self.loaded_sent = true;
        }
        Ok(())
    }

    fn send(&self, packet: S) {
        if let Some(client) = &self.client {
            client.send(packet);
        }
    }

    fn event(&mut self, event: Event) -> Result<()> {
        match event {
            Event::Joined { registries, .. } => self.registries = Some(registries),
            Event::Packet(packet) => self.packet(*packet)?,
            Event::Bundle(events) => {
                for event in events {
                    self.event(event)?;
                }
            }
            Event::Reconfiguring => {
                self.replica = None;
                self.pose = None;
                self.loaded_sent = false;
            }
            Event::Reconfigured(epoch, registries) => {
                self.registries = Some(registries);
                if let Some(client) = &self.client {
                    client.set_client_play_epoch(epoch);
                }
            }
            // Travel, packet errors and disconnects must not fall through
            // into writable demo terrain.
            Event::Transfer { .. } => return Err("unexpected solo server transfer".into()),
            Event::DecodeError(reason) | Event::Disconnected { reason, .. } => {
                return Err(reason.into());
            }
            _ => {}
        }
        Ok(())
    }

    fn dimension(&mut self, spawn: &play::SpawnInfo) -> Result<()> {
        let registry = self
            .registries
            .as_ref()
            .ok_or("solo login before registry negotiation")?;
        if registry
            .name("minecraft:dimension_type", spawn.dimension_type)
            .is_none()
        {
            return Err("unregistered solo dimension type".into());
        }
        let d = registry.dimension(spawn.dimension_type);
        self.replica = Some(SoloReplica::new(
            d.min_y,
            d.height,
            registry.len("minecraft:worldgen/biome"),
            self.state_count,
        )?);
        self.pose = None;
        self.loaded_sent = false;
        Ok(())
    }

    fn packet(&mut self, packet: C) -> Result<()> {
        match packet {
            C::Login(packet) => self.dimension(&packet.spawn)?,
            C::Respawn(packet) => self.dimension(&packet.spawn)?,
            C::PlayerPosition(packet) => {
                let pose = self.pose.unwrap_or_default().corrected(&packet)?;
                self.pose = Some(pose);
                self.correction = self.correction.wrapping_add(1);
                let [x, y, z] = pose.feet;
                self.send(S::AcceptTeleportation(play::AcceptTeleportation {
                    id: packet.teleport,
                    x,
                    y,
                    z,
                    yaw: pose.yaw,
                    pitch: pose.pitch,
                }));
            }
            C::PlayerRotation(packet) => {
                if let Some(pose) = &mut self.pose {
                    let yaw = if packet.relative_yaw {
                        pose.yaw + packet.yaw
                    } else {
                        packet.yaw
                    };
                    let pitch = if packet.relative_pitch {
                        pose.pitch + packet.pitch
                    } else {
                        packet.pitch
                    };
                    if !yaw.is_finite() || !pitch.is_finite() {
                        return Err("invalid solo rotation".into());
                    }
                    pose.yaw = yaw;
                    pose.pitch = pitch.clamp(-90.0, 90.0);
                }
            }
            C::SetHeldSlot(packet) => {
                if (0..9).contains(&packet.slot) {
                    self.selected = packet.slot as usize;
                }
            }
            C::SetPlayerInventory(packet) => {
                if let Some(slot) = usize::try_from(packet.slot)
                    .ok()
                    .and_then(|i| self.hotbar.get_mut(i))
                {
                    *slot = packet.item.map(|item| item.item);
                }
            }
            C::ContainerSetContent(packet) if packet.container == 0 => {
                for (i, slot) in self.hotbar.iter_mut().enumerate() {
                    *slot = packet
                        .items
                        .get(36 + i)
                        .and_then(|item| item.as_ref())
                        .map(|item| item.item);
                }
            }
            C::ContainerSetSlot(packet)
                if packet.container == 0 && (36..45).contains(&packet.slot) =>
            {
                self.hotbar[packet.slot as usize - 36] = packet.item.map(|item| item.item);
            }
            C::Ping(packet) => self.send(S::Pong(packet)),
            C::ChunkBatchFinished(_) => {
                self.send(S::ChunkBatchReceived(play::ChunkBatchReceived {
                    chunks_per_tick: 16.0,
                }))
            }
            C::LevelChunkWithLight(packet) => self
                .replica
                .as_mut()
                .ok_or("solo chunk before login")?
                .load(&packet)?,
            C::ForgetLevelChunk(packet) => {
                if let Some(view) = &mut self.replica {
                    view.forget(packet.pos);
                }
            }
            C::BlockUpdate(packet) => {
                if let Some(view) = &mut self.replica {
                    view.change(&packet)?;
                }
            }
            C::SectionBlocksUpdate(packet) => {
                if let Some(view) = &mut self.replica {
                    view.change_section(&packet)?;
                }
            }
            C::BlockChangedAck(packet) => {
                self.ack = Some(
                    self.ack
                        .map_or(packet.sequence, |old| old.max(packet.sequence)),
                );
            }
            _ => {}
        }
        Ok(())
    }

    pub fn view(&self) -> Option<&SoloReplica> {
        self.replica.as_ref()
    }
    pub fn biome_name(&self, wire_id: i32) -> Option<&str> {
        self.registries
            .as_ref()?
            .name("minecraft:worldgen/biome", wire_id)
    }

    pub fn pose(&self) -> Option<SoloPose> {
        self.pose
    }
    /// Changes only when the server supplies a corrected pose.
    pub fn correction(&self) -> u64 {
        self.correction
    }
    pub fn acknowledged_sequence(&self) -> Option<i32> {
        self.ack
    }

    /// Data sufficient for controls to start near the server's own spawn.
    pub fn playable(&self) -> bool {
        self.pose
            .zip(self.replica.as_ref())
            .is_some_and(|(pose, view)| view.block(pose.feet.map(|p| p.floor() as i32)).is_some())
    }

    /// Send movement and a tick end at gameplay rate, not render rate.
    pub fn tick_pose(
        &mut self,
        pose: SoloPose,
        on_ground: bool,
        horizontal_collision: bool,
    ) -> Result<()> {
        if !self.playable() || !pose.valid() {
            return Err("solo movement is not ready".into());
        }
        let [x, y, z] = pose.feet;
        self.send(S::MovePlayerPosRot(play::MovePlayerPosRot {
            x,
            y,
            z,
            yaw: pose.yaw,
            pitch: pose.pitch.clamp(-90.0, 90.0),
            flags: u8::from(on_ground) | (u8::from(horizontal_collision) << 1),
        }));
        self.pose = Some(pose);
        self.send(S::ClientTickEnd(Empty));
        Ok(())
    }

    /// On explicit use with an empty hand, equip an actual owned block.
    /// Keep a nonempty selection (tools and other use-on-block items included).
    pub fn equip_block_if_empty(&mut self, is_block: impl Fn(&str) -> bool) -> bool {
        if self.hotbar[self.selected].is_some() {
            return true;
        }
        let Some(slot) = self.hotbar.iter().position(|&item| {
            item.and_then(|id| {
                self.builtin
                    .get("minecraft:item")
                    .and_then(|items| items.name(id))
                    .filter(|name| !name.is_empty())
                    .or_else(|| self.registries.as_ref()?.name("minecraft:item", id))
            })
            .is_some_and(&is_block)
        }) else {
            return false;
        };
        self.send(S::SetCarriedItem(play::SetCarriedItem {
            slot: slot as i16,
        }));
        self.selected = slot;
        true
    }

    /// Request use, without changing any client-side voxel. A section or
    /// block update from the server is the only confirmation of an edit.
    pub fn use_main_hand(&mut self, hit: SoloHit) -> Result<i32> {
        if !self.playable()
            || self
                .replica
                .as_ref()
                .and_then(|v| v.block(hit.block))
                .is_none()
        {
            return Err("solo target is not loaded".into());
        }
        if ![
            [0, -1, 0],
            [0, 1, 0],
            [0, 0, -1],
            [0, 0, 1],
            [-1, 0, 0],
            [1, 0, 0],
        ]
        .contains(&hit.face)
            || !hit
                .point
                .iter()
                .zip(hit.block)
                .all(|(&point, block)| (-1e-4..=1.0001).contains(&(point - f64::from(block))))
            || ![
                -33_554_432..=33_554_431,
                -2048..=2047,
                -33_554_432..=33_554_431,
            ]
            .iter()
            .zip(hit.block)
            .all(|(range, coord)| range.contains(&coord))
        {
            return Err("invalid solo block hit".into());
        }
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or("solo input sequence exhausted")?;
        self.send(block_input::use_on(
            0,
            hit.block,
            hit.face,
            hit.point,
            false,
            self.sequence,
        ));
        Ok(self.sequence)
    }

    /// Begin mining a visible block. The server decides whether the first
    /// action is enough (creative mode) and owns the resulting update.
    pub fn start_destroy_main_hand(&mut self, block: [i32; 3], face: [i32; 3]) -> Result<i32> {
        self.send_mining_action(0, block, face)
    }

    pub fn finish_destroy_main_hand(&mut self, block: [i32; 3], face: [i32; 3]) -> Result<i32> {
        self.send_mining_action(3, block, face)
    }

    pub fn abort_destroy_main_hand(&mut self, block: [i32; 3], face: [i32; 3]) -> Result<i32> {
        self.send_mining_action(2, block, face)
    }

    fn send_mining_action(&mut self, action: i32, block: [i32; 3], face: [i32; 3]) -> Result<i32> {
        if !self.playable()
            || self.replica.as_ref().and_then(|v| v.block(block)).is_none()
            || ![
                -33_554_432..=33_554_431,
                -2048..=2047,
                -33_554_432..=33_554_431,
            ]
            .iter()
            .zip(block)
            .all(|(range, coord)| range.contains(&coord))
        {
            return Err("solo mining target is not loaded or representable".into());
        }
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or("solo input sequence exhausted")?;
        self.send(S::PlayerAction(play::PlayerAction {
            action,
            pos: block,
            direction: block_input::face_direction(face),
            sequence: self.sequence,
        }));
        Ok(self.sequence)
    }

    /// Close off-thread and wait for the real server to save the private copy.
    pub fn stop(mut self) -> Result<()> {
        if let Some(client) = &mut self.client {
            client.disconnect();
        }
        self.server.stop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn server_correction_keeps_only_flagged_pose_components_relative() {
        let base = SoloPose {
            feet: [5.0, 42.0, 7.0],
            yaw: 80.0,
            pitch: 50.0,
        };
        let packet = play::PlayerPosition {
            teleport: 4,
            position: [-2.0, 10.0, -3.0],
            delta: [0.0; 3],
            yaw: 20.0,
            pitch: 48.0,
            relatives: relative::X | relative::Z | relative::X_ROT,
        };
        assert_eq!(
            base.corrected(&packet).unwrap(),
            SoloPose {
                feet: [3.0, 10.0, 4.0],
                yaw: 20.0,
                pitch: 90.0
            }
        );
    }
}
