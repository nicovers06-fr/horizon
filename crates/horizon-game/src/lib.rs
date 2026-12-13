//! The game as the platform runs it, for an executable to start (docs/layers.md, "How a Horizon
//! crate plugs in"). The official executable (`horizon-official`, Horizon layer) registers its
//! hooks (`horizon_platform::hooks`) and then calls [`main`]; it never names an engine crate.
//!
//! An executable built on it:
//!
//! ```ignore
//! static GAME_IDENTITY: [u8; horizon_game::GAME_IDENTITY.len()] = horizon_game::GAME_IDENTITY;
//!
//! fn main() {
//!     horizon_game::run_main(|| {
//!         std::hint::black_box(&GAME_IDENTITY);
//!         my_crate::register();
//!         horizon_game::main();
//!     });
//! }
//! ```
//!
//! The platform's own parts register here, in [`main`], as they leave the engine (layer plan M6).
#![forbid(unsafe_code)]

mod look;

/// Identifies an executable as the game for launcher imports, without an API version or build id.
pub const GAME_IDENTITY: [u8; horizon_mod_package::game_identity::MARK.len()] =
    horizon_mod_package::game_identity::MARK;

/// Gives the windows an icon (a PNG). Call it before [`main`]; without it the windows keep the
/// system's default icon. The icon is branding, so the executable gives it, not the platform.
pub fn set_icon_png(png: &'static [u8]) {
    horizon_client::window::set_icon_png(png);
}

/// Gives the page where a player gets the newest launcher, named when the game refuses a folder
/// the launcher never registered. Call it before [`main`]; without it the refusal names no site.
/// The address is the product's, so the executable gives it, not the platform.
pub fn set_launcher_download(page: &'static str) {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    horizon_mod_package::holder::set_launcher_download(page);
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    let _ = page;
}

/// Gives the menus the platform's look (tokens and fonts of `horizon-theme`). [`main`] calls it;
/// an executable that starts the game another way (the launcher's native-mod build) calls it
/// before. A second call keeps the first look.
pub fn give_menu_look() {
    look::give_menus();
}

/// Runs the game with the hooks registered so far, and returns when it ends. Register hooks
/// (`horizon_platform::hooks::register`) before calling it. The menus get the platform's look
/// first ([`give_menu_look`]); the engine alone draws vanilla's neutral one.
pub fn main() {
    give_menu_look();
    horizon_guest_stack::prepare_main();
    horizon_mod_host::exit_if_compile_child();
    let startup = horizon_client::entry::prepare();
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    std::hint::black_box(&horizon_mod_package::holder::CAPABILITY);
    horizon_mod_host::main_with(Vec::new(), &[], &[], startup);
}

/// Establish the executable main thread stack before initialization.
pub use horizon_guest_stack::prepare_main as prepare_main_stack;
/// Run an executable's whole `main` on a main thread stack the guest fits on.
pub use horizon_guest_stack::run_main;

/// A worker sized and checked using the same policy as the desktop game.
#[doc(hidden)]
pub use horizon_guest_stack::spawn as spawn_solo_worker;

pub use horizon_client::assets::RenderAssets;
pub use horizon_client::game::embedded_solo::{SoloEngine, SoloGeometry, SoloSession};
pub use horizon_client::game::solo_play::{SoloHit, SoloPlay, SoloPose, SoloReplica};
pub use horizon_client::solo_paths::SoloPaths;

/// Prepare a standalone offline solo engine on the caller's worker thread.
/// The host stages its own private copy and prepared resources first; this
/// neither launches the desktop UI nor loads installed mods.
pub fn prepare_embedded_solo(paths: SoloPaths) -> Result<SoloEngine, Box<dyn std::error::Error>> {
    SoloEngine::initialize(
        paths,
        horizon_mod_host::install_embedded_solo_platform,
        false,
        &[],
    )
}

#[doc(hidden)]
pub fn prepare_embedded_solo_with_default_art(
    paths: SoloPaths,
    textures: &[(&str, &[u8])],
) -> Result<SoloEngine, Box<dyn std::error::Error>> {
    prepare_embedded_solo_with_default_art_traced(paths, textures, |_| {})
}

#[doc(hidden)]
pub fn prepare_embedded_solo_with_default_art_traced(
    paths: SoloPaths,
    textures: &[(&str, &[u8])],
    stage: impl FnMut(&'static str),
) -> Result<SoloEngine, Box<dyn std::error::Error>> {
    SoloEngine::initialize_traced(
        paths,
        horizon_mod_host::install_embedded_solo_platform,
        false,
        textures,
        stage,
    )
}

/// Developer entry point for the desktop content-only package pipeline. Mod
/// switches and packages are read only from the caller-owned private copy.
/// Native and Wasm modules are never loaded. Hosts must not offer this mode
/// to players until their renderer and inventory can represent mod content.
#[doc(hidden)]
pub fn prepare_embedded_solo_with_data_mods(
    paths: SoloPaths,
) -> Result<SoloEngine, Box<dyn std::error::Error>> {
    SoloEngine::initialize(
        paths,
        horizon_mod_host::install_embedded_solo_platform,
        true,
        &[],
    )
}
