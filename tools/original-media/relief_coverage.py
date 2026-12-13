#!/usr/bin/env python3
"""Measure Relief coverage using file names only from a prepared Horizon folder."""

import argparse
from collections import Counter
import json
import os
from pathlib import Path

from build import TEXTURES


def texture_paths(prepared):
    """Enumerate the base textures, without opening images or following links."""
    if not (prepared / "horizon-resources.json").is_file():
        raise ValueError("expected a prepared Horizon folder (horizon-resources.json)")
    root = prepared / "assets" / "minecraft" / "textures"
    if root.is_symlink() or not root.is_dir():
        raise ValueError("missing base textures directory")
    result = set()
    for current, dirs, names in os.walk(root, followlinks=False):
        directory = Path(current)
        dirs[:] = sorted(n for n in dirs if not (directory / n).is_symlink())
        for name in names:
            image = directory / name
            if name.endswith(".png") and not image.is_symlink() and image.is_file():
                result.add(image.relative_to(root).as_posix())
    if not result:
        raise ValueError("no base textures found; refusing to report an empty pass")
    return result


def compare(prepared):
    base = texture_paths(prepared)
    relief = {f"block/{name}.png" for name in TEXTURES}
    matched = base & relief
    missing = base - relief
    # Keep lists stable and portable. They contain resource keys, not local paths.
    return {
        "base": len(base),
        "relief": len(matched),
        "fallback": len(missing),
        "fallback_by_family": dict(sorted(Counter(
            name.split("/")[0] if "/" in name else "(root)" for name in missing
        ).items())),
        "missing": sorted(missing),
        "unused_relief_keys": sorted(relief - base),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("prepared", type=Path)
    parser.add_argument("--require-complete", action="store_true",
                        help="fail if any base PNG has no original Relief replacement")
    args = parser.parse_args()
    try:
        report = compare(args.prepared)
    except (OSError, ValueError) as error:
        parser.exit(2, f"{error}\n")
    print(json.dumps(report, indent=2))
    return int(args.require_complete and report["fallback"] != 0)


if __name__ == "__main__":
    raise SystemExit(main())
