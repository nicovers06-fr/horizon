#!/usr/bin/env python3
"""Static, offline gate for an already reviewed Android JDK 25 directory."""
import argparse
import os
from pathlib import Path
import re
import struct
import sys

PAGE = 16 * 1024
REQUIRED = (
    "lib/libjli.so",
    "lib/libjava.so",
    "lib/libjimage.so",
    "lib/libzip.so",
    "lib/server/libjvm.so",
)


def inspect_elf(path):
    with path.open("rb") as stream:
        header = stream.read(64)
        if len(header) != 64 or header[:7] != b"\x7fELF\x02\x01\x01":
            raise ValueError("not a little-endian ELF64 object")
        kind, machine, version = struct.unpack_from("<HHI", header, 16)
        if (kind, machine, version) != (3, 183, 1):
            raise ValueError("not an AArch64 ET_DYN object")
        table = struct.unpack_from("<Q", header, 32)[0]
        entry_size, count = struct.unpack_from("<HH", header, 54)
        size = os.fstat(stream.fileno()).st_size
        if entry_size != 56 or not 1 <= count <= 128 or table < 64 or table + count * 56 > size:
            raise ValueError("invalid ELF program table")
        stream.seek(table)
        loads = 0
        for record in struct.iter_unpack("<IIQQQQQQ", stream.read(count * 56)):
            p_type, _, offset, vaddr, _, filesz, memsz, alignment = record
            if p_type != 1:
                continue
            loads += 1
            if filesz > memsz or offset + filesz > size:
                raise ValueError("invalid PT_LOAD size")
            if alignment < PAGE or alignment & (alignment - 1) or (offset - vaddr) % PAGE:
                raise ValueError(f"PT_LOAD not 16 KiB aligned (p_align=0x{alignment:x})")
        if not loads:
            raise ValueError("no loadable ELF segments")


def audit(root):
    root = root.resolve(strict=True)
    lib = root / "lib"
    if not lib.is_dir() or lib.is_symlink():
        raise ValueError("missing or linked lib directory")

    def ordinary(path):
        return path.is_file() and path.resolve() == path and not path.is_symlink()

    release = root / "release"
    modules = lib / "modules"
    if not ordinary(release) or not ordinary(modules) or not modules.stat().st_size:
        raise ValueError("missing ordinary release metadata or modules")
    if release.stat().st_size > 64 * 1024 or not re.search(
        r'^JAVA_VERSION="25(?:\.[0-9]+){0,3}"$',
        release.read_text(encoding="utf-8"),
        flags=re.MULTILINE,
    ):
        raise ValueError("expected release metadata for Java 25")
    errors = []
    for name in REQUIRED:
        if not ordinary(root / name):
            errors.append(f"{name}: required JVM library missing or linked")
    seen = 0
    for folder, dirs, names in os.walk(lib, followlinks=False):
        for name in list(dirs):
            path = Path(folder) / name
            if path.is_symlink():
                dirs.remove(name)
                errors.append(f"{path.relative_to(root)}: linked native directory")
        for name in names:
            if not name.endswith(".so"):
                continue
            path = Path(folder) / name
            try:
                if not ordinary(path):
                    raise ValueError("not an ordinary file")
                inspect_elf(path)
            except (OSError, ValueError) as error:
                errors.append(f"{path.relative_to(root)}: {error}")
            seen += 1
    return seen, sorted(errors)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runtime", type=Path)
    args = parser.parse_args()
    try:
        count, errors = audit(args.runtime)
    except (OSError, ValueError) as error:
        print(f"REJECTED: {error}", file=sys.stderr)
        return 1
    if errors:
        print(f"REJECTED: {len(errors)} problems across {count} ELF libraries.", file=sys.stderr)
        print("\n".join(errors), file=sys.stderr)
        return 1
    print(f"Static ELF checks passed for {count} libraries; device boot remains unverified.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
