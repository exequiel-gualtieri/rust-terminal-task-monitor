#!/usr/bin/env python3
"""Draws the controls of the settings, fonts/controls.txt.

    pip install pillow
    python tools/make-controls.py

Each one takes two cells of 16 by 32 dots, side by side, and the switch three. The window keeps them in memory, so no font has them: where it
cannot, the program writes words. The two arrows are one drawing, as each takes a cell.
"""
from pathlib import Path
from PIL import Image, ImageDraw

ZOOM = 16
ON, OFF = 255, 0

def canvas(cells=2):
    image = Image.new('L', (cells * 16 * ZOOM, 32 * ZOOM))
    pen = ImageDraw.Draw(image)
    scale = lambda points: [v * ZOOM for v in points]
    def line(points, width):
        pen.line(scale(points), fill=ON, width=round(width * ZOOM))
        # Round ends and corners.
        for x, y in zip(points[::2], points[1::2]): pen.ellipse(scale([x - width / 2, y - width / 2, x + width / 2, y + width / 2]), fill=ON)
    def pill(box, fill): pen.rounded_rectangle(scale(box), radius=(box[3] - box[1]) / 2 * ZOOM, fill=fill)
    return image, line, pill

def switch(on):
    image, _, pill = canvas(3)
    pill([3, 5, 47, 27], ON)
    if on: pill([28, 8, 44, 24], OFF)
    else:
        pill([5.4, 7.4, 44.6, 24.6], OFF)
        pill([9, 11, 19, 21], ON)
    return image

def download():
    image, line, _ = canvas()
    line([16, 6, 16, 18], 2.6)
    line([10.5, 13, 16, 18.5, 21.5, 13], 2.6)
    line([7, 20, 7, 25, 25, 25, 25, 20], 2.6)
    return image

def trash():
    image, line, _ = canvas()
    line([7.5, 10, 24.5, 10], 2.4)
    line([13, 9.5, 13, 6.5, 19, 6.5, 19, 9.5], 2.2)
    line([9.5, 10.5, 10.6, 26, 21.4, 26, 22.5, 10.5], 2.4)
    line([14, 14.5, 14, 21.5], 2)
    line([18, 14.5, 18, 21.5], 2)
    return image

def arrows():
    image, line, _ = canvas()
    line([10.5, 9.5, 4.5, 16, 10.5, 22.5], 2.8)
    line([21.5, 9.5, 27.5, 16, 21.5, 22.5], 2.8)
    return image

def rows(image, left):
    small = image.resize((image.width // ZOOM, 32), Image.BOX)
    return ''.join(f'{sum(1 << 15 - x for x in range(16) if small.getpixel((left + x, y)) >= 128):04x}' for y in range(32))

if __name__ == '__main__':
    # In the order of `Control` in src/tui.rs. The window keeps them in twos, so the ends of the switches go together.
    on, off = switch(True), switch(False)
    all = [(on, 0), (on, 16), (on, 32), (off, 32), (off, 0), (off, 16)] + [(image, left) for image in (download(), trash(), arrows()) for left in (0, 16)]
    text = ''.join(f'{rows(*cell)}\n' for cell in all)
    (Path(__file__).parent.parent / 'fonts/controls.txt').write_text(text, encoding='ascii', newline='')
