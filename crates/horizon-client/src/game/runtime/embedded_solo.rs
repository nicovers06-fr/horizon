// game-module-visibility: pub
//! Window-free bootstrap for an app that will join the actual solo server.
//! The caller owns its UI, staged save, local connection, and application lifecycle.
use super::{Options, PackResources, Progress, Resources, Settings};
use crate::solo_paths::{SessionLease, SoloPaths};
use horizon_assets::resource_source::{Resource, ResourceRoot};
use horizon_client::{Result, assets::RenderAssets, net::Session};
use horizon_mod_package::selection::{
    Argument, LaunchArguments, ModSelectionContext, enabled_data_only_packages,
};
use horizon_protocol::connection::Pipe;
use horizon_protocol::{packets::configuration::ClientInformation, text::Language};
use horizon_world::{item_defaults::ItemData, registry::BlockRegistry};
use std::{
    sync::{
        Arc, OnceLock,
        atomic::AtomicBool,
        mpsc::{Receiver, TryRecvError},
    },
    time::Instant,
};

/// Registries belong to the game process. Initialize once on a background
/// thread, then reuse the loaded engine for subsequent opens of the same copy.
pub struct SoloEngine {
    options: Options,
    resources: Arc<Resources>,
    pack: PackResources,
    render_root: ResourceRoot,
    settings: Settings,
    active: Arc<AtomicBool>,
    first_world_started: AtomicBool,
    language: Arc<Language>,
}

/// Read-only PC geometry for an alternate display of the same block registry.
pub struct SoloGeometry {
    resources: Arc<Resources>,
    pack: PackResources,
}

impl SoloGeometry {
    /// Resolve the same per-face tint sources as the desktop mesher.
    pub fn tint(
        &self,
        state: horizon_world::registry::BlockStateId,
        index: i32,
        biome: Option<&str>,
        [x, _, z]: [i32; 3],
    ) -> Option<u32> {
        use horizon_client::mesher::TintSource;
        let biomes = &self.pack.context.biomes;
        let id = biomes.id(biome.unwrap_or("minecraft:plains"));
        let info = biomes.get(id);
        match self.pack.context.tables.tint_source(state, index)? {
            TintSource::Grass => Some(biomes.grass(id, f64::from(x), f64::from(z))),
            TintSource::Foliage => Some(info.foliage),
            TintSource::DryFoliage => Some(info.dry_foliage),
            TintSource::Water => Some(info.water),
            TintSource::Fixed(color) => Some(color),
            _ => None,
        }
    }

    pub fn outline(
        &self,
        id: horizon_world::registry::BlockStateId,
        position: [i32; 3],
    ) -> Vec<horizon_core::geometry::Aabb> {
        use horizon_core::geometry::{Aabb, Vec3};
        use horizon_world::collision_context::EntityContextKind;
        let facts = self.resources.facts().get(id);
        let offset = if facts.outline_offset {
            self.pack
                .context
                .tables
                .offset(id, position[0], position[2])
                .unwrap_or([0.; 3])
        } else {
            [0.; 3]
        };
        let offset = Vec3::new(offset[0], offset[1], offset[2]);
        let cached = self.resources.collision().cached_shapes();
        if let Some(shape) = cached.context_outline_shape(id, EntityContextKind::Player) {
            return shape.boxes().iter().map(|b| b.move_by(offset)).collect();
        }
        facts
            .outline
            .iter()
            .map(|b| {
                Aabb::new(Vec3::new(b[0], b[1], b[2]), Vec3::new(b[3], b[4], b[5])).move_by(offset)
            })
            .collect()
    }

    /// Cached physical bounds, not render or selection bounds. None leaves a
    /// context-dependent solid for the caller's conservative fallback.
    pub fn collision(
        &self,
        id: horizon_world::registry::BlockStateId,
    ) -> Option<&[horizon_core::geometry::Aabb]> {
        use horizon_world::collision_context::EntityContextKind;
        let collision = self.resources.collision();
        if !collision.may_collide(id) {
            return Some(&[]);
        }
        let cached = collision.cached_shapes();
        cached
            .cached_shape(id)
            .ok()
            .flatten()
            .or_else(|| cached.context_collision_shape(id, EntityContextKind::Player))
            .map(|shape| shape.boxes())
    }

    /// Nominal hand mining time. The server still checks tools, status and reach.
    pub fn hand_mining_ticks(&self, id: horizon_world::registry::BlockStateId) -> Option<u32> {
        let facts = self.resources.facts().get(id);
        let divisor = if facts.requires_tool { 100. } else { 30. };
        (facts.hardness.is_finite() && facts.hardness >= 0.)
            .then(|| (facts.hardness * divisor).ceil() as u32)
    }
}

/// A local-only server session. Dropping it requests stop and joins the
/// server thread, so the caller should close it off the render/UI thread.
pub struct SoloSession {
    server: super::integrated::Integrated,
    ready: Receiver<std::result::Result<(Pipe, String), String>>,
    received: bool,
    player: String,
    items: Arc<ItemData>,
    language: Arc<Language>,
    info: ClientInformation,
    // Dropped after the server has joined, even on startup failure.
    _lease: SessionLease,
}

fn checked_textures(
    authored: &[(&str, &[u8])],
) -> Result<std::collections::BTreeMap<String, Resource>> {
    let mut files = std::collections::BTreeMap::new();
    for &(name, png) in authored {
        let Some(_) = name
            .strip_prefix("assets/minecraft/textures/")
            .and_then(|path| {
                path.strip_prefix("block/")
                    .or_else(|| path.strip_prefix("item/"))
            })
            .and_then(|path| path.strip_suffix(".png"))
            .filter(|stem| {
                !stem.is_empty()
                    && stem.len() <= 128
                    && stem
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
            })
        else {
            return Err("invalid bundled Relief texture path".into());
        };
        if png.len() > 1024 * 1024
            || !png.starts_with(b"\x89PNG\r\n\x1a\n")
            || files
                .insert(name.to_owned(), Resource::bytes(png.to_vec()))
                .is_some()
        {
            return Err("invalid or duplicate bundled Relief texture".into());
        }
    }
    Ok(files)
}

impl SoloEngine {
    /// This is a standalone host entry point, not for use alongside a running
    /// desktop client. No launcher, session file, network listener or cwd change.
    /// Input must be a staged private copy owned exclusively by the app.
    #[doc(hidden)]
    pub fn initialize(
        paths: SoloPaths,
        install_platform: impl FnOnce() -> Result<()>,
        use_data_only_mods: bool,
        default_art: &[(&str, &[u8])],
    ) -> Result<Self> {
        Self::initialize_traced(
            paths,
            install_platform,
            use_data_only_mods,
            default_art,
            |_| {},
        )
    }

    #[doc(hidden)]
    pub fn initialize_traced(
        paths: SoloPaths,
        install_platform: impl FnOnce() -> Result<()>,
        use_data_only_mods: bool,
        default_art: &[(&str, &[u8])],
        mut stage: impl FnMut(&'static str),
    ) -> Result<Self> {
        stage("Solo: verify bundled textures");
        let default_art = checked_textures(default_art)?;
        stage("Solo: verify prepared game data");
        if let Some(error) = super::missing_resources(paths.resources(), None) {
            return Err(error.into());
        }
        let launch = LaunchArguments {
            context: ModSelectionContext {
                game_dir: paths.private_root().to_owned(),
                home: paths.private_root().to_owned(),
                dev_mods: Vec::new(),
            },
            rest: vec![Argument::Switch("--headless".to_owned())],
        };
        stage("Solo: configure private game data");
        // A NativeActivity is not a standalone executable; its known resources
        // directory needs no executable-relative discovery.
        let mut options = Options::from_launch_at(launch.clone(), paths.resources().to_owned())?
            .ok_or("could not initialize embedded solo options")?;
        options.execution_role = super::execution_role::ExecutionRole::IntegratedServer;
        options.game_dir = None;
        options.session_file = None;
        options.player_name = None;
        options.spikes = None;
        options.developer_single_player = true;
        if use_data_only_mods {
            options.mods.selected = enabled_data_only_packages(paths.private_root()).into();
            // The private integrated server belongs to a client installation.
            // Keep client asset dependencies for an eventual shared renderer.
            options.mods.jar_side = options.mods.installation_side;
        }
        if !default_art.is_empty() {
            options.mods.default_art = Some(Arc::new(default_art));
        }
        options.solo_paths = Some(Arc::new(paths));
        let paths = options.solo_paths.as_deref().unwrap();

        // Registration is irreversible, even if a later resource table fails.
        static INITIALIZED: OnceLock<()> = OnceLock::new();
        if INITIALIZED.set(()).is_err() {
            stage("Solo: process already initialized");
            return Err("embedded solo initialization has already been attempted".into());
        }

        // A window-free host is still the client distribution: the integrated
        // server and the registration API need the same process snapshot as PC.
        crate::entry::runtime_environment::capture(&launch);
        horizon_client::logging::set_game_home(paths.private_root().to_owned());
        horizon_client::logging::set_player_dir(paths.private_root().to_owned());
        let started = Instant::now();
        stage("Solo: install engine services");
        install_platform()?;
        horizon_client::pack_formats::install();
        crate::entry::install_engine_data_hooks();
        super::native_hooks::install_block_contact_hooks();
        horizon_world::datafix::set_resources(paths.resources());
        stage("Solo: register game data");
        super::register_game_data(&options, paths.resources(), |_| Ok(()))?;
        stage("Solo: compose game resources");
        let root = super::mods::content_root_at(
            paths.resources(),
            &options.mods,
            &paths.cache().join("jars"),
            paths.cache(),
        )?;
        let settings = Settings {
            render_distance: 4,
            simulation_distance: 4,
            ..Settings::default()
        };
        stage("Solo: load game resources");
        let loaded = super::load_resources(
            root.clone(),
            super::pack_finders::data_packs(&options.mods),
            None,
            paths.resources(),
            &settings,
            started,
            false,
            options.execution_role,
            &Progress::new(),
            &mut |_, _| {},
        )?;
        // World generation must read the same composed tables as the registry.
        // Keep SoloPaths on the original input so it still validates the private save.
        options.resources = loaded.root.clone();
        stage("Solo: load game language");
        let language = Arc::new(horizon_client::net::load_language(&loaded.root));
        Ok(Self {
            options,
            resources: loaded.resources,
            pack: loaded.pack,
            render_root: root,
            settings,
            active: Arc::new(AtomicBool::new(false)),
            first_world_started: AtomicBool::new(false),
            language,
        })
    }

    /// Verify the actual generated texture payload without opening a world or
    /// changing any process-wide registrations.
    #[doc(hidden)]
    pub fn validate_default_art(textures: &[(&str, &[u8])]) -> Result<()> {
        checked_textures(textures).map(|_| ())
    }

    /// The canonical block states behind the local server's chunk packets.
    pub fn block_registry(&self) -> &'static BlockRegistry {
        self.pack.assets.registry
    }

    pub(super) fn builtin_registries(&self) -> Result<horizon_protocol::registry::Builtin> {
        use horizon_protocol::registry::Builtin;
        let path =
            Builtin::find(&self.options.resources).ok_or("missing prepared item registry")?;
        Ok(Builtin::load(&path)?)
    }

    pub fn geometry(&self) -> SoloGeometry {
        SoloGeometry {
            resources: self.resources.clone(),
            pack: self.pack.clone(),
        }
    }

    /// Bake the desktop block models and atlas over the registry that owns
    /// the local server's wire IDs. A host should load this on a worker and
    /// retain the result; headless callers do not allocate a graphical atlas.
    pub fn load_block_render_assets(&self) -> Result<RenderAssets> {
        self.pack.assets.reload(&self.render_root)
    }

    /// Start the same integrated worker the desktop window uses. Creating
    /// instead of opening is only allowed once in an explicitly new slot.
    /// Use the same offline name when
    /// reopening so that the server restores the same player's state.
    pub fn open(&self, player: &str) -> Result<SoloSession> {
        if player.is_empty()
            || player.len() > 16
            || !player
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            return Err("invalid offline solo player name".into());
        }
        let prepared = self.options.solo_paths.as_ref().unwrap();
        let folder = prepared
            .world()
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or("invalid embedded save name")?;
        let lease = SessionLease::acquire(&self.active)?;
        let checked = if prepared.is_new_world()
            && !self
                .first_world_started
                .load(std::sync::atomic::Ordering::Acquire)
        {
            SoloPaths::first_world(prepared.resources(), prepared.private_root(), folder)?
        } else {
            SoloPaths::existing(prepared.resources(), prepared.private_root(), folder)?
        };
        if checked.world() != prepared.world() || checked.cache() != prepared.cache() {
            return Err("embedded save or storage path changed".into());
        }
        if checked.is_new_world() {
            self.first_world_started
                .store(true, std::sync::atomic::Ordering::Release);
        }
        let mut options = self.options.clone();
        options.solo_paths = Some(Arc::new(checked));
        let (server, ready) = super::integrated::spawn_embedded(
            self.resources.clone(),
            self.pack.clone(),
            options,
            self.settings.clone(),
            player.to_owned(),
        )?;
        Ok(SoloSession {
            server,
            ready,
            received: false,
            player: player.to_owned(),
            items: self.resources.core.item_data.clone(),
            language: self.language.clone(),
            info: self.settings.client_information(
                self.settings.render_distance.clamp(2, i32::from(i8::MAX)) as i8,
            ),
            _lease: lease,
        })
    }
}

impl SoloSession {
    /// None means still loading (or already handed off). Start the same
    /// in-memory login/configuration path as the desktop client once ready.
    /// The host must wait for Joined and apply Play packets before drawing
    /// a world or enabling input; this result alone means neither.
    pub fn poll_ready(&mut self) -> Result<Option<(Session, String)>> {
        if self.received {
            return Ok(None);
        }
        match self.ready.try_recv() {
            Ok(ready) => {
                self.received = true;
                let (pipe, world) = ready?;
                let session = Session::connect_local(
                    pipe,
                    &self.player,
                    None,
                    self.info.clone(),
                    self.language.clone(),
                    self.items.clone(),
                );
                Ok(Some((session, world)))
            }
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => {
                Err("solo server stopped before opening its world".into())
            }
        }
    }

    pub fn stop(self) -> Result<()> {
        self.server.stop()
    }
}
