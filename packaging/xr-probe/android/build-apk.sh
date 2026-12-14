#!/usr/bin/env bash
# Builds a signed debug APK, not a store release.
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
: "${ANDROID_HOME:?Set ANDROID_HOME to the Android SDK}"
ndk="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/27.3.13750724}"
tools="${ANDROID_BUILD_TOOLS:-$ANDROID_HOME/build-tools/35.0.0}"
platform="${ANDROID_PLATFORM_JAR:-$ANDROID_HOME/platforms/android-35/android.jar}"
ndk_clang="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android29-clang"
ndk_ar="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-ar"
export CC_aarch64_linux_android="$ndk_clang"
export AR_aarch64_linux_android="$ndk_ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$ndk_clang"
# Don't inherit the desktop workspace's unstable rustc options.
export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}"
[[ $CARGO_TARGET_DIR = /* ]] || { echo "CARGO_TARGET_DIR must be absolute" >&2; exit 1; }
for tool in "$ndk_clang" "$ndk_ar" "$tools/aapt2" "$tools/zipalign" "$tools/apksigner"; do
  [[ -x $tool ]] || { echo "Missing tool: $tool" >&2; exit 1; }
done
[[ -f $platform ]] || { echo "Missing Android platform: $platform" >&2; exit 1; }

out="${1:-$root/out}"
mkdir -p "$out"
out=$(cd -- "$out" && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cd "$root"
args=()
first_run="${XR_HORIZON_FIRST_RUN_PAYLOAD:-0}"
unsigned="${XR_UNSIGNED_FIRST_RUN:-0}"
if [[ $unsigned != 0 && ( $unsigned != 1 || $first_run != 1 ) ]]; then
  echo 'XR_UNSIGNED_FIRST_RUN=1 is only for first-run build verification' >&2
  exit 1
fi
relief="${XR_HORIZON_RELIEF:-0}"
if [[ $relief == 1 && ( ${XR_HORIZON_MESH_PROBE:-0} != 1 || ${XR_HORIZON_LIVE_SOLO:-0} == 1 ) ]]; then
  echo 'The Relief playtest requires XR_HORIZON_MESH_PROBE=1 and is not the first-solo build' >&2
  exit 1
fi
if [[ $first_run != 0 && $first_run != 1 ]]; then
  echo 'XR_HORIZON_FIRST_RUN_PAYLOAD must be 0 or 1' >&2
  exit 1
fi
if [[ $first_run == 1 && ${XR_HORIZON_LIVE_SOLO:-0} != 1 ]]; then
  echo 'The offline first-run payload is only supported by the standalone solo build' >&2
  exit 1
fi
manifest="$root/android/AndroidManifest.xml"
apk=horizon-xr-probe-debug.apk
if [[ ${XR_HORIZON_LIVE_SOLO:-0} == 1 ]]; then
  if [[ $unsigned == 0 ]]; then
    : "${XR_DEBUG_KEYSTORE:?Standalone solo requires the existing Android test keystore}"
    [[ -f $XR_DEBUG_KEYSTORE ]] || { echo "Existing solo test keystore not found" >&2; exit 1; }
  fi
  args+=(--manifest-path "$root/../xr-solo/Cargo.toml")
  manifest="$work/AndroidManifest.xml"
  sed -e 's/fr.nicovers06.horizonxrprobe/fr.nicovers06.horizonxrrenderprobe/' \
      -e 's/Horizon XR Probe/Horizon Solo (dev)/' \
      -e 's/versionCode="1"/versionCode="45"/' \
      -e 's/versionName="0.1.0"/versionName="0.30.0-dev"/' \
      -e '/android.hardware.vr.headtracking/s/android:required="true"/android:required="false"/' \
      -e 's/android:launchMode="singleTask"/android:launchMode="standard"/' \
      -e "/<\/intent-filter>/r $root/android/AndroidManifest-preview.xml" \
      "$root/android/AndroidManifest.xml" > "$manifest"
  apk=horizon-xr-solo-dev.apk
  if [[ $first_run == 1 ]]; then
    args+=(--features horizon-startup-diagnostics)
    : "${XR_REVIEWED_ANDROID_JVM:?Point to a verified Android OpenJDK 25 image}"
    : "${XR_VERIFIED_EXPORTER_RELEASE:?Point to the checked Horizon exporter release}"
    top=$(cd "$root/../.." && pwd)
    bash "$top/tools/android-jdk-smoke/stage-jvm.sh" "$XR_REVIEWED_ANDROID_JVM" "$work/jvm"
    # Cargo runs this verifier for the host, never for the Android target.
    (cd "$top"; cargo +1.97.0 run --locked -p horizon-prepare --example stage_android_exporters \
      -- "$XR_VERIFIED_EXPORTER_RELEASE" "$work/exporters")
    # Keep this test flavor distinct. Setup starts only after explicit consent
    # on the device; Internet permission is included only in this flavor.
    sed -i -e 's/versionCode="45"/versionCode="57"/' \
      -e 's/versionName="0.30.0-dev"/versionName="0.30.12-trace-dev"/' \
      -e 's/Horizon Solo (dev)/Horizon Solo (first-run test)/' \
      -e 's/android:hasCode="false"/android:hasCode="true"/' \
      -e 's/android:name="android.app.NativeActivity"/android:name="fr.nicovers06.horizonxr.setup.SetupActivity"/' \
      -e '/<uses-sdk /a\    <uses-permission android:name="android.permission.INTERNET" />' "$manifest"
    python3 "$root/android/split-first-run-manifest.py" "$manifest"
    bash "$root/android/build-setup-ui.sh" "$platform" "$tools/d8" "$work/setup-ui"
    apk=horizon-xr-solo-payload-dev.apk
  fi
elif [[ ${XR_HORIZON_MESH_PROBE:-0} == 1 ]]; then
  args+=(--features horizon-mesh-probe)
  if [[ ${XR_STARTUP_DIAGNOSTICS:-0} == 1 ]]; then
    args+=(--features horizon-startup-diagnostics)
  fi
  manifest="$work/AndroidManifest.xml"
  sed -e 's/fr.nicovers06.horizonxrprobe/fr.nicovers06.horizonxrrenderprobe/' \
      -e 's/Horizon XR Probe/Horizon XR World/' \
      -e 's/versionCode="1"/versionCode="44"/' \
      -e 's/versionName="0.1.0"/versionName="0.29.0"/' \
      -e '/android.hardware.vr.headtracking/s/android:required="true"/android:required="false"/' \
      -e 's/android:launchMode="singleTask"/android:launchMode="standard"/' \
      -e "/<\/intent-filter>/r $root/android/AndroidManifest-preview.xml" \
      "$root/android/AndroidManifest.xml" > "$manifest"
  apk=horizon-xr-mesh-debug.apk
  if [[ $relief == 1 ]]; then
    sed -i -e 's/fr.nicovers06.horizonxrrenderprobe/fr.nicovers06.horizonrelief/' \
      -e 's/Horizon XR World/Horizon Relief/' -e 's/versionCode="44"/versionCode="1"/' \
      -e 's/versionName="0.29.0"/versionName="0.1.0"/' "$manifest"
    apk=horizon-relief-android-debug.apk
    python3 "$root/../../tools/original-media/build.py" "$work/relief.zip"
  fi
elif [[ ${XR_HORIZON_CHUNK_PROBE:-0} == 1 ]]; then
  args+=(--features horizon-chunk-probe)
  manifest="$work/AndroidManifest.xml"
  sed -e 's/fr.nicovers06.horizonxrprobe/fr.nicovers06.horizonxrrenderprobe/' \
      -e 's/Horizon XR Probe/Horizon XR World/' \
      -e 's/versionCode="1"/versionCode="6"/' \
      -e 's/versionName="0.1.0"/versionName="0.4.2"/' "$root/android/AndroidManifest.xml" > "$manifest"
  apk=horizon-xr-chunks-debug.apk
elif [[ ${XR_HORIZON_WORLD_PROBE:-0} == 1 ]]; then
  args+=(--features horizon-world-probe)
  manifest="$work/AndroidManifest.xml"
  sed -e 's/fr.nicovers06.horizonxrprobe/fr.nicovers06.horizonxrrenderprobe/' \
      -e 's/Horizon XR Probe/Horizon XR World/' \
      -e 's/versionCode="1"/versionCode="3"/' \
      -e 's/versionName="0.1.0"/versionName="0.3.0"/' "$root/android/AndroidManifest.xml" > "$manifest"
  apk=horizon-xr-world-debug.apk
elif [[ ${XR_HORIZON_TERRAIN_PROBE:-0} == 1 ]]; then
  args+=(--features horizon-terrain-probe)
  manifest="$work/AndroidManifest.xml"
  sed -e 's/fr.nicovers06.horizonxrprobe/fr.nicovers06.horizonxrrenderprobe/' \
      -e 's/Horizon XR Probe/Horizon XR Terrain/' \
      -e 's/versionCode="1"/versionCode="2"/' \
      -e 's/versionName="0.1.0"/versionName="0.2.0"/' "$root/android/AndroidManifest.xml" > "$manifest"
  apk=horizon-xr-terrain-debug.apk
elif [[ ${XR_HORIZON_RENDER_PROBE:-0} == 1 ]]; then
  args+=(--features horizon-render-probe)
  manifest="$work/AndroidManifest.xml"
  sed -e 's/fr.nicovers06.horizonxrprobe/fr.nicovers06.horizonxrrenderprobe/' \
      -e 's/Horizon XR Probe/Horizon XR Render Probe/' "$root/android/AndroidManifest.xml" > "$manifest"
  apk=horizon-xr-render-probe-debug.apk
fi
: "${XR_LOADER_AAR:=$work/openxr-loader.aar}"
"$tools/aapt2" link -I "$platform" --manifest "$manifest" -o "$work/base.apk"
if [[ $first_run == 1 ]]; then
  # The complete verified payload must be accepted before the long Rust link.
  python3 "$root/android/append-first-run-payload.py" \
    "$work/base.apk" "$work/jvm" "$work/exporters"
fi
"$root/android/prepare-openxr-loader.sh" "$XR_LOADER_AAR"
cargo build --locked --release --lib --target aarch64-linux-android "${args[@]}"
unzip -p "$XR_LOADER_AAR" jni/arm64-v8a/libopenxr_loader.so > "$work/libopenxr_loader.so"
unzip -p "$XR_LOADER_AAR" META-INF/LICENSE > "$work/OpenXR-Loader-LICENSE.txt"
python3 - "$work" "$CARGO_TARGET_DIR" <<'PY'
from pathlib import Path
import sys
import zipfile

work, target = map(Path, sys.argv[1:])
with zipfile.ZipFile(work / "base.apk", "a", compression=zipfile.ZIP_STORED) as apk:
    apk.write(work / "libopenxr_loader.so", "lib/arm64-v8a/libopenxr_loader.so")
    apk.write(target / "aarch64-linux-android/release/libhorizon_xr_probe.so", "lib/arm64-v8a/libhorizon_xr_probe.so")
    apk.write(work / "OpenXR-Loader-LICENSE.txt", "assets/licenses/OpenXR-Loader-LICENSE.txt")
    if (work / "setup-ui/classes.dex").is_file():
        apk.write(work / "setup-ui/classes.dex", "classes.dex")
    if (work / "relief.zip").is_file():
        with zipfile.ZipFile(work / "relief.zip") as relief:
            for name in relief.namelist():
                if name.startswith("assets/relief/sounds/") and name.endswith(".ogg"):
                    apk.writestr(name, relief.read(name))
PY
"$tools/zipalign" -P 16 -f 4 "$work/base.apk" "$work/aligned.apk"
if [[ $unsigned == 1 ]]; then
  "$tools/zipalign" -c -P 16 4 "$work/aligned.apk"
  cp -- "$work/aligned.apk" "$out/horizon-xr-solo-first-run-unsigned.apk"
  exit 0
fi
# Existing debug keystore can be reused for updates. If absent, keep the test key temporary.
# Public debug credentials are not used to protect any production key or identity.
key="${XR_DEBUG_KEYSTORE:-$work/debug.keystore}"
if [[ ! -f $key ]]; then
  keytool -genkeypair -keystore "$key" -storepass android -keypass android -alias androiddebugkey \
    -dname "CN=Horizon XR local test, O=Development" -keyalg RSA -keysize 2048 -validity 365 >/dev/null
fi
"$tools/apksigner" sign --ks "$key" --ks-key-alias androiddebugkey \
  --ks-pass pass:android --key-pass pass:android --out "$out/$apk" "$work/aligned.apk"
"$tools/apksigner" verify --verbose "$out/$apk"
"$tools/zipalign" -c -P 16 4 "$out/$apk"
