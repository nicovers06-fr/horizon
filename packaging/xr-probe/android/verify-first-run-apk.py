#!/usr/bin/env python3
"""Verify the assembled APK envelope; do not extract executable files."""
import re
import sys
import zipfile

PREFIX = "assets/first-run/"
INDEX = PREFIX + "payload-v1.tsv"
# Match first_run_payload.rs so an APK that the runtime refuses cannot ship.
MAX_INDEX = 256 << 10
MAX_PAYLOAD = 256 << 20
MAX_FILE = 128 << 20
MAX_JAVA_MODULES = 160 << 20
MAX_ENTRIES = 4096


def file_limit(path):
    return MAX_JAVA_MODULES if path == "jvm/runtime/modules" else MAX_FILE
REQUIRED = {
    "AndroidManifest.xml",
    "classes.dex",
    "lib/arm64-v8a/libhorizon_xr_probe.so",
    "lib/arm64-v8a/libopenxr_loader.so",
    "lib/arm64-v8a/libhorizon_java.so",
    "lib/arm64-v8a/libjvm.so",
    "lib/arm64-v8a/libjava.so",
    PREFIX + "jvm/runtime/modules",
    PREFIX + "horizon/research-lock.json",
    PREFIX + "horizon/exporters/manifest.json",
    INDEX,
}


def valid_asset(path):
    if path.startswith("jvm/"):
        return path.split("/")[1] in {"runtime", "security", "links", "conf", "openjdk-legal"}
    if path in {
        "horizon/research-lock.json",
        "horizon/crates/horizon-prepare/src/exporters.rs",
        "horizon/exporters/manifest.json",
    }:
        return True
    if path.endswith(".class"):
        return path.startswith((
            "horizon/exporters/client/dev/horizonlab/parity/",
            "horizon/exporters/server/dev/horizonlab/parity/",
        ))
    return path.endswith(".java") and path.startswith(
        "horizon/mods/horizon/src/test/java/dev/horizonlab/parity/"
    )


def verify(apk):
    with zipfile.ZipFile(apk) as archive:
        names = set(archive.namelist())
        if len(names) != len(archive.infolist()) or not REQUIRED <= names:
            raise ValueError(f"duplicate archive members or absent required files: {REQUIRED - names}")
        for name in names:
            if (
                name.startswith(PREFIX)
                or name in {
                    "AndroidManifest.xml",
                    # AAPT2 can emit a resource table even for a manifest-only package.
                    "resources.arsc",
                    "classes.dex",
                    "assets/licenses/OpenXR-Loader-LICENSE.txt",
                }
                or re.fullmatch(r"lib/arm64-v8a/lib[a-z0-9_]+\.so", name)
            ):
                continue
            raise ValueError(f"unexpected APK member: {name}")
        if archive.getinfo(INDEX).file_size > MAX_INDEX:
            raise ValueError("first-run payload index too large")
        rows = archive.read(INDEX).decode("ascii").splitlines()
        if not rows or rows.pop(0) != "horizon-first-run-v1":
            raise ValueError("invalid index version")
        if len(rows) > MAX_ENTRIES:
            raise ValueError("too many payload files")
        paths = set()
        total = 0
        for row in rows:
            length, path = row.split("\t", 1)
            if path in paths or not valid_asset(path) or not re.fullmatch(r"[a-zA-Z0-9_./$-]+", path):
                raise ValueError(f"unexpected first-run object: {path}")
            if any(part in {"", ".", ".."} for part in path.split("/")):
                raise ValueError("invalid asset path")
            if path.endswith((".jar", ".zip")) or (path.endswith(".so") and not path.startswith("jvm/links/")):
                raise ValueError("forbidden archive or executable in writable assets")
            if not length.isascii() or not length.isdecimal():
                raise ValueError("invalid recorded size")
            size = int(length)
            total += size
            if size > file_limit(path) or total > MAX_PAYLOAD:
                raise ValueError(f"oversized first-run payload: {path}")
            info = archive.getinfo(PREFIX + path)
            if size != info.file_size or (path.startswith("jvm/links/") and info.file_size):
                raise ValueError(f"mismatched payload size: {path}")
            paths.add(path)
        actual_payload = {n for n in names if n.startswith(PREFIX)}
        if actual_payload != {PREFIX + p for p in paths} | {INDEX}:
            raise ValueError("unindexed payload entry")
        if archive.testzip() is not None:
            raise ValueError("invalid APK archive CRC")


if __name__ == "__main__":
    verify(sys.argv[1])
    print("Verified the Android launcher, ARM64 layout and indexed first-run envelope.")
