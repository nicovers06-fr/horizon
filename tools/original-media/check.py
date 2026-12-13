#!/usr/bin/env python3
"""Build once in a clean directory and verify every resource by decoding it."""
from io import BytesIO
from pathlib import Path
import hashlib
import json
import struct
import subprocess
import tempfile
import wave
import zipfile

from build import ACTIONS, ITEMS, MATERIALS, SIZE, TEXTURES, demo_atlas, impact, pixels, solo_textures, texture_keys, write_pack

with tempfile.TemporaryDirectory() as work:
    path = Path(work) / "preview.zip"
    write_pack(path, "ffmpeg")
    built_in = Path(work) / "solo-relief"
    solo_textures(built_in)
    bindings = (built_in / "textures.rs").read_text()
    assert len(demo_atlas()) == 7 * SIZE * SIZE * 4
    assert len(list(built_in.rglob("*.png"))) == len(texture_keys())
    assert len(set(TEXTURES)) == len(TEXTURES)
    assert {"gravel", "diamond_ore", "deepslate_gold_ore", "dark_oak_log_top", "birch_planks"} <= set(TEXTURES)
    for name in ("oak_leaves", "cherry_leaves", "poppy", "white_tulip"):
        assert {a for *_, a in pixels(name)} == {0, 255}, name
    for name in ("bricks", "sandstone_top", "rooted_dirt"):
        assert {a for *_, a in pixels(name)} == {255}, name
    for item in ITEMS:
        alpha = [a for *_, a in pixels(item, "item")]
        assert set(alpha) == {0, 255} and 5 <= alpha.count(255) <= 125, item
    fingerprints = set()
    with zipfile.ZipFile(path) as archive:
        assert archive.testzip() is None
        events = json.loads(archive.read("assets/minecraft/sounds.json"))
        assert set(events) == {f"block.{m}.{a}" for m in MATERIALS for a in ACTIONS}
        for key in texture_keys():
            png = archive.read(f"assets/minecraft/textures/{key}")
            assert (built_in / key).read_bytes() == png
            fingerprints.add(hashlib.sha256(png).digest())
            assert f'include_bytes!("{key}")' in bindings
            assert struct.unpack_from(">IIBB", png, 16) == (SIZE, SIZE, 8, 6)
            subprocess.run(["ffmpeg", "-v", "error", "-f", "image2pipe", "-vcodec", "png",
                            "-i", "pipe:0", "-f", "null", "-"], input=png, check=True)
        assert len(fingerprints) == len(texture_keys()), "distinct surfaces must not share a placeholder"
        for event, sounds in events.items():
            assert sounds["replace"] is True and len(sounds["sounds"]) == 3
            for name in sounds["sounds"]:
                namespace, path = name.split(":")
                ogg = archive.read(f"assets/{namespace}/sounds/{path}.ogg")
                result = subprocess.run(["ffmpeg", "-v", "error", "-f", "ogg", "-i", "pipe:0",
                                         "-f", "s16le", "pipe:1"], input=ogg,
                                        capture_output=True, check=True)
                samples = struct.unpack(f"<{len(result.stdout) // 2}h", result.stdout)
                assert 2400 <= len(samples) <= 7400 and 800 <= max(map(abs, samples)) < 24000, name
        assert len(archive.namelist()) == len(texture_keys()) + 3 * len(events) + 3
        assert impact("stone", "break", 1) != impact("stone", "break", 2)
        with wave.open(BytesIO(impact("stone", "break", 1))) as w:
            assert w.getnchannels() == 1
        print(f"Decoded {len(texture_keys())} RGBA textures and {3 * len(events)} mono Vorbis clips.")
