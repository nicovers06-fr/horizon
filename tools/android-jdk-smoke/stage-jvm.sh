#!/usr/bin/env bash
# Stage a reviewed runtime for APK signing; never stage an executable as an asset.
set -euo pipefail
umask 077
here=$(cd "$(dirname "$0")" && pwd)
rt=$(realpath "${1:?pass a verified Bionic ARM64 Java 25 image}")
out=${2:?pass a nonexistent staging directory}
if [[ -e "$out" || -L "$out" ]]; then
  echo 'Java staging destination must not exist' >&2
  exit 1
fi
python3 "$here/../android-export-probe/check-runtime.py" "$rt"
[[ -f "$rt/bin/java" && ! -L "$rt/bin/java" ]]
readelf -Wh "$rt/bin/java" | grep -E 'Machine:[[:space:]]+AArch64' >/dev/null
readelf -Wl "$rt/bin/java" | awk '
  /Requesting program interpreter: \/system\/bin\/linker64/ {bionic=1}
  $1=="LOAD" {n++; if ($NF!="0x4000") bad=1}
  END {exit(!n || !bionic || bad)}
'
test -s "$rt/conf/security/java.security"
test -d "$rt/legal"
out_parent=$(dirname "$out")
scratch=$(mktemp -d "$out_parent/.horizon-jvm-stage-XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
pkg="$scratch/package"
assets="$pkg/assets"
libs="$pkg/lib/arm64-v8a"
mkdir -p "$libs" "$assets"/{runtime,security,links}
cp "$rt/bin/java" "$libs/libhorizon_java.so"
shopt -s nullglob
for native in "$rt"/lib/*.so "$rt"/lib/server/libjvm.so; do
  name=${native##*/}
  [[ "$name" =~ ^lib[a-z0-9_]+\.so$ ]]
  test ! -e "$libs/$name"
  cp "$native" "$libs/$name"
  : > "$assets/links/$name"
done
cp "$rt"/lib/{modules,jvm.cfg,tzdb.dat} "$assets/runtime/"
cp "$rt"/lib/security/{cacerts,blocked.certs,public_suffix_list.dat} "$assets/security/"
cp -RL "$rt/conf" "$assets/conf"
# OpenJDK points many modules at the same license via relative symlinks.
# Resolve only links to regular notices in this exact verified legal tree.
legal=$(realpath -e "$rt/legal")
[[ "$legal" == "$rt/legal" ]] || { echo 'Unexpected Java legal directory link' >&2; exit 1; }
while IFS= read -r -d '' link; do
  target=$(realpath -e "$link")
  [[ "$target" == "$legal/"* && -f "$target" ]] || {
    echo 'Invalid OpenJDK license notice link' >&2
    exit 1
  }
done < <(find "$legal" -type l -print0)
cp -RL "$legal" "$assets/openjdk-legal"
# Only data sits in the app-writable runtime image, copied by the host.
# A .so marker is an empty filename; actual ELF bytes only go into APK lib/.
if [[ -n $(find "$assets" -type f -name '*.so' -size +0c -print -quit) ]]; then
  echo 'Unexpected native bytes in the Java asset directory' >&2
  exit 1
fi
mv -T "$pkg" "$out"
