#!/usr/bin/env bash
# Developer end-to-end harness; never intended for a player's install.
set -euo pipefail
umask 077
here=$(cd "$(dirname "$0")" && pwd)
checkout=$(cd "$here/../.." && pwd)
candidate=$(realpath "${1:?pass the verified ARM64 source candidate tarball}")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cd "$checkout"
test -z "$(git status --porcelain --untracked-files=no)" || {
  echo "Use a clean committed checkout" >&2
  exit 1
}
test ! -e .local && test ! -e exporters && test ! -e .bionic-runtime
export HOME_GAME="$work/private-home"
mkdir -p "$HOME_GAME"/{home,data,config,cache}
export HORIZON_HOME="$HOME_GAME/game" HORIZON_LAUNCHER_HOME="$HOME_GAME/launcher"
export HORIZON_NO_AUDIO=1 HORIZON_LAUNCHER_NO_SELF_UPDATE=1
export XDG_DATA_HOME="$HOME_GAME/data" XDG_CONFIG_HOME="$HOME_GAME/config" XDG_CACHE_HOME="$HOME_GAME/cache"
host_target=${CARGO_TARGET_DIR:-"$checkout/target"}/debug
mkdir "$work/inputs" "$work/private" "$work/fixture"
python3 "$here/fetch-core.py" "$work/inputs"

# Confirm independent PC output before running any ARM64 exporters.
HOME="$HOME_GAME/home" "$host_target/horizon-prepare" --prepare --root "$PWD" \
  --minecraft-dir "$work/inputs/minecraft" --server-jar "$work/inputs/server.jar" \
  --output "$work/oracle"
python3 tools/prepare_output.py digest "$work/oracle" > "$work/pc.digest"
# Supply only Horizon's trusted precompiled classes. Keep all other desktop
# preparation state out of the ARM64 run so it can't silently reuse output.
bundle=(.local/exporters/*)
[[ ${#bundle[@]} -eq 1 && -d "${bundle[0]}/client" && -d "${bundle[0]}/server" ]]
cp -a "${bundle[0]}" exporters
mv .local "$work/desktop-preparation"

# Build a Bionic sysroot from the pinned official Android 35 ARM64 system image.
sysimage="$work/android-35-arm64.zip"
curl -fSs --proto '=https' --retry 2 --max-time 240 \
  https://dl.google.com/android/repository/sys-img/android/arm64-v8a-35_r02.zip -o "$sysimage"
echo "2026a06409db630b56711afdbffb457c1dbaed49  $sysimage" | sha1sum -c
member=$(unzip -Z1 "$sysimage" | grep -E '/system\.img$')
unzip -p "$sysimage" "$member" > "$work/system.img"
rm "$sysimage"
dd if="$work/system.img" of="$work/system-part.img" bs=512 skip=6144 count=1754544 status=none
rm "$work/system.img"
debugfs -R "dump /system/apex/com.android.runtime.apex $work/runtime.apex" "$work/system-part.img"
unzip -p "$work/runtime.apex" apex_payload.img > "$work/runtime.img"
root="$work/sysroot"
bionic="$root/apex/com.android.runtime/lib64/bionic"
mkdir -p "$bionic" "$root/apex/com.android.runtime/bin" "$root/system/bin"
for source in bin/linker64 lib64/bionic/libc.so lib64/bionic/libm.so lib64/bionic/libdl.so; do
  debugfs -R "dump /$source $root/apex/com.android.runtime/$source" "$work/runtime.img"
  test -s "$root/apex/com.android.runtime/$source"
done
chmod +x "$root/apex/com.android.runtime/bin/linker64"
ln -s ../../apex/com.android.runtime/bin/linker64 "$root/system/bin/linker64"
rm "$work"/{system-part.img,runtime.apex,runtime.img}

tar xf "$candidate" -C "$work" jdk/lib jdk/conf jdk/bin/java jdk/release
python3 tools/android-export-probe/check-runtime.py "$work/jdk"
installed="$work/installed"
image="$checkout/.bionic-runtime"
adapter="$work/adapter"
mkdir -p "$installed" "$image/lib/server" "$adapter"
cp "$work/jdk/bin/java" "$installed/libhorizon_java.so"
cp "$work/jdk"/lib/*.so "$work/jdk/lib/server/libjvm.so" "$installed/"
chmod u+x "$installed/libhorizon_java.so"
cp -R "$work/jdk/conf" "$image/"
cp -R "$work/jdk/lib/"{modules,security,jvm.cfg,tzdb.dat} "$image/lib/"
for so in "$installed"/*.so; do
  case "$so" in
    */libhorizon_java.so) ;;
    */libjvm.so) ln -s "$so" "$image/lib/server/" ;;
    *) ln -s "$so" "$image/lib/" ;;
  esac
done
cat > "$adapter/java" <<ADAPTER
#!/bin/sh
exec '$(command -v qemu-aarch64)' -L '$root' -E LD_LIBRARY_PATH='$installed:$bionic' '$installed/libhorizon_java.so' -XX:ActiveProcessorCount=4 "\$@"
ADAPTER
chmod +x "$adapter/java"

HOME="$HOME_GAME/home" timeout 1800 "$host_target/examples/official_input_export" \
  "$checkout" "$work/inputs" "$adapter" "$image"
resources="$checkout/.local/isolated-prepared"
python3 tools/prepare_output.py digest "$resources" > "$work/arm64.digest"
diff -u "$work/pc.digest" "$work/arm64.digest"
printf 'Core PC and Bionic ARM64 exports agree: %s\n' "$(cat "$work/arm64.digest")"
cd "$work"
HOME="$HOME_GAME/home" timeout 450 "$host_target/examples/first_solo_world" "$resources" "$work/private"
ln -s "$resources" "$work/fixture/prepared"
python3 "$here/make-world-fixture.py" "$work/fixture"
read -r before placed < <(python3 -c 'import json,sys; v=json.load(open(sys.argv[1])); print(v["minecraft:air"], v["minecraft:stone"])' "$work/fixture/smoke-ids.json")
HOME="$HOME_GAME/home" timeout 240 "$host_target/examples/embedded_solo_smoke" "$resources" \
  "$work/fixture/smoke-vanilla" fixture XRTester 0 -60 0 "$before" "$placed"
