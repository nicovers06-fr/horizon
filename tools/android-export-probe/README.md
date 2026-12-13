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
