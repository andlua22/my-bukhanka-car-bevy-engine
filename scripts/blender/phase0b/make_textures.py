#!/usr/bin/env python3
"""Dial faces of the five cab gauges (system python3 + PIL).  Writes textures/gauge_<name>.png, 512 px.

The dial disc fills the image.  Angles are clockwise from straight up as the driver sees the dial:
the minimum is at -135 deg, the maximum at +135 deg, which is the sweep of the needles."""
import math
import os

from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, 'textures')
FONT = os.path.join(HERE, '..', '..', '..', 'assets', 'fonts', 'NotoSans-Bold.ttf')
SIZE, SS = 512, 4
C = SIZE * SS / 2
BLACK, WHITE, RED, GREY = (10, 11, 12), (240, 240, 232), (214, 52, 36), (150, 152, 150)
SWEEP = 135.0

# name: (lo, hi, major step, minor step, {value: label}, unit, label size, label radius, red zone, icon)
GAUGES = {
    'speed': (0, 120, 20, 5, {v: str(v) for v in range(0, 121, 20)}, 'km/h', 54, .60, None, None),
    'temp': (40, 120, 40, 10, {40: '40', 80: '80', 120: '120'}, '\u00b0C', 92, .53, (100, 120), 'thermometer'),
    'oil': (0, 6, 2, .5, {0: '0', 2: '2', 4: '4', 6: '6'}, 'bar', 104, .55, (0, 1), 'oil'),
    'amp': (-30, 30, 30, 5, {-30: '\u221230', 0: '0', 30: '+30'}, 'A', 92, .53, None, 'battery'),
    'fuel': (0, 1, .5, .125, {0: '0', .5: '0.5', 1: '\u041f'}, '', 100, .53, (0, .125), 'pump'),
}


def polar(angle, r):
    a = math.radians(angle)
    return C + r * C * math.sin(a), C - r * C * math.cos(a)


def text(d, xy, s, size, fill=WHITE):
    d.text(xy, s, font=ImageFont.truetype(FONT, int(size * SS)), fill=fill, anchor='mm')


def icon(d, kind, cx, cy, k):
    """Small white pictograms, `k` = half height in image pixels."""
    P = lambda *p: [(cx + x * k, cy + y * k) for x, y in p]
    w = int(k * .18)
    if kind == 'pump':
        d.rectangle(P((-.75, -1), (.25, 1)), fill=WHITE)
        d.rectangle(P((-.55, -.75), (.05, -.2)), fill=BLACK)
        d.rectangle(P((-.95, .85), (.45, 1.05)), fill=WHITE)
        d.line(P((.25, -.1), (.6, -.1), (.6, .65), (.9, .65), (.9, -.45), (.55, -.85)), fill=WHITE, width=w, joint='curve')
    elif kind == 'thermometer':
        d.line(P((0, -1), (0, .4)), fill=WHITE, width=int(k * .3))
        d.ellipse(P((-.34, .25), (.34, .93)), fill=WHITE)
        for y in (-.85, -.45, -.05):
            d.line(P((.1, y), (.55, y)), fill=WHITE, width=w)
    elif kind == 'oil':
        d.polygon(P((-.9, -.15), (.45, -.15), (.45, .65), (-.9, .65)), fill=WHITE)
        d.line(P((.4, .2), (1.45, -.5)), fill=WHITE, width=w)
        d.line(P((-.35, -.15), (-.35, -.55)), fill=WHITE, width=w)
        d.line(P((-.7, -.55), (0, -.55)), fill=WHITE, width=w)
        d.line(P((-.9, 0), (-1.4, -.25)), fill=WHITE, width=w)
        d.ellipse(P((1.32, -.15), (1.55, .2)), fill=WHITE)
    elif kind == 'battery':
        d.rectangle(P((-1.1, -.5), (1.1, .75)), outline=WHITE, width=w)
        for x in (-.55, .55):
            d.rectangle(P((x - .25, -.85), (x + .25, -.5)), fill=WHITE)
        d.line(P((-.8, .12), (-.3, .12)), fill=WHITE, width=w)
        d.line(P((.3, .12), (.8, .12)), fill=WHITE, width=w)
        d.line(P((.55, -.13), (.55, .37)), fill=WHITE, width=w)


def dial(name):
    lo, hi, major, minor, labels, unit, size, rl, red, pict = GAUGES[name]
    img = Image.new('RGB', (SIZE * SS, SIZE * SS), BLACK)
    d = ImageDraw.Draw(img)
    ang = lambda v: -SWEEP + 2 * SWEEP * (v - lo) / (hi - lo)
    big = name == 'speed'
    if red:  # PIL measures from 3 o'clock, clockwise
        r = .935
        d.arc((C - r * C, C - r * C, C + r * C, C + r * C), ang(red[0]) - 90, ang(red[1]) - 90, fill=RED, width=int((.075 if big else .10) * C))
    for i in range(round((hi - lo) / minor) + 1):
        v = lo + i * minor
        is_major = abs((v - lo) / major - round((v - lo) / major)) < 1e-6
        mid = big and abs((v - lo) / 10 - round((v - lo) / 10)) < 1e-6
        r0 = .78 if is_major else (.82 if mid else .855)
        width = (.038 if big else .060) if is_major else (.020 if big else .028)
        d.line([polar(ang(v), r0), polar(ang(v), .935)], fill=WHITE, width=int(width * C))
    for v, s in labels.items():
        a, r = ang(v), rl
        if not big and abs(a) > 90:  # the two end numbers sit a little inboard so wide ones fit
            r = rl - .02
        text(d, polar(a, r), s, size)
    if big:
        text(d, (C, C + .66 * C), unit, 46)
        w, h = .30 * C, .078 * C
        y = C - .29 * C
        d.rectangle((C - w, y - h, C + w, y + h), fill=(32, 33, 34), outline=GREY, width=4 * SS)
        for i, ch in enumerate('042718'):
            x = C - w + (i + .5) * w / 3
            if i == 5:
                d.rectangle((x - w / 6 + 2 * SS, y - h + 4 * SS, x + w / 6 - 4 * SS, y + h - 4 * SS), fill=WHITE)
            text(d, (x, y), ch, 30, BLACK if i == 5 else WHITE)
    else:
        if pict:  # between the top number and the hub
            icon(d, pict, C, C - .25 * C, .11 * C)
        if unit:
            text(d, (C, C + .72 * C), unit, 62)
    # hub shadow under the needle
    r = .085 if big else .11
    d.ellipse((C - r * C, C - r * C, C + r * C, C + r * C), fill=(34, 35, 36))
    return img.resize((SIZE, SIZE), Image.LANCZOS)


def main():
    os.makedirs(OUT, exist_ok=True)
    for name in GAUGES:
        dial(name).save(os.path.join(OUT, f'gauge_{name}.png'), optimize=True)
        print('wrote', os.path.join(OUT, f'gauge_{name}.png'))


if __name__ == '__main__':
    main()
