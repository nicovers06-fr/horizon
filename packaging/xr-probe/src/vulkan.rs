#[cfg(not(feature = "horizon-render-probe"))]
use std::io::Cursor;

use anyhow::{Context, Result, ensure};
use ash::vk::{self, Handle};
use glam::Mat4;
use openxr as xr;

#[cfg(feature = "horizon-render-probe")]
use crate::interop;

pub(crate) struct Graphics {
    // Drop the loader last; device and instance dispatch tables use its code.
    _entry: ash::Entry,
    instance: ash::Instance,
    physical: vk::PhysicalDevice,
    device: Option<ash::Device>,
    family: u32,
    #[cfg(feature = "horizon-render-probe")]
    pub(crate) horizon: Option<interop::Gpu>,
}

impl Graphics {
    pub(crate) fn new(xr: &xr::Instance, system: xr::SystemId) -> Result<Self> {
        #[cfg(not(feature = "horizon-render-probe"))]
        let api_version = vk::API_VERSION_1_1;
        #[cfg(feature = "horizon-render-probe")]
        let api_version = interop::INSTANCE_API_VERSION;
        let v = xr::Version::new(
            vk::api_version_major(api_version) as u16,
            vk::api_version_minor(api_version) as u16,
            0,
        );
        let req = xr.graphics_requirements::<xr::Vulkan>(system)?;
        ensure!(
            req.min_api_version_supported <= v
                && v.major() <= req.max_api_version_supported.major(),
            "OpenXR runtime does not admit Vulkan {v}"
        );
        // SAFETY: Vulkan function pointer has the same calling convention and ABI as the
        // OpenXR PFN; the raw creation structs and extension chain live through the calls.
        unsafe {
            let entry = ash::Entry::load().context("load Vulkan")?;
            #[cfg(feature = "horizon-render-probe")]
            ensure!(
                entry
                    .try_enumerate_instance_version()?
                    .unwrap_or(vk::API_VERSION_1_0)
                    >= api_version,
                "Horizon render diagnostic needs a Vulkan 1.3 instance loader",
            );
            let gipa = std::mem::transmute::<
                vk::PFN_vkGetInstanceProcAddr,
                xr::sys::platform::VkGetInstanceProcAddr,
            >(entry.static_fn().get_instance_proc_addr);
            let app = vk::ApplicationInfo::default()
                .application_name(c"Horizon XR Probe")
                .api_version(api_version);
            let info = vk::InstanceCreateInfo::default().application_info(&app);
            #[cfg(feature = "horizon-render-probe")]
            let extensions = interop::instance_extensions(&entry)?;
            #[cfg(feature = "horizon-render-probe")]
            let pointers: Vec<_> = extensions.iter().map(|name| name.as_ptr()).collect();
            #[cfg(feature = "horizon-render-probe")]
            let info = info.enabled_extension_names(&pointers);
            let raw = xr
                .create_vulkan_instance(
                    system,
                    gipa,
                    (&info as *const vk::InstanceCreateInfo).cast(),
                )?
                .map_err(vk::Result::from_raw)?;
            let instance =
                ash::Instance::load(entry.static_fn(), vk::Instance::from_raw(raw as u64));
            let mut out = Self {
                _entry: entry,
                instance,
                physical: vk::PhysicalDevice::null(),
                device: None,
                family: 0,
                #[cfg(feature = "horizon-render-probe")]
                horizon: None,
            };
            out.physical =
                vk::PhysicalDevice::from_raw(xr.vulkan_graphics_device(system, raw)? as u64);
            let props = out.instance.get_physical_device_properties(out.physical);
            ensure!(
                props.api_version >= vk::API_VERSION_1_1,
                "GPU lacks Vulkan 1.1"
            );
            out.family = out
                .instance
                .get_physical_device_queue_family_properties(out.physical)
                .iter()
                .position(|f| f.queue_count > 0 && f.queue_flags.contains(vk::QueueFlags::GRAPHICS))
                .context("GPU selected by OpenXR has no graphics queue")?
                as u32;
            #[cfg(feature = "horizon-render-probe")]
            {
                let horizon = interop::Gpu::new(
                    &out._entry,
                    &out.instance,
                    out.physical,
                    out.family,
                    extensions,
                    |info| {
                        let device = xr
                            .create_vulkan_device(
                                system,
                                gipa,
                                out.physical.as_raw() as _,
                                (info as *const vk::DeviceCreateInfo).cast(),
                            )?
                            .map_err(vk::Result::from_raw)?;
                        let device = ash::Device::load(
                            out.instance.fp_v1_0(),
                            vk::Device::from_raw(device as u64),
                        );
                        // Establish ownership before any later fallible HAL import.
                        out.device = Some(device.clone());
                        Ok(device)
                    },
                )?;
                out.horizon = Some(horizon);
            }
            #[cfg(not(feature = "horizon-render-probe"))]
            {
                let queues = [vk::DeviceQueueCreateInfo::default()
                    .queue_family_index(out.family)
                    .queue_priorities(&[1.0])];
                let info = vk::DeviceCreateInfo::default().queue_create_infos(&queues);
                let raw_device = xr
                    .create_vulkan_device(
                        system,
                        gipa,
                        out.physical.as_raw() as _,
                        (&info as *const vk::DeviceCreateInfo).cast(),
                    )?
                    .map_err(vk::Result::from_raw)?;
                out.device = Some(ash::Device::load(
                    out.instance.fp_v1_0(),
                    vk::Device::from_raw(raw_device as u64),
                ));
            }
            Ok(out)
        }
    }

    #[cfg(all(test, target_os = "linux", feature = "horizon-render-probe"))]
    pub(crate) fn software_test_device() -> Result<Self> {
        // Use the exact HAL import path with direct Vulkan creation in place of
        // xrCreateVulkan* only. No XR runtime or compositor is implied by this test.
        unsafe {
            let entry = ash::Entry::load()?;
            let extensions = interop::instance_extensions(&entry)?;
            let pointers: Vec<_> = extensions.iter().map(|name| name.as_ptr()).collect();
            let app = vk::ApplicationInfo::default().api_version(interop::INSTANCE_API_VERSION);
            let instance = entry.create_instance(
                &vk::InstanceCreateInfo::default()
                    .application_info(&app)
                    .enabled_extension_names(&pointers),
                None,
            )?;
            let mut out = Self {
                _entry: entry,
                instance,
                physical: vk::PhysicalDevice::null(),
                device: None,
                family: 0,
                horizon: None,
            };
            out.physical = out
                .instance
                .enumerate_physical_devices()?
                .into_iter()
                .find(|physical| {
                    out.instance
                        .get_physical_device_properties(*physical)
                        .device_type
                        == vk::PhysicalDeviceType::CPU
                })
                .context("this test needs a CPU Vulkan implementation (Mesa Lavapipe)")?;
            out.family = out
                .instance
                .get_physical_device_queue_family_properties(out.physical)
                .iter()
                .position(|f| f.queue_count > 0 && f.queue_flags.contains(vk::QueueFlags::GRAPHICS))
                .context("no graphics queue")? as u32;
            out.horizon = Some(interop::Gpu::new(
                &out._entry,
                &out.instance,
                out.physical,
                out.family,
                extensions,
                |info| {
                    let device = out.instance.create_device(out.physical, info, None)?;
                    out.device = Some(device.clone());
                    Ok(device)
                },
            )?);
            Ok(out)
        }
    }

    #[cfg(feature = "horizon-render-probe")]
    pub(crate) fn family(&self) -> u32 {
        self.family
    }

    pub(crate) fn binding(&self) -> xr::vulkan::SessionCreateInfo {
        xr::vulkan::SessionCreateInfo {
            instance: self.instance.handle().as_raw() as _,
            physical_device: self.physical.as_raw() as _,
            device: self.device().handle().as_raw() as _,
            queue_family_index: self.family,
            queue_index: 0,
        }
    }

    pub(crate) fn device(&self) -> &ash::Device {
        self.device.as_ref().expect("initialized graphics")
    }
}

impl Drop for Graphics {
    fn drop(&mut self) {
        #[cfg(feature = "horizon-render-probe")]
        drop(self.horizon.take());
        // SAFETY: XR session and all views borrow or are scoped inside Graphics' lifetime.
        unsafe {
            if let Some(device) = &self.device {
                let _ = device.device_wait_idle();
                device.destroy_device(None);
            }
            self.instance.destroy_instance(None);
        }
    }
}

#[cfg(not(feature = "horizon-render-probe"))]
pub(crate) struct Pass<'a> {
    device: &'a ash::Device,
    queue: vk::Queue,
    render: vk::RenderPass,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    pool: vk::CommandPool,
    command: vk::CommandBuffer,
}

#[derive(Clone, Copy)]
pub(crate) struct Cube {
    pub(crate) model: Mat4,
    pub(crate) color: [f32; 4],
}

#[cfg(not(feature = "horizon-render-probe"))]
impl<'a> Pass<'a> {
    pub(crate) fn new(graphics: &'a Graphics, format: vk::Format) -> Result<Self> {
        let device = graphics.device();
        // SAFETY: all created objects belong to this enabled graphics queue/device.
        unsafe {
            let mut pass = Self {
                device,
                queue: device.get_device_queue(graphics.family, 0),
                render: vk::RenderPass::null(),
                layout: vk::PipelineLayout::null(),
                pipeline: vk::Pipeline::null(),
                pool: vk::CommandPool::null(),
                command: vk::CommandBuffer::null(),
            };
            let attachments = [vk::AttachmentDescription::default()
                .format(format)
                .samples(vk::SampleCountFlags::TYPE_1)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE)
                .initial_layout(vk::ImageLayout::UNDEFINED)
                .final_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
            let colors = [vk::AttachmentReference {
                attachment: 0,
                layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            }];
            let subpasses = [vk::SubpassDescription::default()
                .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
                .color_attachments(&colors)];
            let dependencies = [vk::SubpassDependency::default()
                .src_subpass(vk::SUBPASS_EXTERNAL)
                .dst_subpass(0)
                .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
                .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
                .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)];
            pass.render = device.create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&attachments)
                    .subpasses(&subpasses)
                    .dependencies(&dependencies),
                None,
            )?;
            let push = [vk::PushConstantRange {
                stage_flags: vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                offset: 0,
                size: 80,
            }];
            pass.layout = device.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().push_constant_ranges(&push),
                None,
            )?;
            pass.build_pipeline()?;
            pass.pool = device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .queue_family_index(graphics.family)
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                None,
            )?;
            pass.command = device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(pass.pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )?[0];
            Ok(pass)
        }
    }

    unsafe fn build_pipeline(&mut self) -> Result<()> {
        let code = ash::util::read_spv(&mut Cursor::new(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/cube.spv"
        ))))?;
        let d = self.device;
        // SAFETY: SPIR-V generated at build time; shader stays alive until pipeline creation returns.
        unsafe {
            let shader =
                d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
            let stages = [
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::VERTEX)
                    .module(shader)
                    .name(c"vertex_main"),
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::FRAGMENT)
                    .module(shader)
                    .name(c"fragment_main"),
            ];
            let result = d.create_graphics_pipelines(
                vk::PipelineCache::null(),
                &[vk::GraphicsPipelineCreateInfo::default()
                    .stages(&stages)
                    .layout(self.layout)
                    .render_pass(self.render)
                    .vertex_input_state(&vk::PipelineVertexInputStateCreateInfo::default())
                    .input_assembly_state(
                        &vk::PipelineInputAssemblyStateCreateInfo::default()
                            .topology(vk::PrimitiveTopology::LINE_LIST),
                    )
                    .viewport_state(
                        &vk::PipelineViewportStateCreateInfo::default()
                            .viewport_count(1)
                            .scissor_count(1),
                    )
                    .rasterization_state(
                        &vk::PipelineRasterizationStateCreateInfo::default().line_width(1.0),
                    )
                    .multisample_state(
                        &vk::PipelineMultisampleStateCreateInfo::default()
                            .rasterization_samples(vk::SampleCountFlags::TYPE_1),
                    )
                    .color_blend_state(
                        &vk::PipelineColorBlendStateCreateInfo::default()
                            .attachments(&[vk::PipelineColorBlendAttachmentState::default()
                                .color_write_mask(vk::ColorComponentFlags::RGBA)]),
                    )
                    .dynamic_state(
                        &vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&[
                            vk::DynamicState::VIEWPORT,
                            vk::DynamicState::SCISSOR,
                        ]),
                    )],
                None,
            );
            d.destroy_shader_module(shader, None);
            self.pipeline = match result {
                Ok(pipelines) => pipelines[0],
                Err((partial, e)) => {
                    for p in partial {
                        d.destroy_pipeline(p, None);
                    }
                    return Err(e.into());
                }
            };
        }
        Ok(())
    }

    pub(crate) fn target(
        &self,
        image: u64,
        format: vk::Format,
        extent: vk::Extent2D,
    ) -> Result<Target<'a>> {
        let d = self.device;
        // SAFETY: image is borrowed from the session's swapchain on the same Vulkan device.
        unsafe {
            let view = d.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(vk::Image::from_raw(image))
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(format)
                    .subresource_range(
                        vk::ImageSubresourceRange::default()
                            .aspect_mask(vk::ImageAspectFlags::COLOR)
                            .level_count(1)
                            .layer_count(1),
                    ),
                None,
            )?;
            let mut out = Target {
                device: d,
                view,
                framebuffer: vk::Framebuffer::null(),
                extent,
            };
            out.framebuffer = d.create_framebuffer(
                &vk::FramebufferCreateInfo::default()
                    .render_pass(self.render)
                    .attachments(&[view])
                    .width(extent.width)
                    .height(extent.height)
                    .layers(1),
                None,
            )?;
            Ok(out)
        }
    }

    pub(crate) fn draw(&self, target: &Target<'_>, vp: Mat4, cubes: &[Cube]) -> Result<()> {
        let d = self.device;
        let cmd = self.command;
        let area = vk::Rect2D {
            offset: vk::Offset2D::default(),
            extent: target.extent,
        };
        // SAFETY: caller acquired and waited for this image; queue is used on this thread only.
        // This synchronous probe waits before XR image release; production must use bounded fences.
        unsafe {
            d.reset_command_buffer(cmd, vk::CommandBufferResetFlags::empty())?;
            d.begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            d.cmd_begin_render_pass(
                cmd,
                &vk::RenderPassBeginInfo::default()
                    .render_pass(self.render)
                    .framebuffer(target.framebuffer)
                    .render_area(area)
                    .clear_values(&[vk::ClearValue {
                        color: vk::ClearColorValue {
                            float32: [0.02, 0.035, 0.06, 1.0],
                        },
                    }]),
                vk::SubpassContents::INLINE,
            );
            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipeline);
            d.cmd_set_viewport(
                cmd,
                0,
                &[vk::Viewport {
                    x: 0.0,
                    y: 0.0,
                    width: target.extent.width as f32,
                    height: target.extent.height as f32,
                    min_depth: 0.0,
                    max_depth: 1.0,
                }],
            );
            d.cmd_set_scissor(cmd, 0, &[area]);
            for cube in cubes {
                let mut bytes = [0; 80];
                for (out, value) in bytes.chunks_exact_mut(4).zip(
                    (vp * cube.model)
                        .to_cols_array()
                        .into_iter()
                        .chain(cube.color),
                ) {
                    out.copy_from_slice(&value.to_ne_bytes());
                }
                d.cmd_push_constants(
                    cmd,
                    self.layout,
                    vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                    0,
                    &bytes,
                );
                d.cmd_draw(cmd, 24, 1, 0, 0);
            }
            d.cmd_end_render_pass(cmd);
            d.end_command_buffer(cmd)?;
            d.queue_submit(
                self.queue,
                &[vk::SubmitInfo::default().command_buffers(&[cmd])],
                vk::Fence::null(),
            )?;
            d.queue_wait_idle(self.queue)
                .map_err(|e| anyhow::anyhow!("wait for XR eye rendering: {e}"))?;
        }
        Ok(())
    }
}

#[cfg(not(feature = "horizon-render-probe"))]
impl Drop for Pass<'_> {
    fn drop(&mut self) {
        unsafe {
            let _ = self.device.queue_wait_idle(self.queue);
            self.device.destroy_command_pool(self.pool, None);
            self.device.destroy_pipeline(self.pipeline, None);
            self.device.destroy_pipeline_layout(self.layout, None);
            self.device.destroy_render_pass(self.render, None);
        }
    }
}

#[cfg(not(feature = "horizon-render-probe"))]
pub(crate) struct Target<'a> {
    device: &'a ash::Device,
    view: vk::ImageView,
    framebuffer: vk::Framebuffer,
    extent: vk::Extent2D,
}

#[cfg(not(feature = "horizon-render-probe"))]
impl Drop for Target<'_> {
    fn drop(&mut self) {
        unsafe {
            self.device.destroy_framebuffer(self.framebuffer, None);
            self.device.destroy_image_view(self.view, None);
            // The OpenXR runtime owns the VkImage itself.
        }
    }
}
