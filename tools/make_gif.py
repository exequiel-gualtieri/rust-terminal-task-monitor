#!/usr/bin/env python3
"""Turns the frames from examples/demo.rs into docs/demo.gif and docs/demo.png.

Usage: cargo run --release --example demo -- frames.txt
     python tools/make_gif.py frames.txt FONT.ttf
Needs: pip install pyte pillow, and ffmpeg.
"""
import functools
import subprocess
import sys

import pyte
from PIL import Image, ImageDraw, ImageFont

COLS, ROWS, CW, CH, FPS = 110, 30, 9, 18, 15
STILL = 5.4  # second of the still image


def color(value):
    return "#" + value if len(value) == 6 else "#e2eaf6"


ZOOM = 4  # each cell is drawn larger and reduced, for smooth curves
LINES = {"─": "lr", "│": "ud", "┌": "rd", "┐": "ld", "└": "ru", "┘": "lu", "├": "rud", "┤": "lud", "┬": "lrd", "┴": "lru", "┼": "lrud"}
ROUND = {"╭": (1, 1), "╮": (0, 1), "╰": (1, 0), "╯": (0, 0)}  # toward the right, downward
DOTS = ((0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2), (0, 3), (1, 3))


def is_icon(ch):
    return "\ue900" <= ch <= "\ue922"


@functools.lru_cache(None)
def cell(ch, half, fg, bg, font, icons):
    """One cell. An icon takes two: `half` says which."""
    w, h, line = CW * ZOOM, CH * ZOOM, ZOOM
    image = Image.new("RGB", (w, h), bg)
    d = ImageDraw.Draw(image)
    cx, cy = w // 2, h // 2
    if ch == "▀":
        d.rectangle((0, 0, w, h // 2 - 1), fill=fg)
    elif 0x2800 <= ord(ch) < 0x2900:
        r = w * 0.175
        for k, (i, j) in enumerate(DOTS):
            if ord(ch) - 0x2800 >> k & 1:
                x, y = (i + .5) * w / 2, (j + .5) * h / 4
                d.ellipse((x - r, y - r, x + r, y + r), fill=fg)
    elif ch in LINES:
        for side in LINES[ch]:
            x0, y0, x1, y1 = {"l": (0, cy, cx, cy), "r": (cx, cy, w, cy), "u": (cx, 0, cx, cy), "d": (cx, cy, cx, h)}[side]
            d.rectangle((x0 - (x0 == x1) * line // 2, y0 - (y0 == y1) * line // 2, x1 + line // 2 - 1, y1 + line // 2 - 1), fill=fg)
    elif ch in ROUND:
        right, down = ROUND[ch]
        r = w - cx if right else cx
        x, y = cx + r if right else cx - r, cy + r if down else cy - r
        box = (x - r - line // 2, y - r - line // 2, x + r + line // 2 - 1, y + r + line // 2 - 1)
        start = {(1, 1): 180, (0, 1): 270, (1, 0): 90, (0, 0): 0}[right, down]
        d.arc(box, start, start + 90, fill=fg, width=line)
        d.rectangle((cx - line // 2, y if down else 0, cx + line // 2 - 1, h if down else y), fill=fg)
    elif ch in "\ue0b6\ue0b4":
        d.ellipse((0, 0, 2 * w, h) if ch == "\ue0b6" else (-w, 0, w, h), fill=fg)
    elif ch == "\ue0b0":
        d.polygon(((0, 0), (w, cy), (0, h)), fill=fg)
    elif is_icon(ch):
        d.text((-half * w, h * 1900 / 2380), ch, font=icons, fill=fg, anchor="ls")
    elif ch in "▲▼":
        tip, base = (.32, .7) if ch == "▲" else (.7, .32)
        d.polygon(((w * .1, h * base), (w * .9, h * base), (cx, h * tip)), fill=fg)
    elif ch == "●":
        r = w * .35
        d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=fg)
    elif ch != " ":
        d.text((0, h * .76), ch, font=font, fill=fg, anchor="ls")
    return image.resize((CW, CH), Image.LANCZOS)


def draw(screen, font, icons):
    image = Image.new("RGB", (COLS * CW, ROWS * CH))
    for y in range(ROWS):
        left = None
        for x in range(COLS):
            c = screen.buffer[y][x]
            ch, fg, half = c.data[0], color(c.fg), 0
            if ch == " " and left and is_icon(left.data[0]):
                ch, fg, half = left.data[0], color(left.fg), 1
            image.paste(cell(ch, half, fg, color(c.bg), font, icons), (x * CW, y * CH))
            left = c
    return image


def main():
    with open(sys.argv[1], encoding="utf-8", newline="") as f:
        frames = f.read().split("\x1e")[:-1]
    font = ImageFont.truetype(sys.argv[2], 15 * ZOOM)
    icons = ImageFont.truetype("fonts/TaskmonSymbols.ttf", CW * ZOOM * 2048 / 1200)
    screen = pyte.Screen(COLS, ROWS)
    stream = pyte.Stream(screen)
    graph = "split[a][b];[a]palettegen=max_colors=256:stats_mode=full[p];[b][p]paletteuse=dither=none:diff_mode=rectangle"
    ffmpeg = subprocess.Popen(
        ["ffmpeg", "-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{COLS * CW}x{ROWS * CH}",
         "-r", str(FPS), "-i", "-", "-vf", graph, "-loop", "0", "docs/demo.gif"], stdin=subprocess.PIPE)
    for i, text in enumerate(frames):
        stream.feed(text)
        image = draw(screen, font, icons)
        ffmpeg.stdin.write(image.tobytes())
        if i == int(STILL * FPS):
            image.save("docs/demo.png")
    ffmpeg.stdin.close()
    sys.exit(ffmpeg.wait())


main()
