//! Shared solid-terrain vertex format for the desktop and XR renderers.

/// A section vertex: vanilla's `DefaultVertexFormat.BLOCK` (position, colour,
/// UV0, UV2) with the sprite's array layer beside the light, in 24 bytes
/// rather than vanilla's 28: the UV is fixed point, which holds model UVs
/// (multiples of 1/16 and their halves) exactly. The position stays a float:
/// fixed point would move the edges of offset plants and rotated elements by
/// a fraction of a pixel. Terrain has no normal: `ModelBlockRenderer` bakes
/// the face shade into the colour and `terrain.vsh` only multiplies it by the
/// lightmap.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct TerrainVertex {
    /// Section-relative position.
    pub pos: [f32; 3],
    /// UV within the sprite, `UV_STEPS` per unit (`TerrainVertex::new`,
    /// `terrain.wgsl`'s `terrain_uv`).
    pub uv: [u16; 2],
    /// Sprite array layer, with `OPAQUE_LAYER` for opaque leaves and quads over opaque texels.
    pub layer: u16,
    /// Smooth light, 16x fixed point: sky in the low byte, block in the high one.
    pub light: u16,
    /// RGBA8: tint multiplied by directional shade and ambient occlusion.
    pub color: u32,
}
/// `v.round().clamp(0.0, 65535.0) as u16`, without the `roundf` call x86-64's
/// baseline instruction set makes of `f32::round`: clamped first (the same
/// result), the fraction is exact below 2^23, and every float above is whole.
#[inline]
pub fn round_to_u16(v: f32) -> u16 {
    let v = v.clamp(0.0, f32::from(u16::MAX));
    let whole = v as u32;
    (whole + u32::from(v - whole as f32 >= 0.5)) as u16
}
/// Fixed-point steps per unit of `TerrainVertex` UVs, which span `[0, 2)`.
pub const UV_STEPS: f32 = 32768.0;
/// A model quad's own UVs in `TerrainVertex` fixed point, the packing
/// `TerrainVertex::new` does, baked once per face (`BakedFace::uv_fixed`).
pub fn baked_uv(uv: [[f32; 2]; 4]) -> [[u16; 2]; 4] {
    uv.map(|uv| uv.map(|v| round_to_u16(v * UV_STEPS)))
}
/// Fixed-point steps per block of distant-terrain UVs (`TerrainVertex::tiled`),
/// which span `[0, 2048)`: merged faces repeat their sprite once per block.
pub const TILED_UV_STEPS: f32 = 32.0;
impl TerrainVertex {
    pub fn new(pos: [f32; 3], uv: [f32; 2], layer: u16, color: u32, light: u16) -> Self {
        Self {
            pos,
            uv: uv.map(|v| round_to_u16(v * UV_STEPS)),
            layer,
            light,
            color,
        }
    }
    /// A vertex whose UV is already in `UV_STEPS` fixed point (a model face's
    /// own UVs, baked in `BakedFace::uv_fixed`).
    pub fn packed_uv(pos: [f32; 3], uv: [u16; 2], layer: u16, color: u32, light: u16) -> Self {
        Self {
            pos,
            uv,
            layer,
            light,
            color,
        }
    }
    /// A vertex of a merged distant-terrain face, its UV in blocks from the
    /// face's corner. Drawn with an instance UV scale of `1 / TILED_UV_STEPS`.
    pub fn tiled(pos: [f32; 3], uv: [f32; 2], layer: u16, color: u32, light: u16) -> Self {
        Self {
            pos,
            uv: uv.map(|v| round_to_u16(v * TILED_UV_STEPS)),
            layer,
            light,
            color,
        }
    }
    /// The UV the GPU samples.
    pub fn uv(&self) -> [f32; 2] {
        self.uv.map(|v| f32::from(v) / UV_STEPS)
    }
}
/// Ignore texture alpha for an opaque terrain quad.
pub const OPAQUE_LAYER: u16 = 1 << 15;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn production_shader_vertex_layout_stays_stable() {
        assert_eq!(std::mem::size_of::<TerrainVertex>(), 24);
        assert_eq!(std::mem::offset_of!(TerrainVertex, uv), 12);
        assert_eq!(std::mem::offset_of!(TerrainVertex, layer), 16);
        assert_eq!(std::mem::offset_of!(TerrainVertex, light), 18);
        assert_eq!(std::mem::offset_of!(TerrainVertex, color), 20);
        let v = TerrainVertex::new([1., 2., 3.], [0.5, 1.], OPAQUE_LAYER | 3, 0xFFAABBCC, 240);
        assert_eq!(v.uv, [16384, 32768]);
        assert_eq!(v.uv(), [0.5, 1.]);
    }
}
