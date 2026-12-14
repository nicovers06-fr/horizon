"""Original Relief masonry and plant tiles, drawn directly at 16×16."""

from math import cos, sin, tau

# Gray leaf tiles are tinted by the model. The colored species retain color
# when the renderer samples the texture without a biome color.
LEAVES = {
    "oak_leaves": ((154, 154, 154), 3),
    "birch_leaves": ((174, 174, 174), 5),
    "spruce_leaves": ((124, 124, 124), 7),
    "jungle_leaves": ((140, 140, 140), 9),
    "acacia_leaves": ((163, 163, 163), 11),
    "dark_oak_leaves": ((126, 126, 126), 13),
    "mangrove_leaves": ((149, 149, 149), 15),
    "cherry_leaves": ((191, 102, 139), 17),
    "azalea_leaves": ((74, 109, 65), 19),
    "flowering_azalea_leaves": ((89, 113, 69), 21),
    "pale_oak_leaves": ((148, 157, 145), 23),
}
EARTH = {
    "rooted_dirt": (120, 87, 67), "coarse_dirt": (111, 84, 66),
    "podzol_top": (108, 79, 56), "podzol_side": (126, 91, 62),
    "mycelium_top": (111, 97, 114), "mycelium_side": (104, 81, 69),
    "moss_block": (84, 117, 55), "mud": (83, 75, 74),
    "packed_mud": (146, 113, 91), "smooth_stone": (157, 156, 147),
    "smooth_stone_slab_side": (150, 150, 143),
}
BRICKS = {
    "bricks": ((150, 81, 69), (130, 113, 99), 4, 8),
    "stone_bricks": ((133, 134, 129), (85, 88, 85), 8, 8),
    "mossy_stone_bricks": ((126, 130, 113), (78, 90, 72), 8, 8),
    "cracked_stone_bricks": ((132, 130, 121), (92, 83, 76), 8, 8),
    "mud_bricks": ((157, 122, 91), (104, 82, 71), 4, 8),
    "mossy_cobblestone": ((104, 124, 91), (74, 86, 67), 5, 6),
    "polished_granite": ((147, 101, 92), (118, 80, 74), 16, 16),
    "polished_diorite": ((191, 182, 170), (154, 146, 139), 16, 16),
    "polished_andesite": ((140, 137, 131), (111, 110, 110), 16, 16),
    "deepslate_bricks": ((73, 71, 83), (39, 38, 48), 8, 8),
    "deepslate_tiles": ((64, 62, 70), (33, 36, 44), 4, 4),
    "tuff_bricks": ((108, 107, 90), (69, 78, 66), 4, 8),
}
SANDSTONE = {
    f"{family}{part}": (color, part)
    for family, color in (("sandstone", (203, 180, 130)), ("red_sandstone", (169, 97, 52)))
    for part in ("", "_top", "_bottom")
}
FLOWERS = {
    # (petals, center, blossom x/y, spread)
    "poppy": ((184, 51, 57), (89, 44, 49), 7, 5, 3),
    "dandelion": ((238, 190, 64), (171, 120, 49), 9, 6, 3),
    "blue_orchid": ((82, 172, 201), (192, 214, 209), 6, 5, 4),
    "allium": ((176, 113, 185), (124, 68, 139), 8, 4, 4),
    "azure_bluet": ((213, 227, 233), (210, 168, 87), 8, 6, 2),
    "cornflower": ((83, 121, 205), (65, 73, 137), 6, 5, 3),
    "oxeye_daisy": ((227, 225, 209), (208, 156, 67), 8, 4, 3),
    "red_tulip": ((196, 69, 68), (132, 54, 59), 8, 5, 3),
    "pink_tulip": ((209, 113, 148), (158, 69, 107), 9, 5, 3),
    "white_tulip": ((220, 220, 206), (179, 187, 176), 7, 5, 3),
    "orange_tulip": ((219, 136, 65), (161, 83, 44), 8, 5, 3),
}

TEXTURES = (*LEAVES, *EARTH, *BRICKS, *SANDSTONE, *FLOWERS)


def surface_pixel(name, x, y, jitter):
    if name in LEAVES:
        color, phase = LEAVES[name]
        # Offset clusters with staggered vein direction and small clearings.
        row, axis = divmod(y + (x // 5) * 2 + phase, 6)
        cell = (x + (row % 2) * 3 + phase) % 7
        across = abs(cell - 3)
        clear = across + abs(axis - 2) >= 5
        shade = 14 - 5 * across + (9 if axis in (1, 2) else -8) + jitter
        if name == "flowering_azalea_leaves" and (x + 5 * y) % 31 < 4 and not clear:
            color = (198, 111, 156)
        return color, shade, 0 if clear else 255
    if name in EARTH:
        color = EARTH[name]
        pebbles = (5 * x + 7 * y + x * y % 13) % 23
        shade = jitter + 7 * sin((x + 3 * y) * tau / 16) + (9 if pebbles < 4 else 0)
        if name == "rooted_dirt" and (x * 3 + y + y // 3) % 26 == 2:
            color = (162, 119, 89)
        if name.endswith("_side") and y < 3 + (x // 3) % 2 and name != "smooth_stone_slab_side":
            color = EARTH[name.replace("_side", "_top")]
        if name == "smooth_stone_slab_side":
            shade += {7: -13, 0: -16, 1: 9}.get(y % 8, 0)
        return color, shade, 255
    if name in BRICKS:
        body, mortar, h, width = BRICKS[name]
        row, height = divmod(y, h)
        col = (x + (row % 2) * (width // 2)) % width
        if height == 0 or col == 0:
            return mortar, jitter // 2, 255
        stain = cos((x * 3 + y) * tau / 16)
        chipped = name.startswith("cracked") and x == (5 + y // 2) % 16
        return (mortar if chipped else body), jitter + 6 * stain + (9 if height == 1 or col == 1 else 0), 255
    if name in SANDSTONE:
        color, part = SANDSTONE[name]
        band = (y + (x // 5) % 2) % 8
        edge = band in (5, 6) if not part else (x * 3 + y * 5) % 17 < 3
        return color, jitter // 2 + (10 if edge else -3), 255
    if name in FLOWERS:
        petal, center, cx, cy, spread = FLOWERS[name]
        dx, dy = abs(x - cx), abs(y - cy)
        if dx + dy <= 1:
            return center, jitter, 255
        if dx + dy <= spread or dx == dy == 2 and spread > 2:
            return petal, jitter + (8 if y < cy else -4), 255
        if y >= cy and (x == cx + (y - cy) // 5 or y in (11, 12) and dx <= 2):
            return (69, 113, 66), jitter, 255
        return (0, 0, 0), 0, 0
    return None
