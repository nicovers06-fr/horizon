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
and it is not the Android/VR APK. The mobile renderer doesn't yet consume it.
A distinct playable baseline will need those other inputs or original substitutes.
