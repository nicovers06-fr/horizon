#!/usr/bin/env bash
# Resolve the official Khronos Android loader, accepting only the pinned bytes.
set -euo pipefail

aar=${1:?Usage: prepare-openxr-loader.sh PATH_TO_AAR}
sha=a298c326085b09181c85235fb04d37510939bd30938ed4322c093c09780e8643
verify() { printf '%s  %s\n' "$sha" "$1" | sha256sum --check --status; }

if [[ -f $aar ]]; then
  verify "$aar" || { echo "OpenXR loader checksum mismatch: $aar" >&2; exit 1; }
  exit 0
fi

mkdir -p -- "$(dirname -- "$aar")"
download=$(mktemp -- "${aar}.XXXXXX")
trap 'rm -f -- "$download"' EXIT
coordinate=org/khronos/openxr/openxr_loader_for_android/1.1.65/openxr_loader_for_android-1.1.65.aar
for mirror in https://repo.maven.apache.org/maven2 \
              https://maven-central.storage-download.googleapis.com/maven2 \
              https://repo1.maven.org/maven2; do
  if curl -fsSL --connect-timeout 10 --max-time 60 -o "$download" "$mirror/$coordinate" &&
     verify "$download"; then
    mv -f -- "$download" "$aar"
    exit 0
  fi
  echo "No verified OpenXR loader from $mirror" >&2
done
echo "Could not obtain the pinned OpenXR loader" >&2
exit 1
