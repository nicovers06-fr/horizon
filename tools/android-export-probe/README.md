# Horizon Android process diagnostic

This is a small standalone developer app, **not Horizon and not an exporter
runtime**. It contains no Mojang files, opens no network connection, and has
a different Android package ID, so it cannot replace Horizon or access its
app-private saves.

The first setup needs a native child process that can exit independently
of the app. This probe tests the ARM64 executable installed from the signed
APK in Android's native code directory. It does not execute anything under
the writable app directory or open user-provided executables. It checks
parent/child identity and actual page size, observes an expected nonzero
exit, kills a timed-out child, then verifies a new child can run. This says
nothing yet about whether JVM 25 or any Minecraft exporter will run.

## Build and check

From the repository root, with a JDK, Rust with the
`aarch64-linux-android` target, the Android API 35 SDK, and an NDK:

```sh
tools/android-export-probe/test-host.sh
ANDROID_HOME=... ANDROID_NDK_HOME=... XR_DEBUG_KEYSTORE=... \
  tools/android-export-probe/build.sh /path/to/private-output
```

The host test executes real subprocesses under Linux and checks failures,
termination, restart and scratch cleanup. The signed APK build verifies
the Android linker, 16 KiB ELF and ZIP alignment, and the APK signature.

On an ARM64 Android device, install **Diagnostic Horizon**, tap
**Lancer le diagnostic**, and read the final line. No PC or ADB is
needed. Validation is the text beginning with `OK`; an error or app exit
does not count as success. The test app can then be removed independently.
Physical validation of this probe is separate from testing the game,
Java preparation, headset rendering and input parity.

## Vet an Android JDK 25 build

The process diagnostic was validated on an Android phone. It does not validate
the Java runtime: a candidate OpenJDK bundle must pass the separate ABI gate:

```sh
python3 tools/android-export-probe/test-runtime.py
python3 tools/android-export-probe/check-runtime.py /path/to/reviewed-jdk
```

The check is offline and does not execute the runtime. It requires the JDK
25 release metadata, ordinary module image and libraries, AArch64 ELF64,
and 16 KiB alignment throughout every shared object's loadable segments.
It is a gate, not evidence that HotSpot launches or exports on device.
Libraries have to be linked correctly; aligning the surrounding APK does
not fix internal ELF alignment.

Two publicly available candidates examined in December 2026 failed the
same check: the ARM64 Java 25.0.5 image referenced by
[Starling](https://github.com/starling-client/starling/blob/f7104d9e49374e834aa0ff3b76a2b6f8a8ae1e75/THIRD_PARTY_NOTICES.md)
(SHA-256 `d3eb7afe2240c26728a1bb440502c5f18ac3883e932d202dd7f0c9bcbbce4c37`)
and the nominal 16 KiB archive from
[AhooraZen's fork](https://github.com/AhooraZen/PojavLauncher-OpenJDK25-Android/releases/tag/rolling-latest)
(SHA-256 `7dbad2c4c5938f2bd9c2909a2194bd3ff28a54e2809b49d74b96cd3f9b9e36f4`).
Both had 4 KiB load segments in 33 of 34 shared objects, including
`libjli.so` and `libjvm.so`. Neither is packaged here.

The next candidate needs an audited source build of Bionic OpenJDK with the
16 KiB setting applied to **every** native target. Review the
[FCL Android patch set](https://github.com/FCL-Team/Android-OpenJDK-Build/tree/7a0266e745d9b4acf400afa189b58e672900f710)
and the pinned
[OpenJDK 25.0.5 source](https://github.com/openjdk/jdk25u/tree/fda231468e56663992785ec199a6efb8eca3cc7a).
Do not ignore partial patch application. Keep corresponding sources,
patches and license notices if publishing a runtime. Verify executable code
comes only from the installed signed package, then check an original Java
test and a real pinned Horizon exporter against the desktop result before
enabling Android resource preparation.

### Reproduce the source candidate

`build-openjdk.sh --source-only NEW_DIRECTORY` fetches the exact upstream
tag, verifies its commit and the patch's SHA-256, and reconstructs the
patch deterministically. The two known conflicts in the older Android
port are reconciled without accepting any unexpected rejected hunks.

`build-openjdk.sh --build NEW_DIRECTORY NDK_R28C_DIRECTORY` additionally
uses a checksum-pinned host boot JDK, cross-compiles with NDK r28c, and
requires the ABI gate on the built image. The dedicated workflow is
restricted to this port's feature branch. Its output, if successful, is a
**candidate** with its original corresponding source and applied patch.
No Minecraft data or app signing keys are used, and it is not an APK or
evidence of a working JVM on a phone.
