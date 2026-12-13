#!/usr/bin/env bash
# Standalone offline developer test only. Use solely with reviewed Android JDK input.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
rt=$(cd "${1:?pass verified target jlink image}" && pwd)
out=${2:?pass a fresh output directory}
sdk=${ANDROID_HOME:?}
bt=${ANDROID_BUILD_TOOLS:-"$sdk/build-tools/android-15"}
java=${JAVA_HOME:?}
key=${XR_DEBUG_KEYSTORE:?}
platform="$sdk/platforms/android-35/android.jar"
mkdir -p "$out"; out=$(cd "$out" && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
pkg="$work/pkg"
mkdir -p "$work/app" "$work/dex"
bash "$here/stage-jvm.sh" "$rt" "$pkg"
"$java/bin/javac" --release 25 -d "$pkg/assets" "$here/RuntimeSmoke.java"
"$java/bin/java" -Djava.awt.headless=true -cp "$pkg/assets" RuntimeSmoke "$java" | grep -Fx HORIZON_JAVA_25_ZIP_PNG_OK
"$java/bin/javac" --release 11 -classpath "$platform" -d "$work/app" "$here/JvmSmokeActivity.java"
JAVA_HOME="$java" "$bt/d8" --min-api 29 --lib "$platform" --output "$work/dex" \
  "$work/app/fr/nicovers06/horizonjdksmoke/JvmSmokeActivity.class"
cp "$work/dex/classes.dex" "$pkg/"
"$bt/aapt2" link -I "$platform" --manifest "$here/AndroidManifest.xml" -o "$work/base.apk"
(cd "$pkg"; zip -q -0 -r "$work/base.apk" classes.dex lib; zip -q -6 -r "$work/base.apk" assets)
"$bt/zipalign" -P 16 -f 4 "$work/base.apk" "$work/aligned.apk"
apk="$out/horizon-diagnostic-java-0.2.0.apk"
"$bt/apksigner" sign --ks "$key" --ks-key-alias androiddebugkey --ks-pass pass:android --key-pass pass:android \
  --out "$apk" "$work/aligned.apk"
"$bt/apksigner" verify --verbose --print-certs "$apk"
"$bt/zipalign" -c -P 16 4 "$apk"
"$bt/aapt2" dump badging "$apk" | grep -E '^package:|^native-code:|^targetSdkVersion:'
sha256sum "$apk"
