# Horizon Relief: original media preview

Generate a 26.3 resource-pack ZIP from source, even without any local Minecraft files:

```sh
python3 tools/original-media/build.py horizon-relief-preview.zip
```

Requires Python 3 and FFmpeg with libvorbis. The generator does not read any
Minecraft files or make network requests. RGB and alpha are drawn at 16×16
using independent palettes and patterns; footsteps, placement and breaking
use synthesized percussion and filtered noise. The first lot covers 10
block textures and 45 sounds for stone, gravel/earth, grass, sand and wood.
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
