# Horizon XR-00 : baseline du portage

Base du moteur : `a99099ff48af8feab1c2874e22af95aa4fbce558`. Plan :
[portage VR](native-vr-port-plan.md). Prototype isolé :
[Horizon XR Probe](../packaging/xr-probe/README.md).

- Build de référence : `RUSTFLAGS='' cargo +1.97.0 check --locked -p horizon-game --no-default-features`.
  Le manifeste de l’amont annonce Rust 1.95, mais le lock de cette révision
  demande au moins 1.97 pour Wasmtime/Cranelift. Ne pas modifier le lock du
  jeu pour contourner ce décalage. Le probe a son propre lock et Rust 1.95.
- Android : le code d’entrées Android et le feature winit `android-native-activity`
  sont de bonnes références pour l’hôte mobile. Le probe n’embarque pas le
  launcher ni le runtime des mods. Le graphe du jeu complet devra distinguer
  les fonctionnalités audio/contrôleurs, les dépendances fenêtre et le runtime
  transitoire des mods. Le retrait des features par défaut ne suffit pas à
  éliminer Wasmtime du build de référence.
- Steam Frame : l’ABI Rust ne suffit pas ; cibler le runtime
  [Steam Linux Runtime 3.0 ARM64 (Sniper)](https://partner.steamgames.com/doc/steamhardware/steamframe/loadgames)
  et inspecter les dépendances ELF avant le premier essai. Tester le chemin
  natif, pas le streaming ni la compatibilité Android de Steam Frame.
- Matériel : aucune validation de Quest 3, PICO 4 ou Steam Frame ne se déduit
  de la CI. XR-01 reste ouvert jusqu’au retour physique. Le
  [canal privé Meta](https://developers.meta.com/vr/resources/publish-release-channels-add-users/)
  est une piste pour installer depuis le téléphone sans PC, si le compte et
  le canal sont configurés. Il ne valide pas l’import des ressources Java.

**Après XR-01 :** vérifier l’interopérabilité Vulkan/wgpu 30.0.1 et le choix
de device sur le casque qui aura validé le probe, puis créer l’interface de
vues/cibles externes. Garder la boucle du jeu plat inchangée jusque-là.

## XR-02a checkpoint: shared graphics device and first Horizon shader

XR-01 passed on a physical Quest 3, as reported by Nicolas. This does not
validate the different XR-02a renderer.

XR-02a is a separately installable diagnostic. The same Horizon world-line
shader and wgpu/Naga/HAL versions are used on the Vulkan graphics queue chosen
by OpenXR. There is one offscreen wgpu target per eye; each image is copied on
the GPU to a matching acquired OpenXR color image, then restored to
`COLOR_ATTACHMENT_OPTIMAL` before release. Wgpu keeps ownership of its own
textures throughout. The first experiment requires a Vulkan 1.3 instance
loader: with a 1.1 app version, a Vulkan 1.4 software adapter caused the
existing HAL to select unsupported core semaphore calls and SPIR-V 1.6.
A 1.3 application version matches Horizon's native HAL setup. The original
probe still targets 1.1.

Lavapipe plus Khronos validation layers exercises the real shader, stereo
separation, vertical orientation and native copy into simulated swapchain
images on the imported queue. It is not OpenXR runtime validation. Quest 3,
PICO 4 and Steam Frame still need physical testing of this diagnostic, and
on-device performance measurements remain out of scope here.

Next after the interop check: accept offscreen per-eye state in Horizon's
actual scene renderer, keep common world preparation and eye-specific
projection/culling apart, then connect a small asset-free terrain fixture.
Only after that, connect the playable local world.

## XR-02b checkpoint: first visible terrain

Nicolas confirmed XR-02a on his Quest 3, including stereo, both hand markers,
and return from the system menu. XR-02b replaces the identical-looking cube
with a visible original voxel island and leaves the hand markers active. It
runs the game's `vs_terrain_opaque` / `fs_opaque` stages with the desktop
24-byte terrain vertex ABI, a small exterior-face fixture, shared textures
and geometry, and independent reversed-depth textures for the two eyes.
It still does not start the full client, world simulation or desktop window.

The Vulkan software test exercises both eyes, checks visible terrain and
stereo parallax, and runs the image transfer under Khronos validation.
Physical acceptance of XR-02b is separate. Next: connect the real chunk
mesher and a local world/game loop, then test locomotion and basic interaction.

## XR-03a checkpoint: local world playtest

Nicolas confirmed XR-02b's first visible terrain stable on physical Quest 3.
XR-03a adds an original bounded in-memory world with stick locomotion, snap
turns, collision for virtual movement, controller targeting, and reversible
block edits (not persistent). Head and controllers share the same world
transform, while the OpenXR layer still submits runtime-local poses. The
terrain is still rendered through Horizon's real opaque terrain shader;
the terrain data, mesh generator and simulation are a small independent
fixture, not the Java world's terrain or the full Horizon game.

Next: validate controls on hardware, then connect a proper chunk loader and
gameplay state, with local saves and the asset preparation path tracked
separately.

## XR-03b checkpoint: real chunk storage and saves

Nicolas confirms XR-03a's controls on a physical Quest 3. XR-03b replaces
the arena's in-memory edit overlay with real Horizon block positions,
paletted sections, and durable Anvil region saves. The test only loads its
four known columns, not arbitrary desktop worlds. Each accepted edit
coalesces a chunk snapshot to a background writer, which uses the codec's
durable sync and drains on normal shutdown.

The game renderer bridge is unchanged; fixture meshing still uses the
terrain ABI and not Horizon's registry-driven chunk mesher. No general
world streaming or imports are claimed. Next: connect the engine's full
chunk/mesh and runtime paths rather than extrapolating from the fixed arena.

## Quest startup regression in 0.4.0

A user reported that XR-03b closed every time on Quest 3, with no error
visible. Comparing its library to the previously working XR-03a APK
showed a new mimalloc process initializer in the Android ELF's
`INIT_ARRAY`. It runs before `ANativeActivity_onCreate`. The 0.4.1
candidate removes this Android dependency and uses the platform
allocator; a physical retest is still needed to establish causality.

Storage errors now keep the arena running in temporary mode rather than
returning from the NativeActivity. A visible orange cube indicates that
saves are disabled; no unreadable region is replaced. Package identity
and the private save location do not change.

## Quest private save lock (0.4.2)

0.4.1 opens successfully on the user's Quest 3, but shows the temporary
arena marker. The Rust 1.95 Android implementation unconditionally returns
`Unsupported` from `File::try_lock`; Android is excluded from that
implementation's native flock target list. Thus even a new save with a
valid file path could not start its writer. Use rustix's native flock on
Android and Linux instead, keeping a nonblocking exclusive lock and not
changing any save locations or region bytes. Diagnostics distinguish
missing directory, writer initialization and region reading.

## XR-03c: Shared terrain geometry and chunk remeshing

With 0.4.2, Nicolas confirmed the save round trip on Quest 3. This build
shares Horizon's cuboid model baker and the desktop mesher's terrain
vertex type, without linking the desktop window or full client. It replaces
hand-authored face coordinates and ad-hoc vertex packing in the arena mesh.
The arena now caches each column's CPU geometry and invalidates touched
edge neighbors. Tests cover signed block addressing, exposed faces across
a chunk boundary, outward winding, save compatibility and stereo output.
The GPU buffer is still uploaded together; complete registry-driven meshing,
world loading/streaming and physical-device input/performance validation
are separate milestones.

## XR-03d: Optional preview from Anvil region files

The user confirmed XR-03c on Quest 3. XR-03d adds an opt-in, read-only
preview of a small patch from current-version Overworld Anvil files,
including negative-coordinate chunks and region boundaries. Horizon's
region reader and paletted-section decoder supply the actual voxels;
the shared XR box mesh displays only its supported solid block types.
The imported file is not opened for writing, the preview never starts
the arena writer, and on import failure the original arena boots.
See [XR probe instructions](../packaging/xr-probe/README.md#xr-03d-read-only-anvil-terrain-preview-060)
for generating an original sample or using a copied save. Complete
registry-driven rendering, simulation, asset preparation and streaming
are still separate work.

### Phone-only Quest sample (0.6.1)

The packaged sample consists of the same original, Zlib-compressed chunk
records as the generated Anvil fixture. It goes through the same bounded
chunk decoder without needing external files. B on the right Touch/PICO 4
controller swaps the live arena and the read-only sample; returning restores
the same in-memory arena and background writer. The optional file-based
preview remains available. No developer bridge is needed for the sample.

## XR-03e: Canonical block-state decoding (0.7.0)

Nicolas confirmed the self-contained 0.6.1 sample on his Quest 3. XR-03e
feeds a small asset-free palette into Horizon's core `BlockRegistry` and
`BlockSection`, normalizing Java-style and Horizon descriptors before
decoding. The preview keeps canonical numeric identity until mapping it to
diagnostic terrain materials; the same oak state yields different end faces
according to its `axis`. The bundled scene, reached with B, demonstrates
vertical and horizontal logs without touching the old arena or its writer.
No complete registry resource/asset pipeline or arbitrary gameplay is claimed.

## XR-03f: Non-cubic terrain and stepped locomotion (0.8.0)

The Quest 3 user screenshot of 0.7.0 showed a visibly distinct end texture
on the beam; the tops of the posts were physically covered by the beam.
This next fixture exercises actual partial geometry. Registry state
selects a half-cell occupancy mask. Horizon's model baker emits the
exposed halves, including partially occluded faces on neighboring cubes.
The probe shares that occupancy with the aim ray and grounded movement so
that low slabs/straight stairs are walkable but a full wall stops motion.
The arena and its save writer keep their prior behavior. This is a bounded
proof, not the general Minecraft collision/world simulation.

## XR-03g: Progressive terrain windows (0.9.0)

Nicolas confirmed XR-03f works on the real Quest 3. XR-03g extends the
bundled Anvil scene behind the courtyard along a bounded corridor. A
worker decodes requested signed chunk rows into an atomic resident window
around the observer. The scene keeps at most three active rows and pins
the launch data separately for recentering. The mesh cache retains
unaffected rows and rebuilds seams when neighbors change. Render upload
still combines the resident meshes; there is no unlimited world simulation.

### XR-03g: Selection outline correction (0.9.1)

Quest 3 confirmed the 0.9.0 terrain transitions and revealed a progressive
offset of the wireframe on distant pillars. The shared line shader scales
positions slightly towards its origin, which is supposed to be the eye,
not world zero. Fix XR's input rather than modifying the desktop shader:
subtract the eye from line endpoints and use the matching relative view
matrix. The software stereo test repeats the same physical camera/scene
arrangement after a large world translation and compares the mask position.
