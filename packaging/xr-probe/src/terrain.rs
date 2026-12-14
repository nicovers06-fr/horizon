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
    sprite_width: u32,
    #[cfg(feature = "horizon-live-solo")]
    catalog: Option<std::sync::Arc<horizon_game::RenderAssets>>,
    #[cfg(any(test, feature = "horizon-live-solo"))]
    transparent: Option<Transparent>,
}

#[cfg(any(test, feature = "horizon-live-solo"))]
struct Transparent {
    pipeline: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    mesh: Option<wgpu::Buffer>,
    count: u32,
}

impl Terrain {
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        Self::with_sprites(
            device,
            queue,
            format,
            WIDTH,
            LAYERS,
            &sprites(),
            LAYERS,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn with_sprites(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        width: u32,
        layer_count: u32,
        pixels: &[u8],
        split: u32,
        cutout: bool,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(LABEL),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let constants = [
            ("SPRITE_ARRAYS", f64::from(layer_count.div_ceil(split))),
            ("SPRITE_SPLIT", f64::from(split)),
            ("HDR_LIGHTING", 0.),
            ("HDR_WRITE_LIGHT", 1.),
            ("FRAME_LINEAR", if format.is_srgb() { 1. } else { 0. }),
        ];
        let bindings: Vec<_> = (0..=12)
            .map(|binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: match binding {
                    0 => wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    2 | 4 => wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    _ => wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: if binding == 3 || binding == 12 {
                            wgpu::TextureViewDimension::D2
                        } else {
                            wgpu::TextureViewDimension::D2Array
                        },
                        multisampled: false,
                    },
                },
                count: None,
            })
            .collect();
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(LABEL),
            entries: &bindings,
        });
        let terrain_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(LABEL),
            bind_group_layouts: &[Some(&texture_layout)],
            immediate_size: 0,
        });
        let make_pipeline = |translucent: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(LABEL),
            layout: Some(&terrain_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                // The opaque vertex entry point silently drops every cutout
                // face before the fragment shader could shade it.
                entry_point: Some(if cutout || translucent { "vs_terrain" } else { "vs_terrain_opaque" }),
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
            depth_stencil: Some(depth_state(!translucent)),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(if translucent { "fs_translucent" } else if cutout { "fs_solid" } else { "fs_opaque" }),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &constants,
                    ..Default::default()
                },
                targets: &[Some(wgpu::ColorTargetState {
                    format, blend: translucent.then_some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
        };
        let pipeline = make_pipeline(false);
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
            texture.create_view(&wgpu::TextureViewDescriptor {
                // A last bank with a single sprite is still sampled as an array.
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            })
        };
        let bytes_per_layer = width as usize * width as usize * 4;
        let banks: Vec<_> = pixels
            .chunks(bytes_per_layer * split as usize)
            .map(|bank| {
                rgba(
                    LABEL,
                    width,
                    width,
                    (bank.len() / bytes_per_layer) as u32,
                    bank,
                )
            })
            .collect();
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
                resource: wgpu::BindingResource::TextureView(&banks[0]),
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
                resource: wgpu::BindingResource::TextureView(
                    banks.get(binding as usize - 4).unwrap_or(&banks[0]),
                ),
            });
        }
        entries.push(wgpu::BindGroupEntry {
            binding: 12,
            resource: wgpu::BindingResource::TextureView(&white),
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(LABEL),
            layout: &texture_layout,
            entries: &entries,
        });
        #[cfg(any(test, feature = "horizon-live-solo"))]
        let transparent = cutout.then(|| {
            let pipeline = make_pipeline(true);
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Horizon Solo translucent terrain"),
                layout: &texture_layout,
                entries: &entries,
            });
            Transparent {
                pipeline,
                group,
                mesh: None,
                count: 0,
            }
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
            sprite_width: width,
            #[cfg(feature = "horizon-live-solo")]
            catalog: None,
            #[cfg(any(test, feature = "horizon-live-solo"))]
            transparent,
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

    #[cfg(feature = "horizon-world-probe")]
    pub(crate) fn replace_world(
        &mut self,
        device: &wgpu::Device,
        _queue: &wgpu::Queue,
        _format: wgpu::TextureFormat,
        scene: &crate::world::Arena,
    ) -> anyhow::Result<()> {
        #[cfg(feature = "horizon-live-solo")]
        {
            if let Some(live) = &scene.live {
                let catalog = live.render_assets();
                if self
                    .catalog
                    .as_ref()
                    .is_none_or(|old| !std::sync::Arc::ptr_eq(old, catalog))
                {
                    let limits = device.limits();
                    let split = atlas_split(
                        catalog.sprite_size,
                        catalog.texture_layers,
                        catalog.pixels.len(),
                        limits.max_texture_dimension_2d,
                        limits.max_texture_array_layers,
                    )?;
                    let pixels = catalog.pixels.get();
                    *self = Self::with_sprites(
                        device,
                        _queue,
                        _format,
                        catalog.sprite_size,
                        catalog.texture_layers,
                        &pixels,
                        split,
                        true,
                    );
                    self.catalog = Some(catalog.clone());
                }
                let mesh = live.mesh()?;
                self.replace_mesh(device, &mesh.solid);
                if let Some(pass) = &mut self.transparent {
                    pass.count = u32::try_from(mesh.translucent.len() / 24)?;
                    pass.mesh = (pass.count != 0).then(|| {
                        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("Horizon Solo translucent mesh"),
                            contents: &mesh.translucent,
                            usage: wgpu::BufferUsages::VERTEX,
                        })
                    });
                }
                return Ok(());
            } else if self.catalog.is_some() {
                *self = Self::new(device, _queue, _format);
            }
        }
        let bytes = scene.mesh();
        self.replace_mesh(device, &bytes);
        Ok(())
    }

    pub(crate) fn stage(&self, queue: &wgpu::Queue, vp: Mat4, eye: Vec3, anchor: Vec3) {
        let mut globals = [0; SIZE];
        set(&mut globals, VIEW_PROJ, vp.to_cols_array());
        set(&mut globals, FOG_COLOR, SKY);
        set(&mut globals, FOG, [15., 30., 15., 30.]);
        set(
            &mut globals,
            FILTERING,
            [0., self.sprite_width as f32, 0., 4.],
        );
        set(&mut globals, VIEW_ORIGIN, eye.extend(0.).to_array());
        queue.write_buffer(&self.globals, 0, &globals);
        let mut origin = [0; 16];
        set(&mut origin, 0, anchor.extend(1.0 / 32768.0).to_array());
        queue.write_buffer(&self.origin, 0, &origin);
    }

    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.count != 0 {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.group, &[]);
            pass.set_vertex_buffer(0, self.mesh.slice(..));
            pass.set_vertex_buffer(1, self.origin.slice(..));
            pass.draw(0..self.count, 0..1);
        }
        // Render after the opaque depth pass. Fractional faces are not yet
        // sorted per eye, but no longer disappear from the Solo terrain.
        #[cfg(any(test, feature = "horizon-live-solo"))]
        if let Some(layer) = &self.transparent
            && let Some(mesh) = &layer.mesh
        {
            pass.set_pipeline(&layer.pipeline);
            pass.set_bind_group(0, &layer.group, &[]);
            pass.set_vertex_buffer(0, mesh.slice(..));
            pass.set_vertex_buffer(1, self.origin.slice(..));
            pass.draw(0..layer.count, 0..1);
        }
    }
}

#[cfg(any(test, feature = "horizon-live-solo"))]
fn atlas_split(
    width: u32,
    layers: u32,
    bytes: usize,
    max_width: u32,
    max_layers: u32,
) -> anyhow::Result<u32> {
    anyhow::ensure!(
        width > 0 && width <= max_width && layers > 0 && layers <= 32768,
        "Horizon atlas dimensions are not supported by this device"
    );
    let expected = u64::from(width)
        .checked_mul(u64::from(width))
        .and_then(|v| v.checked_mul(u64::from(layers) * 4));
    anyhow::ensure!(
        expected == Some(bytes as u64),
        "incomplete Horizon sprite atlas"
    );
    anyhow::ensure!(
        max_layers > 0 && layers.div_ceil(max_layers) <= 8,
        "Horizon atlas does not fit the GPU's eight sprite arrays"
    );
    Ok(max_layers.min(layers))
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
    #[cfg(all(horizon_relief, feature = "horizon-mesh-probe"))]
    {
        const RELIEF: &[u8; 7 * 16 * 16 * 4] =
            include_bytes!(concat!(env!("OUT_DIR"), "/relief.rgba"));
        out[..RELIEF.len()].copy_from_slice(RELIEF);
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

#[cfg(test)]
mod live_atlas_tests {
    use super::atlas_split;

    #[test]
    fn canonical_indices_cross_the_device_array_limit_without_wrapping() {
        let layers = 1302;
        let width = 64;
        let bytes = (width * width * layers * 4) as usize;
        let split = atlas_split(width, layers, bytes, 4096, 256).unwrap();
        assert_eq!(split, 256);
        assert_eq!(layers.div_ceil(split), 6);
        assert_eq!(((layers - 1) / split, (layers - 1) % split), (5, 21));
        assert!(atlas_split(width, layers, bytes, 4096, 128).is_err());
        assert!(atlas_split(width, layers, bytes - 1, 4096, 256).is_err());
    }
}

#[cfg(all(test, target_os = "linux", feature = "horizon-mesh-probe"))]
mod sampled_sprite_banks {
    use super::*;
    use horizon_assets::terrain_vertex::{OPAQUE_LAYER, TerrainVertex};

    #[test]
    #[ignore = "requires a Vulkan device, e.g. lavapipe"]
    fn terrain_shader_samples_a_sprite_after_the_first_array() {
        for (flag, alpha, translucent) in
            [(OPAQUE_LAYER, 255, false), (0, 255, false), (0, 128, true)]
        {
            sample_sprite(flag, alpha, translucent);
        }
    }

    fn sample_sprite(flag: u16, alpha: u8, translucent: bool) {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .expect("Vulkan adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits::downlevel_defaults(),
            ..Default::default()
        }))
        .unwrap();
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut pixels = vec![0u8; 257 * 4];
        // Red in bank 0, bright green in the first layer of bank 1.
        for rgba in pixels.chunks_exact_mut(4) {
            rgba.copy_from_slice(&[255, 0, 0, 255]);
        }
        pixels[256 * 4..].copy_from_slice(&[0, 255, 0, alpha]);
        let mut terrain =
            Terrain::with_sprites(&device, &queue, format, 1, 257, &pixels, 256, true);
        let vertices = [[-0.8, -0.8, 0.3], [0.8, -0.8, 0.3], [0.0, 0.8, 0.3]]
            .map(|pos| TerrainVertex::new(pos, [0.5; 2], 256 | flag, u32::MAX, 240));
        let bytes = bytemuck::cast_slice(&vertices);
        terrain.replace_mesh(&device, if translucent { &[] } else { bytes });
        if translucent {
            let layer = terrain
                .transparent
                .as_mut()
                .expect("fractional terrain pipeline");
            layer.count = 3;
            layer.mesh = Some(
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: None,
                    contents: bytes,
                    usage: wgpu::BufferUsages::VERTEX,
                }),
            );
        }
        terrain.stage(&queue, Mat4::IDENTITY, Vec3::ZERO, Vec3::ZERO);
        let size = wgpu::Extent3d {
            width: 64,
            height: 32,
            depth_or_array_layers: 1,
        };
        let texture = |format| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                view_formats: &[],
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            })
        };
        let color = texture(format);
        let view = color.create_view(&Default::default());
        let depth = texture(DEPTH).create_view(&Default::default());
        let output = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 64 * 32 * 4,
            mapped_at_creation: false,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        });
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            terrain.draw(&mut pass);
        }
        enc.copy_texture_to_buffer(
            color.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &output,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(32),
                },
            },
            size,
        );
        queue.submit([enc.finish()]);
        let slice = output.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let bytes = slice.get_mapped_range().unwrap();
        let center = &bytes[(16 * 64 + 32) * 4..][..4];
        let green = if translucent { 105..=155 } else { 201..=255 }.contains(&center[1]);
        assert!(
            green && center[0] < 20 && center[2] < 20,
            "expected visible green sprite (flag {flag}, alpha {alpha}), got {center:?}"
        );
    }
}
