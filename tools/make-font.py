#!/usr/bin/env python3
"""Makes the fonts of the program.

    pip install fonttools skia-pathops pillow
    python tools/make-font.py CascadiaMono-Regular.ttf

- fonts/TaskmonConsole.ttf, for the classic console, which draws everything with a single font. Its letters are those of
  Cascadia Mono (ttf/static of its release 2407.24, without icons), by Microsoft, under the SIL Open Font License. That
  license asks for another name in a modified version.
- fonts/TaskmonSymbols.ttf, for Windows Terminal, which takes from it only what its own font lacks. It has no letters:
  everything in it is drawn here.

- fonts/logo.txt, which character of the logo goes in each cell, and fonts/logo-terminal.txt, their drawings for Windows
  Terminal. They use the places of the icons while the logo is on the screen.
- fonts/terminal.txt, for Windows Terminal without installing anything: the program sends it to the window, which keeps it
  in memory (DECDLD, the downloadable characters of the VT220). It has room for 96 of 16x32 dots.

The dots of the graphs, the ends of the labels, the corners and the icons are the same in both. None of them comes from
another font or from a logo. An installed font is never written over, so any change needs another VERSION.
"""
import math
import sys

import pathops
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont
from PIL import Image, ImageDraw, ImageFont

VERSION, CONSOLE_VERSION = 1, 2  # also in src/font.rs
CONSOLE, SYMBOLS = f"Taskmon Console {CONSOLE_VERSION}", f"Taskmon Symbols {VERSION}"
WIDTH, TOP, BOTTOM = 1200, 1900, -480  # of a cell
LEFT, RIGHT, ARROW = 0xE0B6, 0xE0B4, 0xE0B0  # where terminals expect them, as some draw these by themselves
FIRST_ICON = 0xE900
FIRST_LOGO = 0xEA00  # only in the font of the classic console
FIRST_DOTS = 0xEC00  # the 256 braille patterns, where no other font has them: src/tui.rs asks for them there


# Shapes, in a square from 0 to 100 with y going down.
def shape(draw):
    path = pathops.Path()
    pen = path.getPen()
    draw(pen)
    return path


def poly(*points):
    def draw(pen):
        pen.moveTo(points[0])
        for p in points[1:]:
            pen.lineTo(p)
        pen.closePath()
    return shape(draw)


def rect(x0, y0, x1, y1):
    return poly((x0, y0), (x1, y0), (x1, y1), (x0, y1))


def oval(x, y, rx, ry=None):
    ry = ry or rx
    def at(a, k=1.0):
        return x + rx * k * math.cos(a), y + ry * k * math.sin(a)
    def draw(pen):
        step = math.pi / 4
        pen.moveTo(at(0))
        for i in range(8):
            pen.qCurveTo(at((i + .5) * step, 1 / math.cos(step / 2)), at((i + 1) * step))
        pen.closePath()
    return shape(draw)


def add(*paths):
    out = pathops.Path()
    for p in paths:
        out = pathops.op(out, p, pathops.PathOp.UNION)
    return out


def cut(path, *others):
    return pathops.op(path, add(*others), pathops.PathOp.DIFFERENCE)


def both(a, b):
    return pathops.op(a, b, pathops.PathOp.INTERSECTION)


def soft(x0, y0, x1, y1, r):
    """Rectangle with round corners."""
    return add(rect(x0 + r, y0, x1 - r, y1), rect(x0, y0 + r, x1, y1 - r), *(oval(x, y, r) for x in (x0 + r, x1 - r) for y in (y0 + r, y1 - r)))


def line(width, *points):
    """Line of that width through the points, with round joints."""
    parts = [oval(x, y, width / 2) for x, y in points]
    for (ax, ay), (bx, by) in zip(points, points[1:]):
        d = math.hypot(bx - ax, by - ay)
        nx, ny = (ay - by) / d * width / 2, (bx - ax) / d * width / 2
        parts.append(poly((ax + nx, ay + ny), (bx + nx, by + ny), (bx - nx, by - ny), (ax - nx, ay - ny)))
    return add(*parts)


def ring(x, y, outer, inner):
    return cut(oval(x, y, outer), oval(x, y, inner))


def around(x, y, count, part):
    """The same part, turned around a center. Its points go from the center."""
    out = []
    for i in range(count):
        c, s = math.cos(2 * math.pi * i / count), math.sin(2 * math.pi * i / count)
        out.append(poly(*((x + a * c - b * s, y + a * s + b * c) for a, b in part)))
    return add(*out)


def star(x, y, outer, inner):
    return poly(*((x + r * math.sin(a), y - r * math.cos(a)) for i in range(10) for r, a in [(inner if i % 2 else outer, math.pi * i / 5)]))


def chip(inside):
    pins = [rect(*p) for t in (31, 50, 69) for p in ((t - 5, 0, t + 5, 20), (t - 5, 80, t + 5, 100), (0, t - 5, 20, t + 5), (80, t - 5, 100, t + 5))]
    return add(cut(soft(16, 16, 84, 84, 7), inside), *pins)


SHEET = cut(poly((14, 0), (60, 0), (88, 28), (88, 100), (14, 100)), poly((58, 10), (58, 32), (80, 32)))
# In the order of their codes: FIRST_ICON is the first one. The names are for people.
ICONS = {
    "processor": chip(cut(rect(32, 32, 68, 68), rect(43, 43, 57, 57))),
    "screen": add(cut(soft(0, 8, 100, 74, 7), rect(13, 21, 87, 61)), rect(42, 72, 58, 88), soft(24, 84, 76, 95, 5)),
    "memory": add(cut(soft(0, 24, 100, 66, 5), *(rect(x, 35, x + 16, 54) for x in (12, 42, 72))), *(rect(x, 64, x + 9, 80) for x in (5, 22, 39, 53, 70, 87))),
    "gear": cut(add(oval(50, 50, 35), around(50, 50, 8, [(28, -10), (50, -7), (50, 7), (28, 10)])), oval(50, 50, 15)),
    "disk": cut(soft(8, 4, 92, 96, 9), ring(50, 40, 27, 10), soft(60, 78, 82, 86, 4)),
    "waves": add(both(add(ring(50, 86, 82, 68), ring(50, 86, 53, 39)), poly((50, 92), (-50, -8), (150, -8))), oval(50, 83, 13)),
    "star": star(50, 54, 54, 23),
    "network of nodes": add(line(9, (50, 18), (17, 80), (83, 80), (50, 18)), oval(50, 17, 17), oval(17, 81, 17), oval(83, 81, 17)),
    "battery": add(cut(soft(0, 22, 90, 78, 8), rect(58, 34, 78, 66)), rect(88, 38, 100, 62)),
    "part of a circle": add(cut(oval(46, 54, 46), rect(46, 0, 100, 54)), both(oval(54, 46, 46), rect(54, 0, 100, 46))),
    "clock": add(ring(50, 50, 50, 37), line(11, (50, 24), (50, 52), (70, 62))),
    "globe": add(ring(50, 50, 50, 39), cut(oval(50, 50, 26, 50), oval(50, 50, 15, 50)), rect(6, 44, 94, 56)),
    "folder": add(soft(0, 10, 46, 50, 7), cut(soft(0, 22, 100, 90, 7), rect(12, 36, 100, 42))),
    "terminal": cut(soft(0, 6, 100, 94, 9), line(10, (20, 30), (40, 49), (20, 68)), rect(50, 65, 80, 75)),
    "code": add(line(13, (28, 22), (7, 50), (28, 78)), line(13, (72, 22), (93, 50), (72, 78)), line(11, (58, 14), (42, 86))),
    "music": add(oval(22, 80, 19, 16), oval(76, 70, 19, 16), rect(30, 14, 41, 80), rect(84, 4, 95, 70), poly((30, 14), (95, 4), (95, 26), (30, 36))),
    "game pad": cut(soft(0, 20, 100, 80, 26), rect(16, 45, 46, 55), rect(26, 35, 36, 65), oval(66, 60, 8), oval(81, 42, 8)),
    "conversation": cut(add(soft(0, 6, 100, 74, 13), poly((18, 70), (50, 70), (20, 98))), oval(25, 40, 8), oval(50, 40, 8), oval(75, 40, 8)),
    "branch": add(line(10, (24, 16), (24, 84)), line(10, (76, 28), (76, 44), (24, 62)), oval(24, 15, 15), oval(24, 85, 15), oval(76, 20, 15)),
    "shield": cut(add(poly((50, 0), (92, 14), (92, 50), (50, 50)), poly((50, 0), (8, 14), (8, 50), (50, 50)), both(oval(50, 48, 42, 54), rect(0, 48, 100, 110))), poly((50, 14), (80, 24), (80, 50), (74, 66), (50, 87))),
    "magnifier": add(ring(40, 40, 40, 27), line(17, (70, 70), (91, 91))),
    "window": cut(soft(0, 8, 100, 92, 8), rect(11, 32, 89, 81), rect(70, 16, 88, 23)),
    "camera": add(soft(0, 20, 66, 80, 10), poly((72, 44), (100, 22), (100, 78), (72, 56))),
    "play": poly((14, 2), (94, 50), (14, 98)),
    "sheet": cut(SHEET, rect(28, 46, 74, 54), rect(28, 62, 74, 70), rect(28, 78, 58, 86)),
    "bars": add(rect(2, 56, 22, 98), rect(28, 28, 48, 98), rect(54, 44, 74, 98), rect(80, 4, 100, 98)),
    "pulse": line(12, (4, 54), (26, 54), (40, 14), (58, 88), (72, 54), (96, 54)),
    "table": cut(soft(0, 6, 100, 94, 6), *(rect(x, y, x + 23, y + 17) for x in (9, 38, 67) for y in (31, 54))) ,
    "slides": add(cut(soft(0, 6, 100, 70, 6), rect(18, 40, 32, 58), rect(43, 28, 57, 58), rect(68, 18, 82, 58)), line(9, (50, 68), (24, 95)), line(9, (50, 68), (76, 95))),
    "letter": cut(soft(0, 12, 100, 88, 7), line(9, (4, 24), (50, 58), (96, 24))),
    "cloud": add(oval(26, 62, 26), oval(54, 42, 32), oval(79, 65, 21), rect(26, 54, 79, 88)),
    "cylinders": add(*(soft(8, y, 92, y + 27, 10) for y in (2, 36.5, 71))),
    "printer": add(rect(22, 2, 78, 24), cut(soft(0, 30, 100, 76, 7), oval(83, 43, 6), rect(18, 58, 82, 80)), rect(26, 64, 74, 98)),
    "speaker": add(poly((0, 32), (22, 32), (50, 6), (50, 94), (22, 68), (0, 68)), both(add(ring(50, 50, 28, 17), ring(50, 50, 52, 40)), poly((50, 50), (110, -4), (110, 104)))),
    "layers": add(poly((50, 0), (100, 26), (50, 52), (0, 26)), *(poly((0, y), (50, y + 26), (100, y), (100, y + 12), (50, y + 38), (0, y + 12)) for y in (36, 60))),
}


def drawings():
    """Everything drawn here: its code and its shape, in the units of the font."""
    # Dots at the same distance in every direction, also from one cell to the next: a graph is one piece.
    down, side, radius = (TOP - BOTTOM) / 4, WIDTH / 2, 205
    places = [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2), (0, 3), (1, 3)]
    for bits in range(256):
        yield 0x2800 + bits, add(*(oval(side * (x + .5), TOP - down * (y + .5), radius) for k, (x, y) in enumerate(places) if bits >> k & 1))

    middle, half = (TOP + BOTTOM) / 2, (TOP - BOTTOM) / 2
    cell = rect(0, BOTTOM, WIDTH, TOP)
    yield RIGHT, both(oval(0, middle, WIDTH, half), cell)
    yield LEFT, both(oval(WIDTH, middle, WIDTH, half), cell)
    yield ARROW, poly((0, TOP), (WIDTH, middle), (0, BOTTOM))

    # Round corners as wide as a cell allows, with the thickness and the height of the lines of Cascadia Mono.
    thick, axis = 208, 707
    for code, right, below in ((0x256D, 1, 1), (0x256E, 0, 1), (0x2570, 1, 0), (0x256F, 0, 0)):
        x, y = WIDTH * right, axis + (-600 if below else 600)
        quarter = (0 if right else x, y if below else y - 800, x if right else WIDTH, y + 800 if below else y)
        arc = both(cut(oval(x, y, 600 + thick / 2), oval(x, y, 600 - thick / 2)), rect(*quarter))
        yield code, add(arc, rect(600 - thick / 2, BOTTOM - 50 if below else y, 600 + thick / 2, y if below else TOP + 50))

    # Centered with the capital letters and a bit taller. A cell is too narrow for that, so they go on over the next one:
    # the program always leaves a space there.
    scale = 16.4
    for i, path in enumerate(ICONS.values()):
        yield FIRST_ICON + i, path.transform(scale, 0, 0, -scale, 40, 710 + 50 * scale)


# The name of the program in round dots, 28 x 6 cells. Turned upside down it is the same. The bowls are 2 * PHI ** 2 cells
# wide, the d and the p are PHI times as high, the t is the width of a bowl divided by PHI, and the gaps, by PHI ** 4. With
# these, PHI + 2 / PHI ** 2 + PHI ** 2 = 5 and 2 * PHI ** 2 + 2 / PHI ** 2 = 6: every letter falls on whole cells, so
# both o are made of the same characters.
PHI = (1 + 5 ** 0.5) / 2
COLUMNS, LINES, DOT = 28, 6, 0.22  # the radius of a dot, in widths of a cell


def logo():
    """Centers of the dots, in widths of a cell (a cell is 2 high), from the center of the logo."""
    out, step, spread = PHI ** 2 - DOT, 0.56, 0.54  # the outer line of dots, the distance to the inner one, and along it
    points = []
    def along(a, b):
        n = round((b - a) / spread)
        return [a + (b - a) * k / n for k in range(n + 1)]
    def bowl(x, keep=lambda x: True):
        for r, n in ((out, 26), (out - step, 20)):
            for k in range(n):
                dx = r * math.cos(2 * math.pi * k / n)
                if keep(dx):
                    points.append((x + dx, r * math.sin(2 * math.pi * k / n)))
    top = 2 * PHI ** 3 - out - 2 * DOT  # of the d, over the center
    middle = out + 2 * (PHI - 1) * PHI  # of the t
    for side in (1, -1):
        bowl(5 * side)
        bowl(-11 * side, lambda dx: dx * side < out - step - 2 * DOT)
        points += [(side * (x - 11), side * y) for x in (out, out - step) for y in along(-top, out)]
        points += [(side * step / 2, y) for y in along(-middle, middle)]
        points += [(-side * (step / 2 + (PHI - DOT - step / 2) * k / 2), -side * y) for y in (out, out - step) for k in (1, 2)]
    return points


def logo_cells():
    """The cells of the logo that differ, each one with the dots that touch it, and which one goes in each place."""
    dots, cells, places = logo(), {}, []
    for line in range(LINES):
        for column in range(COLUMNS):
            x0, y0 = column - COLUMNS / 2, line * 2 - LINES
            near = sorted((round(x - x0, 6) + 0.0, round(y - y0, 6) + 0.0) for x, y in dots
                          if math.hypot(x - min(max(x, x0), x0 + 1), y - min(max(y, y0), y0 + 2)) < DOT - 0.02)
            places.append(cells.setdefault(tuple(near), len(cells) - 1) if near else None)
            cells.setdefault((), -1)
    return [cell for cell in cells if cell], places


def outline(path):
    pen = TTGlyphPen(None)
    path = pathops.Path(path)
    path.simplify(fix_winding=True, clockwise=True)
    path.draw(pen)
    return pen.glyph()


OWN = "Copyright (c) 2026, Exequiel Gualtieri"
OFL = "SIL Open Font License, Version 1.1: https://scripts.sil.org/OFL"


def console(source, target):
    font = TTFont(source, recalcTimestamp=False)
    glyf, hmtx, order, cmap = font["glyf"], font["hmtx"], font.getGlyphOrder(), font.getBestCmap()
    high = (TOP - BOTTOM) / 2
    # Whole dots, also those that two cells share: each cell shows its part, without a seam.
    parts = [(FIRST_LOGO + i, add(*(oval(x * WIDTH, TOP - y * high, DOT * WIDTH) for x, y in cell))) for i, cell in enumerate(logo_cells()[0])]
    for code, path in [*drawings(), *parts]:
        name = cmap.get(code) or f"uni{code:04X}"
        if code not in cmap:
            order.append(name)
            for table in font["cmap"].tables:
                if table.isUnicode():
                    table.cmap[code] = name
        glyf[name] = glyph = outline(path)
        glyph.recalcBounds(glyf)
        hmtx[name] = (WIDTH, getattr(glyph, "xMin", 0))
    font.setGlyphOrder(order)
    font["maxp"].numGlyphs = len(order)
    # The classic console measures a cell with these two.
    font["OS/2"].usWinAscent, font["OS/2"].usWinDescent = TOP, -BOTTOM
    del font["DSIG"]  # the signature was of the original
    names = font["name"]
    names.names = []
    for number, text in {0: "Copyright (c) 2019 - Present, Microsoft Corporation, with Reserved Font Name Cascadia Code. " + OWN + " (dots, labels, corners and icons).",
                         1: CONSOLE, 2: "Regular", 3: CONSOLE, 4: CONSOLE, 5: f"Version {CONSOLE_VERSION}.000; letters of Cascadia Mono 2407.024",
                         6: CONSOLE.replace(" ", ""), 10: "Letters of Cascadia Mono, by Microsoft. The rest, of Rust Terminal Task Monitor.", 13: OFL, 14: "https://scripts.sil.org/OFL"}.items():
        names.setName(text, number, 3, 1, 0x409)
    font["head"].fontRevision = CONSOLE_VERSION
    font.save(target)


def symbols(target):
    glyphs, widths, cmap = {".notdef": TTGlyphPen(None).glyph(), "space": TTGlyphPen(None).glyph()}, {}, {0x20: "space"}
    for code, path in drawings():
        code = code - 0x2800 + FIRST_DOTS if 0x2800 <= code < 0x2900 else code
        cmap[code] = f"uni{code:04X}"
        glyphs[cmap[code]] = outline(path)
    build = FontBuilder(2048, isTTF=True)
    build.setupGlyphOrder(list(glyphs))
    build.setupCharacterMap(cmap)
    build.setupGlyf(glyphs)
    for name in glyphs:
        widths[name] = (WIDTH, getattr(build.font["glyf"][name], "xMin", 0))
    build.setupHorizontalMetrics(widths)
    build.setupHorizontalHeader(ascent=TOP, descent=BOTTOM)
    build.setupOS2(version=4, sTypoAscender=TOP, sTypoDescender=BOTTOM, sTypoLineGap=0, usWinAscent=TOP, usWinDescent=-BOTTOM, fsSelection=0xC0)
    build.setupNameTable({"copyright": OWN, "familyName": SYMBOLS, "styleName": "Regular", "uniqueFontIdentifier": SYMBOLS, "fullName": SYMBOLS,
                          "version": f"Version {VERSION}.000", "psName": SYMBOLS.replace(" ", ""), "licenseDescription": OFL}, mac=False)
    build.setupPost(isFixedPitch=1)
    build.font["head"].created = build.font["head"].modified = 0  # the same file each time
    build.font.recalcTimestamp = False
    build.save(target)


def memory(source, target):
    """First the 24 ways of filling a cell from below (0 to 4 dots at each side), then the two halves of each icon, and the upper half."""
    dot = ["........", "..####..", ".######.", ".######.", ".######.", ".######.", "..####..", "........"]
    cells = []
    for left in range(5):
        for right in range(5):
            if left + right:
                cells.append(["".join((dot[y % 8] if 4 - y // 8 <= n else "." * 8) for n in (left, right)) for y in range(32)])
    big = 8  # drawn larger and reduced, so that a dot is on when at least half of it is inside
    font = ImageFont.truetype(source, 16 * big * 2048 / WIDTH)
    for i in range(len(ICONS)):
        image = Image.new("L", (32 * big, 32 * big))
        ImageDraw.Draw(image).text((0, 32 * big * TOP / (TOP - BOTTOM)), chr(FIRST_ICON + i), font=font, fill=255, anchor="ls")
        small = image.resize((32, 32), Image.BOX)
        rows = ["".join("#" if small.getpixel((x, y)) >= 128 else "." for x in range(32)) for y in range(32)]
        cells += [[r[:16] for r in rows], [r[16:] for r in rows]]
    cells.append(["".join(dot[y % 8] * 2) if y < 16 else "." * 16 for y in range(32)])  # the upper half, for the large numbers
    assert len(cells) <= 96
    # Font 1, from its first character, erasing it, 16 dots wide, 80 columns, the whole cell, 32 dots high, 96 characters.
    with open(target, "w", encoding="ascii", newline="") as file:
        file.write("\x1bP1;0;2;16;1;2;32;1{ @" + ";".join(map(sixels, cells)) + "\x1b\\")
    return cells


def logo_memory(target, drawings):
    cells, places = logo_cells()
    assert len(cells) <= 2 * len(ICONS)  # it takes their places
    # A point of the window is on when its center is inside a dot.
    rows = [["".join("#" if any(math.hypot((x + 0.5) / 16 - u, (y + 0.5) / 16 - v) < DOT + 1e-4 for u, v in cell) else "." for x in range(16)) for y in range(32)] for cell in cells]
    whole = ["".join(rows[n][y] if n is not None else "." * 16 for n in places[line * COLUMNS:(line + 1) * COLUMNS]) for line in range(LINES) for y in range(32)]
    assert whole == [row[::-1] for row in whole[::-1]], "it has to read the same upside down"
    with open(target, "w", encoding="ascii", newline="") as file:
        file.write("\n".join("".join("." if n is None else chr(0x30 + n) for n in places[i:i + COLUMNS]) for i in range(0, len(places), COLUMNS)))
    with open(drawings, "w", encoding="ascii", newline="") as file:  # the others stay
        file.write("\x1bP1;24;1;16;1;2;32;1{ @" + ";".join(map(sixels, rows)) + "\x1b\\")
    return len(cells)


def logo_svg(target, back=""):
    """For the website and the README: the d and the p, both o and the t, each one in its color."""
    pad = 40 if back else 0
    groups = {"dp": [], "o": [], "t": []}
    for x, y in logo():
        groups["t" if abs(x) < PHI else "o" if abs(x) < 8 else "dp"].append(f"M{(x - DOT) * 20:.1f} {y * 20:.1f}a{DOT * 20:.1f} {DOT * 20:.1f} 0 1 0 {DOT * 40:.1f} 0a{DOT * 20:.1f} {DOT * 20:.1f} 0 1 0 {-DOT * 40:.1f} 0z")
    colors = {"dp": "#ffffff", "o": "#a9b8ff", "t": "#ffd84a"}
    with open(target, "w", encoding="utf8", newline="") as file:
        file.write(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{-COLUMNS * 10 - pad} {-LINES * 20 - pad} {COLUMNS * 20 + 2 * pad} {LINES * 40 + 2 * pad}"><title>dotop</title>{back}'
                   + "".join(f'<path fill="{colors[k]}" d="{"".join(d)}"/>' for k, d in groups.items()) + "</svg>\n")


def sixels(cell):
    cell = cell + ["." * 16] * 4  # six rows at a time
    lines = ["".join(chr(63 + sum((cell[y + k][x] == "#") << k for k in range(6))) for x in range(16)).rstrip("?") for y in range(0, 36, 6)]
    return "/".join(lines).rstrip("/")


if __name__ == "__main__":
    console(sys.argv[1], "fonts/TaskmonConsole.ttf")
    symbols("fonts/TaskmonSymbols.ttf")
    memory("fonts/TaskmonSymbols.ttf", "fonts/terminal.txt")
    print(logo_memory("fonts/logo.txt", "fonts/logo-terminal.txt"), "characters for the logo")
    logo_svg("web/public/logo.svg")
    logo_svg("docs/logo.svg", f'<rect x="{-COLUMNS * 10 - 40}" y="{-LINES * 20 - 40}" width="{COLUMNS * 20 + 80}" height="{LINES * 40 + 80}" rx="32" fill="#1a35c4"/>')
    print(f"dots from U+{FIRST_DOTS:04X}")
    for i, name in enumerate(ICONS):
        print(f"U+{FIRST_ICON + i:04X} {name}")
