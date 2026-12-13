#!/usr/bin/env bash
# Developer diagnostic only: a separate app, never packaged into Horizon.
set -euo pipefail
here=$(cd -- "$(dirname -- "$0")" && pwd)
sdk=${ANDROID_HOME:?ANDROID_HOME must name the Android SDK}
ndk=${ANDROID_NDK_HOME:?ANDROID_NDK_HOME must name an Android NDK}
tools=${ANDROID_BUILD_TOOLS:-"$sdk/build-tools/35.0.0"}
ndkbin="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
platform="$sdk/platforms/android-35/android.jar"
out=${1:?pass an output directory}
key=${XR_DEBUG_KEYSTORE:?use a local Android test keystore}
mkdir -p "$out"
out=$(cd "$out" && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir "$work/classes" "$work/dex"
mkdir -p "$work/payload/lib/arm64-v8a"
helper="$work/payload/lib/arm64-v8a/libhorizon_worker_probe.so"
# The native split is extracted by the package installer, never copied
# into the writable cache directory. Use a standalone Android PIE, not ART.
rustc --edition 2024 -D warnings --target aarch64-linux-android \
  -C linker="$ndkbin/aarch64-linux-android29-clang" \
  -C opt-level=s -C strip=symbols -C panic=abort \
  -C link-arg=-Wl,-z,max-page-size=16384 "$here/worker.rs" -o "$helper"
"$ndkbin/llvm-readelf" -l "$helper" | awk '
  $1=="LOAD" {count++; if ($NF!="0x4000") bad=1}
  END {if(!count || bad) exit 1}'
"$ndkbin/llvm-readelf" -l "$helper" | grep -q 'Requesting program interpreter: /system/bin/linker64'
javac --release 11 -classpath "$platform" -d "$work/classes" \
  "$here/WorkerProbe.java" "$here/ProbeActivity.java"
mapfile -t classes < <(find "$work/classes" -name '*.class' | sort)
"$tools/d8" --min-api 29 --lib "$platform" --output "$work/dex" "${classes[@]}"
cp "$work/dex/classes.dex" "$work/payload/classes.dex"
"$tools/aapt2" link -I "$platform" --manifest "$here/AndroidManifest.xml" -o "$work/base.apk"
(cd "$work/payload" && zip -q -0 "$work/base.apk" classes.dex lib/arm64-v8a/libhorizon_worker_probe.so)
"$tools/zipalign" -P 16 -f 4 "$work/base.apk" "$work/aligned.apk"
apk="$out/horizon-diagnostic-android-0.1.0.apk"
"$tools/apksigner" sign --ks "$key" --ks-key-alias androiddebugkey \
  --ks-pass pass:android --key-pass pass:android --out "$apk" "$work/aligned.apk"
"$tools/apksigner" verify --verbose --print-certs "$apk"
"$tools/zipalign" -c -P 16 4 "$apk"
"$tools/aapt2" dump badging "$apk" | grep -E '^package:|^native-code:|^targetSdkVersion:'
sha256sum "$apk"
