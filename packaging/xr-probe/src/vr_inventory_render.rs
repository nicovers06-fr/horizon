//! Stereoscopic UI for the tracked wrist plane. No extra swapchain is needed.
use crate::inventory::{Inventory, VrPanel};
use glam::{Mat4, Vec2, Vec3};

pub(crate) struct Renderer {
    pipe: wgpu::RenderPipeline,
    buffer: wgpu::Buffer,
}

impl Renderer {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Wrist inventory"),
            source: wgpu::ShaderSource::Wgsl(
                r#"
struct Out { @builtin(position) pos: vec4f, @location(0) color: vec4f };
@vertex fn vertex(@location(0) pos: vec4f, @location(1) color: vec4f) -> Out {
    return Out(pos, color);
}
@fragment fn fragment(in: Out) -> @location(0) vec4f { return in.color; }
"#
                .into(),
            ),
        });
        let pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Wrist inventory"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 32,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Wrist inventory vertices"),
            size: 256 * 1024,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { pipe, buffer }
    }

    pub(crate) fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        view: &wgpu::TextureView,
        (vp, eye): (Mat4, Vec3),
        (panel, inventory): (&VrPanel, &Inventory),
    ) {
        let mut vertices: Vec<[f32; 8]> = Vec::with_capacity(900);
        let mut quad = |points: [Vec3; 4], color: [f32; 4]| {
            for i in [0, 1, 2, 0, 2, 3] {
                let [x, y, z, w] = (vp * points[i].extend(1.)).to_array();
                vertices.push([x, y, z, w, color[0], color[1], color[2], color[3]]);
            }
        };
        let mut paint = |at: Vec2, size: Vec2, color| {
            let corners = [at, at + Vec2::X * size.x, at + size, at + Vec2::Y * size.y];
            quad(corners.map(|p| panel.wrist.point(p)), color);
        };
        if panel.paused {
            #[cfg(target_os = "linux")]
            let hint = panel.resume_hint;
            #[cfg(not(target_os = "linux"))]
            let hint = "Y POUR REPRENDRE";
            crate::pause_panel::paint(hint, panel.stats, &mut paint);
        } else if inventory.open {
            inventory.panel(panel.hover, panel.cursor, &mut paint);
        } else {
            inventory.wrist_hotbar(panel.hover, &mut paint);
        }
        if let Some((from, to)) = panel.ray
            && let Some(width) = (to - from).cross(eye - from).try_normalize()
        {
            let width = width * 0.0015;
            quad(
                [from - width, from + width, to + width, to - width],
                if panel.hover.is_some() {
                    [1., 0.93, 0.36, 1.]
                } else {
                    [0.44, 0.82, 1., 1.]
                },
            );
        }
        queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&vertices));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Wrist inventory overlay"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipe);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..vertices.len() as u32, 0..1);
    }
}
