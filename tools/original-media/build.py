#!/usr/bin/env python3
"""Build a Horizon resource overlay from procedural pixels and synthesized audio only."""
from array import array
from io import BytesIO
from pathlib import Path
import argparse
import hashlib
import json
import math
import random
import struct
import subprocess
import sys
import wave
import zipfile
import zlib

from items import ITEMS, item_pixel
from surfaces import TEXTURES as SURFACES, surface_pixel
from terrain import TEXTURES as TERRAIN, terrain_pixel

SIZE = 16
RATE = 24000
TEXTURES = (
    "stone", "cobblestone", "dirt", "grass_block_top", "grass_block_side",
    "grass_block_side_overlay", "sand", "oak_log", "oak_log_top", "oak_planks",
    *TERRAIN, *SURFACES,
)
MATERIALS = {"stone": (420, 1630), "gravel": (270, 1990), "grass": (165, 3100),
             "sand": (135, 2500), "wood": (220, 1210)}
ACTIONS = ("step", "place", "break")


def rng(key):
    return random.Random(int.from_bytes(hashlib.sha256(key.encode()).digest()[:8], "big"))


def rgb(color, shade):
    return tuple(max(0, min(255, v + int(shade))) for v in color)


def turf_height(x):
    return (3, 5, 5, 4, 3, 4, 6, 5, 4, 3, 3, 4, 6, 5, 4, 3)[x]


def texture_keys():
    """The exact native loader and ZIP keys; never infer type from basename."""
    return tuple(f"block/{n}.png" for n in TEXTURES) + tuple(f"item/{n}.png" for n in ITEMS)


def pixels(name, family="block"):
    rand = rng(name if family == "block" else f"{family}/{name}")
    for y in range(SIZE):
        for x in range(SIZE):
            jitter = rand.randint(-9, 9)
            opacity = 255
            if family == "item":
                color, shade, opacity = item_pixel(name, x, y, jitter)
            elif name in ("dirt", "grass_block_side"):
                color = (119, 87, 62)
                shade = jitter + (16 if (x + 2 * y) % 17 < 3 else 0)
                if name == "grass_block_side" and y < turf_height(x):
                    # Neutral here: the matching overlay adds biome-dependent color.
                    color, shade = (104, 104, 104), 12 + jitter
            elif name == "grass_block_side_overlay":
                color, shade = (149, 149, 149), jitter
                opacity = 255 if y < turf_height(x) else 0
            elif name == "grass_block_top":
                # Horizon applies the biome tint to grayscale grass.
                color, shade = (146, 146, 146), jitter + (17 if (x + 7 * y) % 13 < 4 else 0)
            elif name == "sand":
                color, shade = (218, 198, 155), jitter // 2 + (9 if (x + 4 * y) % 17 == 0 else 0)
            elif name == "stone":
                color, shade = (133, 134, 133), jitter + 7 * math.cos((x - 2 * y) * math.tau / 16)
            elif name == "cobblestone":
                col = (x + 3 * (y // 5)) % SIZE
                color, shade = (125, 127, 125), jitter
                if y in (0, 5, 10) or col in (3, 9):
                    shade -= 34
                elif y in (1, 6, 11) or col in (4, 10):
                    shade += 18
            elif name == "oak_log":
                color = (106, 77, 48)
                shade = jitter + 13 * math.cos(x * math.tau / 4) + (10 if (x + y // 4) % 7 == 0 else 0)
            elif name == "oak_log_top":
                radius = math.hypot((x - 7) * .94, (y - 8) * 1.07)
                color = (159, 119, 72) if radius < 7.4 else (98, 70, 43)
                shade = jitter + (19 if int(radius * 1.35) % 3 == 1 else 0)
            elif name == "oak_planks":  # plank courses with staggered end grain
                color, shade = (170, 127, 76), jitter // 2
                if y % 4 == 0 or (x + 4 * (y // 4)) % 16 == 0:
                    shade -= 32
                elif y % 4 == 1:
                    shade += 9
            else:
                sample = terrain_pixel(name, x, y, jitter)
                if sample is not None:
                    color, shade = sample
                else:
                    surface = surface_pixel(name, x, y, jitter)
                    if surface is None:
                        raise ValueError(f"No Relief pattern for {name}")
                    color, shade, opacity = surface
            yield (*rgb(color, shade), opacity)


def png(name, family="block"):
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    data = bytes(ch for pixel in pixels(name, family) for ch in pixel)
    scan = b"".join(b"\0" + data[i:i+SIZE*4] for i in range(0, len(data), SIZE*4))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", SIZE, SIZE, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(scan, 9)) + chunk(b"IEND", b""))


def solo_textures(destination):
    """Emit the authored PNGs plus compile-time keys for the real solo renderer."""
    destination.mkdir(parents=True, exist_ok=True)
    lines = ["const TEXTURES: &[(&str, &[u8])] = &["]
    for key in texture_keys():
        family, file = key.split("/")
        output = destination / key
        output.parent.mkdir(exist_ok=True)
        output.write_bytes(png(file.removesuffix(".png"), family))
        lines.append(f'    ("assets/minecraft/textures/{key}", include_bytes!("{key}")),')
    (destination / "textures.rs").write_text("\n".join(lines + ["];"]) + "\n")



def demo_atlas():
    """RGBA layers consumed by the shared Android/VR creative test renderer."""
    top = list(pixels("grass_block_top"))
    side = list(pixels("grass_block_side"))
    top = [(*tuple(v * c // 255 for c in (114, 198, 83)), a) for v, _, _, a in top]
    side = [(*tuple(r * c // 255 for c in (124, 208, 96)), a)
            if y // SIZE < turf_height(y % SIZE) else (r, g, b, a)
            for y, (r, g, b, a) in enumerate(side)]
    layers = (top, side, pixels("dirt"), pixels("stone"), pixels("oak_log"),
              pixels("oak_log_top"), pixels("oak_planks"))
    return bytes(c for layer in layers for pixel in layer for c in pixel)


def impact(material, action, take):
    rand = rng(f"{material}/{action}/{take}")
    body, grit = MATERIALS[material]
    body *= rand.uniform(.87, 1.13)
    grit *= rand.uniform(.88, 1.12)
    duration, decay, level = {"step": (.16, 29, .41), "place": (.13, 36, .59),
                              "break": (.28, 17, .67)}[action]
    previous = smooth = 0
    values = array("h")
    for frame in range(int(duration * RATE)):
        t = frame / RATE
        white = rand.uniform(-1, 1)
        smooth += .17 * (white - smooth)
        detail = white - previous
        previous = white
        thud = math.sin(math.tau * (body * t - 10 * t * t)) * math.exp(-50 * t)
        scrape = .52 * smooth + .24 * detail * math.cos(math.tau * grit * t)
        if action == "break":
            scrape *= .7 + .25 * math.sin(math.tau * 30 * t + take) ** 2
        env = min(1., t / .004, (duration - t) / .012) * math.exp(-decay * t)
        signal = level * env * (.48 * thud + scrape)
        values.append(round(max(-.98, min(.98, signal)) * 32767))
    if sys.byteorder != "little":
        values.byteswap()
    pcm = BytesIO()
    with wave.open(pcm, "wb") as w:
        w.setparams((1, 2, RATE, 0, "NONE", "not compressed"))
        w.writeframes(values.tobytes())
    return pcm.getvalue()


def encode(pcm, ffmpeg):
    return subprocess.run([ffmpeg, "-nostdin", "-v", "error", "-f", "wav", "-i", "pipe:0",
                           "-c:a", "libvorbis", "-q:a", "3", "-map_metadata", "-1",
                           "-fflags", "+bitexact", "-flags:a", "+bitexact", "-f", "ogg", "pipe:1"],
                          input=pcm, capture_output=True, check=True).stdout


def write_pack(destination, ffmpeg):
    entries = {"pack.mcmeta": json.dumps({"pack": {"description": "Horizon • Relief (preview)",
                                                   "min_format": [97, 1], "max_format": [97, 1]}})}
    events = {}
    for key in texture_keys():
        family, file = key.split("/")
        entries[f"assets/minecraft/textures/{key}"] = png(file.removesuffix(".png"), family)
    for material in MATERIALS:
        for action in ACTIONS:
            names = [f"relief:blocks/{material}/{action}{take}" for take in (1, 2, 3)]
            events[f"block.{material}.{action}"] = {"replace": True, "sounds": names}
            for take, name in enumerate(names, 1):
                entries[f"assets/{name.replace(':', '/sounds/')}.ogg"] = encode(impact(material, action, take), ffmpeg)
    entries["assets/minecraft/sounds.json"] = json.dumps(events, indent=2)
    entries["README.txt"] = ("Horizon Relief preview. All included pixels and waves are synthesized by build.py.\n"
                             "No Minecraft media files are included. This is a partial overlay, not a game.\n")
    with zipfile.ZipFile(destination, "x", compression=zipfile.ZIP_DEFLATED) as out:
        for name, content in sorted(entries.items()):
            # Fixed ZIP metadata; do not capture source paths or timestamps.
            out.writestr(zipfile.ZipInfo(name), content, compress_type=zipfile.ZIP_DEFLATED)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("destination", type=Path)
    cli.add_argument("--ffmpeg", default="ffmpeg")
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--demo-atlas", action="store_true")
    mode.add_argument("--solo-textures", action="store_true")
    args = cli.parse_args()
    if args.demo_atlas:
        args.destination.write_bytes(demo_atlas())
    elif args.solo_textures:
        solo_textures(args.destination)
    else:
        write_pack(args.destination, args.ffmpeg)
