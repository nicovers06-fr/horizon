//! Phone-only NativeActivity input, Vulkan swapchain and monoscopic view.
use std::time::{Duration, Instant};

use android_activity::{
    AndroidApp, InputStatus, MainEvent, PollEvent,
    input::{InputEvent, MotionAction, Source},
    ndk::native_window::NativeWindow,
};
use anyhow::{Context, Result};
use glam::{Mat4, Vec2, Vec3};
use jni::{
    JavaVM, jni_sig, jni_str,
    objects::{JObject, JString, JValue},
    refs::Global,
};

use crate::{
    android_form_factor::known_headset,
    build_palette::Block,
    flat_controls::{Action, Controls, Layout},
    flat_surface::android_surface_target,
    interop::WorldLines,
    inventory::{ICON, Inventory, inside, slot_art},
    terrain::{DEPTH, SKY, Terrain, reverse},
    vulkan::Cube,
    world::{Arena, ORIGIN, Player, SampleSwitch},
};

pub(crate) fn is_headset(app: &AndroidApp) -> Result<bool> {
    JavaVM::singleton()?.attach_current_thread_for_scope(|env| -> Result<_> {
        let raw = app.activity_as_ptr().cast();
        // SAFETY: android-activity owns this global reference for android_main.
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
        let mut identity = [String::new(), String::new(), String::new(), String::new()];
        for (value, field) in identity.iter_mut().zip([
            jni_str!("MANUFACTURER"),
            jni_str!("BRAND"),
            jni_str!("DEVICE"),
            jni_str!("MODEL"),
        ]) {
            let field = env
                .get_static_field(
                    jni_str!("android/os/Build"),
                    field,
                    jni_sig!("Ljava/lang/String;"),
                )?
                .l()?;
            if !field.is_null() {
                let field = env.cast_local::<JString>(field)?;
                *value = field.try_to_string(env)?;
            }
        }
        let [manufacturer, brand, device, model] = &identity;
        // On the Quest launcher, both generic Android VR checks can be false.
        if known_headset(manufacturer, brand, device, model) {
            return Ok(true);
        }
        let pm = env
            .call_method(
                &activity,
                jni_str!("getPackageManager"),
                jni_sig!("()Landroid/content/pm/PackageManager;"),
                &[],
            )?
            .l()?;
        let feature = env.new_string("android.hardware.vr.headtracking")?;
        if env
            .call_method(
                &pm,
                jni_str!("hasSystemFeature"),
                jni_sig!("(Ljava/lang/String;)Z"),
                &[JValue::Object(feature.as_ref())],
            )?
            .z()?
        {
            return Ok(true);
        }
        let service = env.new_string("uimode")?;
        let ui = env
            .call_method(
                &activity,
                jni_str!("getSystemService"),
                jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                &[JValue::Object(service.as_ref())],
            )?
            .l()?;
        // Android Configuration.UI_MODE_TYPE_VR_HEADSET.
        Ok(!ui.is_null()
            && env
                .call_method(&ui, jni_str!("getCurrentModeType"), jni_sig!("()I"), &[])?
                .i()?
                == 7)
    })
}

pub(crate) fn finish(app: &AndroidApp) {
    let finish = || -> Result<()> {
        JavaVM::singleton()?.attach_current_thread_for_scope(|env| -> Result<()> {
            let raw = app.activity_as_ptr().cast();
            // SAFETY: the NativeActivity still owns this reference.
            let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
            env.call_method(&activity, jni_str!("finish"), jni_sig!("()V"), &[])?;
            Ok(())
        })
    };
    if let Err(error) = finish() {
        log::warn!("Could not close the flat activity: {error:#}");
    }
}

#[derive(Default)]
pub(crate) struct LaunchLifecycle {
    pub window: bool,
    pub focused: bool,
    pub resumed: bool,
}

pub(crate) fn run(
    app: &AndroidApp,
    lifecycle: LaunchLifecycle,
    save: Option<std::path::PathBuf>,
    preview: Option<crate::LaunchPreview>,
    mut trace: impl FnMut(&'static str),
) -> Result<()> {
    let mut scene = Arena::default();
    if let Some(path) = preview {
        if path.is_live() {
            path.load_traced(&mut scene, &mut trace)
                .context("SOLO01: cannot load the local scene")?;
        } else if let Err(error) = path.load(&mut scene) {
            log::warn!("Horizon Android preview rejected: {error:#}");
        }
    }
    let mut sample = if scene.is_live() {
        None
    } else {
        Some(SampleSwitch::with_storage(save.as_deref())?)
    };
    let mut inventory = Inventory::for_scene(scene.is_live(), save.as_deref());
    if !scene.is_preview()
        && let Some(save) = save
        && let Err((_, error)) = scene.load(save)
    {
        log::warn!("Horizon Android storage unavailable: {error:#}");
    }
    let mut player = Player::default();
    let mut controls = Controls::default();
    let mut paused = false;
    let mut pause_changed = false;
    let mut frames = crate::frame_stats::FrameStats::default();
    let mut pause_summary = None;
    let mut inventory_fault_reported = false;
    let mut aimed_bench = false;
    let mut inv_pointer = None;
    let mut cursor = None;
    let mut renderer: Option<Renderer> = None;
    let mut has_window = lifecycle.window;
    let mut focused = lifecycle.focused;
    let mut resumed = lifecycle.resumed;
    let mut destroyed = false;
    let mut yaw = 0.0_f32;
    let mut pitch = -0.15_f32;
    let start = Instant::now();
    let mut last = start;

    while !destroyed {
        let active = has_window && focused && resumed;
        app.poll_events(if active { Some(Duration::ZERO) } else { None }, |event| {
            if let PollEvent::Main(event) = event {
                match event {
                    MainEvent::InitWindow { .. } => has_window = true,
                    MainEvent::TerminateWindow { .. } => {
                        renderer = None; // Drop the surface before Android clears the window.
                        has_window = false;
                    }
                    MainEvent::WindowResized { .. }
                    | MainEvent::ContentRectChanged { .. }
                    | MainEvent::ConfigChanged { .. } => {
                        controls.clear();
                        player.pause();
                    }
                    MainEvent::GainedFocus => focused = true,
                    MainEvent::LostFocus => focused = false,
                    MainEvent::Resume { .. } => resumed = true,
                    MainEvent::Pause => resumed = false,
                    MainEvent::Destroy => destroyed = true,
                    _ => {}
                }
                if !has_window || !focused || !resumed {
                    frames.clear();
                    controls.clear();
                    inv_pointer = None;
                    cursor = None;
                    aimed_bench = false;
                    player.pause();
                    last = Instant::now();
                }
            }
        });
        if destroyed {
            break;
        }

        if has_window
            && renderer.is_none()
            && let Some(window) = app.native_window()
            && dimensions(&window).is_some()
        {
            renderer = Some(Renderer::new(window, &scene)?);
        }
        let layout = renderer
            .as_ref()
            .and_then(|r| dimensions(&r.window))
            .map(|(w, h)| Layout::new(w, h, app.config().density().unwrap_or(160)));
        let active = focused && resumed && layout.is_some();

        if let Ok(mut events) = app.input_events_iter() {
            while events.next(|event| {
                let (Some(layout), InputEvent::MotionEvent(event)) =
                    (layout.as_ref().filter(|_| active), event)
                else {
                    return InputStatus::Unhandled;
                };
                if !matches!(event.source(), Source::Touchscreen | Source::Mouse) {
                    return InputStatus::Unhandled;
                }
                match event.action() {
                    MotionAction::Down | MotionAction::PointerDown => {
                        let p = event.pointer_at_index(event.pointer_index());
                        let point = Vec2::new(p.x(), p.y());
                        if (paused || !inventory.open)
                            && layout.pause_hit(point, paused)
                            && !pause_changed
                        {
                            paused = !paused;
                            if paused {
                                pause_summary = frames.summary();
                            }
                            frames.clear();
                            pause_changed = true;
                            controls.clear();
                            player.pause();
                        } else if paused || pause_changed {
                            // Do not feed touch events behind the modal or into queued world actions.
                        } else if inventory.open {
                            if inv_pointer.is_none() {
                                let (origin, scale) = layout.panel();
                                let uv = (point - origin) / scale;
                                cursor = Some(uv);
                                if let Some(slot) = inventory.at(uv) {
                                    inventory.press(slot);
                                    if inventory.open {
                                        inv_pointer = Some((p.pointer_id(), slot));
                                    }
                                }
                            }
                        } else if !scene.is_live()
                            && point.distance(layout.inventory_icon())
                                <= layout.button_radius() * 1.15
                        {
                            if aimed_bench {
                                inventory.open_table();
                            } else {
                                inventory.press(ICON);
                            }
                            controls.clear();
                            player.pause();
                        } else {
                            let (origin, side) = layout.hotbar();
                            if !scene.is_live() && inside(point, origin, Vec2::new(9. * side, side))
                            {
                                inventory.press(((point.x - origin.x) / side) as usize);
                            } else if !controls.jump_press_at(layout, point, scene.is_live()) {
                                controls.down(layout, p.pointer_id(), point);
                            }
                        }
                    }
                    MotionAction::Up | MotionAction::PointerUp => {
                        let p = event.pointer_at_index(event.pointer_index());
                        if let Some((id, first)) = inv_pointer
                            && id == p.pointer_id()
                        {
                            let (origin, scale) = layout.panel();
                            let uv = (Vec2::new(p.x(), p.y()) - origin) / scale;
                            if let Some(slot) = inventory.at(uv)
                                && inventory.drag_source(first)
                                && inventory.drop_slot(slot)
                                && slot != first
                            {
                                inventory.press(slot);
                            }
                            inv_pointer = None;
                            cursor = None;
                        }
                        controls.up(p.pointer_id());
                    }
                    MotionAction::Move => {
                        for p in event.pointers() {
                            let point = Vec2::new(p.x(), p.y());
                            if inventory.open {
                                if inv_pointer.is_some_and(|(id, _)| id == p.pointer_id()) {
                                    let (origin, scale) = layout.panel();
                                    cursor = Some((point - origin) / scale);
                                }
                            } else {
                                controls.motion(layout, p.pointer_id(), point);
                            }
                        }
                    }
                    MotionAction::Cancel => {
                        controls.clear();
                        inv_pointer = None;
                        cursor = None;
                    }
                    _ => return InputStatus::Unhandled,
                }
                InputStatus::Handled
            }) {}
        }

        let (Some(r), Some(layout)) = (renderer.as_mut(), layout) else {
            if has_window {
                std::thread::sleep(Duration::from_millis(16));
            }
            continue;
        };
        if !active {
            continue;
        }
        if inventory.storage_failed() && !inventory_fault_reported {
            crate::android_preview::inventory_save_fault(app);
            inventory_fault_reported = true;
        }
        let now = Instant::now();
        let delta = now.duration_since(last).as_secs_f32().min(0.04);
        last = now;
        let pause_changed = std::mem::take(&mut pause_changed);
        let jump = controls.take_jump_press() && !inventory.open && !paused && !pause_changed;
        let [place, remove, toggle, home] = if inventory.open || paused || pause_changed {
            [false; 4]
        } else {
            controls.take_actions()
        };
        let switched = sample.as_mut().is_some_and(|sample| {
            sample.update(Some(false), &mut scene)
                | (toggle && sample.update(Some(true), &mut scene))
        });
        let reset = (home || switched) && !scene.is_live();
        if reset {
            frames.clear();
        }
        let mut dirty = switched;
        #[cfg(feature = "horizon-live-solo")]
        {
            let (changed, spawn) = scene.update_live().map_err(|error| {
                trace("Solo: local server did not enter the world");
                error.context("SOLO01: cannot enter the local world")
            })?;
            dirty |= changed;
            if let Some(spawn) = spawn {
                trace("Solo: local player ready");
                player.align_live(Vec3::ZERO, Vec3::NEG_Z, spawn);
            }
        }

        if reset {
            yaw = 0.;
            pitch = -0.15;
            dirty |= scene.reset_stream();
        }
        let look = controls.axes[1];
        yaw = (yaw - look.x * delta * 1.85).rem_euclid(std::f32::consts::TAU);
        pitch = (pitch + look.y * delta * 1.35).clamp(-1.43, 1.43);
        let heading = Vec3::new(-yaw.sin(), 0., -yaw.cos());
        let forward = heading * pitch.cos() + Vec3::Y * pitch.sin();
        if reset {
            player.align(Vec3::ZERO, Vec3::NEG_Z);
        }
        if !paused && !pause_changed {
            player.tick_touch(
                &scene,
                heading,
                controls.axes[0],
                now.duration_since(start).as_nanos().min(i64::MAX as u128) as i64,
                jump,
            );
        }
        let eye = player.transform().transform_point3(Vec3::ZERO);
        #[cfg(feature = "horizon-live-solo")]
        if let Some(live) = &mut scene.live {
            let (grounded, collision) = player.live_contact();
            live.move_player(player.live_feet(eye), forward, grounded, collision)?;
        }

        dirty |= scene.update_stream(eye);
        let block = inventory.block();
        if let Some(block) = block {
            scene.select_build_block(block);
        }
        #[cfg(feature = "horizon-live-solo")]
        if scene.is_live() {
            let mine =
                (!inventory.open && !paused && !pause_changed && !place && controls.break_held())
                    .then_some((eye, forward));
            scene.mine_live(mine, player.live_contact().0)?;
        }
        let old_save_fault = scene.demo_save_fault();
        if !inventory.open
            && !paused
            && place != remove
            && (place || !scene.is_live())
            && (!place || block.is_some() || scene.is_live())
        {
            dirty |= scene.edit_from_ray(eye, forward, place, eye)?;
        }
        #[cfg(feature = "horizon-live-solo")]
        if let Some(live) = &mut scene.live {
            live.drain_notices(&mut trace);
        }
        if scene.demo_save_fault() && (switched || !old_save_fault) {
            crate::android_preview::demo_save_fault(app);
        }
        let target_hit = (!inventory.open && !paused)
            .then(|| scene.hit(eye, forward))
            .flatten();
        aimed_bench = target_hit
            .as_ref()
            .is_some_and(|hit| scene.is_workbench(hit));
        let log_axis = if block == Some(Block::OakLog) {
            target_hit
                .as_ref()
                .and_then(|hit| hit.placement_face())
                .map(|face| face.axis())
        } else {
            None
        };
        let target = target_hit.as_ref().and_then(|hit| {
            if block == Some(Block::OakLog) {
                scene.selection(hit)
            } else {
                scene.highlight(hit.cell)
            }
        });
        if dirty {
            r.terrain
                .replace_world(&r.device, &r.queue, r.config.format, &scene)?;
        }
        let modal = if paused { Some(pause_summary) } else { None };
        match r.draw(
            &layout,
            &controls,
            (eye, forward),
            (target, log_axis, aimed_bench),
            (scene.is_preview(), scene.is_live()),
            (&inventory, cursor, modal),
        )? {
            FrameOutcome::Presented if !paused && !inventory.open => {
                frames.submitted(Instant::now())
            }
            FrameOutcome::Skipped => {}
            FrameOutcome::Recreate => {
                frames.clear();
                renderer = None;
            }
            _ => frames.clear(),
        }
    }
    Ok(())
}

fn dimensions(window: &NativeWindow) -> Option<(u32, u32)> {
    let (w, h) = (window.width(), window.height());
    (w > 0 && h > 0).then_some((w as u32, h as u32))
}

enum FrameOutcome {
    Presented,
    Skipped,
    Interrupted,
    Recreate,
}

type PauseSummary = Option<Option<crate::frame_stats::Summary>>;
type UiState<'a> = (&'a Inventory, Option<Vec2>, PauseSummary);

struct Renderer {
    // Drop surface first; the retained NativeWindow owns the raw handle.
    surface: wgpu::Surface<'static>,
    window: NativeWindow,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    terrain: Terrain,
    depth: wgpu::TextureView,
    hud: Hud,
    lines: WorldLines,
}

impl Renderer {
    fn new(window: NativeWindow, scene: &Arena) -> Result<Self> {
        let (width, height) = dimensions(&window).context("empty Android window")?;
        let mut instance_desc = wgpu::InstanceDescriptor::new_without_display_handle();
        instance_desc.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(instance_desc);
        // SAFETY: NativeWindow retains the handle and outlives the surface.
        let surface =
            unsafe { instance.create_surface_unsafe(android_surface_target(window.ptr().cast())) }
                .context("create phone Vulkan surface")?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .context("no phone Vulkan surface adapter")?;
        let mut config = surface
            .get_default_config(&adapter, width, height)
            .context("phone Vulkan surface has no compatible format")?;
        config.present_mode = wgpu::PresentMode::Fifo;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                required_limits:
                    wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
                ..Default::default()
            }))?;
        surface.configure(&device, &config);
        let mut terrain = Terrain::new(&device, &queue, config.format);
        terrain.replace_world(&device, &queue, config.format, scene)?;
        let depth = depth(&device, width, height);
        let hud = Hud::new(&device, config.format);
        let lines = WorldLines::new(&device, config.format);
        Ok(Self {
            surface,
            window,
            device,
            queue,
            config,
            terrain,
            depth,
            hud,
            lines,
        })
    }

    fn draw(
        &mut self,
        layout: &Layout,
        controls: &Controls,
        (eye, aim): (Vec3, Vec3),
        (target, log_axis, aimed_bench): (Option<Cube>, Option<usize>, bool),
        mode: (bool, bool),
        inventory: UiState<'_>,
    ) -> Result<FrameOutcome> {
        let (w, h) = (layout.size.x as u32, layout.size.y as u32);
        if (w, h) != (self.config.width, self.config.height) {
            self.config.width = w;
            self.config.height = h;
            self.surface.configure(&self.device, &self.config);
            self.depth = depth(&self.device, w, h);
        }
        use wgpu::CurrentSurfaceTexture::*;
        let frame = match self.surface.get_current_texture() {
            Success(f) | Suboptimal(f) => f,
            Timeout => {
                std::thread::sleep(Duration::from_millis(16));
                return Ok(FrameOutcome::Skipped);
            }
            Occluded => {
                std::thread::sleep(Duration::from_millis(16));
                return Ok(FrameOutcome::Interrupted);
            }
            Lost => return Ok(FrameOutcome::Recreate),
            Outdated => {
                self.surface.configure(&self.device, &self.config);
                return Ok(FrameOutcome::Interrupted);
            }
            Validation => anyhow::bail!("phone Vulkan surface validation failed"),
        };
        let p = Mat4::perspective_rh(62_f32.to_radians(), w as f32 / h as f32, 0.055, 96.);
        let vp = reverse(p * Mat4::look_to_rh(eye, aim, Vec3::Y));
        self.terrain.stage(&self.queue, vp, eye, ORIGIN);
        let line_count = self
            .lines
            .stage(&self.queue, vp, eye, [w, h], target.as_slice());
        let count = self.hud.upload(
            &self.queue,
            layout,
            controls,
            (target.is_some(), log_axis, aimed_bench),
            mode,
            inventory,
        );

        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let [r, g, b, a] = SKY.map(f64::from);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(color(
                    &view,
                    wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                ))],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            self.terrain.draw(&mut pass);
            self.lines.draw(&mut pass, line_count);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(color(&view, wgpu::LoadOp::Load))],
                ..Default::default()
            });
            pass.set_pipeline(&self.hud.pipeline);
            pass.set_vertex_buffer(0, self.hud.buffer.slice(..));
            pass.draw(0..count, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
        Ok(FrameOutcome::Presented)
    }
}

fn color(
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPassColorAttachment<'_> {
    wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations {
            load,
            store: wgpu::StoreOp::Store,
        },
    }
}

fn depth(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("Android flat depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

struct Hud {
    pipeline: wgpu::RenderPipeline,
    buffer: wgpu::Buffer,
}

impl Hud {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Android touch HUD"),
            source: wgpu::ShaderSource::Wgsl(include_str!("flat_hud.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Android touch HUD"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 24,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0=>Float32x2,1=>Float32x4],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Android touch HUD vertices"),
            size: 256 * 1024,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { pipeline, buffer }
    }

    fn upload(
        &self,
        queue: &wgpu::Queue,
        layout: &Layout,
        controls: &Controls,
        (target, log_axis, aimed_bench): (bool, Option<usize>, bool),
        (preview, live): (bool, bool),
        (inventory, cursor, pause_summary): UiState<'_>,
    ) -> u32 {
        const WHITE: [f32; 4] = [1., 1., 1., 0.93];
        const PANEL: [f32; 4] = [0.015, 0.023, 0.04, 0.72];
        let r = layout.radius;
        let mut mesh = Overlay {
            size: layout.size,
            verts: Vec::with_capacity(2400),
        };
        if let Some(summary) = pause_summary {
            mesh.rect(Vec2::ZERO, layout.size, [0.02, 0.02, 0.02, 0.55]);
            let (origin, scale) = layout.panel();
            crate::pause_panel::paint("TOUCHER POUR REPRENDRE", summary, &mut |at, size, color| {
                mesh.rect(origin + at * scale, size * scale, color)
            });
            queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&mesh.verts));
            return mesh.verts.len() as u32;
        }
        if inventory.open {
            mesh.rect(Vec2::ZERO, layout.size, [0.02, 0.02, 0.02, 0.55]);
            let (origin, scale) = layout.panel();
            let cursor = cursor
                .filter(|&uv| inside(uv, crate::inventory::PANEL_ORIGIN, crate::inventory::SIZE));
            inventory.panel(
                cursor.and_then(|uv| inventory.at(uv)),
                cursor,
                &mut |at, size, color| mesh.rect(origin + at * scale, size * scale, color),
            );
            queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&mesh.verts));
            return mesh.verts.len() as u32;
        }
        for (center, offset) in controls.visible_sticks() {
            mesh.circle(center, r, [0.09, 0.15, 0.12, 0.40]);
            mesh.ring(center, r, r / 30., [0.96, 0.93, 0.86, 0.60]);
            let knob = center + offset;
            mesh.circle(knob, layout.thumb, [0.90, 0.78, 0.54, 0.75]);
            mesh.ring(knob, layout.thumb, r / 60., [0.96, 0.93, 0.86, 0.87]);
        }
        let br = layout.button_radius();
        for (action, at) in layout.buttons {
            if live && !matches!(action, Action::Place | Action::Break) {
                continue;
            }
            mesh.circle(at, br, PANEL);
            mesh.ring(
                at,
                br,
                br * 0.042,
                if action == Action::Terrain && preview {
                    [0.25, 1., 0.5, 1.]
                } else {
                    WHITE
                },
            );
            let mut line = |x0, y0, x1, y1| {
                mesh.line(
                    at + Vec2::new(x0, y0) * br,
                    at + Vec2::new(x1, y1) * br,
                    br * 0.10,
                    WHITE,
                )
            };
            match action {
                Action::Place | Action::Break => {
                    line(-0.43, 0., 0.43, 0.);
                    if action == Action::Place {
                        line(0., -0.43, 0., 0.43);
                    }
                }
                Action::Terrain => {
                    line(-0.48, 0.29, -0.05, -0.38);
                    line(-0.05, -0.38, 0.21, 0.02);
                    line(0.13, -0.1, 0.26, -0.28);
                    line(0.26, -0.28, 0.54, 0.29);
                    line(-0.48, 0.29, 0.54, 0.29);
                }
                Action::Recenter => {
                    line(-0.42, -0.03, 0., -0.43);
                    line(0., -0.43, 0.42, -0.03);
                    line(-0.28, -0.12, -0.28, 0.39);
                    line(0.28, -0.12, 0.28, 0.39);
                    line(-0.28, 0.39, 0.28, 0.39);
                }
            }
        }
        if live {
            let at = layout.jump_icon();
            mesh.circle(at, br, PANEL);
            mesh.ring(at, br, br * 0.042, WHITE);
            let up = at - Vec2::Y * br * 0.40;
            mesh.line(at + Vec2::Y * br * 0.38, up, br * 0.10, WHITE);
            for side in [-1., 1.] {
                mesh.line(at + Vec2::X * (br * 0.30 * side), up, br * 0.10, WHITE);
            }
        }
        if !live {
            let (origin, side) = layout.hotbar();
            for (i, &block) in inventory.hotbar.iter().enumerate() {
                slot_art(
                    Vec2::ZERO,
                    block,
                    false,
                    i == inventory.active,
                    &mut |p, size, color| {
                        let at = origin + Vec2::X * (i as f32 * side);
                        mesh.rect(at + p * (side / 18.), size * (side / 18.), color);
                    },
                );
            }
        }
        let pause = layout.pause_icon();
        mesh.circle(pause, br, PANEL);
        mesh.ring(pause, br, br * 0.042, WHITE);
        for x in [-0.29, 0.12] {
            mesh.rect(
                pause + Vec2::new(x, -0.36) * br,
                Vec2::new(0.17, 0.72) * br,
                WHITE,
            );
        }
        if !live {
            let menu = layout.inventory_icon();
            mesh.circle(menu, br, PANEL);
            mesh.ring(menu, br, br * 0.042, WHITE);
            for y in -1..=1 {
                for x in -1..=1 {
                    mesh.rect(
                        menu + Vec2::new(x as f32, y as f32) * br * 0.32 - Vec2::splat(br * 0.105),
                        Vec2::splat(br * 0.21),
                        WHITE,
                    );
                }
            }
            if aimed_bench {
                mesh.rect(
                    menu + Vec2::new(-br * 0.82, br * 1.12),
                    Vec2::new(br * 1.64, br * 0.42),
                    PANEL,
                );
                crate::inventory_text::draw(
                    "ETABLI",
                    menu + Vec2::new(-br * 0.65, br * 1.19),
                    br * 0.055,
                    [1., 0.90, 0.54, 1.],
                    &mut |p, size, color| mesh.rect(p, size, color),
                );
            }
        }
        let center = layout.size * 0.5;
        let col = if target { [0.30, 1., 0.57, 1.] } else { WHITE };
        for direction in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
            let from = center + direction * br * 0.081;
            let to = center + direction * br * 0.21;
            mesh.line(from, to, br * 0.046, PANEL);
            mesh.line(from, to, br * 0.023, col);
        }
        if let Some(axis) = log_axis {
            let at = center + Vec2::new(-br * 0.52, br * 0.36);
            mesh.rect(at, Vec2::new(br * 1.04, br * 0.34), PANEL);
            let name = if axis == 1 { "VERT" } else { "HORIZ" };
            let ink = if axis == 1 {
                [1., 0.86, 0.32, 1.]
            } else {
                [0.26, 0.93, 1., 1.]
            };
            let px = br * 0.047;
            let text_x = at.x + (br * 1.04 - name.len() as f32 * 4. * px) * 0.5;
            crate::inventory_text::draw(
                name,
                Vec2::new(text_x, at.y + br * 0.05),
                px,
                ink,
                &mut |p, size, color| mesh.rect(p, size, color),
            );
        }
        queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&mesh.verts));
        mesh.verts.len() as u32
    }
}

struct Overlay {
    size: Vec2,
    verts: Vec<[f32; 6]>,
}

impl Overlay {
    fn rect(&mut self, at: Vec2, size: Vec2, color: [f32; 4]) {
        let a = at;
        let b = at + Vec2::X * size.x;
        let c = at + size;
        let d = at + Vec2::Y * size.y;
        self.triangle([a, b, c], color);
        self.triangle([a, c, d], color);
    }

    fn triangle(&mut self, p: [Vec2; 3], [r, g, b, a]: [f32; 4]) {
        self.verts.extend(p.map(|p| {
            [
                p.x / self.size.x * 2. - 1.,
                1. - p.y / self.size.y * 2.,
                r,
                g,
                b,
                a,
            ]
        }));
    }
    fn circle(&mut self, at: Vec2, r: f32, color: [f32; 4]) {
        for i in 0..24 {
            self.triangle([at, at + unit(i) * r, at + unit(i + 1) * r], color);
        }
    }
    fn ring(&mut self, at: Vec2, r: f32, width: f32, color: [f32; 4]) {
        for i in 0..24 {
            let u = unit(i);
            let v = unit(i + 1);
            let [a, b, c, d] = [
                at + u * r,
                at + v * r,
                at + v * (r - width),
                at + u * (r - width),
            ];
            self.triangle([a, b, c], color);
            self.triangle([a, c, d], color);
        }
    }
    fn line(&mut self, a: Vec2, b: Vec2, width: f32, color: [f32; 4]) {
        let normal = (b - a).normalize().perp() * width * 0.5;
        self.triangle([a - normal, b - normal, b + normal], color);
        self.triangle([a - normal, b + normal, a + normal], color);
    }
}

fn unit(i: i32) -> Vec2 {
    Vec2::from_angle(i as f32 * std::f32::consts::TAU / 24.)
}
