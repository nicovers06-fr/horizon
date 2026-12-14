# Android Java 25 preparation diagnostic

This separate developer APK runs only an original Java 25 class. It checks startup,
the private runtime location, and a synthetic PNG round-trip through ZIP and ImageIO.
No Mojang data, credentials, network permissions, or game saves are involved.
A passing result is not proof that the real Mojang exporters or VR mode work.

## Build

Verify the SHA-256 manifest of the source candidate from the Android OpenJDK
workflow. On an x86-64 build host with the pinned boot JDK, extract the candidate
and build a reduced Android image from its target jmods:

```sh
"$JAVA_HOME/bin/jlink" --module-path "$PWD/jdk/jmods" \
  --add-modules java.desktop,jdk.zipfs --endian little --no-header-files \
  --no-man-pages --compress=zip-6 --output probe-runtime
bash tools/android-jdk-smoke/build.sh "$PWD/probe-runtime" "$PWD/probe-out"
```

Set `ANDROID_HOME`, `JAVA_HOME` and `XR_DEBUG_KEYSTORE` to the Android SDK 35,
the pinned host JDK 25 and a developer signing key. `ANDROID_BUILD_TOOLS` can
override the SDK build-tools directory. The signing key does not
belong in source control. The APK contains only installer-extracted executables
and private links to them. The copied runtime data is non-executable; the test
bytecode is part of the signed APK and cannot be supplied by an intent.

Install alongside Horizon, open **Diagnostic Java Horizon**, then tap
**Tester Java 25**. Record the displayed result; no ADB is required.
Keep the corresponding OpenJDK source, applied patch, licenses and build scripts
with any distributed APK, together with the local diagnostic sources.

## Host loader replay (optional)

On Linux, point `bash tools/android-jdk-smoke/check-bionic-user.sh` to the final
verified diagnostic APK, a sysroot extracted from a verified official Android
ARM64 image, and the `qemu-aarch64` executable. It replays the Android launcher's
flat native-library layout, using the same Java class and configuration bytes.
Success here does not validate installation, Android sandbox behavior or
strict 16 KiB operation on a physical device.


### Reuse the reviewed runtime layout

`bash tools/android-jdk-smoke/stage-jvm.sh JDK NEW_DIRECTORY` stages a reviewed
Bionic JDK or jlink image without signing anything. The packager must verify
the candidate checksum and retain the runtime's corresponding source, patches
and license notices. Native ELF files belong only in the APK's
`lib/arm64-v8a/`; `assets/` contains configuration, module data, license
notices and empty link markers. The diagnostic builder uses this exact layout.
Staging does not acquire or package any Minecraft files and does not enable
account sign-in or first-run preparation in the game.

For the exporter's side of the setup payload, pass a trusted release tree whose
`exporters/` was built by `horizon-prepare compile-exporters` from the exact
pinned inputs (only its `client/`, `server/` and `manifest.json`). Stage with:

```sh
cargo run --locked -p horizon-prepare --example stage_android_exporters -- \
  VERIFIED_RELEASE NEW_DIRECTORY
```

This output contains only Horizon's original sources and verified classes,
the preparer's compiler identity and `research-lock.json`. It includes no
game jars, assets, saves, tokens or download cache. The helper is an offline
packaging step, not an APK, a release or a substitute for launcher entitlement.
