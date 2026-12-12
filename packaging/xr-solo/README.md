# Horizon standalone solo render integration

Experimental developer build, not a replacement for the existing XR demo.
This workspace uses Rust 1.97 and the real Horizon gameplay/host libraries.
It compiles the same rendering source as the probe without changing the
probe's lock or its Rust 1.95 requirements.

On Android this build selects the phone or headset renderer as usual, then
starts Horizon's in-process solo server for the privately staged
`horizon-solo/saves/fixture`. It also requires a prepared
`horizon-solo/resources` for the same game version. It does not download
game data or package Mojang resources. An absent input stops the standalone
launch instead of selecting the demo.

### Import a private developer fixture on Android

On the phone or headset, share a ZIP with **Horizon Solo (dev)** through the
Android file manager. The archive is a private copy prepared by the user,
not the demo ZIP. Put these entries at its root:

- `horizon-solo.txt`, containing exactly `horizon-solo-bundle-v1` and one LF.
- `resources/`, containing that player's prepared Horizon resource folder,
  including `horizon-resources.json` for the correct game version.
- `saves/fixture/`, containing the disposable creative world with
  `level.dat`, not the original. Omit the old `session.lock` and custom data
  packs.

The app stages, validates and then installs one private slot. A ZIP never
overwrites an installed world, and malformed, oversized, linked and
traversal entries are refused. Subsequent launches use the installed copy.
Keep the archive private and do not upload its game data to GitHub.
This import path requires no ADB, but it does not prepare the user's game
resources for them. The real-world device test is still required.

Both render paths use the same bounded view of authoritative voxel updates
and send the actual ray hit to the real server. The viewport uses the
existing preview block palette: use a small creative fixture with only
supported block states, and a block in HorizonXR's selected inventory slot.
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
