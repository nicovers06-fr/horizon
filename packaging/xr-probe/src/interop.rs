//! Experimental XR-02 path: Horizon's world-line shader on the Vulkan device
//! selected by OpenXR. The game renderer and its desktop surface are unchanged.
use std::{ffi::CStr, time::Duration};

use anyhow::{Context, Result, ensure};
use ash::vk::{self, Handle};
use glam::{Mat4, Vec3};
use wgpu::{hal, hal::api::Vulkan};

use crate::vulkan::{Cube, Graphics};

const LABEL: &str = "Horizon XR world lines";
const SHADER: &str = concat!(
    include_str!("../../../crates/horizon-shader-api/packs/horizon_hdr/hdr_look.wgsl"),
    include_str!("../../../crates/horizon-client-render/src/hdr_light.wgsl"),
    include_str!("../../../crates/horizon-client-render/src/gfx/world_primitives.wgsl")
);
const WAIT_NS: u64 = 2_000_000_000;
// Match the Vulkan API chosen by Horizon's wgpu-hal for modern loaders.
// Its device feature and SPIR-V negotiation relies on the advertised device API.
pub(crate) const INSTANCE_API_VERSION: u32 = vk::API_VERSION_1_3;

pub(crate) fn instance_extensions(entry: &ash::Entry) -> Result<Vec<&'static CStr>> {
    Ok(hal::vulkan::Instance::desired_extensions(
        entry,
        INSTANCE_API_VERSION,
        wgpu::InstanceFlags::empty(),
    )?)
}

pub(crate) struct Gpu {
    queue: wgpu::Queue,
    device: wgpu::Device,
    _adapter: wgpu::Adapter,
    _instance: wgpu::Instance,
}

impl Gpu {
    /// Raw handles belong to Graphics, which drops the entire wgpu graph first.
    /// No wgpu handles escape this module, and Pass and Target borrow Graphics.
    pub(crate) unsafe fn new(
        entry: &ash::Entry,
        instance: &ash::Instance,
        physical: vk::PhysicalDevice,
        family: u32,
        extensions: Vec<&'static CStr>,
        create_device: impl FnOnce(&vk::DeviceCreateInfo<'_>) -> Result<ash::Device>,
    ) -> Result<Self> {
        #[cfg(target_os = "android")]
        let sdk = u32::try_from(android_activity::AndroidApp::sdk_version())?;
        #[cfg(not(target_os = "android"))]
        let sdk = 0;
        // SAFETY: the instance uses the same loader/version and the HAL's full
        // requested extension list. The callback leaves destruction to Graphics.
        let hal_instance = unsafe {
            hal::vulkan::Instance::from_raw(
                entry.clone(),
                instance.clone(),
                INSTANCE_API_VERSION,
                sdk,
                None,
                extensions,
                wgpu::InstanceFlags::empty(),
                Default::default(),
                false,
                Some(Box::new(|| {})),
            )?
        };
        let exposed = hal_instance
            .expose_adapter(physical)
            .context("wgpu cannot use the GPU chosen by OpenXR")?;
        let features = wgpu::Features::empty();
        let limits = wgpu::Limits::downlevel_defaults()
            .using_resolution(exposed.capabilities.limits.clone());
        let extensions = exposed.adapter.required_device_extensions(features);
        let pointers: Vec<_> = extensions.iter().map(|name| name.as_ptr()).collect();
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(family)
            .queue_priorities(&[1.0])];
        let mut physical_features = exposed
            .adapter
            .physical_device_features(&extensions, features);
        let info = physical_features.add_to_device_create(
            vk::DeviceCreateInfo::default()
                .queue_create_infos(&queues)
                .enabled_extension_names(&pointers),
        );
        let raw_device = create_device(&info)?;
        let desc = wgpu::DeviceDescriptor {
            label: Some("Horizon OpenXR Vulkan device"),
            required_features: features,
            required_limits: limits,
            ..Default::default()
        };
        // SAFETY: created through xrCreateVulkanDeviceKHR from this physical
        // adapter and exactly the HAL's features and graphics queue description.
        let (instance, adapter, device, queue) = unsafe {
            let opened = exposed.adapter.device_from_raw(
                raw_device.clone(),
                Some(Box::new(|| {})),
                &extensions,
                features,
                &desc.required_limits,
                &desc.memory_hints,
                family,
                0,
            )?;
            let instance = wgpu::Instance::from_hal::<Vulkan>(hal_instance);
            let adapter = instance.create_adapter_from_hal(exposed);
            let (device, queue) = adapter.create_device_from_hal(opened, &desc)?;
            (instance, adapter, device, queue)
        };
        Ok(Self {
            queue,
            device,
            _adapter: adapter,
            _instance: instance,
        })
    }
}

pub(crate) fn format(format: vk::Format) -> Result<wgpu::TextureFormat> {
    Ok(match format {
        vk::Format::R8G8B8A8_SRGB => wgpu::TextureFormat::Rgba8UnormSrgb,
        vk::Format::B8G8R8A8_SRGB => wgpu::TextureFormat::Bgra8UnormSrgb,
        vk::Format::R8G8B8A8_UNORM => wgpu::TextureFormat::Rgba8Unorm,
        vk::Format::B8G8R8A8_UNORM => wgpu::TextureFormat::Bgra8Unorm,
        _ => anyhow::bail!("unsupported OpenXR color format: {format:?}"),
    })
}

pub(crate) struct Pass<'a> {
    gpu: &'a Gpu,
    format: wgpu::TextureFormat,
    lines: WorldLines,
    copy: CopyPass<'a>,
    #[cfg(feature = "horizon-mesh-probe")]
    inventory: crate::vr_inventory_render::Renderer,
    #[cfg(feature = "horizon-terrain-probe")]
    terrain: crate::terrain::Terrain,
}

pub(crate) struct Target<'a> {
    extent: vk::Extent2D,
    texture: wgpu::Texture,
    source: vk::Image,
    // Prevent any texture from outliving the Vulkan device it was created on.
    _gpu: &'a Gpu,
    #[cfg(feature = "horizon-terrain-probe")]
    depth: wgpu::TextureView,
}

impl<'a> Pass<'a> {
    pub(crate) fn new(graphics: &'a Graphics, raw_format: vk::Format) -> Result<Self> {
        let gpu = graphics
            .horizon
            .as_ref()
            .context("missing Horizon Vulkan device")?;
        let format = format(raw_format)?;
        let device = &gpu.device;
        let checks = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let lines = WorldLines::new(device, format);
        #[cfg(feature = "horizon-terrain-probe")]
        let terrain = crate::terrain::Terrain::new(device, &gpu.queue, format);
        #[cfg(feature = "horizon-mesh-probe")]
        let inventory = crate::vr_inventory_render::Renderer::new(device, format);
        if let Some(error) = pollster::block_on(checks.pop()) {
            anyhow::bail!("Horizon line pipeline: {error}");
        }

        Ok(Self {
            gpu,
            format,
            lines,
            copy: CopyPass::new(graphics)?,
            #[cfg(feature = "horizon-mesh-probe")]
            inventory,
            #[cfg(feature = "horizon-terrain-probe")]
            terrain,
        })
    }

    #[cfg(feature = "horizon-world-probe")]
    pub(crate) fn set_world(&mut self, scene: &crate::world::Arena) -> Result<()> {
        self.terrain
            .replace_world(&self.gpu.device, &self.gpu.queue, self.format, scene)
    }

    pub(crate) fn target(&self, format_vk: vk::Format, extent: vk::Extent2D) -> Result<Target<'a>> {
        ensure!(format(format_vk)? == self.format, "XR format changed");
        ensure!(
            extent.width.max(extent.height) <= self.gpu.device.limits().max_texture_dimension_2d,
            "XR eye size exceeds wgpu limits"
        );
        let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Horizon XR eye output"),
            size: wgpu::Extent3d {
                width: extent.width,
                height: extent.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        // SAFETY: this is a Vulkan-only device. Target keeps the owner of the handle.
        let source = unsafe {
            texture
                .as_hal::<Vulkan>()
                .context("eye output is not Vulkan")?
                .raw_handle()
        };
        #[cfg(feature = "horizon-terrain-probe")]
        let depth = self
            .gpu
            .device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("Horizon XR eye depth"),
                size: texture.size(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: crate::terrain::DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        Ok(Target {
            extent,
            texture,
            source,
            _gpu: self.gpu,
            #[cfg(feature = "horizon-terrain-probe")]
            depth,
        })
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "optional per-eye terrain and wrist panel context"
    )]
    pub(crate) fn draw(
        &self,
        target: &Target<'_>,
        destination: u64,
        vk_vp: Mat4,
        cubes: &[Cube],
        eye_origin: Vec3,
        #[cfg(feature = "horizon-terrain-probe")] terrain_anchor: Option<Vec3>,
        #[cfg(feature = "horizon-mesh-probe")] inventory: Option<(
            &crate::inventory::VrPanel,
            &crate::inventory::Inventory,
        )>,
    ) -> Result<()> {
        ensure!(cubes.len() <= 6, "too many diagnostic cubes");
        let queue = &self.gpu.queue;
        let device = &self.gpu.device;
        // The raw probe projection flips Y for a positive Vulkan viewport.
        // WGSL's clip convention is up; its Vulkan backend performs the flip itself.
        let vp = Mat4::from_scale(Vec3::new(1.0, -1.0, 1.0)) * vk_vp;
        #[cfg(feature = "horizon-terrain-probe")]
        let vp = crate::terrain::reverse(vp);
        #[cfg(feature = "horizon-terrain-probe")]
        if let Some(anchor) = terrain_anchor {
            self.terrain.stage(queue, vp, eye_origin, anchor);
        }
        let clear = wgpu::Color {
            r: 0.02,
            g: 0.035,
            b: 0.06,
            a: 1.0,
        };
        #[cfg(feature = "horizon-terrain-probe")]
        let clear = if terrain_anchor.is_some() {
            wgpu::Color {
                r: 0.23,
                g: 0.46,
                b: 0.71,
                a: 1.0,
            }
        } else {
            clear
        };
        let line_count = self.lines.stage(
            queue,
            vp,
            eye_origin,
            [target.extent.width, target.extent.height],
            cubes,
        );
        let view = target.texture.create_view(&Default::default());
        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some(LABEL) });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(LABEL),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                #[cfg(feature = "horizon-terrain-probe")]
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            #[cfg(feature = "horizon-terrain-probe")]
            if terrain_anchor.is_some() {
                self.terrain.draw(&mut pass);
            }
            self.lines.draw(&mut pass, line_count);
        }
        #[cfg(feature = "horizon-mesh-probe")]
        if let Some((panel, inventory)) = inventory {
            self.inventory.encode(
                &mut encoder,
                queue,
                &view,
                (vp, eye_origin),
                (panel, inventory),
            );
        }
        encoder.transition_resources(
            std::iter::empty(),
            std::iter::once(wgpu::TextureTransition {
                texture: &target.texture,
                selector: None,
                state: wgpu::TextureUses::COPY_SRC,
            }),
        );
        let submission = queue.submit([encoder.finish()]);
        // Diagnostic only: a bounded GPU wait, not a CPU readback. The copy
        // does not change the source layout tracked by wgpu.
        device.poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(Duration::from_secs(2)),
        })?;
        // SAFETY: acquired XR image, completed and transitioned wgpu source,
        // identical format/size, no concurrent accesses to the shared queue.
        unsafe { self.copy.copy(target, vk::Image::from_raw(destination)) }
    }
}

/// Shared depth-tested, eye-relative line pass for OpenXR and the phone view.
pub(crate) struct WorldLines {
    pipeline: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    globals: wgpu::Buffer,
    lines: wgpu::Buffer,
}

impl WorldLines {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(LABEL),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let constants = [("FRAME_LINEAR", if format.is_srgb() { 1. } else { 0. })];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(LABEL),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_line"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 32,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Unorm8x4, 3 => Float32],
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            #[cfg(not(feature = "horizon-terrain-probe"))]
            depth_stencil: None,
            #[cfg(feature = "horizon-terrain-probe")]
            depth_stencil: Some(crate::terrain::depth_state(false)),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_line"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &constants,
                    ..Default::default()
                },
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let buffer = |size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(LABEL),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let globals = buffer(80, wgpu::BufferUsages::UNIFORM);
        let lines = buffer(6 * 12 * 32, wgpu::BufferUsages::VERTEX);
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(LABEL),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        Self {
            pipeline,
            group,
            globals,
            lines,
        }
    }

    pub(crate) fn stage(
        &self,
        queue: &wgpu::Queue,
        vp: Mat4,
        eye_origin: Vec3,
        extent: [u32; 2],
        cubes: &[Cube],
    ) -> u32 {
        if cubes.is_empty() {
            return 0;
        }
        // Horizon's line shader slightly shrinks endpoints toward the eye
        // to avoid depth fighting. Its contract is eye-relative coordinates;
        // scaling absolute world positions instead drifts toward world zero.
        let line_vp = vp * Mat4::from_translation(eye_origin);
        let mut data = [0; 80];
        for (dest, v) in data
            .chunks_exact_mut(4)
            .zip(line_vp.to_cols_array().into_iter().chain([
                extent[0] as f32,
                extent[1] as f32,
                0.,
                0.,
            ]))
        {
            dest.copy_from_slice(&v.to_le_bytes());
        }
        queue.write_buffer(&self.globals, 0, &data);
        let mut data = [0; 6 * 12 * 32];
        let line_count = write_lines(cubes, eye_origin, &mut data);
        if line_count != 0 {
            queue.write_buffer(&self.lines, 0, &data[..line_count as usize * 32]);
        }

        line_count
    }

    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, line_count: u32) {
        if line_count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_vertex_buffer(0, self.lines.slice(..));
        pass.draw(0..4, 0..line_count);
    }
}

fn write_lines(cubes: &[Cube], eye_origin: Vec3, dest: &mut [u8]) -> u32 {
    const EDGES: [(u8, u8); 12] = [
        (0, 1),
        (2, 3),
        (4, 5),
        (6, 7),
        (0, 2),
        (1, 3),
        (4, 6),
        (5, 7),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    let mut slot = dest.chunks_exact_mut(32);
    for cube in cubes {
        let corners: [_; 8] = std::array::from_fn(|i| {
            let c = |bit| if i & bit == 0 { -0.5 } else { 0.5 };
            cube.model.transform_point3(Vec3::new(c(1), c(2), c(4))) - eye_origin
        });
        let [r, g, b, a] = cube.color.map(|c| (c.clamp(0., 1.) * 255.).round() as u8);
        for (a_index, b_index) in EDGES {
            let bytes = slot.next().expect("preallocated diagnostic line buffer");
            for (dst, f) in bytes[..24].chunks_exact_mut(4).zip(
                corners[a_index as usize]
                    .to_array()
                    .into_iter()
                    .chain(corners[b_index as usize].to_array()),
            ) {
                dst.copy_from_slice(&f.to_le_bytes());
            }
            bytes[24..28].copy_from_slice(&[b, g, r, a]);
            bytes[28..32].copy_from_slice(&2.0_f32.to_le_bytes());
        }
    }
    (cubes.len() * EDGES.len()) as u32
}

struct CopyPass<'a> {
    device: &'a ash::Device,
    queue: vk::Queue,
    pool: vk::CommandPool,
    command: vk::CommandBuffer,
    fence: vk::Fence,
}

impl<'a> CopyPass<'a> {
    fn new(graphics: &'a Graphics) -> Result<Self> {
        let device = graphics.device();
        // SAFETY: these objects are created for the very same graphics queue as wgpu.
        unsafe {
            let mut copy = Self {
                device,
                queue: device.get_device_queue(graphics.family(), 0),
                pool: device.create_command_pool(
                    &vk::CommandPoolCreateInfo::default()
                        .queue_family_index(graphics.family())
                        .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                    None,
                )?,
                command: vk::CommandBuffer::null(),
                fence: vk::Fence::null(),
            };
            copy.command = device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(copy.pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )?[0];
            copy.fence = device.create_fence(&vk::FenceCreateInfo::default(), None)?;
            Ok(copy)
        }
    }

    unsafe fn copy(&self, target: &Target<'_>, destination: vk::Image) -> Result<()> {
        let d = self.device;
        let cmd = self.command;
        let range = vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .level_count(1)
            .layer_count(1);
        let layers = vk::ImageSubresourceLayers::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .layer_count(1);
        let barrier = vk::ImageMemoryBarrier::default()
            .image(destination)
            .subresource_range(range)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED);
        // SAFETY: commands use an acquired XR image on the shared queue. The
        // full image is overwritten, so UNDEFINED can discard its prior content.
        unsafe {
            d.reset_fences(&[self.fence])?;
            d.reset_command_buffer(cmd, vk::CommandBufferResetFlags::empty())?;
            d.begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            d.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                    .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)],
            );
            d.cmd_copy_image(
                cmd,
                target.source,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                destination,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &[vk::ImageCopy::default()
                    .src_subresource(layers)
                    .dst_subresource(layers)
                    .extent(vk::Extent3D {
                        width: target.extent.width,
                        height: target.extent.height,
                        depth: 1,
                    })],
            );
            d.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier
                    .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                    .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .dst_access_mask(
                        vk::AccessFlags::COLOR_ATTACHMENT_READ
                            | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                    )],
            );
            d.end_command_buffer(cmd)?;
            d.queue_submit(
                self.queue,
                &[vk::SubmitInfo::default().command_buffers(&[cmd])],
                self.fence,
            )?;
            if let Err(e) = d.wait_for_fences(&[self.fence], true, WAIT_NS) {
                // Don't release a swapchain image with pending commands on error.
                let _ = d.queue_wait_idle(self.queue);
                return Err(e).context("wait for Horizon eye image copy");
            }
        }
        Ok(())
    }
}

impl Drop for CopyPass<'_> {
    fn drop(&mut self) {
        // SAFETY: the submit path drains outstanding work before returning.
        unsafe {
            self.device.destroy_fence(self.fence, None);
            self.device.destroy_command_pool(self.pool, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizon_line_shader_validates_without_game_assets() {
        let module = naga::front::wgsl::parse_str(SHADER).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
        let names: Vec<_> = module
            .entry_points
            .iter()
            .map(|ep| ep.name.as_str())
            .collect();
        assert!(names.contains(&"vs_line") && names.contains(&"fs_line"));
    }

    #[test]
    fn line_instances_keep_horizon_bgra_packing_and_eye_relative_position() {
        let mut bytes = [0; 12 * 32];
        let cube = Cube {
            model: Mat4::from_translation(Vec3::new(1.0, 2.0, -3.0)),
            color: [1., 0.5, 0., 1.],
        };
        assert_eq!(
            write_lines(&[cube], Vec3::new(0.0, 0.0, -2.0), &mut bytes),
            12
        );
        let read = |i| f32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        assert_eq!([read(0), read(4), read(8)], [0.5, 1.5, -1.5]);
        assert_eq!([read(12), read(16), read(20)], [1.5, 1.5, -1.5]);
        assert_eq!(&bytes[24..28], &[0, 128, 255, 255]);
        assert_eq!(read(28), 2.);
    }

    #[test]
    fn xr_copy_preserves_srgb_and_channel_order() {
        assert_eq!(
            format(vk::Format::R8G8B8A8_SRGB).unwrap(),
            wgpu::TextureFormat::Rgba8UnormSrgb
        );
        assert_eq!(
            format(vk::Format::B8G8R8A8_UNORM).unwrap(),
            wgpu::TextureFormat::Bgra8Unorm
        );
        assert!(format(vk::Format::D32_SFLOAT).is_err());
    }
}

#[cfg(all(test, target_os = "linux"))]
mod gpu_test {
    use super::*;

    #[test]
    #[ignore = "requires a CPU Vulkan driver; run with --ignored and validation layers"]
    fn renders_both_eyes_and_copies_to_vulkan_images() {
        check_eye_images(
            #[cfg(feature = "horizon-world-probe")]
            crate::world::Arena::default(),
            #[cfg(feature = "horizon-mesh-probe")]
            None,
        );
    }

    #[cfg(feature = "horizon-mesh-probe")]
    #[test]
    #[ignore = "requires a CPU Vulkan driver; run with --ignored and validation layers"]
    fn renders_both_eyes_of_the_bundled_preview() {
        let mut arena = crate::world::Arena::default();
        let mut sample = crate::world::SampleSwitch::new().unwrap();
        sample.update(Some(false), &mut arena);
        assert!(sample.update(Some(true), &mut arena));
        check_eye_images(arena, None);
    }

    #[cfg(feature = "horizon-mesh-probe")]
    #[test]
    #[ignore = "requires a CPU Vulkan driver; run with --ignored and validation layers"]
    fn renders_both_eyes_with_wrist_panel() {
        check_eye_images(crate::world::Arena::default(), Some(true));
    }

    #[cfg(feature = "horizon-mesh-probe")]
    #[test]
    #[ignore = "requires a CPU Vulkan driver; run with --ignored and validation layers"]
    fn renders_both_eyes_with_closed_inventory_hotbar() {
        check_eye_images(crate::world::Arena::default(), Some(false));
    }

    fn check_eye_images(
        #[cfg(feature = "horizon-world-probe")] arena: crate::world::Arena,
        #[cfg(feature = "horizon-mesh-probe")] wrist_open: Option<bool>,
    ) {
        let graphics = Graphics::software_test_device().unwrap();
        let pass = Pass::new(&graphics, vk::Format::R8G8B8A8_UNORM).unwrap();
        #[cfg(feature = "horizon-world-probe")]
        let pass = {
            let mut pass = pass;
            pass.set_world(&arena).unwrap();
            pass
        };
        let gpu = pass.gpu;
        let size = wgpu::Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        };
        let cube = Cube {
            model: Mat4::from_translation(Vec3::new(0., 0.1, -2.)),
            color: [1., 0., 0., 1.],
        };
        let fov = openxr::Fovf {
            angle_left: -0.5,
            angle_right: 0.5,
            angle_up: 0.5,
            angle_down: -0.5,
        };
        let centroid = |eye: f32, shift: Vec3| {
            let target = pass
                .target(
                    vk::Format::R8G8B8A8_UNORM,
                    vk::Extent2D {
                        width: size.width,
                        height: size.height,
                    },
                )
                .unwrap();
            let destination = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Simulated OpenXR swapchain image"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            // No wgpu command ever reads this mock runtime-owned texture.
            // Raw copy and barrier are checked by Vulkan validation.
            let dst = unsafe { destination.as_hal::<Vulkan>().unwrap().raw_handle() };
            let eye_origin = shift + Vec3::new(eye, 0., 0.);
            let vp = crate::math::projection(fov, 0.05, 100.) * Mat4::from_translation(-eye_origin);
            let translated = Cube {
                model: Mat4::from_translation(shift) * cube.model,
                color: cube.color,
            };
            #[cfg(feature = "horizon-world-probe")]
            let anchor = crate::world::ORIGIN;
            #[cfg(all(
                feature = "horizon-terrain-probe",
                not(feature = "horizon-world-probe")
            ))]
            let anchor = Vec3::new(-0.26, -1.35, -4.8);
            #[cfg(feature = "horizon-mesh-probe")]
            let (inventory, panel) = {
                use crate::inventory::{Inventory, VrPanel, Wrist};
                let mut inventory = Inventory::default();
                if wrist_open == Some(true) {
                    inventory.toggle();
                }
                let grip = Mat4::from_translation(shift + Vec3::new(0.39, -0.30, -0.91));
                let wrist = Wrist::from_grip(grip, shift).unwrap();
                (
                    inventory,
                    VrPanel {
                        paused: false,
                        resume_hint: "Y POUR REPRENDRE",
                        stats: None,
                        cursor: Some(glam::Vec2::new(25., 35.)),
                        hover: Some(900),
                        wrist,
                        ray: Some((
                            shift + Vec3::new(0.1, -0.30, -0.48),
                            wrist.point(glam::Vec2::new(25., 35.)),
                        )),
                    },
                )
            };
            pass.draw(
                &target,
                dst.as_raw(),
                vp,
                &[translated],
                eye_origin,
                #[cfg(feature = "horizon-terrain-probe")]
                Some(anchor + shift),
                #[cfg(feature = "horizon-mesh-probe")]
                wrist_open.map(|_| (&panel, &inventory)),
            )
            .unwrap();
            let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Test-only pixel readback"),
                size: (size.width * size.height * 4) as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            enc.copy_texture_to_buffer(
                target.texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(size.width * 4),
                        rows_per_image: Some(size.height),
                    },
                },
                size,
            );
            gpu.queue.submit([enc.finish()]);
            let (tx, rx) = std::sync::mpsc::channel();
            let slice = buffer.slice(..);
            slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
            gpu.device
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
            rx.recv_timeout(Duration::from_secs(2)).unwrap().unwrap();
            let bytes = slice.get_mapped_range().unwrap();
            #[cfg(feature = "horizon-mesh-probe")]
            if wrist_open == Some(true) {
                let panel_pixels = bytes.chunks_exact(4).filter(|c| c[..3] == [204; 3]).count();
                assert!(
                    panel_pixels > 30,
                    "wrist panel must be composited in each eye"
                );
            }

            #[cfg(feature = "horizon-mesh-probe")]
            if wrist_open == Some(false) {
                let bar_pixels = bytes
                    .chunks_exact(4)
                    .filter(|c| {
                        c[..3]
                            .iter()
                            .zip([36u8, 38, 46])
                            .all(|(a, b)| a.abs_diff(b) <= 1)
                    })
                    .count();
                assert!(
                    bar_pixels > 6,
                    "closed inventory hotbar not visible in each eye"
                );
            }

            #[cfg(feature = "horizon-terrain-probe")]
            {
                let greens = bytes
                    .chunks_exact(4)
                    .filter(|c| {
                        c[1] > c[0].saturating_add(c[0] / 3) && c[1] > c[2].saturating_add(35)
                    })
                    .count();
                assert!(
                    greens > 120,
                    "expected the Horizon grass terrain in the rendered image, found {greens} green pixels"
                );
            }
            let (sum, count, sum_y) = bytes
                .chunks_exact(4)
                .enumerate()
                .filter(|(_, c)| c[0] > 200 && c[1] < 30)
                .fold((0, 0, 0), |(sum, count, y), (i, _)| {
                    (
                        sum + i % size.width as usize,
                        count + 1,
                        y + i / size.width as usize,
                    )
                });
            assert!(count > 20, "expected visible red world lines");
            assert!(
                sum_y / count < 32,
                "positive world Y must be above the image center"
            );
            sum as f32 / count as f32
        };
        let left = centroid(-0.032, Vec3::ZERO);
        let right = centroid(0.032, Vec3::ZERO);
        assert!(left > right + 1.0, "eye parallax lost");
        let far = Vec3::new(32., 0., -50.);
        for (eye, near) in [(-0.032, left), (0.032, right)] {
            let distant = centroid(eye, far);
            assert!(
                (distant - near).abs() < 0.15,
                "outline drifted at far world coordinates: near {near}, far {distant}"
            );
        }
    }
}
