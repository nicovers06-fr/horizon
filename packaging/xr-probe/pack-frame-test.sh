#!/usr/bin/env bash
# Package the standalone Linux executable, not the Android/Lepton variant.
set -euo pipefail
export LC_ALL=C

if [[ $# != 2 || $2 != *.tar.gz ]]; then
  echo "Usage: $0 horizon-xr-mesh-arm64 OUTPUT.tar.gz" >&2
  exit 2
fi
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(git -C "$root" rev-parse --show-toplevel)
revision=$(git -C "$repo_root" rev-parse HEAD)
binary=$1
archive=$2
elf=$(readelf -h "$binary")
if ! grep -Eq 'Class:[[:space:]]+ELF64' <<< "$elf" ||
   ! grep -Eq 'Machine:[[:space:]]+AArch64' <<< "$elf"; then
  echo "Expected a native Linux ARM64 executable" >&2
  exit 1
fi
segments=$(readelf -W -l "$binary")
if [[ $segments != *"/lib/ld-linux-aarch64.so.1"* ]]; then
  echo "Expected the GNU/Linux ARM64 ELF interpreter" >&2
  exit 1
fi
versions=$(readelf -W --version-info "$binary")
glibc=$(grep -oE 'GLIBC_[0-9.]+' <<< "$versions" | sort -Vu | tail -n 1)
if [[ $(printf '%s\n' "$glibc" GLIBC_2.31 | sort -V | tail -n 1) != GLIBC_2.31 ]]; then
  echo "Executable requires $glibc, above the Sniper build baseline" >&2
  exit 1
fi

work=$(mktemp -d)
temporary=$(mktemp -- "${archive}.tmp.XXXXXX")
trap 'rm -rf -- "$work"; rm -f -- "$temporary"' EXIT
pack="$work/horizon-steam-frame"
mkdir -p "$pack/LICENSES"
install -m 755 -- "$binary" "$pack/horizon-xr-mesh-arm64"
sed 's@](../../CONTROLS.md)@](CONTROLS.md)@g' "$root/steam-frame-test.md" > "$pack/LISEZ-MOI.md"
# Keep links navigable after extracting the archive outside the checkout.
sed "s@](packaging/xr-probe/@](https://github.com/nicovers06-fr/horizon/blob/$revision/packaging/xr-probe/@g" \
  "$repo_root/CONTROLS.md" > "$pack/CONTROLS.md"
install -m 644 -- "$repo_root/LICENSE" "$repo_root/THIRD_PARTY_NOTICES.md" "$pack/"
install -m 644 -- "$repo_root/LICENSES/"*.txt "$pack/LICENSES/"
printf 'Revision: %s\nArchitecture: Linux AArch64\nHighest imported GLIBC symbol: %s\nSource: https://github.com/nicovers06-fr/horizon/tree/%s\n' \
  "$revision" "$glibc" "$revision" > "$pack/BUILD.txt"
(
  cd "$pack"
  sha256sum horizon-xr-mesh-arm64 BUILD.txt LISEZ-MOI.md CONTROLS.md LICENSE THIRD_PARTY_NOTICES.md LICENSES/*.txt > SHA256SUMS.txt
)
tar -C "$work" -czf "$temporary" horizon-steam-frame
mv -f -- "$temporary" "$archive"
printf 'Steam Frame test pack: %s\n' "$archive"
