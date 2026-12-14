#!/usr/bin/env python3
"""Generate an original, tiny Anvil scene for the XR reader (no game assets)."""

import argparse
import re
import struct
import zlib
import zipfile
from pathlib import Path


def nbt_string(value):
    encoded = value.encode("ascii")
    return struct.pack(">H", len(encoded)) + encoded


def field(tag, name, value):
    return bytes([tag]) + nbt_string(name) + value


def sequence(tag, values):
    return struct.pack(">Bi", tag, len(values)) + b"".join(values)


def block(name, properties=()):
    state = field(8, "Name", nbt_string("minecraft:" + name))
    if properties:
        contents = b"".join(field(8, key, nbt_string(value)) for key, value in properties)
        state += field(10, "Properties", contents + b"\0")
    return state + b"\0"


def relief_block(x, y, z):
    # A gentle descent due north from spawn, then a high arch and asymmetric
    # lookout. All geometry and textures are original preview fixtures.
    half = -min(8, max(0, -z - 1) // 2)
    full, slab = divmod(half, 2)
    if -9 <= y < full:
        return 1 if y == full - 1 and not slab else 3
    if y == full and slab:
        return 7
    if z == -19 and -4 <= x <= 4 and (
        (abs(x) >= 3 and full <= y <= 8) or 7 <= y <= 8
    ):
        return 2
    if 5 <= x <= 7 and -25 <= z <= -23 and full <= y <= 18:
        border = x != 6 or z != -24
        if border and (y % 4 != 2 or (x + z) % 2 == 0):
            return 2 if y != 18 else 4
    return 0


def chunk_bytes(cx, cz, version, imported=False, grid=False, relief=False, sides=False):
    # This fixture crosses both signed region boundaries. Make an asymmetric
    # stone wall and an oak frame on a patterned floor near spawn.
    words = [0] * 256
    for i in range(4096):
        x, y, z = (i & 15) + 16 * cx, i >> 8, ((i >> 4) & 15) + 16 * cz
        material = 0
        if y == 0:
            material = 1 if (x + z) % 4 else 3
        if cz <= -2:
            # Distinct repeated trail markers with clear room between them.
            offset = z % 16
            if y == 0 and (-1 <= x <= 0 or offset == 8):
                material = 2 if cz % 2 == 0 else 3
            if offset == 8 and x in (-4, 4) and 1 <= y <= (2 + abs(cz) % 3):
                material = 4 if cz % 2 == 0 else 2
            if offset == 3 and x in (-5, 5) and 1 <= y <= 2:
                material = 4
        if z == -8 and -4 <= x <= 4 and x not in (2, 3) and 1 <= y <= (3 if x % 2 == 0 else 2):
            material = 2
        if (x, z) in {(-4, -5), (3, -5)} and 1 <= y <= 4:
            material = 4
        if z == -5 and y == 5 and -4 <= x <= 3:
            material = 5
        if x == 3 and y == 5 and -4 <= z <= -2:
            material = 6
        if -1 <= x <= 0 and y == 1:
            if z in (-2, -3, -7):
                material = 7
            elif z == -4:
                material = 8
            elif z == -5:
                material = 2
            elif z == -6:
                material = 9
        # Only the exported fixture has a wide stone entry arch.
        if imported and z == -3 and -4 <= x <= 4 and (
            (abs(x) == 4 and 1 <= y <= 4) or y == 4
        ):
            material = 2
        # Only the 2-D export has this portal, across the eastern chunk seam.
        if grid and x == 20 and -4 <= z <= 4 and (
            (abs(z) == 4 and 1 <= y <= 4) or y == 4
        ):
            material = 2
        if sides and x in (-29, -20, 20, 33) and -4 <= z <= 4 and (
            (abs(z) == 4 and 1 <= y <= 4) or y == 4
        ):
            material = (2 if x > 0 else 4) if y < 4 else (2 if x > 0 else 5)
        words[i // 16] |= material << ((i % 16) * 4)
    palette = [block(name) for name in ("air", "grass_block", "stone", "dirt")]
    palette += [block("oak_log", (("axis", axis),)) for axis in ("y", "x", "z")]
    palette.append(block("stone_slab", (("type", "bottom"), ("waterlogged", "false"))))
    for facing in ("north", "south"):
        palette.append(block("stone_stairs", (
            ("facing", facing), ("half", "bottom"), ("shape", "straight"), ("waterlogged", "false")
        )))
    def section(height, words):
        states = field(9, "palette", sequence(10, palette))
        states += field(12, "data", struct.pack(">i256Q", len(words), *words))
        return field(1, "Y", bytes([height])) + field(10, "block_states", states + b"\0") + b"\0"

    if relief:
        sections = []
        for sy in range(3, 6):
            relief_words = [0] * 256
            for i in range(4096):
                x = (i & 15) + 16 * cx
                y = (i >> 8) + sy * 16 - 65
                z = ((i >> 4) & 15) + 16 * cz
                relief_words[i // 16] |= relief_block(x, y, z) << ((i % 16) * 4)
            if any(relief_words):
                sections.append(section(sy, relief_words))
    else:
        sections = [section(4, words)]
    root = b"\x0a\0\0"
    for name, value in (("DataVersion", version), ("xPos", cx), ("zPos", cz)):
        root += field(3, name, struct.pack(">i", value))
    root += field(9, "sections", sequence(10, sections)) + b"\0"
    return zlib.compress(root)


def region(columns, rows, version, imported=False, grid=False, relief=False):
    header = bytearray(8192)
    data = bytearray()
    for cx in columns:
        for cz in rows:
            compressed = chunk_bytes(cx, cz, version, imported, grid, relief)
            record = struct.pack(">IB", len(compressed) + 1, 2) + compressed
            slot = (cx & 31) + (cz & 31) * 32
            sectors = (len(record) + 4095) // 4096
            offset = 2 + len(data) // 4096
            struct.pack_into(">I", header, slot * 4, (offset << 8) | sectors)
            data += record.ljust(sectors * 4096, b"\0")
    return bytes(header + data)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="directory to create; must not exist")
    parser.add_argument("--rust", action="store_true", help="generate a Rust source module instead")
    parser.add_argument("--stream", action="store_true", help="generate the full seven-row Anvil trail")
    parser.add_argument("--import-zip", action="store_true", help="write a distinctive headset import ZIP")
    parser.add_argument("--grid-zip", action="store_true", help="write a two-axis import ZIP")
    parser.add_argument("--editable-grid-zip", action="store_true", help="write an opt-in editable test ZIP")
    parser.add_argument("--relief-zip", action="store_true", help="write a multi-section valley preview ZIP")
    parser.add_argument("--sides", action="store_true", help="generate the bundled lateral chunks in Rust")
    args = parser.parse_args()
    if sum((args.rust, args.stream, args.import_zip, args.grid_zip, args.editable_grid_zip, args.relief_zip, args.sides)) > 1:
        parser.error("select only one output mode")
    version_file = Path(__file__).resolve().parents[2] / "crates/horizon-core/src/version.rs"
    version = int(re.search(r"pub const DATA_VERSION: i32 = (\d+);", version_file.read_text())[1])
    out = args.destination
    if args.grid_zip or args.editable_grid_zip or args.relief_zip:
        with zipfile.ZipFile(out, "x", compression=zipfile.ZIP_DEFLATED) as archive:
            format_marker = "horizon-anvil-editable-v1\n" if args.editable_grid_zip else "horizon-anvil-preview-v1\n"
            archive.writestr("horizon-preview.txt", format_marker)
            archive.writestr("origin.txt", "0 64 0 5 5 -9 20\n" if args.relief_zip else "0 64 0 5 5\n")
            for rx, xs in ((-1, range(-2, 0)), (0, range(0, 3))):
                for rz, zs in ((-1, range(-2, 0)), (0, range(0, 3))):
                    archive.writestr(f"region/r.{rx}.{rz}.mca", region(xs, zs, version, grid=True, relief=args.relief_zip))
        return
    if args.import_zip:
        with zipfile.ZipFile(out, "x", compression=zipfile.ZIP_DEFLATED) as archive:
            archive.writestr("horizon-preview.txt", "horizon-anvil-preview-v1\n")
            archive.writestr("origin.txt", "0 64 0 7\n")
            for x in (-1, 0):
                archive.writestr(f"region/r.{x}.-1.mca", region([x], range(-6, 0), version, True))
                archive.writestr(f"region/r.{x}.0.mca", region([x], [0], version, True))
        return
    if args.rust or args.sides:
        with out.open("w", encoding="ascii") as output:
            flag = "--sides" if args.sides else "--rust"
            output.write(f"// Generated by make-preview-sample.py {flag}. Original synthetic terrain.\n")
            output.write("pub(super) fn chunk(x: i32, z: i32) -> Option<&'static [u8]> {\n")
            output.write("    Some(match (x, z) {\n")
            for x in (-2, 1, 2) if args.sides else (-1, 0):
                for z in range(-6, 1):
                    data = chunk_bytes(x, z, version, sides=args.sides)
                    output.write(f"        ({x}, {z}) => &[\n")
                    for i in range(0, len(data), 13):
                        output.write("            " + ", ".join(str(b) for b in data[i:i+13]) + ",\n")
                    output.write("        ],\n")
            output.write("        _ => return None,\n    })\n}\n")
        return
    out.mkdir()
    (out / "region").mkdir()
    for x in (-1, 0):
        (out / "region" / f"r.{x}.-1.mca").write_bytes(
            region([x], range(-6 if args.stream else -1, 0), version)
        )
        (out / "region" / f"r.{x}.0.mca").write_bytes(region([x], [0], version))
    (out / "origin.txt").write_text("0 64 0 7\n" if args.stream else "0 64 0\n", encoding="ascii")


if __name__ == "__main__":
    main()
