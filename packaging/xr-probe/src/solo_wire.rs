//! Developer-only Play input bridge. It targets the same in-process transport
//! as desktop solo after login; this module does not run an integrated server.
use crate::world::{Arena, BLOCK, ORIGIN};
use anyhow::{Context, Result, ensure};
use glam::Vec3;
use horizon_protocol::{
    connection::{Connection, Pipe},
    packets::play::{Serverbound, block_input},
};

#[derive(Clone, Copy)]
enum Input {
    Use,
    Destroy,
}

fn request(
    arena: &Arena,
    ray_origin: Vec3,
    direction: Vec3,
    // Absolute position of the local XR cell [0, 0, 0].
    world_zero: [i32; 3],
    input: Input,
    sequence: i32,
) -> Result<Option<Serverbound>> {
    ensure!(sequence >= 0, "negative prediction sequence");
    let Some((hit, point)) = arena.trace_hit(ray_origin, direction) else {
        return Ok(None);
    };
    let mut pos = world_zero;
    for (world, delta) in pos.iter_mut().zip(hit.cell) {
        *world = world
            .checked_add(delta)
            .context("world coordinate overflow")?;
    }
    ensure!(
        [
            -33_554_432..=33_554_431,
            -2048..=2047,
            -33_554_432..=33_554_431
        ]
        .iter()
        .zip(pos)
        .all(|(range, value)| range.contains(&value)),
        "hit not representable in protocol position"
    );
    let face = hit.placement_face().map_or([0, 1, 0], |face| {
        face.direction().map(|component| component as i32)
    });
    let packet = match input {
        Input::Use => {
            let local = (point - ORIGIN) / BLOCK;
            // Keep the large integer translation in f64; near the world edge
            // an f32 absolute point would erase the within-block cursor.
            let absolute = std::array::from_fn(|i| f64::from(world_zero[i]) + f64::from(local[i]));
            block_input::use_on(
                0,
                pos,
                face,
                absolute,
                hit.placement_face().is_none(),
                sequence,
            )
        }
        Input::Destroy => {
            block_input::start_destroy(pos, block_input::face_direction(face), sequence)
        }
    };
    Ok(Some(packet))
}

/// A protocol harness, not a mock world server: the receiving end decodes the
/// actual bytes and compares against independently chosen coordinates/faces.
pub(crate) fn check() -> Result<()> {
    let arena = Arena::default();
    let (a, b) = Pipe::pair();
    let mut client = Connection::local(a);
    let mut receiver = Connection::local(b);
    receiver
        .reader
        .set_read_timeout(Some(std::time::Duration::from_secs(2)))?;
    // The test clicks the top of an unobstructed floor at a negative Z.
    // Use large offsets near the world border to detect precision loss.
    let world_zero = [29_999_900, 65, -29_999_900];
    let origin = ORIGIN + Vec3::new(1.25, 2.0, -1.25) * BLOCK;
    let clicked = [29_999_901, 64, -29_999_902];
    for (input, sequence) in [(Input::Use, 17), (Input::Destroy, 18)] {
        let packet = request(&arena, origin, Vec3::NEG_Y, world_zero, input, sequence)?
            .context("fixture ray missed the floor")?;
        client.send(&packet.try_encode()?)?;
        let (id, body) = receiver.recv()?;
        match (input, Serverbound::decode(id, &body)?) {
            (Input::Use, Serverbound::UseItemOn(p)) => ensure!(
                p.hand == 0
                    && p.pos == clicked
                    && p.face == 1
                    && (Vec3::from_array(p.cursor) - Vec3::new(0.25, 1.0, 0.75))
                        .abs()
                        .max_element()
                        < 1e-5
                    && !p.inside
                    && !p.world_border
                    && p.sequence == 17,
                "unexpected place request: {p:?}"
            ),
            (Input::Destroy, Serverbound::PlayerAction(p)) => ensure!(
                p.action == 0 && p.pos == clicked && p.direction == 1 && p.sequence == 18,
                "unexpected destroy request: {p:?}"
            ),
            _ => anyhow::bail!("unexpected packet type"),
        }
    }
    ensure!(
        request(&arena, origin, Vec3::Y, world_zero, Input::Use, 19)?.is_none(),
        "miss must not create a request"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn touch_and_xr_ray_reaches_desktop_local_play_transport() {
        super::check().unwrap();
    }
}
