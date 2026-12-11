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
chmod +x "$work/link"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER="$work/link"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}"
export ZIG_GLOBAL_CACHE_DIR="${ZIG_GLOBAL_CACHE_DIR:-$CARGO_TARGET_DIR/zig-cache}"
[[ $CARGO_TARGET_DIR = /* ]] || { echo "CARGO_TARGET_DIR must be absolute" >&2; exit 1; }
export RUSTFLAGS="${RUSTFLAGS:-} -C linker-flavor=gcc"
(
  cd "$root"
  cargo build --locked --release --target aarch64-unknown-linux-gnu --bin horizon-xr-probe
)
install -m 755 "$CARGO_TARGET_DIR/aarch64-unknown-linux-gnu/release/horizon-xr-probe" "$out/horizon-xr-probe-arm64"
readelf -h "$out/horizon-xr-probe-arm64" | grep -q AArch64
