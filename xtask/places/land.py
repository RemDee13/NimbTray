"""Writes crates/nimb-core/data/land.txt from the file ne_110m_land.shp of Natural Earth.

    python3 -I xtask/places/land.py <folder with ne_110m_land.shp>

Natural Earth (https://www.naturalearthdata.com) is in the public domain. A dot of the map covers
more than two degrees, so corners that move a coast by less than a quarter of one are left out.
"""

import math
import pathlib
import struct
import sys

DATA = pathlib.Path(__file__).resolve().parent.parent.parent / "crates/nimb-core/data"
SOUTH = -56
TOLERANCE = 0.25
# Square degrees. Smaller islands get their dot from a city of the list.
SMALLEST = 0.8


def rings(data):
    at = 100
    while at < len(data):
        length = 2 * struct.unpack(">i", data[at + 4 : at + 8])[0]
        shape = data[at + 8 : at + 8 + length]
        at += 8 + length
        parts, count = struct.unpack("<2i", shape[36:44])
        starts = [*struct.unpack(f"<{parts}i", shape[44 : 44 + 4 * parts]), count]
        numbers = struct.unpack(f"<{2 * count}d", shape[44 + 4 * parts : 44 + 4 * parts + 16 * count])
        points = list(zip(numbers[::2], numbers[1::2]))
        yield from (points[start:end] for start, end in zip(starts, starts[1:]))


def area(ring):
    return abs(sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(ring, ring[1:]))) / 2


def simpler(line):
    """The corners without which the line would move too far (Douglas and Peucker)."""
    if len(line) < 3:
        return line
    (x, y), (to_x, to_y) = line[0], line[-1]
    length = math.hypot(to_x - x, to_y - y)

    def off(point):
        if length == 0:
            return math.hypot(point[0] - x, point[1] - y)
        return abs((to_x - x) * (y - point[1]) - (x - point[0]) * (to_y - y)) / length

    worst = max(range(1, len(line) - 1), key=lambda index: off(line[index]))
    if off(line[worst]) < TOLERANCE:
        return [line[0], line[-1]]
    return simpler(line[: worst + 1])[:-1] + simpler(line[worst:])


def number(value):
    return f"{value:.1f}".removesuffix(".0").replace("-0", "0") if abs(value) < 0.05 else f"{value:.1f}".removesuffix(".0")


def main(folder):
    data = (pathlib.Path(folder) / "ne_110m_land.shp").read_bytes()
    lines = []
    for ring in rings(data):
        if max(y for _, y in ring) < SOUTH or area(ring) < SMALLEST:
            continue
        corners = simpler(ring)[:-1]
        lines.append(" ".join(f"{number(x)},{number(y)}" for x, y in corners))
    (DATA / "land.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(len(lines), "outlines", sum(line.count(",") for line in lines), "corners", file=sys.stderr)


main(sys.argv[1])
