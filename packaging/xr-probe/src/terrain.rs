//! An original, deterministic scene for testing Horizon's opaque terrain
//! pipeline in stereo, without game files, a registry or world simulation.
use glam::{Mat4, Vec3, Vec4};
use wgpu::util::DeviceExt;

const SHADER: &str = include!("terrain_shader.wgsl.rs");
include!(concat!(env!("OUT_DIR"), "/terrain_abi.rs"));

const WIDTH: u32 = 16;
#[cfg(not(feature = "horizon-mesh-probe"))]
const LAYERS: u32 = 4;
#[cfg(feature = "horizon-mesh-probe")]
const LAYERS: u32 = 9;
const LABEL: &str = "Horizon XR terrain";
pub(crate) const SKY: [f32; 4] = [0.20, 0.43, 0.67, 1.0];
pub(crate) const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

pub(crate) struct Terrain {
    pipeline: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    mesh: wgpu::Buffer,
    origin: wgpu::Buffer,
    globals: wgpu::Buffer,
    count: u32,
}

impl Terrain {
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(LABEL),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let constants = [
            ("HDR_LIGHTING", 0.),
            ("HDR_WRITE_LIGHT", 1.),
            ("FRAME_LINEAR", if format.is_srgb() { 1. } else { 0. }),
        ];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(LABEL),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_terrain_opaque"),
                compilation_options: Default::default(),
                // Same storage order as Horizon's 24-byte TerrainVertex.
                buffers: &[
                    Some(wgpu::VertexBufferLayout {
                        array_stride: 24,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0=>Float32x3,1=>Uint16x2,2=>Uint16,4=>Uint8x2,3=>Unorm8x4],
                    }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: 16,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![5=>Float32x4],
                    }),
                ],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(depth_state(true)),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_opaque"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &constants,
                    ..Default::default()
                },
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let rgba = |label: &str, width, height, layers, data: &[u8]| {
            let size = wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: layers,
            };
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            // Upload rows with the explicit WebGPU copy alignment. Giving each
            // image its own staging buffer also keeps its copy regions distinct.
            let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
            let mut padded = vec![0; (stride * height * layers) as usize];
            for (dst, src) in padded
                .chunks_exact_mut(stride as usize)
                .zip(data.chunks_exact((width * 4) as usize))
            {
                dst[..src.len()].copy_from_slice(src);
            }
            let staging = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: &padded,
                usage: wgpu::BufferUsages::COPY_SRC,
            });
            let mut encoder = device.create_command_encoder(&Default::default());
            encoder.copy_buffer_to_texture(
                wgpu::TexelCopyBufferInfo {
                    buffer: &staging,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(stride),
                        rows_per_image: Some(height),
                    },
                },
                texture.as_image_copy(),
                size,
            );
            queue.submit([encoder.finish()]);
            texture.create_view(&Default::default())
        };
        let sprites = rgba(
            "Original XR terrain tiles",
            WIDTH,
            WIDTH,
            LAYERS,
            &sprites(),
        );
        // A single white texel covers the whole neutral lightmap (clamped
        // sampling). This view also serves the unused SDR threshold binding.
        let white = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("Horizon XR neutral lightmap"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let mut clear = device.create_command_encoder(&Default::default());
        drop(clear.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Initialize neutral diagnostic lighting"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &white,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        }));
        queue.submit([clear.finish()]);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let buffer = |size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(LABEL),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let globals = buffer(SIZE as u64, wgpu::BufferUsages::UNIFORM);
        let origin = buffer(16, wgpu::BufferUsages::VERTEX);
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&sprites),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(&white),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
        ];
        for binding in 5..=11 {
            entries.push(wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(&sprites),
            });
        }
        entries.push(wgpu::BindGroupEntry {
            binding: 12,
            resource: wgpu::BindingResource::TextureView(&white),
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(LABEL),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        let bytes = mesh();
        let count = u32::try_from(bytes.len() / 24).expect("fixture size");
        let mesh = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(LABEL),
            contents: &bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        Self {
            pipeline,
            group,
            mesh,
            origin,
            globals,
            count,
        }
    }

    #[cfg(feature = "horizon-world-probe")]
    pub(crate) fn replace_mesh(&mut self, device: &wgpu::Device, bytes: &[u8]) {
        self.count = u32::try_from(bytes.len() / 24).expect("bounded world mesh");
        self.mesh = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Horizon XR edited arena"),
            contents: bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
    }

    pub(crate) fn stage(&self, queue: &wgpu::Queue, vp: Mat4, eye: Vec3, anchor: Vec3) {
        let mut globals = [0; SIZE];
        set(&mut globals, VIEW_PROJ, vp.to_cols_array());
        set(&mut globals, FOG_COLOR, SKY);
        set(&mut globals, FOG, [15., 30., 15., 30.]);
        set(&mut globals, FILTERING, [0., WIDTH as f32, 0., 4.]);
        set(&mut globals, VIEW_ORIGIN, eye.extend(0.).to_array());
        queue.write_buffer(&self.globals, 0, &globals);
        let mut origin = [0; 16];
        set(&mut origin, 0, anchor.extend(1.0 / 32768.0).to_array());
        queue.write_buffer(&self.origin, 0, &origin);
    }

    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_vertex_buffer(0, self.mesh.slice(..));
        pass.set_vertex_buffer(1, self.origin.slice(..));
        pass.draw(0..self.count, 0..1);
    }
}

fn set<const N: usize>(data: &mut [u8], offset: usize, values: [f32; N]) {
    for (byte, f) in data[offset..offset + N * 4].chunks_exact_mut(4).zip(values) {
        byte.copy_from_slice(&f.to_le_bytes());
    }
}

pub(crate) fn depth_state(write: bool) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: DEPTH,
        depth_write_enabled: Some(write),
        depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
        stencil: Default::default(),
        bias: Default::default(),
    }
}

pub(crate) fn reverse(vp: Mat4) -> Mat4 {
    // Reverse clip depth (w - z); the Horizon terrain renderer clears to 0.
    Mat4::from_cols(Vec4::X, Vec4::Y, -Vec4::Z, Vec4::Z + Vec4::W) * vp
}

fn sprites() -> Vec<u8> {
    let mut out = Vec::new();
    for layer in 0..LAYERS {
        for y in 0..WIDTH {
            for x in 0..WIDTH {
                let speck = ((x * 53 + y * 31 + (x ^ y) * 11 + layer * 17) % 29) as i32 - 14;
                let base: [i32; 3] = match layer {
                    0 => [86, 164, 73],
                    1 if y < 5 + x % 3 => [86, 151, 60],
                    1 => [144, 91, 56],
                    2 => [146, 97, 63],
                    4 => {
                        // Long, darker seams parallel to the baked log axis.
                        let seam = (x + (y / 7) % 2) % 6;
                        match seam {
                            0 => [55, 33, 17],
                            1 => [78, 47, 24],
                            _ => [104, 67, 35],
                        }
                    }
                    5 => {
                        // Bright cut wood and dark concentric rings, with a
                        // bark rim so the end stays discernible on a phone.
                        let dx = x as f32 - 7.2;
                        let dy = y as f32 - 7.7;
                        let radius = (dx * dx + dy * dy).sqrt();
                        if x == 0 || y == 0 || x == 15 || y == 15 {
                            [76, 48, 25]
                        } else if radius < 0.9
                            || (radius > 1.8 && radius < 2.8)
                            || (radius > 4.3 && radius < 5.4)
                            || (radius > 6.7 && radius < 7.7)
                        {
                            [144, 84, 40]
                        } else {
                            [220, 172, 103]
                        }
                    }
                    6 => {
                        let course = y / 4;
                        if y % 4 == 0 || (x + course * 5) % 16 == 0 {
                            [102, 74, 44]
                        } else {
                            let grain = ((x * 3 + course * 11) % 13) as i32;
                            [178 + grain, 133 + grain, 82 + grain]
                        }
                    }
                    7 => {
                        if x == 0
                            || y == 0
                            || x == 15
                            || y == 15
                            || x == 5
                            || x == 10
                            || y == 5
                            || y == 10
                        {
                            [76, 44, 23]
                        } else {
                            [185, 132, 72]
                        }
                    }
                    8 => {
                        if !(2..=13).contains(&x) || y > 13 {
                            [82, 50, 25]
                        } else if y < 3 {
                            [153, 87, 42]
                        } else if (x + 2 * y).is_multiple_of(9) {
                            [145, 118, 79]
                        } else {
                            [119, 80, 46]
                        }
                    }
                    _ => [123, 140, 159],
                };
                out.extend(base.map(|v| (v + speck).clamp(0, 255) as u8));
                out.push(255);
            }
        }
    }
    out
}

fn voxel([x, y, z]: [i32; 3]) -> Option<u16> {
    if !(-4..=4).contains(&x) || !(-4..=4).contains(&z) || y < -2 {
        return None;
    }
    let distance = x.abs() + z.abs();
    if distance > 7 || (distance > 5 && y < -1) {
        return None;
    }
    let height = i32::from(z <= 0 && distance < 6)
        + i32::from(z <= -1 && x.abs() < 3)
        + i32::from(z <= -2 && x.abs() <= 1);
    if y > height {
        return None;
    }
    if y == height {
        Some(0)
    } else if y >= -1 {
        Some(2)
    } else {
        Some(3)
    }
}

fn mesh() -> Vec<u8> {
    mesh_from(-4..=4, -2..=3, -4..=4, 0.52, voxel)
}

pub(crate) fn mesh_from(
    xs: std::ops::RangeInclusive<i32>,
    ys: std::ops::RangeInclusive<i32>,
    zs: std::ops::RangeInclusive<i32>,
    step: f32,
    voxel: impl Fn([i32; 3]) -> Option<u16>,
) -> Vec<u8> {
    // Each face uses outward, CCW winding and omits the face of an internal voxel.
    const FACES: [([i32; 3], [[i32; 3]; 4], u8); 6] = [
        ([1, 0, 0], [[1, 0, 0], [1, 1, 0], [1, 1, 1], [1, 0, 1]], 176),
        (
            [-1, 0, 0],
            [[0, 0, 1], [0, 1, 1], [0, 1, 0], [0, 0, 0]],
            202,
        ),
        ([0, 1, 0], [[0, 1, 1], [1, 1, 1], [1, 1, 0], [0, 1, 0]], 255),
        (
            [0, -1, 0],
            [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]],
            132,
        ),
        ([0, 0, 1], [[1, 0, 1], [1, 1, 1], [0, 1, 1], [0, 0, 1]], 221),
        (
            [0, 0, -1],
            [[0, 0, 0], [0, 1, 0], [1, 1, 0], [1, 0, 0]],
            183,
        ),
    ];
    const UV: [[u16; 2]; 4] = [[0, 32768], [0, 0], [32768, 0], [32768, 32768]];
    let mut bytes = Vec::new();
    for x in xs {
        for y in ys.clone() {
            for z in zs.clone() {
                let Some(layer) = voxel([x, y, z]) else {
                    continue;
                };
                for (normal, corners, shade) in FACES {
                    if voxel([x + normal[0], y + normal[1], z + normal[2]]).is_some() {
                        continue;
                    }
                    let layer = if layer == 0 && normal != [0, 1, 0] {
                        1
                    } else {
                        layer
                    };
                    for i in [0, 1, 2, 0, 2, 3] {
                        for v in [x + corners[i][0], y + corners[i][1], z + corners[i][2]] {
                            bytes.extend((v as f32 * step).to_le_bytes());
                        }
                        for uv in UV[i] {
                            bytes.extend(uv.to_le_bytes());
                        }
                        bytes.extend((layer | 0x8000).to_le_bytes());
                        bytes.extend([240, 0, shade, shade, shade, 255]);
                    }
                }
            }
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diagnostic_mesh_has_only_exposed_faces_and_original_texture_layers() {
        let bytes = mesh();
        let faces = (-4..=4)
            .flat_map(|x| (-2..=3).flat_map(move |y| (-4..=4).map(move |z| [x, y, z])))
            .filter(|&p| voxel(p).is_some())
            .map(|[x, y, z]| {
                [
                    [x + 1, y, z],
                    [x - 1, y, z],
                    [x, y + 1, z],
                    [x, y - 1, z],
                    [x, y, z + 1],
                    [x, y, z - 1],
                ]
                .into_iter()
                .filter(|&p| voxel(p).is_none())
                .count()
            })
            .sum::<usize>();
        assert!(faces > 100);
        assert_eq!(bytes.len(), faces * 24 * 6);
        for layer in [0_u16, 1, 2, 3] {
            assert!(
                bytes
                    .chunks_exact(24)
                    .any(|v| u16::from_le_bytes([v[16], v[17]]) == 0x8000 | layer)
            );
        }
        assert_eq!(sprites().len(), (WIDTH * WIDTH * LAYERS * 4) as usize);
    }
}
