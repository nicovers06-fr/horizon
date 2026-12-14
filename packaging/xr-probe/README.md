# Horizon XR Probe (XR-01)

A deliberately isolated Rust/OpenXR/Vulkan diagnostic, **not the Horizon game**.
It uses no Minecraft files, network login, tracking uploads, Java game runtime,
vendor-specific SDK code, or PC streaming. It submits a stationary wireframe
cube at about two metres and small controller markers to both eyes. Press an
individual trigger (or the simple-controller Select button) to change that
marker's colour; press both to recentre the cube horizontally. A runtime
recenter is applied when its announced reference-space change takes effect.

For the playable mesh preview, see the [current controls for each platform](../../CONTROLS.md). The initial diagnostic cube described above has different controls.

## Build and validate

Rust 1.95.0 is sufficient for this isolated package. It does not set the
toolchain for Horizon proper. Run the package tests separately:

```sh
cd packaging/xr-probe
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo check --locked --target aarch64-linux-android --lib
cargo check --locked --target aarch64-unknown-linux-gnu
```

- **Quest 3 / PICO 4:** Linux build host, JDK with keytool, SDK 35,
  build-tools 35.0.0, NDK 27.3.13750724, Rust target `aarch64-linux-android`.
  Run `android/build-apk.sh`. The loader is the checksum-pinned Khronos AAR.
  The output is a **debug-signed test APK**, not ready for store release; to
  install updates with ADB keep the same test key via `XR_DEBUG_KEYSTORE`.
  A configured private manufacturer test channel and its signing requirements
  are separate from producing the APK.
- **Steam Frame:** Linux host, Rust target `aarch64-unknown-linux-gnu` and
  Zig 0.15.2. Run `./build-frame.sh`. The ARM64 ELF links against a glibc 2.31
  baseline. The [Valve Devkit client](https://partner.steamgames.com/doc/steamhardware/steamframe/loadgames)
  must select **Steam Linux Runtime 3.0 ARM64 (Sniper)**. No Proton, Lepton or
  streaming. Confirm the installed runtime exposes Vulkan/OpenXR on hardware.
- **Linux smoke:** `cargo run --locked` tests the same path with an installed
  OpenXR runtime and Vulkan-capable GPU. Without a runtime, an explicit loader
  error is expected, not a successful visual test.

## Physical acceptance (not covered by CI)

1. Install the APK on a Quest 3 or PICO 4 using an authorized test route; on
   Steam Frame add the native ELF through the devkit. Record the headset model,
   firmware, runtime name/version, and source revision.
2. Launch on the headset, disconnect from the development machine if used only
   for installation, then verify both eyes see the same cube with normal
   stereo parallax and head motion. Verify each controller marker, independent
   trigger feedback, and both triggers together to recentre. Steam Frame
   initially uses the runtime's Touch binding; PICO uses the PICO 4 profile
   if exposed.
3. Bring up the system menu, resume, suspend and resume, and relaunch. Check
   no stuck input, black eye, left/right mismatch, crash or spatial jump on
   a normal focus change. A true session loss currently requests a relaunch
   rather than recreating the session in place.
4. Save the `HorizonXR` Android log (e.g. `adb logcat -s HorizonXR`) or
   Linux process log, and note the first stereo submission count. A built
   package, headless test, or runtime that only enumerates extensions is
   not proof of on-device rendering.

The diagnostic waits for Vulkan at each eye's release. Do not extrapolate its
timings to the game. The next step is to qualify Horizon's wgpu adapter and
frame ownership without this synchronous diagnostic design.

**Reference:** [OpenXR specification](https://registry.khronos.org/OpenXR/specs/1.1/html/xrspec.html);
[openxrs Vulkan usage example](https://docs.rs/crate/openxr/0.22.0/source/examples/vulkan.rs).

## XR-02a: Horizon rendering diagnostic

The opt-in build renders the same tiny stereo test scene with Horizon's actual
`world_primitives.wgsl` line stages, not the standalone probe shader. It uses
the desktop game's pinned wgpu/Naga version and vendored Vulkan HAL, on
OpenXR's chosen Vulkan physical device, logical device and graphics queue.
It does not load a world, textures or Minecraft files.

```bash
XR_HORIZON_RENDER_PROBE=1 ./android/build-apk.sh out
XR_HORIZON_RENDER_PROBE=1 ./build-frame.sh out
cargo +1.95.0 test --locked --features horizon-render-probe
```

Android produces `horizon-xr-render-probe-debug.apk` (app **Horizon XR Render
Probe**) with its own package ID. It installs alongside the original XR-01
probe. Linux produces `horizon-xr-render-probe-arm64` for Steam Frame.
The experiment needs a Vulkan 1.3 instance loader and OpenXR swapchain color
images supporting transfer destination usage. It keeps two wgpu offscreen
textures, one per eye, and copies GPU-to-GPU to the acquired images before
release; no CPU pixel readback in the app. It waits twice per eye for the
diagnostic, not a basis for benchmarking or production frame pacing.

Test the right app on the headset: the wireframe cube and hand markers should
have depth, remain upright, and track your head and controllers. Each trigger
changes its matching marker; both triggers recenter. Check that the view
returns after opening and closing the system menu. On Android,
`adb logcat -s HorizonXR` (or the device log viewer) helps locate a black
screen/exit. The assets-free CPU Vulkan test exercises the same wgpu shader
and native copy barriers using simulated swapchain images. It does not test
a headset compositor or confirm compatibility on any particular device.

## XR-02b: First visible terrain

```bash
XR_HORIZON_TERRAIN_PROBE=1 ./android/build-apk.sh out
XR_HORIZON_TERRAIN_PROBE=1 ./build-frame.sh out
cargo +1.95.0 test --locked --features horizon-terrain-probe
```

Open **Horizon XR Terrain**. The build reuses the XR-02a render package ID
at version 2 (use the same developer test key to update it); the original
XR-01 probe has a different ID and remains installed. The arm64 Steam Frame
build is `horizon-xr-terrain-arm64`.

Look ahead and slightly down: a small stepped island of grass, clay and stone
should stay fixed in space when you move your head. On first launch turn to
a clear direction and squeeze both triggers together to place it in front of
you. Test both controller markers and opening/closing the system menu. The
scene is stationary and deliberately has no artificial locomotion, collision,
editing, saves, downloads or networking. These are original diagnostic
textures, not Minecraft assets. No desktop machine is required at runtime.

The probe draws the opaque stages of the actual Horizon terrain shader with
the production vertex layout, one cached exterior-face mesh, per-eye
projection and reversed depth, through the Vulkan/OpenXR path tested in
XR-02a. Shader reflection at build time provides the uniform offsets. The
software GPU test checks that terrain pixels are present and that the hands'
stereo parallax is preserved. It is not a headset performance benchmark.

## XR-03a: local world playtest

```bash
XR_HORIZON_WORLD_PROBE=1 ./android/build-apk.sh out
XR_HORIZON_WORLD_PROBE=1 ./build-frame.sh out
cargo +1.95.0 test --locked --features horizon-world-probe
```

Open **Horizon XR World**. The version-3 APK uses the same package ID and
requires the same signing key as XR-02a/b for an in-place update. On Linux
use the ARM64 executable `horizon-xr-world-arm64`.

- Left stick: walk in the direction you are looking, with natural strafing.
- Right stick left/right: turn by 30° once per push.
- Aim with your right hand: the targeted block is outlined.
- Right trigger removes the target; left trigger places a stone block on
  the selected face. The floor is protected; edits reset on app restart.
- Movement is bounded by the voxel arena. Stick movement cannot cross a
  solid block. Physical movement tracked by the headset is not blocked.

The world is an original small in-memory test arena, with no external assets
or downloads. The renderer uses Horizon's terrain shader; this is not yet a
Java world, chunk streaming, the desktop game loop, persistence or multiplayer.

## XR-03b: persistent world using Horizon chunks

```bash
XR_HORIZON_CHUNK_PROBE=1 ./android/build-apk.sh out
XR_HORIZON_CHUNK_PROBE=1 ./build-frame.sh out
cargo +1.95.0 test --locked --features horizon-chunk-probe
```

Update **Horizon XR World** with version 4. Controls and arena are the same:
this build's visible difference is that blocks placed or removed remain after
closing and reopening the application. Changes made in the older in-memory
build cannot be recovered. Try placing one block, closing the app from the
Quest menu, and reopening it to see the same block.

The arena now uses `horizon-core` block/chunk addressing,
`horizon-world` paletted sections and its real Anvil/NBT region codec.
The bounded arena contains four signed-coordinate chunk columns. Each
accepted edit queues the changed column for background saving; orderly
shutdown drains the writer. On Android saves live in private app storage;
on Linux in `${XDG_DATA_HOME:-$HOME/.local/share}/horizon-xr-world/region`.
An exclusive session lock prevents concurrent writes. Invalid chunks are
not overwritten by a fallback world.

The four columns are kept resident and rendered with the XR arena mesher
and Horizon terrain shader; no general Java save import, infinite chunks,
server, or full Horizon client loop is enabled yet.

### Quest startup recovery (0.4.1)

Install the newer APK over 0.4.0, using the same developer test key. The
Android build uses the system allocator; it no longer links mimalloc or
runs its initializer at library load. Desktop allocation behavior is unchanged.
The APK retains the same package ID and private save path.

A storage error no longer exits the app. An orange wireframe cube floating
near the start means **temporary arena, saves disabled**. The app does not
replace unreadable save files. If the cube appears, or the app still closes
at launch, report the symptom before removing the app or clearing its data.

### Quest save lock (0.4.2)

The headset confirmed that 0.4.1 started but entered temporary mode.
Rust 1.95's standard file locking API returns `Unsupported` on Android.
This build uses rustix's native nonblocking exclusive `flock` on both
platforms. The same lock file, arena format and private directory are kept.

Test by placing or removing a block, fully closing **Horizon XR World**,
and reopening it. No orange cubes should appear. If the temporary mode
still appears, report how many orange wireframe cubes you see: one means
the private path is missing; two indicate the save writer could not start;
three indicate existing region data could not be read. All three are
non-writing modes and leave existing files intact.

## XR-03c: shared model baking and per-column mesh cache (0.5.0)

```bash
XR_HORIZON_MESH_PROBE=1 ./android/build-apk.sh out
XR_HORIZON_MESH_PROBE=1 ./build-frame.sh out
cargo +1.95.0 test --locked --features horizon-mesh-probe
```

This update uses Horizon's asset baker for the opaque box faces and the
same typed 24-byte terrain vertex that the desktop meshing code uses.
The arena builds and caches geometry separately for each of its four
resident chunk columns. Editing a boundary block invalidates both sides
of that boundary. The combined GPU upload is still a single buffer;
the cache does not introduce streaming or a new world.

The arena, controls and saved blocks remain the same. Install version 7
as an update to **Horizon XR World**, using the same developer test
certificate. Check the existing save, and place or break blocks near the
center where the two sides meet: no block faces should disappear.

The desktop world mesher's complete block registry, mod/material/model
lookups, ambient lighting and dynamic delivery loop are not running in
this build. The next integration needs to connect those systems.

## XR-03d: read-only Anvil terrain preview (0.6.0)

The default launch still loads the editable arena and the existing private save.
An optional preview reads a bounded 13 × 17 × 6-block patch from a **copy** of
the Overworld's Anvil region files using Horizon's NBT/region and section
decoders. Use a world saved with this Horizon checkout's current data version;
old worlds are not migrated. Close the source game before copying its files.

In the preview directory put the required `region/r.X.Z.mca` files and a
plain-text `origin.txt` containing three integers `X Y Z`. Choose Y as the
floor's block coordinate, not the player's eye position. The patch looks
toward negative Z. The origin must have blocks beneath the player and three
blocks of clearance. The player can look, move with both sticks and aim,
but cannot place or break blocks in this mode. Walking off the loaded floor
is prevented. The current materials support grass, dirt/coarse dirt,
stone/cobblestone/bedrock and air; other blocks in the crop, missing chunks,
private XR arena regions and external chunk payloads are rejected. The arena
reopens normally if no origin marker is found. A magenta cube and an
`HorizonXR` log entry indicate a rejected preview; neither save is overwritten.

On Linux, set an explicit preview directory. Validate the same reader without
an OpenXR runtime via:

```bash
HORIZON_XR_PREVIEW=/path/to/preview ./horizon-xr-mesh-arm64 --check-preview
HORIZON_XR_PREVIEW=/path/to/preview ./horizon-xr-mesh-arm64
```

On Quest/PICO the app looks for `horizon-xr-preview` in its app-specific
external data directory. With a developer ADB connection, place a sample
there, restart Horizon XR World, and verify that the patterned floor and
stone wall appear. These steps do not need a Minecraft installation:

```bash
python3 packaging/xr-probe/make-preview-sample.py /tmp/horizon-xr-preview
base=/sdcard/Android/data/fr.nicovers06.horizonxrrenderprobe/files
adb shell mkdir -p "$base/horizon-xr-preview"
adb push /tmp/horizon-xr-preview/. "$base/horizon-xr-preview/"
```

To switch back, close the app and rename `origin.txt` to `origin.disabled`
in that external directory. Your arena save remains in internal app storage.
This milestone does not load a full world, gameplay, entities, mods, fluids,
arbitrary block models, or Java game assets.

### 0.6.1: Explore the sample from the headset, without a computer

Update **Horizon XR World** in place with version code 9. On Quest Touch
controllers, press **B on the right controller** to switch between your
arena and the bundled sample. Press **B** again to return. Your arena and
its save writer remain loaded; the sample has no writer. It is the same
original terrain as the standalone fixture above, decoded in memory with
Horizon, so no file copy, developer bridge, or Minecraft assets are needed.
The view starts at the entrance each time you switch. The button uses the
standard OpenXR path for Touch/PICO 4, with original bindings preserved if
that path is unavailable. Physical verification is separate on each device.

### 0.7.0: Horizon's block registry and oriented logs

Press **B on the right controller** to see a wooden frame alongside the
stone wall. Look at the log ends: their ring faces follow the vertical posts
and the two horizontal beam directions. Press **B** again to return to the
unchanged editable arena. Version code 10 installs over the earlier APK.

The preview now decodes each relevant palette/section with Horizon's
`BlockRegistry` and `BlockSection`. The built-in subset adds oak logs with
all three valid axes, correctly defaults omitted axis to Y, and rejects
invalid states. The renderer uses original diagnostic bark and ring tiles;
it does not load Minecraft assets. A desktop world's palette entries for
the sampled sections must all be in this small registry. The original arena
save, gameplay and preview-file entry points are unchanged. This is not the
full desktop registry, server loop or dynamic chunk renderer.

### 0.8.0: Walk on slabs and stairs

Install version code 11 over Horizon XR World. Press **B** on the right
controller. Walk straight along the stone path using the left stick:
climb the low slabs, ascend a two-step stair to the platform, then descend
toward the wall. The wall stops movement. Approach slowly for the first
headset test; press **B** again to return to the original arena.

The stone slab and straight bottom stair states are decoded by Horizon's
block registry. Exposed model faces are baked by Horizon; the XR probe
uses the same half-block occupancy for drawing, pointing and thumbstick
collision. On a step the camera rises or lowers gradually. This fixture
does not simulate falling, jumping, crouching or real-world room-scale
collisions. Only dry bottom/top/double slabs and dry straight lower stairs
are supported in the small preview catalog. The packaged demo is
read-only and needs no ADB, separate import, or game assets.

### 0.9.0: Explore beyond the starting courtyard

Install version code 12 over Horizon XR World. Press **B** on the right
controller, then walk through the opening on the **right side of the
stone wall**. Follow the center path past several pairs of stone and
wooden pillars. Turn around and retrace the same path. Press **B** to
return to the original arena.

The bundled trail contains seven bounded chunk rows. The start shows two
rows; a background worker decodes neighboring rows from original chunk
records as you move. At most three rows are active at once. Whole windows
swap between frames, and the previous terrain remains if decoding fails.
Returning to the arena or recentering preserves the private save. This
proves local read-only streaming, not an infinite world, multiplayer, or
disk streaming of an arbitrary Java save.

### 0.9.1: Keep the block outline aligned after walking

On Quest 3, the 0.9.0 sample's yellow selection outline could shift away
from the selected block as the player moved from the start. The shared
Horizon line shader expects eye-relative positions for its depth bias.
XR now submits the outline in that coordinate system independently for
each eye; the aim ray, terrain positions, and save data are unchanged.

Install version code 13 in place. Press **B**, pass through the opening
to the right of the wall, and aim at a pillar beyond the courtyard.
The outline should keep following a full block's edges as you move.

### Stream a copied Anvil preview from disk

The optional fourth integer in `origin.txt` selects 2 to 64 rows of
16 blocks each, including the row at local Z=0. For example, `0 64 0 7`
loads a bounded strip from local Z=-96 to +3. The first two rows must
contain a valid starting area; the remaining rows are read by a worker
as the player approaches. The last intact window stays available if a
later chunk is missing or invalid. Three-value markers still use the
original short preview.

Use `make-preview-sample.py --stream DIRECTORY` for an original Anvil
fixture covering all seven rows, and `--check-preview` to validate all
declared rows without an OpenXR runtime. The limited block catalog still
applies. Files remain read-only, and the bundled B-button demo and private
arena saves are unchanged. Importing user files directly on the headset
without a computer is a separate step, not included here.

### 0.10.0: Open a preview ZIP on the headset

Install version code 14 as an update to **Horizon XR World**, using the
same test signer. Close Horizon before opening the ZIP from the headset's
Files/Downloads app. Use **Open with** or **Share → Horizon XR World** with
the ZIP itself, not the extracted folder. The app receives a temporary
Android read grant; it does not ask for storage permissions. Availability
of these actions depends on the headset's file app and is not proven by a
successful APK build.

Test using the ZIP generated by `make-preview-sample.py --import-zip PATH`.
A wide stone arch directly ahead distinguishes the imported world from the
built-in B-button demo. Walk through it and past the wall to see a later
row. Exit and launch from the app library normally to return to the saved
arena. Keep the existing app installed; no PC, ADB, or uninstall is needed.

This preview is session-only. The ZIP must contain a root
`horizon-preview.txt` marker with `horizon-anvil-preview-v1` and a newline,
an `origin.txt` marker, and the required `region/r.X.Z.mca` files.
The Android handoff validates all declared rows before entering XR,
uses a disposable app-private cache (removed on normal exit), and does
not modify the source or the arena. A rejected import leaves the arena
available with the existing magenta preview diagnostic. This is not a
general-purpose Minecraft world import or an in-app folder browser.

### 0.11.0: Explore an imported map in two directions

A five-integer marker such as `0 64 0 5 5` describes a rectangular
preview instead of a narrow strip: the last two values give the width
and depth in 16-block tiles, each odd and between 3 and 9. A preview keeps
up to nine neighboring tiles visible and prefetches on both horizontal
axes. It swaps complete windows only, preserves the last usable window on
a read error, and remeshes the changed edges. Three- and four-integer
markers and the built-in B-button trail remain supported unchanged.

For the headset test, update to version code 15 in place and use the
`--grid-zip` fixture through the same file-manager menu as 0.10.0.
Turn right at the start and walk across the open ground toward the stone
arch that appears past the old side boundary. Walk through it and turn
back, then quit and reopen normally to check the original arena. The
imported preview is still read-only and uses the small supported block
catalog; it is not a full playable Java world.

### 0.12.0: Resolve the first terrain models from assets

Grass and all three oak log axes now use the same JSON model inheritance,
blockstate binding and model baker as the Horizon client. These bundled
JSON resources and textures are original preview assets. When a slab or
stair covers only part of a log face, the visible portion keeps the UVs
and texture orientation of the full face.

Update in place to version code 16 and press **B** in the arena. Observe
that the bark grain follows the horizontal beams and the vertical posts,
and that the exposed ends still show rings. This change does not add
arbitrary resource-pack support or modify saves or imported worlds.

### 0.13.0: Android phone play in the same APK

The mesh APK no longer requires a head-tracking feature for installation.
A device reporting Android VR head tracking or VR headset UI mode keeps
the OpenXR entry point, with no phone controls over it. Other Android
devices use a monoscopic Vulkan NativeActivity surface. The phone needs
Android 10+, ARM64 and Vulkan 1.1. This is the same playable preview,
not the full desktop game.

| Action | VR | Android phone (landscape) |
| --- | --- | --- |
| Walk / strafe | Left thumbstick | Left on-screen stick |
| Turn / aim | Right thumbstick snap + head and controller tracking | Right on-screen stick and middle reticle |
| Place / break | Left / right trigger | Plus / minus |
| Arena ↔ read-only sample | B | Mountain button |
| Recenter | OpenXR recenter | House button |

On the phone, hold the left stick, aim with the right, lift only the
right thumb and tap minus or plus with it while still moving. Each press
does one edit, using the same reach, collision and read-only rules as VR.
Home/resume and input cancellation clear both on-screen sticks. Install
in place with version code 17; the app package and arena save are unchanged.

### 0.13.1: Fix phone startup

Provide the Android display handle as well as the native window handle.
wgpu otherwise rejects the phone surface before reaching the Android Vulkan
backend. Install version code 18 over 0.13.0; the OpenXR path is unchanged.

### 0.14.0: Explore below the spawn level

A rectangular preview can append minimum and maximum local Y to its
five-number marker. For example, `0 64 0 5 5 -9 20` loads a 30-layer
band (maximum 32) spanning both below the spawn floor and above the old
ceiling. Other markers are unchanged. Terrain beyond the band is not
loaded; unsupported blocks and overly complex tiles are rejected by
preview validation. The world stays read-only and the arena is unchanged.

Generate a valley with `make-preview-sample.py --relief-zip PATH`.
Open the unextracted ZIP with Horizon, then walk straight down the
terraces, pass through the tall stone arch and return to spawn. Use the
left stick on Android phones and the left controller stick on Android
VR / Linux ARM64 VR. Real phone and headset tests are separate from CI.

Keep shared gameplay compatible with Android touch phones, Meta Quest 3
and PICO 4 (native Android OpenXR), and Steam Frame (native Linux ARM64
OpenXR). A successful build or a pass on one device does not validate
the other devices.

### 0.14.1: Verify sideways streaming without importing a ZIP

The built-in terrain now streams a five-tile-wide grid while keeping its
original trail. On the phone tap the mountain icon (on a headset press B).
From spawn move the left stick directly right or left without touching the
look stick. The stone arches are on the right, and the wooden ones are on
the left. A second arch lies beyond the first on each side.

Android also accepts a shared content URI provided via ClipData. An import
now reports whether the read-only map opened or the app returned to the
arena. Android still enforces read permissions, and archive validation is
unchanged. Old deliberately narrow imports remain narrow.

### 0.14.2: Floating phone joysticks

On Android phones, a drag can start anywhere in either half of the play
area. The stick appears at the first contact only once you drag past the
touch threshold, and disappears when you release. Start on the left to
walk or strafe, and on the right to look. Both work together, and a finger
keeps its role even if it crosses the middle. The + and − buttons retain
place and break, and physical VR controllers are unchanged.

### 0.15.0: Beyond the sample boundaries

The built-in mountain/B scene keeps its original trail, arches and start.
Beyond its former edges, the worker creates deterministic terrain tiles
with gentle changes in height. Retracing a route recreates the same tiles;
at most nine are visible at once. There is still a distant coordinate
limit, and the world is a read-only preview.

In the built-in scene, push the left stick directly right from spawn,
walk through both stone arches and continue onto the new grass. Turn back
or use the home button to reset. No ZIP is needed. Imported maps remain
finite and are never extrapolated; the saved arena is unchanged.

### 0.15.1: Edit buttons at the bottom

On Android phones, + (place) and − (break) now sit together at the
bottom-right, with room below their touch targets. Mountain, home and
floating joysticks are unchanged. Physical VR bindings are unchanged.

### 0.16.0: Edit the generated world during a session

Enter the built-in mountain/B scene to place and break blocks using the
same controls as in the arena. Edits remain when tiles stream out or
when switching back from the arena, but are not yet saved across app
restarts. The feet and base floor are protected. Imported maps stay
read-only and the arena keeps its separate existing save.

To test on a phone, open Mountain, aim at the ground several blocks
ahead and tap **+**, then aim at the new block and tap **−**. On a
headset use the left and right triggers as in the arena.

### 0.16.1: A visible block selection on Android phones

The phone now draws the same depth-tested, eye-relative selection outline as
OpenXR. It follows the ray used by the break/place buttons and updates after an
edit; aiming at empty space removes the outline. Slabs show their own height;
stairs show the selected voxel. Saves and input mapping are unchanged.

### 0.17.0: Generated-world edits survive restarting the app

The Mountain / B demo keeps its own private, bounded snapshot of block edits
next to (not within) the arena's Anvil region directory. Accepted edits are
committed atomically before appearing. A corrupt or locked snapshot is not
replaced: the demo opens read-only (Android phone toast, XR orange marker).
Arena saves and read-only imported ZIPs are unaffected. Saves stay on-device.

### 0.18.0: Choose the block to place

Tap one of the three slots (stone, dirt, grass) at bottom left on Android,
then aim and use + as before. In VR, A on the right controller cycles the
same three blocks; the right hand marker shows the selected color. B and the
triggers retain their original roles. Both the arena and generated demo
support the same materials; imported maps remain read-only. Old stone and
air edits are loaded without moving them. The generator is unchanged.

### 0.19.0: Creative inventory interaction preview

The phone opens a centered creative item picker from the top grid button.
It shares the desktop coordinates (5 rows of 9, then a 9-slot hotbar).
Tap a catalogue block and then a hotbar slot, or drag to the slot. Close
the panel and tap the wanted hotbar slot to equip it. The world does not
receive edit inputs while the panel is open.

In VR press left **X**, look at the panel attached behind the left grip,
aim with the right controller and click with the right trigger. The ray
highlights the slot and is never used to mine while the panel is open.
Press X again or click the close button. Actual arm tracking is derived
from the left controller, not an elbow/body tracking extension. Existing
right A cycling, B scene switch and trigger mappings remain outside the UI.
The pointer/input separation references [QuestCraft's controls](https://github.com/QuestCraftPlusPlus/QuestCraft#controls)
and [Vivecraft's main-hand GUI pointer](https://www.vivecraft.org/how-to-play/#other-vr-features).
The left-arm panel is Horizon's adaptation, not QuestCraft's default menu.

This preview supports the demo's three creative blocks. It does not yet
port the PC's full catalogue, resource visuals, search, tabs, or survival
stack, equipment and crafting screens. Do not treat it as full PC parity.

### 0.20.0: Creative tabs and search on the demo

The item picker uses desktop tab, search field and player-storage coordinates.
**Blocs** lists the demo items. **Rech** filters by French or English name
or item identifier. Tap/click the search field to type on the shared in-panel
keyboard, then use **>** to hide it. **Sac** opens three storage rows and the
hotbar, with click/drag transfer and an explicit discard slot.

Touch and the right-hand VR ray share the same selection and hit regions.
The demo still has three blocks; the full desktop resource catalogue, item
stacks, crafting, desktop skin and persistent player inventory are not
included. No existing world save is migrated or changed.

### 0.21.0: Keep the creative kit between sessions

The nine hotbar slots, 27 storage cells and selected position are saved
automatically on-device. Dropping an item onto a slot commits it before
the screen updates. If the process closes while an item picked from your
own kit is on the cursor, it returns to its reserved slot; a catalogue
copy that was never deposited is not saved. A locked or corrupt kit is
not overwritten. Arena terrain, generated-world edits and imported maps
keep their existing storage paths and formats.

### 0.22.0: Oak logs and planks

The creative catalogue adds oak logs and oak planks, searchable in French
(`buche`, `planche`, `chene`) or English. Logs follow the clicked face:
vertical against a top or bottom, horizontal against a side. The palette uses
canonical oak log states and the oak planks block without bundling game assets.
Both editable scenes save the wood; the inventory and terrain readers still
accept older save versions. The existing generator and input are unchanged.

### 0.22.1: Read log placement direction before placing

When holding an oak log, the aimed cube face is outlined in gold for
vertical or blue for horizontal placement. The phone also labels the
predicted axis at the reticle. Both feedback and placement use the same
clicked face. Cut ends have brighter wood and more distinct rings. The
block state and save formats are unchanged.

### 0.23.0: First personal crafting recipe

Open **Sac** and put an oak log into any cell in the 2×2 crafting grid.
Take the result, four oak planks, with a tap or the right-hand VR ray and
put them in your inventory. Taking the result consumes one log; extra
or incorrect ingredients disable the preview. The grid and result share
the desktop personal-inventory coordinates, and output stacks can merge.
Old single-item kits load as one per slot. The craft and storage contents
are written as one private snapshot so a restart cannot duplicate a result.
This is one built-in recipe in the creative demo, not the full recipe pack.

### 0.24.0: Craft, place and use a crafting table

In **Sac**, pick up four oak planks and tap each cell of the personal 2×2
grid to deposit one per tap. Take the crafting table from the result slot
and put it in the hotbar. Place the table, aim at it and open the inventory
button (labelled **Établi** on phones) or press left **X** in VR. That opens
a 3×3 table grid; aiming elsewhere still opens the ordinary inventory.

The test build has two recipes: log to planks, and a 2×2 square of planks to
table. Both work in the table when valid. Contents of the demo's shared
table grid are carried between stations and saved without modifying old
kit or world data. Full recipes and per-station world containers are out
of scope for this build.

### 0.25.0: Oak slabs

At the table, put three oak planks in a single horizontal row to craft six
oak slabs ([vanilla recipe reference](https://www.minecraft.net/en-us/article/slab)).
Collect the result, move it to the hotbar and place it like other blocks.
Aim at a top face to place a lower slab, or at an underside to place an
upper slab. Side placement uses the lower half in this prototype; combining
two slabs in the same cell is not yet implemented. Inventory and terrain
keep their existing saves. The probe still uses the creative placement
rules and does not decrement the hotbar when placing blocks.

### 0.25.1: Diagnose a headset stuck on the launch screen

Android resumes the native activity before opening OpenXR. After creating the
session and eye resources, the probe allows up to 30 seconds for its first
stereo submission while the runtime returns control to the frame loop.
If it fails, it reports XR00 (Android resume), XR01 (session readiness),
XR02 (compositor visibility), XR03 (tracking/first frame), or XR04 (other
OpenXR error), and closes the Android activity. The timeout does not
interrupt a driver call that never returns. An already-running session
can still pause and resume without triggering the startup timeout.

This change leaves the Android phone path and save formats unchanged.

### 0.25.2: Startup diagnostics without ADB

For the Android mesh debug APK, build with `XR_STARTUP_DIAGNOSTICS=1` to
create a local `Horizon-XR-demarrage-*.txt` report in Downloads. The first
line records the current step *before* entering native OpenXR/Vulkan calls,
and the remaining lines list the first visit to each step. Recording stops
after the first stereo frame is submitted, or immediately after selecting the
flat renderer. The file contains no world data and is not transmitted.
If the file is absent, native entry or Downloads publication may not have
happened. The normal APK does not create reports.

### 0.25.3: Preserve immersive startup on Quest and PICO

A Quest 3 startup report showed the phone renderer being selected before
OpenXR. Android's generic head-tracking feature and UI-mode queries alone
do not identify every headset at native startup. Recognize Quest and PICO
hardware from Android build identity as well, using the headset OEM names
also found in [ALVR's device detection](https://github.com/alvr-org/ALVR/blob/master/alvr/system_info/src/lib.rs).
Normal Android phones still take the touch path. The app ID, manifest launch
mode, save formats, and Linux OpenXR startup are unchanged.

### 0.25.4: Select hotbar slots directly in VR

The full inventory and the quick hotbar sit farther back and inward along
the left forearm, positioned from the tracked grip and headset. Raise that
arm with the inventory closed. Aim the right controller at
a slot in the compact hotbar and press the right trigger to equip it. The
selected slot is outlined; the panel consumes the trigger instead of mining
through it. Left X still opens the full inventory to fill the hotbar, and
right A still cycles occupied slots. Phone controls and saves are unchanged.

### 0.25.5: Craft stone slabs

At a placed crafting table, put three ordinary stone blocks in one horizontal
row to craft six stone slabs. Keep the other six slots empty and move the
result to the hotbar. Stone slabs use the same upper/lower placement controls
as oak slabs. Existing worlds and inventories still load; inventories or demo
worlds containing newly crafted stone slabs require this version or later.

### 0.26.0: Combine matching slabs

Equip a slab of the same material and aim at the flat face facing the empty
half of an existing slab: the top of a lower slab or the underside of an
upper slab. Place to fill that cell. Aiming at the side still places a slab
beside it. Oak and stone cannot merge with each other. The full-height slab
keeps its material on reload in both editable worlds.

### 0.27.0: Pause the standalone world

Press left **Y** with a Touch or PICO controller profile, or tap the pause
icon at the top right on an Android phone. While paused, you cannot walk,
edit blocks or switch worlds; headset tracking remains active. Press **Y**
again in VR, or touch the pause card on the phone to resume. The game keeps
its current position and inventory. Steam Frame uses runtime remapping
for the Touch binding until its native controls are added.

### 0.28.0: Local frame pacing in the pause card

Walk for around ten seconds in the same scene, then pause. Both Android
touch and OpenXR show the app's submission rate in FPS and the 95th
percentile interval between consecutive submissions in milliseconds. The
window is the last 480 intervals (at least 30 before showing numbers).
It excludes paused and background time and resets on scene change or resume.
It measures application pacing, not panel refresh, GPU time or compositor
reprojection. No record is stored or sent, and no PC or ADB is needed.

### Native Steam Frame actions (Linux ARM64 only)

When the [Steam Frame OpenXR extension](https://partner.steamgames.com/doc/steamhardware/steamframe/input)
is advertised, the standalone Linux build suggests native bindings.
Left D-pad down opens the inventory or targeted workbench, and left View
pauses or resumes. Right A cycles the hotbar, B switches terrain, both
thumbsticks retain locomotion/turning, and the triggers retain placement
and breaking. The pause card consults the active left-hand profile, not the
headset model. Other runtimes retain their previous compatibility bindings.
No Android control or save change. A device smoke test is still required.

Use the dedicated `horizon-steam-frame-test` CI artifact for a device handoff.
It contains the executable, the exact source revision, checksums and a
[French smoke-test guide](steam-frame-test.md). It is not a store release.

### 0.29.0: Play in an editable Anvil copy

This headless milestone prepares an explicitly editable copy of an existing
supported preview ZIP. It does not write into the ZIP or into a regular
preview. The phone and OpenXR frontends use the same scene edit path.

On Android, import the opt-in test archive with Android Open with / Share.
Create one with `make-preview-sample.py --editable-grid-zip OUTPUT.zip`:
`horizon-preview.txt` uses `horizon-anvil-editable-v1` with a newline.
The app creates one private copy without replacing any existing copy, and
reopens it from the launcher. Ordinary preview ZIPs keep the v1 read-only
marker and never write. On Linux ARM64 set `HORIZON_XR_EDITABLE_COPY` to an
explicitly prepared copy, not the underlying `world` directory. See
[CONTROLS.md](../../CONTROLS.md#jouer-dans-une-copie-anvil-éditable).

```sh
cargo build --locked --features horizon-mesh-probe
./test-anvil-copy.sh target/debug/horizon-xr-probe
```

The test aims and places stone through the game scene, checks the live mesh
and ray selection, then reopens it in another process to break the same block.
A final disk read verifies the removal.
It also checks the untouched original hashes, spawn protection and refusal
to overwrite an existing destination.

`--copy-preview-world INPUT.zip NEW_DIRECTORY` creates the explicit copy;
`--edit-copy-block COPY_DIRECTORY LOCAL_X LOCAL_Y LOCAL_Z stone|air` performs
the storage-only edit. `--read-copy-block COPY_DIRECTORY LOCAL_X LOCAL_Y LOCAL_Z`
checks a local coordinate. The scope is a bounded current-version preview and
stored block-state sections, not a full Java save. The writer preserves other
NBT, but this storage probe does not run ticks, derived simulation updates,
lighting or heightmap maintenance. Do not copy its regions back into a
production save.

### Shared desktop solo input bridge (developer check)

Desktop solo joins the real IntegratedServer through a local
`horizon_protocol::connection::Pipe`. The bridge below starts at the **Play**
boundary, after login and configuration would have finished. It sends a
right-click or a START_DESTROY_BLOCK request using the same Build/Break
packet constructors as the desktop client, with the XR ray's **clicked** cell,
face and exact within-block cursor, not the predicted placement cell.

```sh
cargo run --locked --features horizon-solo-wire -- --check-solo-wire
```

The wire check decodes requests at a receiving endpoint and separately
drives one renderer section with framed, synthetic server updates. Different
registry IDs, negative sections, acknowledgement without terrain change,
unknown states, and a forgotten chunk are covered. This is not a real world
server: it does not claim that a real server has accepted the XR request.
The developer feature is not included in the playable APK.

### Actual solo-server persistence oracle (Linux)

With your private prepared 26.3 resources and built `horizon-client` and
`horizon-ctl` binaries, run from the repository root:

```sh
python3 tools/native_solo_copy_e2e.py --resources /path/to/prepared/26.3 --bin-dir target/fast
```

This separate host harness starts the desktop solo game headless, generates a
fixture, and copies it into an isolated game directory. It aims and clicks
normally in the copy, asks the integrated server to confirm the new block,
requires a clean quit and released save lock, reopens and checks the same
state again, and checks the original save digest. It does not exercise XR
hardware or attach the XR transport to the game. With no prepared resources,
the live harness fails preflight rather than passing or silently skipping.
CI checks its offline lock/hash helpers but cannot run the live oracle
without private game data. For preparation, see
[Horizon native client](../../docs/native-client.md#run-from-a-checkout).

### ARM64 check of the existing gameplay crate

Run these from the repository root, not from the standalone XR Cargo
workspace. Install the two Rust targets for the workspace's toolchain
(Rust 1.97.0 for the current root lockfile). Use the Android NDK ARM64
compiler for the first check and an ARM64 GNU compiler/sysroot (Zig with
the 2.31 glibc baseline is supported by the XR build) for the second.

```sh
cargo +1.97.0 check --locked --no-default-features -p horizon-gameplay --target aarch64-linux-android
cargo +1.97.0 check --locked --no-default-features -p horizon-gameplay --target aarch64-unknown-linux-gnu
```

The check uses the real gameplay crate with no launcher. It does **not**
start or package an integrated server. That crate still pulls
`horizon-client-lib` and some renderer/windowing dependencies. On Android,
the reusable client library must select the same Winit native activity
backend as the desktop game's Android build configuration, even when
`horizon-client` is absent from the dependency graph.

The native client's solo bootstrap now resolves a single save path before
starting its worker. The world loader and mod-side server configs use that
same path; the desktop uses it for the local resource pack and icon. The
worker returns the game-controlled local `Pipe` and the existing stop/save
handle without starting or connecting a desktop window itself. The XR host
still needs its own resource startup and session wiring; this refactor does
not add an embedded server to the APK.

For the future embedded host, the actual engine now exposes a read-only
`horizon_client::solo_paths::SoloPaths::existing` preflight. Pass the
absolute path to the host's private data directory, a single save folder
already staged under its `saves` directory, and the absolute path to the
user's prepared game resources. It rejects mismatched game versions and
overlapping writable/resource directories before initialization. It does
not open the world, validate every resource, or replace the session lock.
The game registration phase and native data hooks remain the same for the
desktop entry. Resource overlays can take a caller-supplied cache and jar
directory instead of relying on the process directory.

### Offline first-start payload (developer build only)

For packaging verification, set `XR_HORIZON_LIVE_SOLO=1` and
`XR_HORIZON_FIRST_RUN_PAYLOAD=1` in the existing Android build command.
Use the same debug keystore and pass the independently verified Android ARM64
OpenJDK 25 image as `XR_REVIEWED_ANDROID_JVM` and the checked original Horizon
exporter release as `XR_VERIFIED_EXPORTER_RELEASE`. See
[the Android JDK verification notes](../../tools/android-jdk-smoke/README.md).

The builder stages and validates both inputs before signing
`horizon-xr-solo-payload-dev.apk`. Native libraries are installed by Android;
the `assets/first-run/` files do not contain Minecraft jars or game resources.
This APK is a packaging checkpoint: it does not yet prepare resources from
the app UI or sign in, and it still needs a prepared resource bundle to play.
Do not install it over an active test copy just to verify packaging.
