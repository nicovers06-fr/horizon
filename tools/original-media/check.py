#!/usr/bin/env python3
"""Build once in a clean directory and verify every resource by decoding it."""
from io import BytesIO
from pathlib import Path
import json
import struct
import subprocess
import tempfile
import wave
import zipfile

from build import ACTIONS, MATERIALS, SIZE, TEXTURES, impact, write_pack

with tempfile.TemporaryDirectory() as work:
    path = Path(work) / "preview.zip"
    write_pack(path, "ffmpeg")
    with zipfile.ZipFile(path) as archive:
        assert archive.testzip() is None
        events = json.loads(archive.read("assets/minecraft/sounds.json"))
        assert set(events) == {f"block.{m}.{a}" for m in MATERIALS for a in ACTIONS}
        for texture in TEXTURES:
            png = archive.read(f"assets/minecraft/textures/block/{texture}.png")
            assert struct.unpack_from(">IIBB", png, 16) == (SIZE, SIZE, 8, 6)
            subprocess.run(["ffmpeg", "-v", "error", "-f", "image2pipe", "-vcodec", "png",
                            "-i", "pipe:0", "-f", "null", "-"], input=png, check=True)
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
        assert len(archive.namelist()) == len(TEXTURES) + 3 * len(events) + 3
        assert impact("stone", "break", 1) != impact("stone", "break", 2)
        with wave.open(BytesIO(impact("stone", "break", 1))) as w:
            assert w.getnchannels() == 1
        print(f"Decoded {len(TEXTURES)} RGBA textures and {3 * len(events)} mono Vorbis clips.")
