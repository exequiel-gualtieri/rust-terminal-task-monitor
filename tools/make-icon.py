#!/usr/bin/env python3
"""Makes assets/taskmon.ico and web/public/icon.svg: the d of the logo with a dot inside. Upside down it is the p.

    pip install pillow
    python tools/make-icon.py
"""
from PIL import Image, ImageDraw

PHI = (1 + 5 ** 0.5) / 2
SIZE, BLUE, WHITE, YELLOW = 256, "#1a35c4", "#ffffff", "#ffd84a"
# The d is PHI times as high as its bowl, as in the logo.
HIGH = 188
R, STROKE = HIGH / PHI / 2, 24
X, BOTTOM = SIZE / 2, (SIZE + HIGH) / 2
Y = BOTTOM - R
BAR = (X + R - STROKE, BOTTOM - HIGH, X + R, BOTTOM)
DOT = R / PHI ** 2 - 1


def picture(size):
    k = 8 * size / SIZE
    image = Image.new("RGBA", (size * 8, size * 8))
    draw = ImageDraw.Draw(image)
    def circle(r, color):
        draw.ellipse([(X - r) * k, (Y - r) * k, (X + r) * k, (Y + r) * k], fill=color)
    draw.rounded_rectangle([4 * k, 4 * k, 252 * k, 252 * k], 52 * k, fill=BLUE)
    circle(R, WHITE)
    circle(R - STROKE, BLUE)
    draw.rectangle([v * k for v in BAR], fill=WHITE)
    circle(DOT, YELLOW)
    return image.resize((size, size), Image.BOX)


sizes = [256, 64, 48, 40, 32, 24, 20, 16]
pictures = [picture(n) for n in sizes]
pictures[0].save("assets/taskmon.ico", sizes=[(n, n) for n in sizes], append_images=pictures[1:])
with open("web/public/icon.svg", "w", encoding="ascii", newline="") as file:
    file.write(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256"><rect x="4" y="4" width="248" height="248" rx="52" fill="{BLUE}"/>'
               f'<circle cx="{X:.0f}" cy="{Y:.1f}" r="{R - STROKE / 2:.1f}" fill="none" stroke="{WHITE}" stroke-width="{STROKE}"/>'
               f'<path fill="{WHITE}" d="M{BAR[0]:.1f} {BAR[1]:.1f}h{STROKE}v{HIGH}h-{STROKE}z"/><circle cx="{X:.0f}" cy="{Y:.1f}" r="{DOT:.1f}" fill="{YELLOW}"/></svg>\n')
