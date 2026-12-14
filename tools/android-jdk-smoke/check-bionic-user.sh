#!/usr/bin/env bash
# Host smoke with the exact native libraries + runtime data from a reviewed APK.
# Requires a verified official ARM64 Android userspace; not a device/SELinux test.
set -euo pipefail
apk=$(realpath "${1:?pass the verified diagnostic APK}")
root=$(realpath "${2:?pass a verified Bionic sysroot}")
qemu=$(realpath "${3:?pass a qemu-aarch64 executable}")
syslib="$root/apex/com.android.runtime/lib64/bionic"
test -x "$root/system/bin/linker64"
test -s "$syslib/libc.so"
wk=$(mktemp -d)
trap 'rm -rf -- "$wk"' EXIT
(
  cd "$wk"
  unzip -q "$apk" 'lib/arm64-v8a/*' 'assets/runtime/*' 'assets/security/*' 'assets/conf/*' \
    'assets/RuntimeSmoke.class'
)
native="$wk/lib/arm64-v8a"
image="$wk/image"
mkdir -p "$image/lib/"{server,security}
mv "$wk/assets/runtime/"* "$image/lib/"
mv "$wk/assets/security/"* "$image/lib/security/"
mv "$wk/assets/"{conf,RuntimeSmoke.class} "$image/"
test -s "$image/conf/security/java.security"
while IFS= read -r -d '' lib; do
  name=${lib##*/}
  [[ "$name" =~ ^lib[a-z0-9_]+\.so$ ]]
  case "$name" in
    libjvm.so) ln -s "$lib" "$image/lib/server/$name" ;;
    libhorizon_java.so) chmod u+x "$lib" ;;
    *) ln -s "$lib" "$image/lib/$name" ;;
  esac
done < <(find "$native" -maxdepth 1 -type f -name '*.so' -print0)
(
  cd "$image"
  env -i PATH="$PATH" timeout 90 "$qemu" -L "$root" -E JAVA_HOME="$image" \
    -E LD_LIBRARY_PATH="$native:$syslib" "$native/libhorizon_java.so" \
    -Xshare:off -Xmx192m -Djava.awt.headless=true "-Djava.io.tmpdir=$image" \
    -cp "$image" RuntimeSmoke "$image"
) | tee "$wk/result"
grep -Fxq HORIZON_JAVA_25_ZIP_PNG_OK "$wk/result"
