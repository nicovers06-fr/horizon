"""Original 16×16 Relief terrain and timber patterns. No external inputs."""

import math

MINERALS = {
    "granite": (151, 105, 94), "diorite": (190, 185, 176),
    "andesite": (139, 137, 130), "tuff": (108, 108, 91),
    "calcite": (208, 206, 191), "deepslate": (73, 72, 81),
    "bedrock": (70, 67, 65), "obsidian": (42, 30, 59),
    "gravel": (126, 118, 111), "clay": (141, 156, 169),
    "red_sand": (180, 103, 53), "snow": (227, 237, 241),
    "netherrack": (109, 57, 57), "blackstone": (62, 54, 68),
    "end_stone": (196, 193, 145),
}
ORES = {
    "coal_ore": (52, 48, 47), "iron_ore": (180, 139, 106),
    "copper_ore": (192, 106, 69), "gold_ore": (211, 170, 61),
    "redstone_ore": (184, 42, 47), "lapis_ore": (52, 79, 181),
    "diamond_ore": (62, 203, 189), "emerald_ore": (54, 175, 102),
}
TIMBERS = {
    "spruce": ((80, 57, 41), (139, 104, 70)),
    "birch": ((205, 198, 180), (200, 178, 126)),
    "jungle": ((95, 78, 57), (174, 124, 101)),
    "acacia": ((100, 91, 83), (177, 108, 76)),
    "dark_oak": ((66, 49, 39), (110, 75, 50)),
    "mangrove": ((95, 79, 66), (138, 64, 59)),
    "cherry": ((65, 39, 51), (208, 157, 151)),
    "pale_oak": ((142, 131, 126), (216, 208, 188)),
}

TEXTURES = (
    *MINERALS, "deepslate_top", *ORES, *("deepslate_" + n for n in ORES),
    *(f"{wood}_{part}" for wood in TIMBERS for part in ("log", "log_top", "planks")),
)


def terrain_pixel(name, x, y, jitter):
    """Return base color and relief displacement, or None outside this lot."""
    if name in MINERALS or name == "deepslate_top":
        color = MINERALS["deepslate" if name == "deepslate_top" else name]
        bands = math.cos((x + 3 * y) * math.tau / 16)
        grain = (5 * x + 7 * y + x * y % 11) % 17
        if name == "snow":
            return color, jitter // 4 + 2 * bands
        if name in ("clay", "red_sand"):
            return color, jitter // 2 + (9 if grain < 3 else 0)
        if name in ("deepslate", "blackstone"):
            return color, jitter + (12 if (y + x // 3) % 5 == 1 else -5)
        return color, jitter + (14 if grain < 4 else -4) + 4 * bands
    ore = name.removeprefix("deepslate_")
    if ore in ORES:
        dark = name != ore
        matrix = (74, 73, 81) if dark else (133, 134, 133)
        # Sparse, paired facets give veins an outline and a lit edge.
        distance = min(
            abs(x - cx) + abs(y - cy)
            for cx, cy in ((3, 5), (5, 6), (11, 3), (12, 4), (9, 12), (11, 11))
        )
        if distance <= 1:
            return ORES[ore], jitter + (15 if (x + y) % 3 == 0 else -8)
        return matrix, jitter + (-19 if distance == 2 else 4 * math.cos((x - 2 * y) * math.tau / 16))
    wood, sep, part = name.partition("_")
    if sep and wood in ("dark", "pale"):
        prefix, _, part = part.partition("_")
        wood += "_" + prefix
    if wood not in TIMBERS:
        return None
    bark, timber = TIMBERS[wood]
    if part == "log":
        mark = -68 if wood == "birch" and (x + 3 * y + y // 3) % 19 < 3 else 0
        return bark, jitter + 11 * math.cos((x + y // 5) * math.tau / 4) + mark
    if part == "log_top":
        r = math.hypot((x - 7) * .94, (y - 8) * 1.07)
        return (timber if r < 7.4 else bark), jitter + (17 if int(r * 1.47) % 3 == 1 else 0)
    if part == "planks":
        seam = y % 4 == 0 or (x + 5 * (y // 4)) % 16 == 0
        return timber, jitter // 2 + (-29 if seam else 9 if y % 4 == 1 else 0)
    return None
