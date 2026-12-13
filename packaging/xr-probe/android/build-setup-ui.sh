#!/usr/bin/env bash
# Build just the framework-native first-run UI (no dependency on Gradle).
set -euo pipefail
src=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
[[ $# == 3 ]] || { echo "usage: $0 ANDROID_JAR D8 OUTPUT_DIR" >&2; exit 2; }
platform=$1
d8=$2
out=$3
javac_bin=javac
if [[ -n ${JAVA_HOME:-} ]]; then javac_bin="$JAVA_HOME/bin/javac"; fi
mkdir -p "$out"
classes=$(mktemp -d)
trap 'rm -rf -- "$classes"' EXIT
"$javac_bin" --release 8 -encoding UTF-8 -cp "$platform" -d "$classes" \
    "$src/java/fr/nicovers06/horizonxr/setup/SetupActivity.java"
mapfile -t inputs < <(find "$classes" -name '*.class' -print)
"$d8" --min-api 29 --lib "$platform" --output "$out" "${inputs[@]}"
[[ -s $out/classes.dex ]]
