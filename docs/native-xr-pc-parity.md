# Horizon PC parity on Android and standalone XR

The reference is the Horizon desktop client at the same game and protocol
version. Keep Android touch, Android OpenXR and Linux ARM64/OpenXR as native
front ends of the same game. Controls and presentation may change for the
device; they must not replace the game rules.

The current solo APK is a developer fixture: it opens a prepared private
copy, renders a bounded palette and uses a preselected inventory slot. Its
demo siblings' saves, crafting UI and block catalogue are not evidence of
parity. Do not remove the working demonstration or present it as the final
port.

| Area | Desktop path to share | Acceptance on the port |
| --- | --- | --- |
| First setup | Horizon's own preparation of a legitimately obtained copy of the exact Java Edition version | Obtain only authorized base data, keep it out of Git and the APK, make transfer and setup usable without the player's PC, then prove a fresh launch in airplane mode after setup. Fail with an actionable error if preparation is absent or mismatched. |
| Worlds | Desktop world list, create/open requests, integrated Rust server, Anvil saves and migrations | Create and reopen a normal world; keep original imports untouched; move across chunk boundaries, change blocks, visit a second dimension, quit and verify persisted changes and player state. |
| Rendering | Horizon model, texture, entity, light and chunk loaders | Render normal and modded states from the server identity. Replace the developer palette adapter; show the same blocks, items, textures and models in phone and stereo XR. No silent substitution. |
| Play and UI | Desktop player, inventory, crafting and interaction protocol | Equip from the real inventory, craft, place, mine, fight or interact, and recover the same results after restart. Adapt layout, hit tests and input, not rules. |
| Mods: content | Desktop `horizon-mods` discovery, manifest, dependency and reload handling | Install and disable the same content package on Android without a separate catalogue; verify its recipe and block appear and persist; reject unsupported or conflicting packages without corrupting the world. |
| Mods: Wasm | Desktop sandbox, capability checks and mod API | Import a compatible prebuilt `mod.wasm` without a compiler on-device, exercise a hook, and verify default-off and disable behaviour. |
| Mods: native Rust | Desktop native build and exact build compatibility checks | Build a permitted native mod for the target, verify the exact engine/API match, and expose its unsupported-platform reason when it cannot run. Never try to load a desktop DLL on ARM64. |
| Multiplayer and desktop services | Desktop protocol and account boundaries | Separate local and network paths; verify compatible servers, reconnect, configuration and mod negotiation before making parity claims. |
| Playability | Existing desktop gameplay plus device-appropriate input and rendering | Check touch on a phone, controllers on Quest/PICO and Linux ARM64 on Steam Frame; record actual runtime and device separately from CI. |

Use the [embedded solo smoke test](native-solo-host.md#headless-smoke-entry-point)
for the first authoritative server and persistence check. Extend it with an
isolated fixture using an original test content mod; pass the same fixture
through the desktop client and both Android modes. Continue through the
remaining features without making an isolated demo a release gate for
unrelated code. Java mod compatibility, where the PC installation opts
into a separate bridge, is a distinct verification item, not an outcome
implied by support for Horizon mods. See the [Horizon mod guide](modding/src/start/installing.md).

### Content-only mod preparation check

On a development machine, the existing `embedded_solo_smoke` example accepts
`--data-mods` before its usual arguments. It reads the desktop
`horizon-mods.txt` switches and `.hmod` packages from the staged private
instance, uses Horizon's ordinary content loader, and bakes the desktop block
atlas against the same registry used by the local server. In that mode pass
the staged mod block's namespaced identifier instead of a numeric placed
state, and give the fixture player that block in the selected slot. The
example checks for baked geometry and a sprite layer before it places and
reopens the block. Use your own prepared resources and a disposable creative
save; do not copy credentials or Mojang files into the repository. This path does not
execute Wasm or native mods, and the Android/VR APK does not enable it: the
preview renderer still needs to consume Horizon's baked models and atlas.

### First native solo terrain pass

The touch and OpenXR frontends use the same bounded scene. Each loaded cell
retains its real server block-state ID. The scene uses the desktop model
catalog (including state variants and baked UVs) and uploads the corresponding
sprite pixels in Vulkan texture-array banks. A packet update changes the
scene from authoritative data, not from an optimistic local edit. The
original demo keeps its own mesh and atlas.

This pass renders opaque and alpha-cutout faces. It is not the complete
desktop renderer: the window is still bounded, lighting is neutral,
translucent sorting, fluids, biome tint and the desktop collision and
inventory behavior are not wired into this frontend. A device with
insufficient atlas capacity fails explicitly rather than remapping textures.

### First-run acquisition boundary

`horizon_prepare::official_inputs` builds a bounded acquisition plan from
Horizon release pins and Mojang's matching version and asset-index
metadata. It identifies game archives, libraries and the original assets
used by the preparer. A private staging scan counts only files whose size
and hash pass; cancelled or corrupt downloads do not count as complete.
The platform-neutral API delegates networking to a caller; the optional
`official-https` feature supplies a blocking Rustls transport, restricted to
exact official hosts over HTTPS. It does not follow redirects, forward a
session, or accept partial HTTP responses. The first request comes from a
release-pinned fingerprint; the version document must verify before the
asset index can be requested. A completely verified cache resumes offline.
Ownership authorization and the export step still belong to the launcher.
No Mojang data is bundled.

To dry-run the plan on a developer machine (nothing is downloaded):

```sh
cargo run -p horizon-prepare --example official_input_plan -- \
  research-lock.json /path/to/26.3.json /path/to/34.json /path/to/private-cache
```

To run acquisition in a developer environment with a licensed copy, pass
one of the release's accepted `manifest_sha1` values and an existing
private directory. This writes verified inputs, not playable resources:

```sh
cargo run -p horizon-prepare --features official-https --example official_input_download -- \
  research-lock.json <manifest-sha1> /absolute/private-cache
```

Android still needs to invoke the Rust worker through first-run UI and
run the Java 25 preparation exporters in an Android-compatible process.
The desktop exporter currently starts a JVM as a subprocess; that is not
a validated Android runner. The Rust game must not read an incomplete
staging directory or report it as playable.

### First world on Android

The live Android app no longer needs a pre-made save alongside a valid
prepared resource folder. When the application's default private world
directory is absent, the integrated server reserves it exclusively and
generates the world with Horizon's standard generator. Later launches
open the same save. An existing incomplete, linked, or unreadable save
is an error; it is never silently replaced. A private prepared-resource
ZIP can omit the save; if it supplies one, its level data is validated
through the existing import path.

Developer regression check with previously prepared resources and a fresh,
empty private directory (no sample world is needed):

```sh
cargo run --no-default-features -p horizon-game --example first_solo_world -- \
  /absolute/prepared/resources /absolute/empty/private-root
```

This does not yet prepare the official resources on Android. It verifies
that a compatible prepared resource folder is enough to start world
creation, even when there is no save to import.

### Preparation runtime boundary

`horizon_prepare::prepare_with_runtime` accepts a launcher-owned
`runtime::ExportRuntime`. It checks the required Java major before
creating preparation directories, then routes class compilation, validation,
one-shot exporters and vanilla data generation through that runtime. The
desktop CLI still uses its existing JDK discovery and reusable JVM
workers. A supplied runtime runs one-shot jobs in private working
directories and can serialize them to limit memory use. A matching validated
bundle of Horizon's own exporter classes avoids on-device compilation.

This is not an Android JVM implementation. The Android app must package
and verify a compatible runtime and launch it in a separate app process:
a Java export may redirect process-wide streams or call `System.exit`.
Do not run an exporter inside the native game activity, or select a
runtime or class bundle from imported world files.
