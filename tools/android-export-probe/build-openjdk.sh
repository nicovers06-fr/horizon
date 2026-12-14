#!/usr/bin/env bash
# Developer-only source candidate. No downloaded Android binaries are run,
# no game data is used, and this script never signs or updates an APK.
set -euo pipefail

src=fda231468e56663992785ec199a6efb8eca3cc7a
tag=jdk-25.0.5-ga
fcl=7a0266e745d9b4acf400afa189b58e672900f710
patch_sha=c9aa3e953f9abcf1f4b3b3ac2af92d1a33fca9349d5cca6c38c4b75db450119b
boot_sha=760f91b22c3efc9bd1b64ff950598231be82928cc807e30691a0e7a2995a62c0
boot_url=https://github.com/adoptium/temurin25-binaries/releases/download/jdk-25.0.5.1%2B2/OpenJDK25U-jdk_x64_linux_hotspot_25.0.5.1_2.tar.gz

here=$(cd -- "$(dirname -- "$0")" && pwd)
mode=${1:?pass --source-only or --build}
work=${2:?pass a new working directory}
ndk=
case "$mode" in
  --source-only) [[ $# == 2 ]] ;;
  --build)
    [[ $# == 3 ]]
    ndk=$(cd -- "$3" && pwd)
    grep -Eq '^Pkg.Revision[[:blank:]]*=[[:blank:]]*28\.2\.13676358[[:blank:]]*$' "$ndk/source.properties"
    for tool in autoconf m4 clang clang++ gcc g++ make zip unzip readelf pkg-config; do
      command -v "$tool" >/dev/null || { echo "Missing required build dependency: $tool" >&2; exit 1; }
    done
    ;;
  *) exit 2 ;;
esac
mkdir -- "$work"
work=$(cd -- "$work" && pwd)
export GIT_TERMINAL_PROMPT=0
fetch() {
  local url=$1 file=$2 sha=$3
  curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
    --connect-timeout 15 --max-time 300 --retry 2 --output "$file" "$url"
  printf '%s  %s\n' "$sha" "$file" | sha256sum --strict -c -
}
git -c advice.detachedHead=false clone --quiet --single-branch --depth 1 --branch "$tag" \
  https://github.com/openjdk/jdk25u.git "$work/openjdk"
fetch "https://raw.githubusercontent.com/FCL-Team/Android-OpenJDK-Build/$fcl/patches/jdk25u_android.diff" \
  "$work/fcl-android.diff" "$patch_sha"
python3 "$here/prepare-openjdk-source.py" "$work/openjdk" "$work/fcl-android.diff"
git -C "$work/openjdk" diff --binary > "$work/applied-openjdk-android.diff"
printf '%s\n' "OpenJDK: $src" "Android patch: $fcl ($patch_sha)" > "$work/SOURCE.txt"
if [[ "$mode" == --source-only ]]; then
  sha256sum "$work/applied-openjdk-android.diff"
  exit 0
fi

fetch "$boot_url" "$work/boot.tar.gz" "$boot_sha"
mkdir "$work/boot"
tar -xzf "$work/boot.tar.gz" --directory "$work/boot" --no-same-owner --strip-components=1
rm "$work/boot.tar.gz"
"$work/boot/bin/javac" -version

ndk_bin="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
target=aarch64-linux-android29
for tool in "$target-clang" "$target-clang++" llvm-ar llvm-objcopy llvm-ranlib llvm-strip llvm-readelf; do
  test -x "$ndk_bin/$tool"
done
"$ndk_bin/$target-clang" --version
mkdir "$work/stubs"
# Bionic provides POSIX threads and clocks in libc rather than separate DSOs.
for stub in pthread rt thread_db; do
  "$ndk_bin/llvm-ar" crs "$work/stubs/lib$stub.a"
done
# This is a separate cross toolchain; host generators must run with host clang.
export CC="$ndk_bin/$target-clang" CXX="$ndk_bin/$target-clang++"
export BUILD_CC="$(command -v clang)" BUILD_CXX="$(command -v clang++)"
# Keep host libc headers out of the Android compiler search path. These
# two header families supply declarations for optional desktop libraries.
mkdir "$work/desktop-headers"
cp -R /usr/include/cups /usr/include/fontconfig "$work/desktop-headers/"
printf '%s\n' '#include <stdlib.h>' '#include <cups/cups.h>' \
  '#include <fontconfig/fontconfig.h>' '#ifndef __BIONIC__' \
  '#error Expected Android Bionic headers' '#endif' |
  "$CC" -I"$work/desktop-headers" -x c -fsyntax-only -
cd "$work/openjdk"
bash ./configure --with-conf-name=android-arm64 \
  --with-boot-jdk="$work/boot" --openjdk-target=aarch64-linux-android \
  --with-toolchain-type=clang --with-tools-dir="$ndk_bin" \
  --with-extra-cflags='-DANDROID -DLE_STANDALONE -Wno-error=implicit-function-declaration -Wno-error=int-conversion' \
  --with-extra-cxxflags='-DANDROID -DLE_STANDALONE' \
  --with-extra-ldflags="-L$work/stubs -Wl,-z,max-page-size=16384,-z,common-page-size=16384,--undefined-version" \
  --enable-headless-only=yes --disable-precompiled-headers --disable-warnings-as-errors \
  --enable-option-checking=fatal --with-freetype=bundled --with-zlib=bundled \
  --with-cups-include="$work/desktop-headers" --with-fontconfig-include="$work/desktop-headers" \
  --with-native-debug-symbols=none --with-debug-level=release --with-jvm-variants=server \
  AR="$ndk_bin/llvm-ar" OBJCOPY="$ndk_bin/llvm-objcopy" \
  RANLIB="$ndk_bin/llvm-ranlib" STRIP="$ndk_bin/llvm-strip"
make CONF=android-arm64 JOBS=4 images
image="$work/openjdk/build/android-arm64/images/jdk"
python3 "$here/check-runtime.py" "$image"
printf '%s\n' "NDK: $(grep 'Pkg.Revision' "$ndk/source.properties")" \
  "Host compiler: $("$BUILD_CC" --version | sed -n 1p)" "Boot JDK SHA-256: $boot_sha" >> "$work/SOURCE.txt"
printf '%s\n' "$image"
