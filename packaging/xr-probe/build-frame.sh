#!/usr/bin/env bash
# Build an ARM64 executable whose libc imports do not exceed the Sniper baseline.
set -euo pipefail
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
out="${1:-$root/out}"
mkdir -p "$out"
command -v zig >/dev/null
[[ $(zig version) = 0.15.2 ]] || { echo "Use Zig 0.15.2" >&2; exit 1; }
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cat > "$work/link" <<'SH'
#!/bin/sh
exec zig cc -target aarch64-linux-gnu.2.31 "$@"
SH
cat > "$work/ar" <<'SH'
#!/bin/sh
exec zig ar "$@"
SH
cat > "$work/cc" <<'SH'
#!/usr/bin/env bash
# cc-rs adds Rust's LLVM triple. Zig wants its own triple with a glibc floor.
args=()
for arg in "$@"; do
  [[ "$arg" == --target=aarch64-unknown-linux-gnu ]] || args+=("$arg")
done
exec zig cc -target aarch64-linux-gnu.2.31 "${args[@]}"
SH
chmod +x "$work/link" "$work/cc" "$work/ar"
export CC_aarch64_unknown_linux_gnu="$work/cc"
export AR_aarch64_unknown_linux_gnu="$work/ar"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER="$work/link"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}"
export ZIG_GLOBAL_CACHE_DIR="${ZIG_GLOBAL_CACHE_DIR:-$CARGO_TARGET_DIR/zig-cache}"
[[ $CARGO_TARGET_DIR = /* ]] || { echo "CARGO_TARGET_DIR must be absolute" >&2; exit 1; }
export RUSTFLAGS="${RUSTFLAGS:-} -C linker-flavor=gcc"
args=()
exe=horizon-xr-probe-arm64
if [[ ${XR_HORIZON_MESH_PROBE:-0} == 1 ]]; then
  args+=(--features horizon-mesh-probe)
  exe=horizon-xr-mesh-arm64
elif [[ ${XR_HORIZON_CHUNK_PROBE:-0} == 1 ]]; then
  args+=(--features horizon-chunk-probe)
  exe=horizon-xr-chunks-arm64
elif [[ ${XR_HORIZON_WORLD_PROBE:-0} == 1 ]]; then
  args+=(--features horizon-world-probe)
  exe=horizon-xr-world-arm64
elif [[ ${XR_HORIZON_TERRAIN_PROBE:-0} == 1 ]]; then
  args+=(--features horizon-terrain-probe)
  exe=horizon-xr-terrain-arm64
elif [[ ${XR_HORIZON_RENDER_PROBE:-0} == 1 ]]; then
  args+=(--features horizon-render-probe)
  exe=horizon-xr-render-probe-arm64
fi
(
  cd "$root"
  cargo build --locked --release --target aarch64-unknown-linux-gnu --bin horizon-xr-probe "${args[@]}"
)
install -m 755 "$CARGO_TARGET_DIR/aarch64-unknown-linux-gnu/release/horizon-xr-probe" "$out/$exe"
readelf -h "$out/$exe" | grep -q AArch64
