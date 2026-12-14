//! Shared sample geometry for rendering, ray queries and step collision.
//! Each bit represents an occupied half-block cell. Not a general shape engine.
pub(crate) const SLAB_BOTTOM: u16 = 16;
pub(crate) const SLAB_TOP: u16 = 17;
pub(crate) const STAIR_N: u16 = 18;
pub(crate) const STAIR_S: u16 = 19;
pub(crate) const STAIR_W: u16 = 20;
pub(crate) const STAIR_E: u16 = 21;
pub(crate) const OAK_SLAB_BOTTOM: u16 = 22;
pub(crate) const OAK_SLAB_TOP: u16 = 23;
pub(crate) const OAK_SLAB_DOUBLE: u16 = 24;
pub(crate) const STONE_SLAB_DOUBLE: u16 = 25;

pub(crate) fn mask(material: u16) -> u8 {
    match material {
        SLAB_BOTTOM | OAK_SLAB_BOTTOM => 0x0f,
        SLAB_TOP | OAK_SLAB_TOP => 0xf0,
        STAIR_N => 0x3f,
        STAIR_S => 0xcf,
        STAIR_W => 0x5f,
        STAIR_E => 0xaf,
        _ => u8::MAX,
    }
}

pub(crate) fn is_partial(material: u16) -> bool {
    mask(material) != u8::MAX
}

pub(crate) fn has(mask: u8, [x, y, z]: [i32; 3]) -> bool {
    mask & (1 << (x + 2 * z + 4 * y)) != 0
}

pub(crate) fn solid(position: [i32; 3], material: impl FnOnce([i32; 3]) -> Option<u16>) -> bool {
    let block = position.map(|x| x.div_euclid(2));
    material(block).is_some_and(|id| has(mask(id), position.map(|x| x.rem_euclid(2))))
}
