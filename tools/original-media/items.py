"""Small original item sprites in the same bright-edged Relief style."""

TOOL_METAL = {
    "wooden": (157, 111, 63), "stone": (136, 140, 136),
    "iron": (191, 207, 204), "golden": (222, 172, 65),
    "diamond": (70, 192, 176), "netherite": (95, 78, 99),
}
TOOLS = ("pickaxe", "axe", "shovel", "hoe", "sword")
INGOTS = {
    "iron_ingot": (188, 204, 207), "gold_ingot": (221, 175, 73),
    "copper_ingot": (196, 118, 82), "netherite_ingot": (106, 92, 113),
}
GEMS = {
    "coal": ((59, 58, 64), 5, 6), "charcoal": ((75, 58, 52), 5, 6),
    "diamond": ((72, 198, 180), 5, 6), "emerald": ((60, 170, 109), 4, 6),
    "lapis_lazuli": ((80, 107, 197), 5, 5), "quartz": ((206, 192, 173), 4, 6),
    "amethyst_shard": ((168, 111, 206), 3, 6),
}
ITEMS = (
    *(f"{material}_{tool}" for material in TOOL_METAL for tool in TOOLS),
    *INGOTS, *GEMS, "stick",
)


def item_pixel(name, x, y, jitter):
    # Rotate into a fixed diagonal coordinate system: along the handle and
    # across it. Each tool's silhouette is distinct even without its colors.
    axis, side = x - y, x + y - 15
    material, _, tool = name.partition("_")
    if material in TOOL_METAL and tool in TOOLS:
        head = False
        if tool == "pickaxe":
            head = (2 <= axis <= 8 and abs(side) <= 6 and
                    (axis + abs(side) // 2 >= 6))
        elif tool == "axe":
            head = (1 <= axis <= 7 and -6 <= side <= 2 and
                    (axis - side >= 1))
        elif tool == "shovel":
            head = 2 <= axis <= 9 and abs(side) <= 3 - abs(axis - 6) // 2
        elif tool == "hoe":
            head = 3 <= axis <= 7 and -5 <= side <= 2
        elif tool == "sword":
            head = (axis == 0 and abs(side) <= 4 or
                    1 <= axis <= 12 and abs(side) <= (2 if axis <= 9 else 1))
        if head:
            shade = (23 if (side <= -2 or axis in (7, 11)) else -16 if side > 1 else 0)
            return TOOL_METAL[material], shade + jitter // 2, 255
        if -12 <= axis <= 5 and abs(side) <= 1:
            stop = -1 if tool == "sword" else 4
            if axis <= stop:
                return (121, 84, 55), (15 if side < 0 else -8) + jitter // 2, 255
    if name == "stick" and -12 <= axis <= 9 and abs(side) <= 1:
        return (139, 99, 60), (11 if side < 0 else -7) + jitter, 255
    if name in INGOTS:
        row = y - 5
        col = x - (6 - row // 2)
        if 0 <= row <= 6 and 0 <= col <= (7 if row in (0, 6) else 9):
            shade = 27 if row <= 1 else -24 if row >= 5 or col in (0, 8, 9) else 0
            return INGOTS[name], shade + jitter // 2, 255
    if name in GEMS:
        color, rx, ry = GEMS[name]
        dx, dy = x - 7, y - 7
        if abs(dx) * ry + abs(dy) * rx <= (rx * ry + 6):
            shade = 22 if dx + 2 * dy < -4 else -22 if dx - dy > 2 else 4
            if name in {"coal", "charcoal"}:
                shade += (x * 3 + y * 7) % 17 - 8
            return color, shade + jitter // 2, 255
    return (0, 0, 0), 0, 0
