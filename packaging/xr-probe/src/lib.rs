#![cfg(any(target_os = "linux", target_os = "android"))]

#[cfg(all(feature = "horizon-mesh-probe", target_os = "android"))]
mod android_flat;
#[cfg(all(feature = "horizon-mesh-probe", any(target_os = "android", test)))]
mod android_form_factor;
#[cfg(all(feature = "horizon-mesh-probe", target_os = "android"))]
mod android_preview;
#[cfg(all(feature = "horizon-startup-diagnostics", target_os = "android"))]
mod android_startup_trace;
#[cfg(feature = "horizon-mesh-probe")]
mod anvil_copy;
#[cfg(feature = "horizon-mesh-probe")]
mod build_palette;
#[cfg(feature = "horizon-mesh-probe")]
mod bundled_sample;
#[cfg(feature = "horizon-mesh-probe")]
mod bundled_sides;
#[cfg(feature = "horizon-mesh-probe")]
mod chunk_mesh;
#[cfg(feature = "horizon-chunk-probe")]
mod chunks;
#[cfg(feature = "horizon-mesh-probe")]
mod demo_crafting;
#[cfg(feature = "horizon-mesh-probe")]
mod demo_save;
#[cfg(all(feature = "horizon-mesh-probe", any(target_os = "android", test)))]
mod flat_controls;
#[cfg(all(feature = "horizon-mesh-probe", any(target_os = "android", test)))]
mod flat_surface;
#[cfg(all(feature = "horizon-mesh-probe", target_os = "linux"))]
mod frame_controller;
#[cfg(feature = "horizon-mesh-probe")]
mod frame_stats;
#[cfg(feature = "horizon-render-probe")]
mod interop;
#[cfg(feature = "horizon-mesh-probe")]
mod inventory;
#[cfg(feature = "horizon-mesh-probe")]
mod inventory_save;
#[cfg(feature = "horizon-mesh-probe")]
mod inventory_text;
mod math;
#[cfg(feature = "horizon-mesh-probe")]
mod pause_panel;
#[cfg(feature = "horizon-mesh-probe")]
mod preview_generation;
#[cfg(feature = "horizon-mesh-probe")]
mod preview_models;
#[cfg(feature = "horizon-mesh-probe")]
mod preview_registry;
#[cfg(feature = "horizon-mesh-probe")]
mod preview_shapes;
#[cfg(feature = "horizon-mesh-probe")]
mod preview_stream;
#[cfg(feature = "horizon-mesh-probe")]
mod preview_zip;
#[cfg(feature = "horizon-mesh-probe")]
mod private_save;
#[cfg(feature = "horizon-mesh-probe")]
mod region_preview;
#[cfg(any(
    test,
    all(feature = "horizon-startup-diagnostics", target_os = "android")
))]
mod startup_trace;
#[cfg(feature = "horizon-terrain-probe")]
mod terrain;
#[cfg(feature = "horizon-mesh-probe")]
mod vr_inventory_render;

mod vulkan;
#[cfg(feature = "horizon-world-probe")]
mod world;

use std::time::Duration;

use anyhow::{Context, Result, ensure};
use ash::vk;
use glam::{Mat4, Vec3};
#[cfg(feature = "horizon-render-probe")]
use interop::{Pass, Target};
use openxr as xr;
use vulkan::{Cube, Graphics};
#[cfg(not(feature = "horizon-render-probe"))]
use vulkan::{Pass, Target};

const STEREO: xr::ViewConfigurationType = xr::ViewConfigurationType::PRIMARY_STEREO;
#[cfg(target_os = "linux")]
type Platform = ();
#[cfg(target_os = "android")]
type Platform = xr::AndroidPlatformInfo;

fn info(message: std::fmt::Arguments<'_>) {
    #[cfg(target_os = "android")]
    log::info!("{message}");
    #[cfg(target_os = "linux")]
    eprintln!("{message}");
}

/// Prepare a new editable storage copy of a supported preview ZIP.
#[cfg(feature = "horizon-mesh-probe")]
pub fn create_anvil_copy(zip: &std::path::Path, dest: &std::path::Path) -> Result<()> {
    anvil_copy::CopyWorld::create(zip, dest)
}

/// Write one basic block in an explicitly prepared copy (storage smoke test).
#[cfg(feature = "horizon-mesh-probe")]
pub fn edit_anvil_copy(dest: &std::path::Path, local: [i32; 3], place: bool) -> Result<()> {
    anvil_copy::CopyWorld::open(dest)?.edit(local, place)
}

/// Read one block through the same Anvil reader used by the XR scene.
#[cfg(feature = "horizon-mesh-probe")]
pub fn read_anvil_copy(dest: &std::path::Path, local: [i32; 3]) -> Result<Option<u16>> {
    anvil_copy::CopyWorld::open(dest)?.block(local)
}

#[cfg(feature = "horizon-solo-wire")]
mod solo_view;
#[cfg(feature = "horizon-solo-wire")]
mod solo_wire;

/// Exercise the native client's local Play transport with a real XR aim.
#[cfg(feature = "horizon-solo-wire")]
pub fn check_solo_wire() -> Result<()> {
    solo_wire::check()?;
    solo_view::check()
}

#[cfg(feature = "horizon-live-solo")]
mod canonical_mesh;
#[cfg(feature = "horizon-live-solo")]
mod live_solo;
#[cfg(all(feature = "horizon-live-solo", any(target_os = "android", test)))]
mod solo_bundle;
#[cfg(any(
    feature = "horizon-live-solo",
    all(test, feature = "horizon-world-probe")
))]
mod solo_motion;
#[cfg(all(feature = "horizon-live-solo", any(target_os = "android", test)))]
mod solo_slot;

/// Distinguish an ordinary preview from a private playable copy at launch.
#[cfg(feature = "horizon-mesh-probe")]
pub enum LaunchPreview {
    ReadOnly(std::path::PathBuf),
    Editable(std::path::PathBuf),
    #[cfg(feature = "horizon-live-solo")]
    Solo(horizon_game::SoloPaths),
}

#[cfg(feature = "horizon-mesh-probe")]
impl LaunchPreview {
    pub(crate) fn is_live(&self) -> bool {
        #[cfg(feature = "horizon-live-solo")]
        return matches!(self, Self::Solo(_));
        #[cfg(not(feature = "horizon-live-solo"))]
        false
    }

    pub(crate) fn load(self, scene: &mut world::Arena) -> Result<bool> {
        self.load_traced(scene, |_| {})
    }

    pub(crate) fn load_traced(
        self,
        scene: &mut world::Arena,
        _trace: impl FnMut(&'static str),
    ) -> Result<bool> {
        match self {
            Self::ReadOnly(path) => scene.load_preview(&path),
            #[cfg(feature = "horizon-live-solo")]
            Self::Solo(paths) => {
                #[cfg(target_os = "android")]
                let live = live_solo::load_on_worker(paths, _trace)?;
                #[cfg(not(target_os = "android"))]
                let live = live_solo::LiveScene::new(paths, _trace)?;
                scene.live = Some(live);
                Ok(true)
            }
            Self::Editable(path) => {
                scene.load_anvil_copy(&path)?;
                Ok(true)
            }
        }
    }
}

/// Exercise the shared touch/OpenXR scene without depending on a display.
#[cfg(feature = "horizon-mesh-probe")]
pub fn play_anvil_fixture_step(dest: &std::path::Path, place: bool) -> Result<()> {
    use glam::Vec3;
    let mut scene = world::Arena::default();
    LaunchPreview::Editable(dest.to_owned()).load(&mut scene)?;
    // Straight down from above the fixture's unobstructed grass tile.
    let target = [2, 0, 1];
    let ray_start = world::Arena::center([2, 2, 1]);
    let hit = scene
        .hit(ray_start, Vec3::NEG_Y)
        .context("fixture ray missed")?;
    let expected_hit = if place { [2, -1, 1] } else { target };
    anyhow::ensure!(
        hit.cell == expected_hit,
        "fixture did not reopen with the expected block"
    );
    let before = scene.mesh();
    scene.select_build_block(build_palette::Block::Stone);
    anyhow::ensure!(scene.edit(hit, place, Vec3::ZERO), "game command refused");
    anyhow::ensure!(
        scene.voxel(target) == place.then_some(3) && scene.mesh() != before,
        "edit did not update the live scene"
    );
    let next_hit = scene
        .hit(ray_start, Vec3::NEG_Y)
        .context("edited fixture ray missed")?;
    anyhow::ensure!(
        next_hit.cell == if place { target } else { [2, -1, 1] },
        "selection still sees the old terrain"
    );
    Ok(())
}

/// Check the exact same preview loader as the XR entry point, without a headset.
#[cfg(feature = "horizon-mesh-probe")]
pub fn check_preview(dir: &std::path::Path) -> Result<()> {
    let source = region_preview::DiskPreview::open(dir)?.context("missing preview origin.txt")?;
    let mut scene = world::Arena::default();
    scene.apply_preview(source.clone())?;
    if let Some([rx, rz]) = source.grid {
        for x in -rx..=rx {
            for z in -rz..=rz {
                if !((-1..=0).contains(&x) && (-1..=0).contains(&z)) {
                    source
                        .tile([x, z])
                        .with_context(|| format!("validate preview tile [{x}, {z}]"))?;
                }
            }
        }
    } else if let Some(rows) = source.rows {
        for row in (1 - rows)..=-2 {
            source
                .row(row)
                .with_context(|| format!("validate preview row {row}"))?;
        }
    }
    Ok(())
}

/// Validate an import exactly as the Android handoff does, without a headset.
#[cfg(all(feature = "horizon-mesh-probe", target_os = "linux"))]
pub fn check_preview_zip(path: &std::path::Path) -> Result<()> {
    preview_zip::TempPreview::load(std::fs::File::open(path)?, &std::env::temp_dir())?;
    Ok(())
}

// Allow cold runtime initialization, but don't leave the user watching the
// system splash forever after the runtime returns without a usable frame.
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Startup {
    Session,
    VisibleFrame,
    Tracking,
    Complete,
}

impl Startup {
    fn check(self, elapsed: Duration) -> Result<()> {
        if elapsed < FIRST_FRAME_TIMEOUT {
            return Ok(());
        }
        let stage = match self {
            Self::Session => "XR01: OpenXR session did not become ready",
            Self::VisibleFrame => "XR02: OpenXR compositor did not request a visible frame",
            Self::Tracking => "XR03: no valid stereo tracking or first frame",
            Self::Complete => return Ok(()),
        };
        anyhow::bail!(stage);
    }
}

/// Runs a native OpenXR session; the host checks its lifecycle between frames.
pub fn run(
    platform: &Platform,
    stop: impl FnMut() -> bool,
    #[cfg(feature = "horizon-chunk-probe")] save: Option<std::path::PathBuf>,
    #[cfg(feature = "horizon-mesh-probe")] preview: Option<LaunchPreview>,
    #[cfg(feature = "horizon-mesh-probe")] import_failed: bool,
) -> Result<()> {
    run_traced(
        platform,
        stop,
        #[cfg(feature = "horizon-chunk-probe")]
        save,
        #[cfg(feature = "horizon-mesh-probe")]
        preview,
        #[cfg(feature = "horizon-mesh-probe")]
        import_failed,
        |_| {},
    )
}

fn run_traced(
    platform: &Platform,
    mut stop: impl FnMut() -> bool,
    #[cfg(feature = "horizon-chunk-probe")] save: Option<std::path::PathBuf>,
    #[cfg(feature = "horizon-mesh-probe")] preview: Option<LaunchPreview>,
    #[cfg(feature = "horizon-mesh-probe")] import_failed: bool,
    mut trace: impl FnMut(&'static str),
) -> Result<()> {
    // SAFETY: the installed OpenXR loader has the API ABI; Android host passes the live VM/activity.
    if stop() {
        return Ok(());
    }
    trace("OpenXR: loader");
    let entry = unsafe { xr::Entry::load(platform) }.context("load platform OpenXR loader")?;
    trace("OpenXR: enumerate extensions");
    let available = entry
        .enumerate_extensions()
        .context("enumerate OpenXR extensions; check the active headset runtime")?;
    ensure!(
        available.khr_vulkan_enable2,
        "OpenXR runtime lacks XR_KHR_vulkan_enable2"
    );
    let mut extensions = xr::ExtensionSet::default();
    extensions.khr_vulkan_enable2 = true;
    extensions.bd_controller_interaction = available.bd_controller_interaction;
    #[cfg(target_os = "android")]
    {
        ensure!(
            available.khr_android_create_instance,
            "runtime lacks XR_KHR_android_create_instance"
        );
        extensions.khr_android_create_instance = true;
    }
    #[cfg(all(feature = "horizon-mesh-probe", target_os = "linux"))]
    let native_frame = frame_controller::enable(&available, &mut extensions);
    trace("OpenXR: create instance");
    let instance = entry.create_instance(
        &xr::ApplicationInfo {
            application_name: "Horizon XR Probe",
            application_version: 1,
            engine_name: "Horizon XR",
            engine_version: 1,
            api_version: xr::Version::new(1, 0, 0),
        },
        &extensions,
        &[],
        platform,
    )?;
    trace("OpenXR: discover headset and view configuration");
    let props = instance.properties()?;
    info(format_args!(
        "OpenXR runtime: {} {}",
        props.runtime_name, props.runtime_version
    ));
    let system = instance.system(xr::FormFactor::HEAD_MOUNTED_DISPLAY)?;
    let modes = instance.enumerate_environment_blend_modes(system, STEREO)?;
    let blend = if modes.contains(&xr::EnvironmentBlendMode::OPAQUE) {
        xr::EnvironmentBlendMode::OPAQUE
    } else {
        *modes
            .first()
            .context("missing stereo environment blend mode")?
    };
    let views = instance.enumerate_view_configuration_views(system, STEREO)?;
    ensure!(
        views.len() == 2,
        "expected exactly two primary stereo views"
    );
    trace("Vulkan: initialize graphics");
    let graphics = Graphics::new(&instance, system).context("initialize OpenXR Vulkan graphics")?;
    // SAFETY: Graphics selected this device/queue through OpenXR and outlives the session.
    trace("OpenXR: create session");
    let (session, mut wait, mut stream) =
        unsafe { instance.create_session::<xr::Vulkan>(system, &graphics.binding()) }
            .context("create OpenXR session")?;
    trace("OpenXR: tracking space and controller bindings");
    let local =
        session.create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY)?;
    let controls = Controls::new(
        &instance,
        &session,
        extensions.bd_controller_interaction,
        #[cfg(all(feature = "horizon-mesh-probe", target_os = "linux"))]
        native_frame,
    )?;
    trace("Vulkan: select swapchain format and create render pass");
    let format = select_format(&session.enumerate_swapchain_formats()?)?;
    let pass = Pass::new(&graphics, format)?;
    trace("World: load terrain and inventory");
    #[cfg(feature = "horizon-world-probe")]
    let (mut pass, mut arena, mut player) =
        (pass, world::Arena::default(), world::Player::default());
    #[cfg(feature = "horizon-mesh-probe")]
    let demo_path = save.clone();
    #[cfg(feature = "horizon-mesh-probe")]
    let (save, preview_fault) = match preview {
        Some(map) if map.is_live() => {
            map.load_traced(&mut arena, &mut trace)
                .context("SOLO01: cannot load the local scene")?;
            (None, false)
        }
        Some(map) => match map.load(&mut arena) {
            Ok(true) => {
                info(format_args!("Horizon region scene loaded"));
                (None, false)
            }
            Ok(false) => (save, false),
            Err(error) => {
                info(format_args!(
                    "Region preview rejected; using arena: {error:#}"
                ));
                (save, true)
            }
        },
        None => (save, import_failed),
    };
    #[cfg(feature = "horizon-chunk-probe")]
    let storage_fault = match save {
        Some(dir) => match arena.load(dir) {
            Ok(()) => 0,
            Err((code, error)) => {
                info(format_args!(
                    "XR storage unavailable; temporary arena; no files replaced: {error:#}"
                ));
                code
            }
        },
        #[cfg(feature = "horizon-mesh-probe")]
        None if arena.is_preview() => 0,
        None => {
            info(format_args!("XR storage path unavailable; temporary arena"));
            1
        }
    };
    #[cfg(feature = "horizon-mesh-probe")]
    let mut inventory = inventory::Inventory::for_scene(arena.is_live(), demo_path.as_deref());
    #[cfg(feature = "horizon-mesh-probe")]
    let (mut inventory_edge, mut pointer_edge, mut cycle_edge) = (
        inventory::Edge::default(),
        inventory::Edge::default(),
        inventory::Edge::default(),
    );
    #[cfg(feature = "horizon-mesh-probe")]
    let mut block_edit_ready = true;
    #[cfg(feature = "horizon-live-solo")]
    let mut solo_input_seen = [false; 3];
    #[cfg(feature = "horizon-mesh-probe")]
    let (mut pause_edge, mut pause_anchor) = (inventory::Edge::default(), None);
    #[cfg(feature = "horizon-mesh-probe")]
    let (mut frames, mut pause_summary) = (frame_stats::FrameStats::default(), None);
    #[cfg(all(feature = "horizon-mesh-probe", target_os = "linux"))]
    let mut pause_hint = "Y POUR REPRENDRE";
    #[cfg(feature = "horizon-mesh-probe")]
    let mut sample = if arena.is_live() {
        None
    } else {
        match world::SampleSwitch::with_storage(demo_path.as_deref()) {
            Ok(sample) => Some(sample),
            Err(error) => {
                info(format_args!("Bundled terrain rejected: {error:#}"));
                None
            }
        }
    };
    #[cfg(feature = "horizon-world-probe")]
    pass.set_world(&arena)?;
    #[cfg(feature = "horizon-render-probe")]
    info(format_args!(
        "XR-02: Horizon world lines on OpenXR Vulkan queue"
    ));
    trace("OpenXR: create both eye swapchains");
    let [left, right] = [
        Eye::new(&session, &pass, views[0], format)?,
        Eye::new(&session, &pass, views[1], format)?,
    ];
    let mut eyes = [left, right];
    let mut events = xr::EventDataBuffer::new();
    let mut running = false;
    let mut focused = false;
    let mut exit_requested = None;
    #[cfg(not(feature = "horizon-terrain-probe"))]
    let mut center = Vec3::new(0.0, 0.0, -2.0);
    #[cfg(all(
        feature = "horizon-terrain-probe",
        not(feature = "horizon-world-probe")
    ))]
    let mut center = Vec3::new(-0.26, -1.35, -4.8);
    #[cfg(all(
        feature = "horizon-terrain-probe",
        not(feature = "horizon-world-probe")
    ))]
    let mut place_terrain = true;
    let mut pending_recenter = None;
    #[cfg(not(feature = "horizon-world-probe"))]
    let mut last_pressed = false;
    let mut frame_count: u64 = 0;
    let first_frame = std::time::Instant::now();
    let mut startup = Startup::Session;
    trace("OpenXR: wait for session READY");
    loop {
        while let Some(event) = instance.poll_event(&mut events)? {
            match event {
                xr::Event::SessionStateChanged(e) => {
                    let state = e.state();
                    info(format_args!("OpenXR session: {state:?}"));
                    focused = state == xr::SessionState::FOCUSED;
                    #[cfg(feature = "horizon-world-probe")]
                    if !focused {
                        player.pause();
                        #[cfg(feature = "horizon-mesh-probe")]
                        {
                            inventory_edge.update(None);
                            pause_edge.update(None);
                            frames.clear();
                            pointer_edge.update(None);
                            cycle_edge.update(None);
                            block_edit_ready = false;
                        }
                        #[cfg(feature = "horizon-mesh-probe")]
                        if let Some(sample) = &mut sample {
                            sample.update(None, &mut arena);
                        }
                    }
                    match state {
                        xr::SessionState::READY if !running => {
                            if frame_count == 0 {
                                trace("OpenXR: xrBeginSession");
                            }
                            session
                                .begin(STEREO)
                                .context("begin OpenXR stereo session")?;
                            running = true;
                            if startup != Startup::Complete {
                                startup = Startup::VisibleFrame;
                            }
                        }
                        xr::SessionState::STOPPING if running => {
                            session.end()?;
                            running = false;
                        }
                        xr::SessionState::EXITING => return Ok(()),
                        xr::SessionState::LOSS_PENDING => {
                            anyhow::bail!("OpenXR session lost; relaunch probe")
                        }
                        _ => {}
                    }
                }
                xr::Event::InstanceLossPending(_) => {
                    anyhow::bail!("OpenXR instance lost; relaunch probe")
                }
                xr::Event::ReferenceSpaceChangePending(e)
                    if e.reference_space_type() == xr::ReferenceSpaceType::LOCAL =>
                {
                    pending_recenter = Some(e.change_time())
                }
                _ => {}
            }
        }
        if stop() || exit_requested.is_some() {
            if !running {
                return Ok(());
            }
            if exit_requested.is_none() {
                session.request_exit()?;
                exit_requested = Some(std::time::Instant::now());
            }
            ensure!(
                exit_requested.is_none_or(|t| t.elapsed() < Duration::from_secs(3)),
                "runtime did not stop the session after exit request"
            );
        }
        if exit_requested.is_none() {
            startup.check(first_frame.elapsed())?;
        }
        if !running {
            std::thread::sleep(Duration::from_millis(32));
            continue;
        }
        if frame_count == 0 {
            trace("OpenXR: xrWaitFrame");
        }
        let state = wait.wait().context("wait for OpenXR frame")?;
        if frame_count == 0 {
            trace("OpenXR: xrBeginFrame");
        }
        stream.begin().context("begin OpenXR frame")?;
        let time = state.predicted_display_time;
        if !state.should_render {
            if frame_count == 0 {
                trace("OpenXR: no visible frame requested yet");
            }
            #[cfg(feature = "horizon-mesh-probe")]
            {
                inventory_edge.update(None);
                pause_edge.update(None);
                frames.clear();
                pointer_edge.update(None);
                cycle_edge.update(None);
                block_edit_ready = false;
            }
            #[cfg(feature = "horizon-world-probe")]
            player.pause();
            stream.end(time, blend, &[])?;
            continue;
        }
        if startup != Startup::Complete {
            startup = Startup::Tracking;
        }
        let rendered = (|| -> Result<Option<Vec<xr::View>>> {
            if frame_count == 0 {
                trace("OpenXR: xrLocateViews");
            }
            let (flags, eyes_now) = session.locate_views(STEREO, time, &local)?;
            if !flags.contains(
                xr::ViewStateFlags::POSITION_VALID | xr::ViewStateFlags::ORIENTATION_VALID,
            ) || eyes_now.len() != 2
            {
                #[cfg(feature = "horizon-world-probe")]
                player.pause();
                #[cfg(feature = "horizon-mesh-probe")]
                {
                    inventory_edge.update(None);
                    pause_edge.update(None);
                    frames.clear();
                    pointer_edge.update(None);
                    cycle_edge.update(None);
                    block_edit_ready = false;
                }
                #[cfg(feature = "horizon-mesh-probe")]
                if let Some(sample) = &mut sample {
                    sample.update(None, &mut arena);
                }
                return Ok(None);
            }
            let hands = if focused {
                controls.sample(&session, &local, time)?
            } else {
                [Hand::default(), Hand::default()]
            };
            #[cfg(feature = "horizon-live-solo")]
            if focused && arena.is_live() {
                let present = [
                    hands[0].axis.length_squared() > 0.09,
                    hands.iter().any(|hand| hand.aim.is_some()),
                    hands.iter().any(|hand| hand.pressed),
                ];
                for (i, label) in [
                    "Solo VR: left stick sampled",
                    "Solo VR: controller aim tracked",
                    "Solo VR: trigger sampled",
                ]
                .into_iter()
                .enumerate()
                {
                    if present[i] && !solo_input_seen[i] {
                        solo_input_seen[i] = true;
                        trace(label);
                    }
                }
            }
            #[cfg(not(feature = "horizon-world-probe"))]
            {
                let pressed = hands.iter().all(|h| h.pressed);
                let recenter = pending_recenter
                    .is_some_and(|change| time.as_nanos() >= change.as_nanos())
                    || pressed && !last_pressed;
                #[cfg(feature = "horizon-terrain-probe")]
                let recenter = recenter || std::mem::take(&mut place_terrain);
                if recenter {
                    let left = math::pose(eyes_now[0].pose);
                    let right = math::pose(eyes_now[1].pose);
                    let midpoint = (left.w_axis.truncate() + right.w_axis.truncate()) * 0.5;
                    let forward = -left.z_axis.truncate();
                    let horizontal = Vec3::new(forward.x, 0.0, forward.z)
                        .try_normalize()
                        .unwrap_or(Vec3::NEG_Z);
                    #[cfg(not(feature = "horizon-terrain-probe"))]
                    {
                        center = midpoint + horizontal * 2.0;
                    }
                    #[cfg(feature = "horizon-terrain-probe")]
                    {
                        center = midpoint + horizontal * 4.8 + Vec3::new(-0.26, -1.35, 0.);
                    }
                    pending_recenter = None;
                    info(format_args!("Probe recentered"));
                }
                last_pressed = pressed;
            }
            #[cfg(feature = "horizon-mesh-probe")]
            let mut wrist_panel = None;
            #[cfg(feature = "horizon-mesh-probe")]
            let pause_changed =
                pause_edge.update(if focused { hands[0].pause_button } else { None });
            #[cfg(feature = "horizon-mesh-probe")]
            if pause_changed {
                if pause_anchor.take().is_none() {
                    pause_summary = frames.summary();
                    #[cfg(all(feature = "horizon-mesh-probe", target_os = "linux"))]
                    {
                        pause_hint = controls.pause_hint(&session);
                    }
                    let tracking = player.transform();
                    let left = tracking * math::pose(eyes_now[0].pose);
                    let right = tracking * math::pose(eyes_now[1].pose);
                    let head = (left.w_axis.truncate() + right.w_axis.truncate()) * 0.5;
                    pause_anchor = Some(inventory::Wrist::in_front(head, -left.z_axis.truncate()));
                }
                frames.clear();
                pointer_edge.update(None);
                block_edit_ready = false;
                player.pause();
            }
            #[cfg(feature = "horizon-mesh-probe")]
            let paused = pause_anchor.is_some();
            #[cfg(feature = "horizon-mesh-probe")]
            let menu_changed = inventory_edge.update(
                if focused && !paused && !pause_changed && !arena.is_live() {
                    hands[0].inventory_button
                } else {
                    None
                },
            );
            #[cfg(feature = "horizon-mesh-probe")]
            if menu_changed {
                let targets_bench = !inventory.open
                    && hands[1]
                        .aim
                        .map(|pose| player.transform() * math::pose(pose))
                        .and_then(|aim| arena.hit(aim.w_axis.truncate(), -aim.z_axis.truncate()))
                        .is_some_and(|hit| arena.is_workbench(&hit));
                if targets_bench {
                    inventory.open_table();
                } else {
                    inventory.toggle();
                }
                pointer_edge.update(None);
                block_edit_ready = false;
                player.pause();
            }
            #[cfg(feature = "horizon-mesh-probe")]
            let primary_pressed = cycle_edge.update(if focused && !paused && !pause_changed {
                hands[1].palette_button
            } else {
                None
            });
            #[cfg(feature = "horizon-mesh-probe")]
            if primary_pressed && !inventory.open && !arena.is_live() {
                inventory.cycle();
            }
            #[cfg(feature = "horizon-live-solo")]
            let mut solo_guide = None;
            #[cfg(feature = "horizon-world-probe")]
            let (tracking, highlight) = {
                let left = math::pose(eyes_now[0].pose);
                let right = math::pose(eyes_now[1].pose);
                let midpoint = (left.w_axis.truncate() + right.w_axis.truncate()) * 0.5;
                let forward = -left.z_axis.truncate();
                let recenter =
                    pending_recenter.is_some_and(|change| time.as_nanos() >= change.as_nanos());
                if recenter {
                    pending_recenter = None;
                    #[cfg(feature = "horizon-mesh-probe")]
                    if arena.reset_stream() {
                        pass.set_world(&arena)?;
                    }
                }
                #[cfg(feature = "horizon-mesh-probe")]
                let recenter = {
                    let switched = sample.as_mut().is_some_and(|sample| {
                        sample.update(
                            if inventory.open || paused || pause_changed {
                                None
                            } else {
                                hands[1].preview_button
                            },
                            &mut arena,
                        )
                    });
                    if switched {
                        frames.clear();
                        player.pause();
                        pass.set_world(&arena)?;
                        info(format_args!("Switched Horizon XR scene"));
                    }
                    recenter || switched
                };
                #[cfg(feature = "horizon-live-solo")]
                {
                    let (dirty, spawn) = arena.update_live().map_err(|error| {
                        trace("Solo: local server did not enter the world");
                        error.context("SOLO01: cannot enter the local world")
                    })?;
                    if let Some(spawn) = spawn {
                        trace("Solo: local player ready");
                        player.align_live(midpoint, forward, spawn);
                    }
                    if dirty {
                        pass.set_world(&arena)?;
                    }
                }
                #[cfg(feature = "horizon-live-solo")]
                let recenter = recenter && !arena.is_live();
                let axes = [hands[0].axis, hands[1].axis];
                #[cfg(feature = "horizon-mesh-probe")]
                let axes = if inventory.open || paused || pause_changed {
                    [glam::Vec2::ZERO; 2]
                } else {
                    axes
                };
                // Keep rendering fresh headset poses while the game stops moving,
                // including a half-step height interpolation already underway.
                #[cfg(feature = "horizon-mesh-probe")]
                if paused && !recenter {
                    player.pause();
                } else {
                    if primary_pressed && arena.is_live() {
                        player.request_jump();
                    }
                    player.tick(&arena, midpoint, forward, axes, time.as_nanos(), recenter);
                }
                #[cfg(not(feature = "horizon-mesh-probe"))]
                player.tick(&arena, midpoint, forward, axes, time.as_nanos(), recenter);
                let tracking = player.transform();
                let world_head = tracking.transform_point3(midpoint);
                #[cfg(feature = "horizon-live-solo")]
                if let Some(live) = &mut arena.live {
                    let (grounded, collision) = player.live_contact();
                    live.move_player(
                        player.live_feet(world_head),
                        tracking.transform_vector3(forward),
                        grounded,
                        collision,
                    )?;
                }

                #[cfg(feature = "horizon-mesh-probe")]
                if arena.update_stream(world_head) {
                    pass.set_world(&arena)?;
                }
                let aim = hands[1]
                    .aim
                    .or(hands[0].aim)
                    .map(|p| tracking * math::pose(p));
                let hit = |arena: &world::Arena| {
                    aim.and_then(|m| arena.hit(m.w_axis.truncate(), -m.z_axis.truncate()))
                };
                #[cfg(feature = "horizon-live-solo")]
                if arena.is_live()
                    && focused
                    && !paused
                    && !pause_changed
                    && let Some(ray) = aim
                    && let Some(dir) = (-ray.z_axis.truncate()).try_normalize()
                {
                    let origin = ray.w_axis.truncate();
                    let distance = arena
                        .trace_hit(origin, dir)
                        .map_or(0.65, |(_, point)| origin.distance(point))
                        .max(0.04);
                    solo_guide = Some(Cube {
                        model: Mat4::from_scale_rotation_translation(
                            Vec3::new(0.004, 0.004, distance),
                            glam::Quat::from_rotation_arc(Vec3::Z, dir),
                            origin + dir * (distance * 0.5),
                        ),
                        color: [0.38, 0.89, 1., 1.],
                    });
                }
                // Both hands use the same visible right-hand aim. In a one-controller
                // profile the available aim is used instead.
                let can_edit = focused;
                #[cfg(feature = "horizon-mesh-probe")]
                let can_edit = {
                    let mut can_edit = can_edit;
                    if let Some(anchor) = pause_anchor {
                        wrist_panel = Some(inventory::VrPanel::pause(
                            anchor,
                            pause_summary,
                            #[cfg(target_os = "linux")]
                            pause_hint,
                        ));
                        can_edit = false;
                    } else if pause_changed {
                        can_edit = false;
                    } else if arena.is_live() {
                        // This slice uses the real player's selected slot,
                        // not the unrelated demo wrist inventory.
                        if !block_edit_ready && hands.iter().all(|h| !h.pressed) {
                            block_edit_ready = true;
                        }
                        can_edit &= block_edit_ready;
                    } else if inventory.open {
                        let wrist = hands[0].pose.and_then(|grip| {
                            inventory::Wrist::from_grip(tracking * math::pose(grip), world_head)
                        });
                        let right = hands[1].aim.map(|pose| tracking * math::pose(pose));
                        let click = pointer_edge.update(
                            (focused && wrist.is_some() && right.is_some())
                                .then_some(hands[1].pressed),
                        );
                        if let Some(wrist) = wrist {
                            let mut panel = inventory::VrPanel {
                                paused: false,
                                stats: None,
                                #[cfg(target_os = "linux")]
                                resume_hint: "Y POUR REPRENDRE",
                                wrist,
                                hover: None,
                                cursor: None,
                                ray: None,
                            };
                            if let Some(right) = right {
                                let from = right.w_axis.truncate();
                                let dir = -right.z_axis.truncate();
                                let hit = wrist.aim(from, dir);
                                panel.ray =
                                    Some((from, hit.map_or(from + dir * 0.7, |(_, point)| point)));
                                if let Some((uv, _)) = hit {
                                    panel.cursor = Some(uv);
                                    panel.hover = inventory.at(uv);
                                    if click && let Some(slot) = panel.hover {
                                        inventory.press(slot);
                                        block_edit_ready = false;
                                    }
                                }
                            }
                            if inventory.open {
                                wrist_panel = Some(panel);
                            }
                        }
                        can_edit = false;
                    } else {
                        if !block_edit_ready && hands.iter().all(|h| !h.pressed) && !menu_changed {
                            block_edit_ready = true;
                        }
                        can_edit &= block_edit_ready && !menu_changed;
                        let right = hands[1].aim.map(|pose| tracking * math::pose(pose));
                        // Sample the trigger even away from the bar. Holding it
                        // while moving the ray onto the bar must not equip a slot.
                        let select = pointer_edge
                            .update((can_edit && right.is_some()).then_some(hands[1].pressed));
                        if let Some(wrist) = hands[0].pose.and_then(|grip| {
                            inventory::Wrist::from_grip(tracking * math::pose(grip), world_head)
                        }) {
                            let (panel, shields_world) =
                                inventory::VrPanel::hotbar(wrist, right, select, &mut inventory);
                            wrist_panel = Some(panel);
                            can_edit &= !shields_world;
                        }
                    }
                    if !arena.is_live() {
                        if let Some(block) = inventory.block() {
                            arena.select_build_block(block);
                        } else if hands[0].pressed {
                            can_edit = false;
                        }
                    }
                    can_edit
                };
                let [place, remove] = player.edit_edges([hands[0].pressed, hands[1].pressed]);
                #[cfg(feature = "horizon-live-solo")]
                if arena.is_live() {
                    let mine = if can_edit && hands[1].pressed && !hands[0].pressed {
                        aim.map(|ray| (ray.w_axis.truncate(), -ray.z_axis.truncate()))
                    } else {
                        None
                    };
                    arena.mine_live(mine, player.live_contact().0)?;
                }
                #[cfg(feature = "horizon-mesh-probe")]
                if can_edit
                    && place != remove
                    && (place || !arena.is_live())
                    && let Some(ray) = aim
                    && arena.edit_from_ray(
                        ray.w_axis.truncate(),
                        -ray.z_axis.truncate(),
                        place,
                        world_head,
                    )?
                {
                    pass.set_world(&arena)?;
                }
                #[cfg(not(feature = "horizon-mesh-probe"))]
                if can_edit
                    && place != remove
                    && let Some(h) = hit(&arena)
                    && arena.edit(h, place, world_head)
                {
                    pass.set_world(&arena)?;
                }
                #[cfg(feature = "horizon-live-solo")]
                if let Some(live) = &mut arena.live {
                    live.drain_notices(&mut trace);
                }
                let highlight = hit(&arena).and_then(|h| arena.highlight(h.cell));
                #[cfg(feature = "horizon-mesh-probe")]
                let highlight = if !arena.is_live()
                    && inventory.block() == Some(build_palette::Block::OakLog)
                {
                    hit(&arena).as_ref().and_then(|h| arena.selection(h))
                } else {
                    highlight
                };
                #[cfg(feature = "horizon-mesh-probe")]
                let highlight = if inventory.open || paused || pause_changed {
                    None
                } else {
                    highlight
                };
                (tracking, highlight)
            };
            #[cfg(feature = "horizon-mesh-probe")]
            let (storage_fault, preview_fault) =
                if sample.as_ref().is_some_and(|sample| sample.active) {
                    (u8::from(arena.demo_save_fault()), false)
                } else {
                    (storage_fault, preview_fault)
                };
            #[cfg(feature = "horizon-world-probe")]
            let center = world::ORIGIN;
            for (eye, view) in eyes.iter_mut().zip(&eyes_now) {
                let eye_pose = math::pose(view.pose);
                #[cfg(feature = "horizon-world-probe")]
                let eye_pose = tracking * eye_pose;
                let vp = math::projection(view.fov, 0.05, 100.) * eye_pose.inverse();
                let mut cubes = Vec::with_capacity(3);
                #[cfg(not(feature = "horizon-terrain-probe"))]
                cubes.push(Cube {
                    model: Mat4::from_translation(center),
                    color: [0.2, 1., 0.7, 1.],
                });
                for (i, hand) in hands.iter().enumerate() {
                    if let Some(p) = hand.pose {
                        let color = match (i, hand.pressed) {
                            (_, true) => [1., 1., 0.4, 1.],
                            (0, false) => [1., 0.25, 0.5, 1.],
                            _ => [0.25, 0.65, 1., 1.],
                        };
                        #[cfg(feature = "horizon-mesh-probe")]
                        let color = if i == 1 && hand.palette_button.is_some() && !hand.pressed {
                            inventory
                                .block()
                                .map_or([0.38, 0.41, 0.45, 1.], |block| block.color())
                        } else {
                            color
                        };
                        let model = math::pose(p) * Mat4::from_scale(Vec3::splat(0.10));
                        #[cfg(feature = "horizon-world-probe")]
                        let model = tracking * model;
                        cubes.push(Cube { model, color });
                    }
                }
                #[cfg(feature = "horizon-world-probe")]
                if let Some(outline) = highlight {
                    cubes.push(outline);
                }
                #[cfg(feature = "horizon-live-solo")]
                if let Some(guide) = solo_guide.as_ref()
                    && cubes.len() < 6
                {
                    cubes.push(Cube {
                        model: guide.model,
                        color: guide.color,
                    });
                }
                #[cfg(feature = "horizon-chunk-probe")]
                for marker in 0..storage_fault {
                    cubes.push(Cube {
                        model: Mat4::from_translation(Vec3::new(
                            f32::from(marker) * 0.34 - 0.28,
                            0.18,
                            -1.6,
                        )) * Mat4::from_scale(Vec3::splat(0.27)),
                        color: [1., 0.46, 0.03, 1.],
                    });
                }
                #[cfg(feature = "horizon-mesh-probe")]
                if preview_fault {
                    cubes.push(Cube {
                        model: Mat4::from_translation(Vec3::new(0.52, 0.18, -1.6))
                            * Mat4::from_scale(Vec3::splat(0.27)),
                        color: [0.83, 0.16, 0.65, 1.],
                    });
                }
                let first_frame_trace: Option<&mut dyn FnMut(&'static str)> =
                    (frame_count == 0).then_some(&mut trace);
                eye.draw(
                    &pass,
                    first_frame_trace,
                    vp,
                    &cubes,
                    #[cfg(feature = "horizon-render-probe")]
                    eye_pose.w_axis.truncate(),
                    #[cfg(feature = "horizon-terrain-probe")]
                    center,
                    #[cfg(feature = "horizon-mesh-probe")]
                    wrist_panel.as_ref().map(|panel| (panel, &inventory)),
                )?;
            }
            Ok(Some(eyes_now))
        })();

        match rendered {
            Ok(Some(views)) => {
                let layers = [eyes[0].project(&views[0]), eyes[1].project(&views[1])];
                let layer = xr::CompositionLayerProjection::new()
                    .space(&local)
                    .views(&layers);
                if frame_count == 0 {
                    trace("OpenXR: submit first stereo frame");
                }
                stream
                    .end(time, blend, &[&layer])
                    .context("submit OpenXR stereo frame")?;
                if frame_count == 0 {
                    trace("OpenXR: first stereo frame accepted");
                }
                startup = Startup::Complete;
                frame_count += 1;
                #[cfg(feature = "horizon-mesh-probe")]
                if focused && pause_anchor.is_none() && !inventory.open {
                    frames.submitted(std::time::Instant::now());
                } else {
                    frames.clear();
                }
                if frame_count == 1 || frame_count.is_multiple_of(900) {
                    info(format_args!("Stereo submissions: {frame_count}"));
                }
            }
            Ok(None) => stream.end(time, blend, &[])?,
            Err(error) => {
                let _ = stream.end(time, blend, &[]);
                return Err(error);
            }
        }
    }
}

fn select_format(formats: &[u32]) -> Result<vk::Format> {
    [
        vk::Format::R8G8B8A8_SRGB,
        vk::Format::B8G8R8A8_SRGB,
        vk::Format::R8G8B8A8_UNORM,
        vk::Format::B8G8R8A8_UNORM,
    ]
    .into_iter()
    .find(|f| formats.contains(&(f.as_raw() as u32)))
    .context("runtime does not expose a supported four-channel stereo format")
}

struct Eye<'a> {
    // Drop Vulkan framebuffers/image views before the runtime swapchain that owns the images.
    #[cfg(not(feature = "horizon-render-probe"))]
    targets: Vec<Target<'a>>,
    #[cfg(feature = "horizon-render-probe")]
    target: Target<'a>,
    #[cfg(feature = "horizon-render-probe")]
    images: Vec<u64>,
    chain: xr::Swapchain<xr::Vulkan>,
    extent: xr::Extent2Di,
}

impl<'a> Eye<'a> {
    fn new(
        session: &xr::Session<xr::Vulkan>,
        pass: &Pass<'a>,
        view: xr::ViewConfigurationView,
        format: vk::Format,
    ) -> Result<Self> {
        let w = view.recommended_image_rect_width;
        let h = view.recommended_image_rect_height;
        ensure!(w > 0 && h > 0, "invalid dimensions for XR eye");
        let usage_flags = xr::SwapchainUsageFlags::COLOR_ATTACHMENT;
        #[cfg(feature = "horizon-render-probe")]
        let usage_flags = usage_flags | xr::SwapchainUsageFlags::TRANSFER_DST;
        let chain = session.create_swapchain(&xr::SwapchainCreateInfo {
            create_flags: xr::SwapchainCreateFlags::EMPTY,
            usage_flags,
            format: format.as_raw() as u32,
            sample_count: 1,
            width: w,
            height: h,
            face_count: 1,
            array_size: 1,
            mip_count: 1,
        })?;
        let extent = vk::Extent2D {
            width: w,
            height: h,
        };
        let images = chain.enumerate_images()?;
        ensure!(
            !images.is_empty(),
            "XR runtime did not provide swapchain images"
        );
        #[cfg(not(feature = "horizon-render-probe"))]
        let targets = images
            .into_iter()
            .map(|image| pass.target(image, format, extent))
            .collect::<Result<Vec<_>>>()?;
        #[cfg(feature = "horizon-render-probe")]
        let target = pass.target(format, extent)?;
        Ok(Self {
            #[cfg(not(feature = "horizon-render-probe"))]
            targets,
            #[cfg(feature = "horizon-render-probe")]
            target,
            #[cfg(feature = "horizon-render-probe")]
            images,
            chain,
            extent: xr::Extent2Di {
                width: i32::try_from(w)?,
                height: i32::try_from(h)?,
            },
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        pass: &Pass<'_>,
        mut trace: Option<&mut dyn FnMut(&'static str)>,
        vp: Mat4,
        cubes: &[Cube],
        #[cfg(feature = "horizon-render-probe")] eye_origin: Vec3,
        #[cfg(feature = "horizon-terrain-probe")] terrain_anchor: Vec3,
        #[cfg(feature = "horizon-mesh-probe")] inventory: Option<(
            &inventory::VrPanel,
            &inventory::Inventory,
        )>,
    ) -> Result<()> {
        if let Some(trace) = &mut trace {
            trace("OpenXR: xrAcquireSwapchainImage");
        }
        let i = self.chain.acquire_image()? as usize;
        if let Some(trace) = &mut trace {
            trace("OpenXR: xrWaitSwapchainImage");
        }
        self.chain.wait_image(xr::Duration::INFINITE)?;
        if let Some(trace) = &mut trace {
            trace("Vulkan: render and copy eye image");
        }
        #[cfg(not(feature = "horizon-render-probe"))]
        let result = self
            .targets
            .get(i)
            .context("invalid acquired image index")
            .and_then(|target| pass.draw(target, vp, cubes));
        #[cfg(feature = "horizon-render-probe")]
        let result = self
            .images
            .get(i)
            .context("invalid acquired image index")
            .and_then(|image| {
                pass.draw(
                    &self.target,
                    *image,
                    vp,
                    cubes,
                    eye_origin,
                    #[cfg(feature = "horizon-terrain-probe")]
                    Some(terrain_anchor),
                    #[cfg(feature = "horizon-mesh-probe")]
                    inventory,
                )
            });
        if let Some(trace) = trace {
            trace("OpenXR: xrReleaseSwapchainImage");
        }
        let released = self.chain.release_image();
        result?;
        released?;
        Ok(())
    }

    fn project(&self, view: &xr::View) -> xr::CompositionLayerProjectionView<'_, xr::Vulkan> {
        xr::CompositionLayerProjectionView::new()
            .pose(view.pose)
            .fov(view.fov)
            .sub_image(
                xr::SwapchainSubImage::new()
                    .swapchain(&self.chain)
                    .image_rect(xr::Rect2Di {
                        offset: xr::Offset2Di { x: 0, y: 0 },
                        extent: self.extent,
                    }),
            )
    }
}

#[derive(Default)]
struct Hand {
    pose: Option<xr::Posef>,
    pressed: bool,
    #[cfg(feature = "horizon-mesh-probe")]
    preview_button: Option<bool>,
    #[cfg(feature = "horizon-mesh-probe")]
    palette_button: Option<bool>,
    #[cfg(feature = "horizon-mesh-probe")]
    inventory_button: Option<bool>,
    #[cfg(feature = "horizon-mesh-probe")]
    pause_button: Option<bool>,
    #[cfg(feature = "horizon-world-probe")]
    axis: glam::Vec2,
    #[cfg(feature = "horizon-world-probe")]
    aim: Option<xr::Posef>,
}

struct Controls {
    set: xr::ActionSet,
    pose: xr::Action<xr::Posef>,
    select: xr::Action<bool>,
    #[cfg(feature = "horizon-mesh-probe")]
    preview_button: xr::Action<bool>,
    #[cfg(feature = "horizon-mesh-probe")]
    palette_button: xr::Action<bool>,
    #[cfg(feature = "horizon-mesh-probe")]
    inventory_button: xr::Action<bool>,
    #[cfg(feature = "horizon-mesh-probe")]
    pause_button: xr::Action<bool>,
    #[cfg(all(feature = "horizon-mesh-probe", target_os = "linux"))]
    frame_profile: Option<xr::Path>,
    users: [xr::Path; 2],
    spaces: [xr::Space; 2],
    #[cfg(feature = "horizon-world-probe")]
    axes: xr::Action<xr::Vector2f>,
    #[cfg(feature = "horizon-world-probe")]
    aim: xr::Action<xr::Posef>,
    #[cfg(feature = "horizon-world-probe")]
    aim_spaces: [xr::Space; 2],
}

impl Controls {
    fn new(
        instance: &xr::Instance,
        session: &xr::Session<xr::Vulkan>,
        pico_controller: bool,
        #[cfg(all(feature = "horizon-mesh-probe", target_os = "linux"))] native_frame: bool,
    ) -> Result<Self> {
        let set = instance.create_action_set("probe", "Horizon XR probe", 0)?;
        let names = ["/user/hand/left", "/user/hand/right"];
        let users = [
            instance.string_to_path(names[0])?,
            instance.string_to_path(names[1])?,
        ];
        let pose = set.create_action::<xr::Posef>("grip", "Controller grip", &users)?;
        let select = set.create_action::<bool>("select", "Test trigger", &users)?;
        #[cfg(feature = "horizon-mesh-probe")]
        let preview_button =
            set.create_action::<bool>("preview", "Toggle sample terrain", &users[1..])?;
        #[cfg(feature = "horizon-mesh-probe")]
        let palette_button =
            set.create_action::<bool>("build_palette", "Cycle building block", &users[1..])?;
        #[cfg(feature = "horizon-mesh-probe")]
        let inventory_button =
            set.create_action::<bool>("inventory", "Open wrist inventory", &users[..1])?;
        #[cfg(feature = "horizon-mesh-probe")]
        let pause_button =
            set.create_action::<bool>("pause_game", "Pause or resume", &users[..1])?;
        #[cfg(feature = "horizon-world-probe")]
        let axes = set.create_action::<xr::Vector2f>("axes", "Walk and snap turn", &users)?;
        #[cfg(feature = "horizon-world-probe")]
        let aim = set.create_action::<xr::Posef>("aim", "Block pointer", &users)?;
        #[cfg(all(feature = "horizon-mesh-probe", target_os = "linux"))]
        let mut frame_profile = None;
        for (profile, button) in [
            (
                "/interaction_profiles/khr/simple_controller",
                "/input/select/click",
            ),
            (
                "/interaction_profiles/oculus/touch_controller",
                "/input/trigger/value",
            ),
            (
                "/interaction_profiles/bytedance/pico4_controller",
                "/input/trigger/value",
            ),
            #[cfg(all(feature = "horizon-mesh-probe", target_os = "linux"))]
            (frame_controller::PROFILE, frame_controller::TRIGGER),
        ] {
            #[cfg(all(feature = "horizon-mesh-probe", target_os = "linux"))]
            if profile == frame_controller::PROFILE && !native_frame {
                continue;
            }
            if profile.starts_with("/interaction_profiles/bytedance/") && !pico_controller {
                continue;
            }
            let paths = names
                .iter()
                .map(|name| -> Result<_> {
                    Ok((
                        instance.string_to_path(&format!("{name}/input/grip/pose"))?,
                        instance.string_to_path(&format!("{name}{button}"))?,
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            let bindings = paths
                .into_iter()
                .flat_map(|(grip, trigger)| {
                    [
                        xr::Binding::new(&pose, grip),
                        xr::Binding::new(&select, trigger),
                    ]
                })
                .collect::<Vec<_>>();
            #[cfg(feature = "horizon-world-probe")]
            let bindings = {
                let mut bindings = bindings;
                for name in names {
                    bindings.push(xr::Binding::new(
                        &aim,
                        instance.string_to_path(&format!("{name}/input/aim/pose"))?,
                    ));
                    if !profile.starts_with("/interaction_profiles/khr/") {
                        bindings.push(xr::Binding::new(
                            &axes,
                            instance.string_to_path(&format!("{name}/input/thumbstick"))?,
                        ));
                    }
                }
                bindings
            };
            let profile_path = instance.string_to_path(profile)?;
            #[cfg(feature = "horizon-mesh-probe")]
            let bindings = {
                let mut bindings = bindings;
                if !profile.starts_with("/interaction_profiles/khr/") {
                    let b = instance.string_to_path("/user/hand/right/input/b/click")?;
                    bindings.push(xr::Binding::new(&preview_button, b));
                    let a = instance.string_to_path("/user/hand/right/input/a/click")?;
                    bindings.push(xr::Binding::new(&palette_button, a));
                    #[cfg(target_os = "linux")]
                    if profile == frame_controller::PROFILE {
                        for (action, path) in [
                            (&inventory_button, frame_controller::INVENTORY),
                            (&pause_button, frame_controller::PAUSE),
                        ] {
                            bindings.push(xr::Binding::new(action, instance.string_to_path(path)?));
                        }
                        match instance.suggest_interaction_profile_bindings(profile_path, &bindings)
                        {
                            Ok(()) => frame_profile = Some(profile_path),
                            Err(xr::sys::Result::ERROR_PATH_UNSUPPORTED) => {
                                info(format_args!(
                                    "Steam Frame profile rejected; keeping compatibility bindings"
                                ));
                            }
                            Err(error) => return Err(error.into()),
                        }
                        continue;
                    }
                    let x = instance.string_to_path("/user/hand/left/input/x/click")?;
                    bindings.push(xr::Binding::new(&inventory_button, x));
                    let y = instance.string_to_path("/user/hand/left/input/y/click")?;
                    bindings.push(xr::Binding::new(&pause_button, y));
                    // Runtimes that don't expose Y can still use the existing bindings.
                    match instance.suggest_interaction_profile_bindings(profile_path, &bindings) {
                        Ok(()) => continue,
                        Err(xr::sys::Result::ERROR_PATH_UNSUPPORTED) => {
                            bindings.pop();
                        }
                        Err(error) => return Err(error.into()),
                    }
                    match instance.suggest_interaction_profile_bindings(profile_path, &bindings) {
                        Ok(()) => continue,
                        Err(xr::sys::Result::ERROR_PATH_UNSUPPORTED) => {
                            bindings.pop();
                        }
                        Err(error) => return Err(error.into()),
                    }
                    match instance.suggest_interaction_profile_bindings(profile_path, &bindings) {
                        Ok(()) => continue,
                        Err(xr::sys::Result::ERROR_PATH_UNSUPPORTED) => {
                            bindings.pop();
                        }
                        Err(error) => return Err(error.into()),
                    }
                    match instance.suggest_interaction_profile_bindings(profile_path, &bindings) {
                        Ok(()) => continue,
                        // Preserve the established controls on runtimes that omit B.
                        Err(xr::sys::Result::ERROR_PATH_UNSUPPORTED) => {
                            bindings.pop();
                        }
                        Err(error) => return Err(error.into()),
                    }
                }
                bindings
            };
            match instance.suggest_interaction_profile_bindings(profile_path, &bindings) {
                Ok(()) => {}
                Err(xr::sys::Result::ERROR_PATH_UNSUPPORTED) => {
                    info(format_args!("Profile not exposed: {profile}"))
                }
                Err(error) => return Err(error.into()),
            }
        }
        session.attach_action_sets(&[&set])?;
        let spaces = [
            pose.create_space(session, users[0], xr::Posef::IDENTITY)?,
            pose.create_space(session, users[1], xr::Posef::IDENTITY)?,
        ];
        #[cfg(feature = "horizon-world-probe")]
        let aim_spaces = [
            aim.create_space(session, users[0], xr::Posef::IDENTITY)?,
            aim.create_space(session, users[1], xr::Posef::IDENTITY)?,
        ];
        Ok(Self {
            set,
            pose,
            select,
            #[cfg(feature = "horizon-mesh-probe")]
            preview_button,
            #[cfg(feature = "horizon-mesh-probe")]
            palette_button,
            #[cfg(feature = "horizon-mesh-probe")]
            inventory_button,
            #[cfg(feature = "horizon-mesh-probe")]
            pause_button,
            #[cfg(all(feature = "horizon-mesh-probe", target_os = "linux"))]
            frame_profile,
            users,
            spaces,
            #[cfg(feature = "horizon-world-probe")]
            axes,
            #[cfg(feature = "horizon-world-probe")]
            aim,
            #[cfg(feature = "horizon-world-probe")]
            aim_spaces,
        })
    }

    #[cfg(all(feature = "horizon-mesh-probe", target_os = "linux"))]
    fn pause_hint(&self, session: &xr::Session<xr::Vulkan>) -> &'static str {
        if self.frame_profile.is_some_and(|frame| {
            session
                .current_interaction_profile(self.users[0])
                .is_ok_and(|active| active == frame)
        }) {
            "VIEW POUR REPRENDRE"
        } else {
            "Y POUR REPRENDRE"
        }
    }

    fn sample(
        &self,
        session: &xr::Session<xr::Vulkan>,
        local: &xr::Space,
        time: xr::Time,
    ) -> Result<[Hand; 2]> {
        match session.sync_actions(&[xr::ActiveActionSet::new(&self.set)]) {
            Ok(()) => {}
            Err(xr::sys::Result::SESSION_NOT_FOCUSED) => {
                return Ok([Hand::default(), Hand::default()]);
            }
            Err(error) => return Err(error.into()),
        }
        let mut hands = [Hand::default(), Hand::default()];
        for (i, hand) in hands.iter_mut().enumerate() {
            #[cfg(feature = "horizon-world-probe")]
            {
                let axis = self.axes.state(session, self.users[i])?;
                if axis.is_active
                    && axis.current_state.x.is_finite()
                    && axis.current_state.y.is_finite()
                {
                    hand.axis = glam::Vec2::new(
                        axis.current_state.x.clamp(-1., 1.),
                        axis.current_state.y.clamp(-1., 1.),
                    );
                }
                if self.aim.is_active(session, self.users[i])? {
                    let location = self.aim_spaces[i].locate(local, time)?;
                    hand.aim = location
                        .location_flags
                        .contains(
                            xr::SpaceLocationFlags::POSITION_VALID
                                | xr::SpaceLocationFlags::ORIENTATION_VALID,
                        )
                        .then_some(location.pose);
                }
            }
            if self.pose.is_active(session, self.users[i])? {
                let location = self.spaces[i].locate(local, time)?;
                hand.pose = location
                    .location_flags
                    .contains(
                        xr::SpaceLocationFlags::POSITION_VALID
                            | xr::SpaceLocationFlags::ORIENTATION_VALID,
                    )
                    .then_some(location.pose);
            }
            let select = self.select.state(session, self.users[i])?;
            hand.pressed = select.is_active && select.current_state;
        }
        #[cfg(feature = "horizon-mesh-probe")]
        {
            let state = self.preview_button.state(session, self.users[1])?;
            hands[1].preview_button = state.is_active.then_some(state.current_state);
            let state = self.palette_button.state(session, self.users[1])?;
            hands[1].palette_button = state.is_active.then_some(state.current_state);
            let state = self.inventory_button.state(session, self.users[0])?;
            hands[0].inventory_button = state.is_active.then_some(state.current_state);
            let state = self.pause_button.state(session, self.users[0])?;
            hands[0].pause_button = state.is_active.then_some(state.current_state);
        }
        Ok(hands)
    }
}

#[cfg(all(
    target_os = "android",
    feature = "horizon-live-solo",
    horizon_first_run_payload
))]
mod android_first_run;
#[cfg(all(unix, any(test, all(target_os = "android", horizon_first_run_payload))))]
#[allow(
    dead_code,
    reason = "Staging is opt-in in the signed first-run package"
)]
mod first_run_payload;
#[cfg(all(
    feature = "horizon-live-solo",
    horizon_first_run_payload,
    any(target_os = "android", all(target_os = "linux", test))
))]
mod first_run_worker;

#[cfg(all(
    feature = "horizon-live-solo",
    any(target_os = "android", all(target_os = "linux", test))
))]
mod solo_android_slot;

#[cfg(all(target_os = "android", horizon_relief, feature = "horizon-mesh-probe"))]
mod android_relief;

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    use android_activity::{MainEvent, PollEvent};
    use std::time::Duration;

    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("HorizonXR")
            .with_max_level(log::LevelFilter::Info),
    );
    #[cfg(feature = "horizon-startup-diagnostics")]
    let mut report = android_startup_trace::open(&app);
    let mut trace = |_stage: &'static str| {
        #[cfg(feature = "horizon-startup-diagnostics")]
        if let Some(writer) = &mut report
            && let Err(error) = writer.mark(_stage)
        {
            log::warn!("Horizon startup trace write failed: {error}");
            report = None;
        }
    };
    trace("Android: native entry");
    #[cfg(all(horizon_relief, feature = "horizon-mesh-probe"))]
    let _audio = match android_relief::Session::load(&app) {
        Ok(audio) => Some(audio),
        Err(error) => {
            log::warn!("Horizon Relief audio unavailable: {error:#}");
            None
        }
    };
    // SAFETY: android-activity owns both handles for the duration of android_main.
    let platform = unsafe {
        xr::AndroidPlatformInfo::new(app.vm_as_ptr().cast(), app.activity_as_ptr().cast())
    };
    let mut destroyed = false;
    #[cfg(all(feature = "horizon-live-solo", horizon_first_run_payload))]
    let mut lifecycle = android_flat::LaunchLifecycle::default();
    #[cfg(all(
        feature = "horizon-mesh-probe",
        not(all(feature = "horizon-live-solo", horizon_first_run_payload))
    ))]
    let lifecycle = android_flat::LaunchLifecycle::default();
    #[cfg(all(feature = "horizon-chunk-probe", not(feature = "horizon-live-solo")))]
    let save = app
        .internal_data_path()
        .map(|dir| dir.join("horizon-xr-world").join("region"));
    #[cfg(feature = "horizon-live-solo")]
    let (save, preview, import_failed) = {
        let paths = app
            .internal_data_path()
            .context("Android private storage unavailable")
            .and_then(|root| {
                trace("Solo: check incoming import");
                match android_preview::shared_file(&app) {
                    Ok(Some((file, _))) => {
                        let installed = solo_bundle::install(file, &root, |stage| {
                            horizon_game::SoloPaths::first_world(
                                &stage.join("resources"),
                                stage,
                                "fixture",
                            )?;
                            Ok(())
                        });
                        if let Err(error) = installed {
                            log::warn!("Horizon solo bundle rejected: {error:#}");
                            android_preview::solo_bundle_fault(&app);
                        }
                    }
                    Ok(None) => {}
                    Err(error) => {
                        log::warn!("Horizon solo handoff rejected: {error:#}");
                        android_preview::solo_bundle_fault(&app);
                    }
                }
                let slot = root.join("horizon-solo");
                #[cfg(horizon_first_run_payload)]
                if matches!(
                    std::fs::symlink_metadata(&slot),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound
                ) {
                    trace("Solo: waiting for first-run setup");
                    return android_first_run::prepare(&app, &root, &mut lifecycle);
                }
                trace("Solo: open existing private world");
                let folder = solo_android_slot::folder(&slot)?;
                horizon_game::SoloPaths::first_world(&slot.join("resources"), &slot, folder)
                    .map(Some)
                    .context("prepared solo resources required; existing saves must be readable")
            });
        match paths {
            Ok(Some(paths)) => (None, Some(LaunchPreview::Solo(paths)), false),
            Ok(None) => {
                android_flat::finish(&app);
                return;
            }
            Err(error) => {
                trace("Solo: startup setup or resource validation failed");
                log::error!("Horizon solo: {error:#}");
                android_preview::solo_launch_fault(&app);
                android_flat::finish(&app);
                return;
            }
        }
    };
    #[cfg(all(feature = "horizon-mesh-probe", not(feature = "horizon-live-solo")))]
    let imported = android_preview::import(&app);
    #[cfg(all(feature = "horizon-mesh-probe", not(feature = "horizon-live-solo")))]
    let (preview, import_failed) = match imported.as_ref() {
        Ok(Some(archive)) if !archive.editable() => {
            android_preview::notice(&app, Some(archive));
            (
                Some(LaunchPreview::ReadOnly(archive.path().to_owned())),
                false,
            )
        }
        Ok(Some(archive)) => {
            let result = android_preview::editable_path(&app).and_then(|path| {
                anvil_copy::CopyWorld::commit_import(archive, &path)?;
                Ok(path)
            });
            match result {
                Ok(path) => {
                    android_preview::editable_notice(&app, true);
                    (Some(LaunchPreview::Editable(path)), false)
                }
                Err(error) => {
                    log::warn!("Horizon editable import refused: {error:#}");
                    android_preview::editable_notice(&app, false);
                    (None, true)
                }
            }
        }
        Ok(None) => match android_preview::editable_path(&app) {
            Ok(path) if path.exists() => (Some(LaunchPreview::Editable(path)), false),
            _ => (
                app.external_data_path()
                    .map(|dir| LaunchPreview::ReadOnly(dir.join("horizon-xr-preview"))),
                false,
            ),
        },
        Err(error) => {
            log::warn!("Horizon preview import refused: {error:#}");
            android_preview::notice(&app, None);
            (None, true)
        }
    };
    trace("Android: detect headset or phone");
    #[cfg(feature = "horizon-mesh-probe")]
    match android_flat::is_headset(&app) {
        Ok(false) => {
            trace("Android: selected phone renderer");
            #[cfg(all(feature = "horizon-live-solo", horizon_first_run_payload))]
            let flat_solo = preview.as_ref().is_some_and(LaunchPreview::is_live);
            let result = android_flat::run(&app, lifecycle, save, preview, &mut trace);
            if let Err(error) = &result {
                log::error!("Horizon Android 3D: {error:#}");
                if error.to_string().starts_with("SOLO01:") {
                    android_preview::xr_launch_fault(&app, "SOLO01");
                } else {
                    trace("Android: phone renderer returned an error");
                }
            }
            #[cfg(all(feature = "horizon-live-solo", horizon_first_run_payload))]
            if flat_solo {
                // run() has already dropped the renderer and joined the local
                // server. NativeActivity completes teardown before recycling
                // the one-shot process-wide engine registrations.
                if let Err(error) = android_first_run::close_solo(&app) {
                    log::warn!("Could not close the finished flat Solo process: {error:#}");
                    android_flat::finish(&app);
                }
                return;
            }
            if result.is_err() {
                android_flat::finish(&app);
            }
            return;
        }
        Ok(true) => {
            #[cfg(all(feature = "horizon-live-solo", horizon_first_run_payload))]
            match android_first_run::offer_immersive(&app) {
                Ok(true) => return,
                Ok(false) => (), // The explicit immersive activity handles OpenXR.
                Err(error) => {
                    trace("Horizon: could not open headset launcher panel");
                    log::error!("Horizon headset panel: {error:#}");
                    android_flat::finish(&app);
                    return;
                }
            }
            trace("Android: selected headset renderer");
        }
        Err(error) => {
            // Preserve the headset path when the platform check itself fails.
            log::warn!("Horizon form-factor detection unavailable: {error:#}");
            trace("Android: headset detection failed, trying OpenXR");
        }
    }
    // NativeActivity starts this thread in onCreate, not onResume. Process
    // Android lifecycle before talking to the immersive runtime; don't require
    // a flat Android window or Android focus for a compositor-owned surface.
    trace("Android: wait for activity resume");
    #[cfg(feature = "horizon-mesh-probe")]
    let mut resumed = lifecycle.resumed;
    #[cfg(not(feature = "horizon-mesh-probe"))]
    let mut resumed = false;
    let resume_deadline = std::time::Instant::now() + FIRST_FRAME_TIMEOUT;
    while !resumed && !destroyed {
        let remaining = resume_deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            trace("XR00: activity resume timed out");
            log::error!("XR00: Android activity did not resume");
            #[cfg(feature = "horizon-mesh-probe")]
            {
                android_preview::xr_launch_fault(&app, "XR00");
                android_flat::finish(&app);
            }
            return;
        }
        app.poll_events(Some(remaining), |event| match event {
            PollEvent::Main(MainEvent::Resume { .. }) => resumed = true,
            PollEvent::Main(MainEvent::Pause) => resumed = false,
            PollEvent::Main(MainEvent::Destroy) => destroyed = true,
            _ => {}
        });
    }
    if destroyed {
        return;
    }
    #[cfg(all(feature = "horizon-live-solo", horizon_first_run_payload))]
    let headset_solo = preview.as_ref().is_some_and(LaunchPreview::is_live);
    let result = run_traced(
        &platform,
        || {
            app.poll_events(Some(Duration::ZERO), |event| {
                if matches!(event, PollEvent::Main(MainEvent::Destroy)) {
                    destroyed = true;
                }
            });
            destroyed
        },
        #[cfg(feature = "horizon-chunk-probe")]
        save,
        #[cfg(feature = "horizon-mesh-probe")]
        preview,
        #[cfg(feature = "horizon-mesh-probe")]
        import_failed,
        &mut trace,
    );
    if let Err(error) = result {
        log::error!("{error:#}");
        #[cfg(feature = "horizon-mesh-probe")]
        if !destroyed {
            let code = match error.to_string().split(':').next() {
                Some("XR01") => "XR01",
                Some("XR02") => "XR02",
                Some("XR03") => "XR03",
                Some("SOLO01") => "SOLO01",
                _ => "XR04",
            };
            android_preview::xr_launch_fault(&app, code);
        }
    }
    #[cfg(all(feature = "horizon-live-solo", horizon_first_run_payload))]
    if headset_solo {
        // The renderer and Solo session have torn down. Finish through the
        // same NativeActivity path as on mobile, including on Android Destroy.
        trace("Solo: VR renderer and server closed");
        if let Err(error) = android_first_run::close_solo(&app) {
            log::warn!("Could not close the finished VR Solo process: {error:#}");
            if !destroyed {
                android_flat::finish(&app);
            }
        }
        return;
    }
    // Returning from android_main alone can leave a blank native activity.
    #[cfg(feature = "horizon-mesh-probe")]
    if !destroyed {
        android_flat::finish(&app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_submitted_first_frame_disarms_the_startup_deadline() {
        for (stage, code) in [
            (Startup::Session, "XR01"),
            (Startup::VisibleFrame, "XR02"),
            (Startup::Tracking, "XR03"),
        ] {
            assert!(stage.check(Duration::from_secs(29)).is_ok());
            assert!(
                stage
                    .check(Duration::from_secs(30))
                    .unwrap_err()
                    .to_string()
                    .starts_with(code)
            );
        }
        assert!(Startup::Complete.check(Duration::from_secs(300)).is_ok());
    }

    #[test]
    fn negotiated_format_prefers_srgb_and_rejects_noncolor_formats() {
        let input = [
            vk::Format::R8G8B8A8_UNORM.as_raw() as _,
            vk::Format::B8G8R8A8_SRGB.as_raw() as _,
        ];
        assert_eq!(select_format(&input).unwrap(), vk::Format::B8G8R8A8_SRGB);
        assert!(select_format(&[vk::Format::D32_SFLOAT.as_raw() as _]).is_err());
    }
}
