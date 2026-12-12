# Horizon standalone solo render integration

Experimental developer build, not a replacement for the existing XR demo.
This workspace uses Rust 1.97 and the real Horizon gameplay/host libraries.
It compiles the same rendering source as the probe without changing the
probe's lock or its Rust 1.95 requirements.

On Android this build selects the phone or headset renderer as usual, then
starts Horizon's in-process solo server for the privately staged
`horizon-solo/saves/fixture`. It also requires a prepared
`horizon-solo/resources` for the same game version. It does not import ZIPs,
download game data, or package Mojang resources. An absent input stops the
standalone launch instead of selecting the demo. This is presently a
developer fixture, not an installer or import flow for end users.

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
