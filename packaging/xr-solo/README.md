# Horizon standalone solo render integration

Experimental developer build, not a replacement for the existing XR demo.
This workspace uses Rust 1.97 and the real Horizon gameplay/host libraries.
It compiles the same rendering source as the probe without changing the
probe's lock or its Rust 1.95 requirements.

On Android this build selects the phone or headset renderer as usual, then
starts Horizon's in-process solo server for the privately staged
`horizon-solo/saves/fixture`. A genuinely absent save is created on
first launch. A prepared `horizon-solo/resources` for the same game
version is still required. Builds without the optional first-run kit do not
acquire that input. No build packages Mojang resources. An absent input stops
the standalone launch instead of selecting the demo.

### Import a private developer fixture on Android

On the phone or headset, share a ZIP with **Horizon Solo (dev)** through the
Android file manager. The archive is a private copy prepared by the user,
not the demo ZIP. Put these entries at its root:

- `horizon-solo.txt`, containing exactly `horizon-solo-bundle-v1` and one LF.
- `resources/`, containing that player's prepared Horizon resource folder,
  including `horizon-resources.json` for the correct game version.
- Optional: `saves/fixture/` containing a disposable copy with
  `level.dat`, not the original. Omit the old `session.lock` and custom
  data packs. If there is no save directory in the archive, the live
  integrated server generates a fresh world. An incomplete save is
  refused, not reset.

The app stages, validates and then installs one private slot. A ZIP never
overwrites an installed world, and malformed, oversized, linked and
traversal entries are refused. Subsequent launches use the installed copy.
Keep the archive private and do not upload its game data to GitHub.
This import path requires no ADB, but it does not prepare the user's game
resources for them. The real-world device test is still required.

Both render paths use the same bounded view of authoritative voxel updates
and send the actual ray hit to the real server. The viewport uses the
desktop catalog's opaque and alpha-cutout terrain faces and textures.
For placement tests, use a small creative fixture with a block in
HorizonXR's selected inventory slot.
The demo inventory is intentionally not an inventory for the real server.
Advanced gameplay, survival mining and full palette parity are not claimed.

```sh
cargo +1.97.0 check --locked --manifest-path packaging/xr-solo/Cargo.toml \
  --target aarch64-linux-android
```

Use the compiler settings from the Android probe build (NDK API 29).
This is a compile check, not an APK, a headset validation or a save test.
See [embedded solo host](../../docs/native-solo-host.md) for the live test.

For a developer signing environment, the existing APK packager accepts
`XR_HORIZON_LIVE_SOLO=1` with Rust 1.97 and an explicit, existing
`XR_DEBUG_KEYSTORE`. It reuses the established package ID and will not
generate a replacement key for this mode. This only packages the executable;
it does not stage the assets or certify that the solo fixture works.

For the Linux ARM64 live build, set `HORIZON_XR_SOLO_ROOT` to an absolute
private directory with `resources/`. This enters the same solo path
instead of the demo and creates the same default slot when it is absent.
Do not combine it with the read-only or editable preview variables. This
is a developer launch option, not a validated Steam Frame release.

## Default textures: Horizon Relief

The real solo renderer on phone and headset bakes the included original
Relief PNGs into Horizon's standard block atlas. The supplied vanilla sprite
is replaced for each authored key without changing the model, registry,
server data or any save files. The first ten textures are generated offline
at build time (Python 3); this first integration is not yet a full substitute
for the source game's remaining art or data. No compiled APK should be
called final before the full original-media and standalone startup gates pass.

### Signed first-start staging

The optional Android payload has a versioned index of signed data assets.
The staging reader streams them into the private scratch directory with
size and path checks, and links only to Java libraries installed by Android.
It never copies executables into writable storage and never publishes a world
by itself. The first-run worker prepares the resources and validates the
result before publishing a new private slot.

### First-run worker (integration in progress)

With `XR_HORIZON_FIRST_RUN_PAYLOAD=1`, the Solo crate compiles a setup
worker for Android. It reads the signed kit from the installed app, prepares
resources in private scratch storage, and publishes only a completed slot.
An existing slot is never replaced, even if it is incomplete. A developer
APK without the kit still uses the existing prepared ZIP import.

When there is no installed slot and no valid prepared ZIP was supplied,
the first-run Activity offers a choice before acquiring data. It shows
progress, supports cancel/retry and does not request any credentials. It
preserves the OS ZIP opening route. Java builds only this first-run screen;
the actual game host and both render paths remain Rust. The first-run build
needs a host JDK (`javac`) and Android build tools (`d8`) in addition to the
signed runtime and exporter inputs. No downloaded game data is put back into
the APK. Phone and headset startup must be verified separately on hardware.

On Android, the real Solo scene initializes on the same guest-sized stack
policy as the desktop engine, not on the default NativeActivity stack.
The local world and composed resource cache take native file locks; the update
does not remove an existing slot. If an earlier failed startup left exactly one
zero-byte `session.lock` and no other entries in `saves/fixture`, the app uses
`saves/fixture-android-recovery` without modifying the original directory.
An existing save or any other incomplete contents are never redirected.
Diagnostic builds record separate native stages for registry initialization,
atlas baking and local server launch for both renderers.

The branch-only **XR Solo first-run APK assembly** job builds an aligned,
unsigned APK for a separate signing step. Do not try to install the unsigned
artifact. The existing debug key is never read by GitHub Actions. The job
validates the complete APK envelope and retains the OpenJDK source and patch
separately. Never upload prepared worlds, runtime game inputs or a signing key
with these artifacts.
