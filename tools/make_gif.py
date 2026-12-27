#!/usr/bin/env python3
"""Turns the frames from examples/demo.rs into docs/demo.gif and docs/demo.png.

Usage: cargo run --release --example demo -- frames.txt
     python tools/make_gif.py frames.txt FONT.ttf
Needs: pip install pyte pillow, and ffmpeg.
"""
import subprocess
import sys

import pyte
from PIL import Image, ImageDraw, ImageFont

COLS, ROWS, CW, CH, FPS = 110, 30, 9, 18, 15
STILL = 5.4  # second of the still image


def color(value):
    return "#" + value if len(value) == 6 else "#e2eaf6"


def draw(screen, font):
    image = Image.new("RGB", (COLS * CW, ROWS * CH))
    d = ImageDraw.Draw(image)
    for y in range(ROWS):
        for x in range(COLS):
            cell = screen.buffer[y][x]
            px, py, fg, ch = x * CW, y * CH, color(cell.fg), cell.data
            d.rectangle((px, py, px + CW - 1, py + CH - 1), fill=color(cell.bg))
            if ch == "▀":
                d.rectangle((px, py, px + CW - 1, py + CH // 2 - 1), fill=fg)
            elif 0x2800 <= ord(ch[0]) < 0x2900:
                bits = ord(ch[0]) - 0x2800
                for k, (i, j) in enumerate(((0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2), (0, 3), (1, 3))):
                    if bits >> k & 1:
                        left, top = px + 1 + i * 4, py + 1 + round(j * 4.5)
                        d.rectangle((left, top, left + 2, top + 2), fill=fg)
            elif ch in "┌┐└┘─│":
                cx, cy = px + CW // 2, py + CH // 2
                if ch in "─┐┘":
                    d.line((px, cy, cx, cy), fill=fg)
                if ch in "─┌└":
                    d.line((cx, cy, px + CW - 1, cy), fill=fg)
                if ch in "│└┘":
                    d.line((cx, py, cx, cy), fill=fg)
                if ch in "│┌┐":
                    d.line((cx, cy, cx, py + CH - 1), fill=fg)
            elif ch in "▲▼":
                tip, base = (py + 5, py + 12) if ch == "▲" else (py + 12, py + 5)
                d.polygon(((px + 1, base), (px + 7, base), (px + 4, tip)), fill=fg)
            elif ch == "●":
                d.ellipse((px + 1, py + 6, px + 7, py + 12), fill=fg)
            elif ch != " ":
                d.text((px, py + 1), ch, font=font, fill=fg)
    return image


def main():
    with open(sys.argv[1], encoding="utf-8", newline="") as f:
        frames = f.read().split("\x1e")[:-1]
    font = ImageFont.truetype(sys.argv[2], 15)
    screen = pyte.Screen(COLS, ROWS)
    stream = pyte.Stream(screen)
    graph = "split[a][b];[a]palettegen=max_colors=160:stats_mode=full[p];[b][p]paletteuse=dither=none:diff_mode=rectangle"
    ffmpeg = subprocess.Popen(
        ["ffmpeg", "-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{COLS * CW}x{ROWS * CH}",
         "-r", str(FPS), "-i", "-", "-vf", graph, "-loop", "0", "docs/demo.gif"], stdin=subprocess.PIPE)
    for i, text in enumerate(frames):
        stream.feed(text)
        image = draw(screen, font)
        ffmpeg.stdin.write(image.tobytes())
        if i == int(STILL * FPS):
            image.save("docs/demo.png")
    ffmpeg.stdin.close()
    sys.exit(ffmpeg.wait())


main()
