#!/usr/bin/env python3
"""Append verified staging output before APK alignment and signing."""
from pathlib import Path
import re
import sys
import zipfile


def files(root):
    if not root.is_dir() or root.is_symlink():
        raise ValueError(f"invalid staging directory: {root}")
    for path in sorted(root.rglob("*")):
        if path.is_symlink() or not (path.is_dir() or path.is_file()):
            raise ValueError(f"unexpected staged member: {path}")
        if path.is_file():
            yield path, path.relative_to(root)


def staged_entries(jvm, exporters):
    paths = {}
    native = set()
    markers = set()

    def add(source, destination, compression):
        if destination in paths:
            raise ValueError(f"duplicate member: {destination}")
        paths[destination] = (source, compression)

    for path, rel in files(jvm):
        name = path.name
        if rel.parent == Path("lib/arm64-v8a") and re.fullmatch(r"lib[a-z0-9_]+\.so", name):
            native.add(name)
            add(path, rel.as_posix(), zipfile.ZIP_STORED)
            continue
        if rel.parts[0] != "assets" or len(rel.parts) < 3:
            raise ValueError(f"unexpected JVM file: {rel}")
        area = rel.parts[1]
        if area == "links":
            if len(rel.parts) != 3 or not re.fullmatch(r"lib[a-z0-9_]+\.so", name) or path.stat().st_size:
                raise ValueError(f"invalid JVM link marker: {rel}")
            markers.add(name)
        elif area not in {"runtime", "security", "conf", "openjdk-legal"} or rel.suffix == ".so":
            raise ValueError(f"unexpected JVM asset: {rel}")
        add(path, "assets/first-run/jvm/" + Path(*rel.parts[1:]).as_posix(), zipfile.ZIP_DEFLATED)

    if native != markers | {"libhorizon_java.so"} or not {"libjava.so", "libjvm.so"} <= markers:
        raise ValueError("the ARM64 JVM files don't match their link markers")
    if any("assets/first-run/jvm/" + rel not in paths for rel in (
        "runtime/modules", "runtime/jvm.cfg", "conf/security/java.security",
    )):
        raise ValueError("incomplete JVM data")

    classes = set()
    for path, rel in files(exporters):
        raw = rel.as_posix()
        if raw in {"research-lock.json", "crates/horizon-prepare/src/exporters.rs", "exporters/manifest.json"}:
            pass
        elif rel.suffix == ".java" and raw.startswith("mods/horizon/src/test/java/dev/horizonlab/parity/"):
            pass
        elif rel.suffix == ".class" and raw.startswith(
            ("exporters/client/dev/horizonlab/parity/", "exporters/server/dev/horizonlab/parity/")
        ):
            classes.add(rel.parts[1])
        else:
            raise ValueError(f"unexpected exporter asset: {rel}")
        add(path, "assets/first-run/horizon/" + raw, zipfile.ZIP_DEFLATED)
    if classes != {"client", "server"} or any(
        "assets/first-run/horizon/" + rel not in paths for rel in (
            "research-lock.json", "crates/horizon-prepare/src/exporters.rs", "exporters/manifest.json",
        )
    ):
        raise ValueError("incomplete Horizon exporter data")
    return paths


def append(apk_path, jvm, exporters):
    paths = staged_entries(jvm, exporters)
    with zipfile.ZipFile(apk_path, "a") as apk:
        prefix = "assets/first-run/"
        index_name = prefix + "payload-v1.tsv"
        duplicates = (paths.keys() | {index_name}) & set(apk.namelist())
        if duplicates:
            raise ValueError(f"APK already has staged entries: {sorted(duplicates)}")
        index = []
        for destination, (path, compression) in sorted(paths.items()):
            if destination.startswith(prefix):
                name = destination.removeprefix(prefix)
                if not re.fullmatch(r"[a-zA-Z0-9_./$-]+", name):
                    raise ValueError(f"unsupported payload path: {name}")
                index.append(f"{path.stat().st_size}\t{name}\n")
            apk.write(path, destination, compression)
        apk.writestr(index_name, "horizon-first-run-v1\n" + "".join(index))


if __name__ == "__main__":
    append(*map(Path, sys.argv[1:]))
