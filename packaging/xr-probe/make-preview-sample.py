#!/usr/bin/env python3
"""Generate an original, tiny Anvil scene for the XR reader (no game assets)."""

import argparse
import re
import struct
import zlib
from pathlib import Path


def nbt_string(value):
    encoded = value.encode("ascii")
    return struct.pack(">H", len(encoded)) + encoded


def field(tag, name, value):
    return bytes([tag]) + nbt_string(name) + value


def sequence(tag, values):
    return struct.pack(">Bi", tag, len(values)) + b"".join(values)


def block(name):
    return field(8, "Name", nbt_string("minecraft:" + name)) + b"\0"


def region(cx, cz, version):
    # This fixture crosses both signed region boundaries. Make an asymmetric
    # stone wall with two grass pillars on a patterned floor near spawn.
    words = [0] * 256
    for i in range(4096):
        x, y, z = (i & 15) + 16 * cx, i >> 8, ((i >> 4) & 15) + 16 * cz
        material = 0
        if y == 0:
            material = 1 if (x + z) % 4 else 3
        if z == -8 and -4 <= x <= 4 and 1 <= y <= (3 if x % 2 == 0 else 2):
            material = 2
        if (x, z) in {(-4, -4), (3, -5)} and 1 <= y <= 3:
            material = 1
        words[i // 16] |= material << ((i % 16) * 4)
    palette = [block(name) for name in ("air", "grass_block", "stone", "dirt")]
    states = field(9, "palette", sequence(10, palette))
    states += field(12, "data", struct.pack(">i256Q", len(words), *words))
    section = field(1, "Y", bytes([4])) + field(10, "block_states", states + b"\0") + b"\0"
    root = b"\x0a\0\0"
    for name, value in (("DataVersion", version), ("xPos", cx), ("zPos", cz)):
        root += field(3, name, struct.pack(">i", value))
    root += field(9, "sections", sequence(10, [section])) + b"\0"
    compressed = zlib.compress(root)
    record = struct.pack(">IB", len(compressed) + 1, 2) + compressed
    header = bytearray(8192)
    slot = (cx & 31) + (cz & 31) * 32
    sectors = (len(record) + 4095) // 4096
    struct.pack_into(">I", header, slot * 4, (2 << 8) | sectors)
    return bytes(header) + record.ljust(sectors * 4096, b"\0")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="directory to create; must not exist")
    args = parser.parse_args()
    version_file = Path(__file__).resolve().parents[2] / "crates/horizon-core/src/version.rs"
    version = int(re.search(r"pub const DATA_VERSION: i32 = (\d+);", version_file.read_text())[1])
    out = args.destination
    out.mkdir()
    (out / "region").mkdir()
    for x in (-1, 0):
        for z in (-1, 0):
            (out / "region" / f"r.{x}.{z}.mca").write_bytes(region(x, z, version))
    (out / "origin.txt").write_text("0 64 0\n", encoding="ascii")


if __name__ == "__main__":
    main()
