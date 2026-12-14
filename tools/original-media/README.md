# Horizon Relief: original media preview

Generate a 26.3 resource-pack ZIP from source, even without any local Minecraft files:

```sh
python3 tools/original-media/build.py horizon-relief-preview.zip
```

Requires Python 3 and FFmpeg with libvorbis. The generator does not read any
Minecraft files or make network requests. RGB and alpha are drawn at 16×16
using independent palettes and patterns; footsteps, placement and breaking
use synthesized percussion and filtered noise. This lot covers 117 block textures (terrain, ores, timber, foliage, flowers and masonry)
and 42 item sprites (tools, ingots and common minerals), plus 45 sounds for stone, gravel/earth, grass, sand and wood. The Solo client
uses the same generated textures by default, below the player’s chosen
resource packs. Uncovered surfaces still use the base pack during development;
this is not yet a full replacement.
No maps, source-game images, samples, music or branding are packaged.

To try the overlay in the **desktop** Horizon client, put the ZIP in
`resourcepacks/` and enable it under Resource Packs. This is a partial overlay:
it does not supply registries, models, world-generation data or game code,
and it is not the Android/VR APK. The ZIP is not installed directly on mobile; use the playtest build below.
A distinct playable baseline will need those other inputs or original substitutes.

## Android phone and VR playtest

Build with `XR_HORIZON_RELIEF=1 XR_HORIZON_MESH_PROBE=1
packaging/xr-probe/android/build-apk.sh` (plus the SDK, NDK and signing
configuration from the Android build instructions). This produces
`horizon-relief-android-debug.apk` with its own package identifier, so it
installs next to earlier Horizon builds and uses a separate save.

The phone and OpenXR render paths share the seven generated atlas layers
(grass top/side, dirt, stone, oak bark/end/planks). Android SoundPool plays the
original sounds on accepted edits and actual horizontal movement, not when a
trigger misses or the player pushes against a wall. Unsupported materials use
the stone sound; the full sound pack remains available in the overlay ZIP.
This APK uses the existing creative-world playtest. It does not contain
Mojang media/data or replace the separate Horizon Solo port.

## Measure what still uses base textures

Run this against a locally prepared 26.3 resources folder:

```sh
python3 tools/original-media/relief_coverage.py /path/to/prepared-resources
python3 tools/original-media/relief_coverage.py /path/to/prepared-resources --require-complete
```

The report only reads file names. It lists unmatched texture keys by family;
the strict command fails while a base PNG remains uncovered. This is a coverage
check, not a check of animation metadata, sounds, artwork quality, game parity,
or real-device behavior. Keep the report local unless you mean to share it.
