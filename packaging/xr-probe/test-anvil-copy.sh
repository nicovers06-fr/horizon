#!/usr/bin/env bash
# End-to-end storage round trip through separate runs of the playable probe binary.
set -euo pipefail
probe=$(realpath -- "${1:?pass the built horizon-xr-probe executable}")
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
python3 "$root/make-preview-sample.py" --editable-grid-zip "$tmp/source.zip"
(cd "$tmp"; sha256sum source.zip > original.sha256)
unzip -q "$tmp/source.zip" -d "$tmp/source"
find "$tmp/source" -type f -print0 | sort -z | xargs -0 sha256sum > "$tmp/unpacked.sha256"

"$probe" --copy-preview-world "$tmp/source.zip" "$tmp/copy"
if "$probe" --edit-copy-block "$tmp/source" 2 0 1 stone; then
  echo "unexpected in-place edit to an ordinary preview" >&2
  exit 1
fi
[[ $("$probe" --read-copy-block "$tmp/copy" 2 0 1) == air ]]
"$probe" --play-copy-fixture-step "$tmp/copy" stone
if "$probe" --copy-preview-world "$tmp/source.zip" "$tmp/copy"; then
  echo "unexpected overwrite of an existing copy" >&2
  exit 1
fi
[[ $("$probe" --read-copy-block "$tmp/copy" 2 0 1) == stone ]]
[[ $("$probe" --read-copy-block "$tmp/copy" 3 0 1) == air ]]
HORIZON_XR_PREVIEW="$tmp/copy/world" "$probe" --check-preview
if "$probe" --edit-copy-block "$tmp/copy" 0 0 0 stone; then
  echo "unexpected placement in the protected spawn" >&2
  exit 1
fi
"$probe" --play-copy-fixture-step "$tmp/copy" air
[[ $("$probe" --read-copy-block "$tmp/copy" 2 0 1) == air ]]
(cd "$tmp"; sha256sum -c original.sha256)
sha256sum -c "$tmp/unpacked.sha256"
