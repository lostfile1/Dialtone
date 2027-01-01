#!/usr/bin/env python3
"""Draws Dialtone's built-in furniture into crates/dtnet/src/furniture.png.

Original pixel art, 16 pixels to a tile. Each piece sits at the top left of
a 48x64 cell, eight cells to a row, in the order of BUILTIN in
crates/proto/src/furniture.rs. Needs Pillow.
"""
import os
from PIL import Image, ImageDraw

K = (28, 26, 24)
WOOD, WOOD2, WOOD3 = (164, 106, 58), (128, 78, 42), (200, 146, 88)
RED, RED2, RED3 = (184, 64, 56), (136, 40, 44), (220, 108, 92)
TEAL, TEAL2, TEAL3 = (36, 140, 140), (22, 98, 104), (96, 196, 188)
VIO, VIO2, VIO3 = (104, 72, 168), (72, 44, 124), (150, 122, 208)
GRY, GRY2, GRY3 = (150, 148, 142), (104, 102, 98), (206, 204, 196)
WHT, CRM = (250, 248, 240), (232, 220, 188)
GRN, GRN2, GRN3 = (52, 132, 64), (30, 92, 48), (110, 184, 92)
YEL, YEL2 = (242, 194, 48), (196, 140, 28)
BLU, BLU2, BLU3 = (58, 110, 200), (34, 70, 146), (140, 190, 240)
PNK, ORG = (224, 72, 140), (232, 120, 40)
GLOW = (120, 240, 200)
cells = []


def piece(w, h):
    """A new piece, w by h tiles counting what rises above its floor."""
    im = Image.new("RGBA", (w * 16, h * 16), (0, 0, 0, 0))
    cells.append(im)
    return im, ImageDraw.Draw(im)


def box(d, x0, y0, x1, y1, c, edge=K, hi=None, lo=None):
    d.rectangle((x0, y0, x1, y1), fill=c, outline=edge)
    if hi:
        d.line((x0 + 1, y0 + 1, x1 - 1, y0 + 1), fill=hi)
    if lo:
        d.line((x0 + 1, y1 - 1, x1 - 1, y1 - 1), fill=lo)


def dots(im, c, *pts):
    for p in pts:
        im.putpixel(p, c + (255,))


# chair
im, d = piece(1, 1)
box(d, 3, 0, 12, 7, WOOD, hi=WOOD3)
d.line((6, 2, 6, 6), fill=WOOD2); d.line((9, 2, 9, 6), fill=WOOD2)
box(d, 2, 7, 13, 11, WOOD3, lo=WOOD)
box(d, 2, 11, 4, 15, WOOD2); box(d, 11, 11, 13, 15, WOOD2)
# armchair
im, d = piece(1, 1)
box(d, 2, 0, 13, 8, RED, hi=RED3)
box(d, 3, 7, 12, 12, RED3, lo=RED)
box(d, 0, 5, 3, 13, RED, hi=RED3); box(d, 12, 5, 15, 13, RED, hi=RED3)
box(d, 2, 12, 13, 14, RED2)
dots(im, K, (2, 15), (13, 15))
# sofa
im, d = piece(2, 1)
box(d, 2, 0, 29, 8, TEAL, hi=TEAL3)
d.line((15, 1, 15, 7), fill=TEAL2)
box(d, 3, 7, 15, 12, TEAL3, lo=TEAL); box(d, 15, 7, 28, 12, TEAL3, lo=TEAL)
box(d, 0, 5, 3, 13, TEAL, hi=TEAL3); box(d, 28, 5, 31, 13, TEAL, hi=TEAL3)
box(d, 2, 12, 29, 14, TEAL2)
dots(im, K, (2, 15), (29, 15), (3, 15), (28, 15))
# stool
im, d = piece(1, 1)
d.line((5, 9, 3, 15), fill=K); d.line((10, 9, 12, 15), fill=K); d.line((7, 10, 7, 14), fill=WOOD2); d.line((8, 10, 8, 14), fill=K)
d.ellipse((2, 4, 13, 10), fill=VIO, outline=K); d.line((5, 6, 10, 6), fill=VIO3)
# bench
im, d = piece(2, 1)
box(d, 1, 2, 30, 5, WOOD, hi=WOOD3)
box(d, 1, 8, 30, 11, WOOD3, lo=WOOD)
for x in (3, 26):
    box(d, x, 5, x + 2, 8, GRY2); box(d, x, 11, x + 2, 15, GRY2)
# small table
im, d = piece(1, 1)
box(d, 2, 10, 4, 15, WOOD2); box(d, 11, 10, 13, 15, WOOD2)
box(d, 0, 2, 15, 10, WOOD3, hi=CRM); box(d, 0, 9, 15, 12, WOOD)
# long table
im, d = piece(2, 1)
box(d, 2, 10, 5, 15, WOOD2); box(d, 26, 10, 29, 15, WOOD2)
box(d, 0, 1, 31, 10, WOOD3, hi=CRM); box(d, 0, 9, 31, 12, WOOD)
d.line((5, 5, 14, 5), fill=WOOD); d.line((18, 7, 27, 7), fill=WOOD)
# round table with a cloth
im, d = piece(2, 2)
box(d, 13, 22, 18, 30, WOOD2); d.ellipse((8, 27, 23, 31), fill=WOOD2, outline=K)
d.ellipse((1, 7, 30, 27), fill=GRY3, outline=K); d.ellipse((1, 3, 30, 23), fill=WHT, outline=K)
d.ellipse((6, 7, 25, 19), outline=RED3)
d.ellipse((13, 10, 18, 14), fill=PNK, outline=K); d.line((16, 6, 16, 10), fill=GRN)
# computer desk
im, d = piece(2, 2)
box(d, 1, 24, 6, 31, WOOD2); box(d, 23, 24, 30, 31, WOOD2); d.line((24, 27, 29, 27), fill=K); dots(im, YEL, (26, 26), (26, 29))
box(d, 0, 16, 31, 24, WOOD3, hi=CRM); box(d, 0, 23, 31, 26, WOOD)
box(d, 8, 3, 22, 15, CRM, lo=GRY); box(d, 10, 5, 20, 12, (20, 40, 60))
d.line((12, 7, 16, 7), fill=GLOW); d.line((12, 9, 18, 9), fill=GLOW)
box(d, 11, 15, 19, 17, GRY); box(d, 8, 18, 22, 21, CRM, lo=GRY); box(d, 25, 18, 28, 21, CRM)
# bookshelf
im, d = piece(2, 2)
box(d, 0, 0, 31, 31, WOOD, hi=WOOD3)
cols = [RED, BLU, YEL, GRN, VIO, TEAL, ORG, CRM, PNK]
n = 0
for row in (3, 12, 21):
    d.rectangle((2, row, 29, row + 7), fill=(70, 42, 24))
    x = 3
    while x < 28:
        wd = 2 + n % 2; tall = 1 + (n * 5) % 3
        if (n * 7) % 11 != 3:
            d.rectangle((x, row + tall, min(x + wd - 1, 28), row + 7), fill=cols[n % 9])
        x += wd + (1 if n % 4 == 0 else 0); n += 1
    d.line((1, row + 8, 30, row + 8), fill=WOOD3)
# single bed
im, d = piece(1, 2)
box(d, 0, 1, 15, 8, WOOD, hi=WOOD3)
box(d, 1, 6, 14, 29, WHT); box(d, 3, 8, 12, 13, CRM, edge=GRY)
box(d, 1, 14, 14, 29, BLU, hi=BLU3, lo=BLU2); d.line((2, 17, 13, 17), fill=BLU3)
box(d, 0, 28, 15, 31, WOOD2)
# double bed
im, d = piece(2, 2)
box(d, 0, 0, 31, 8, WOOD, hi=WOOD3)
box(d, 1, 6, 30, 29, WHT); box(d, 3, 8, 14, 13, CRM, edge=GRY); box(d, 17, 8, 28, 13, CRM, edge=GRY)
box(d, 1, 14, 30, 29, RED, hi=RED3, lo=RED2)
for x in range(5, 28, 6):
    d.line((x, 18, x + 2, 18), fill=RED3); d.line((x + 2, 23, x + 4, 23), fill=RED3)
box(d, 0, 28, 31, 31, WOOD2)
# wardrobe
im, d = piece(1, 2)
box(d, 0, 2, 15, 29, WOOD, hi=WOOD3); box(d, 0, 0, 15, 3, WOOD3)
box(d, 2, 5, 7, 26, WOOD2, edge=(90, 54, 28)); box(d, 8, 5, 13, 26, WOOD2, edge=(90, 54, 28))
dots(im, YEL, (6, 16), (9, 16)); d.line((1, 30, 3, 30), fill=K); d.line((12, 30, 14, 30), fill=K)
# drawers
im, d = piece(1, 1)
box(d, 0, 0, 15, 14, WOOD, hi=WOOD3)
for y in (3, 7, 11):
    d.line((2, y + 3, 13, y + 3), fill=WOOD2); d.line((7, y + 1, 8, y + 1), fill=YEL)
dots(im, K, (1, 15), (14, 15))
# floor lamp
im, d = piece(1, 2)
d.line((7, 10, 7, 28), fill=K); d.line((8, 10, 8, 28), fill=GRY2)
d.ellipse((3, 27, 12, 31), fill=GRY2, outline=K)
d.polygon([(5, 1), (10, 1), (14, 10), (1, 10)], fill=YEL, outline=K); d.line((5, 4, 4, 8), fill=WHT)
# tall plant
im, d = piece(1, 2)
box(d, 4, 23, 11, 31, ORG, hi=(248, 170, 100)); box(d, 3, 21, 12, 24, ORG)
for (x0, y0, x1, y1, c) in [(6, 4, 9, 21, GRN), (1, 8, 7, 14, GRN), (8, 6, 14, 12, GRN3), (0, 14, 7, 19, GRN2), (8, 13, 15, 19, GRN), (4, 1, 11, 8, GRN3)]:
    d.ellipse((x0, y0, x1, y1), fill=c, outline=GRN2)
# cactus
im, d = piece(1, 1)
box(d, 4, 11, 11, 15, RED, hi=RED3)
d.rounded_rectangle((6, 0, 9, 11), 2, fill=GRN, outline=GRN2); d.line((3, 4, 3, 7), fill=GRN); d.line((3, 7, 6, 7), fill=GRN); d.line((12, 2, 12, 5), fill=GRN); d.line((9, 5, 12, 5), fill=GRN)
dots(im, PNK, (7, 0), (8, 0)); dots(im, GRN3, (7, 3), (8, 6), (7, 9))
# rug
im, d = piece(3, 2)
d.rectangle((1, 2, 46, 29), fill=RED2); d.rectangle((3, 4, 44, 27), outline=YEL); d.rectangle((6, 7, 41, 24), fill=RED)
d.polygon([(23, 9), (36, 15), (24, 22), (11, 16)], fill=YEL2, outline=YEL); d.polygon([(23, 12), (30, 15), (24, 19), (17, 16)], fill=TEAL)
for y in range(3, 29, 2):
    dots(im, CRM, (0, y), (47, y))
# round rug
im, d = piece(2, 2)
for r, c in ((0, VIO2), (3, VIO3), (6, VIO), (9, YEL), (12, VIO2)):
    d.ellipse((r, r, 31 - r, 31 - r), fill=c)
# television
im, d = piece(1, 1)
d.line((5, 0, 7, 3), fill=K); d.line((11, 0, 8, 3), fill=K)
box(d, 0, 3, 15, 14, WOOD, hi=WOOD3); box(d, 2, 5, 10, 12, BLU3); d.line((3, 7, 7, 7), fill=WHT)
dots(im, YEL, (12, 6), (13, 6), (12, 9)); d.line((12, 11, 13, 11), fill=K); dots(im, K, (2, 15), (13, 15))
# jukebox
im, d = piece(1, 2)
d.rounded_rectangle((0, 3, 15, 30), 7, fill=VIO, outline=K); d.rounded_rectangle((2, 5, 13, 27), 5, outline=YEL)
d.pieslice((3, 6, 12, 18), 180, 360, fill=PNK, outline=K); d.rectangle((3, 12, 12, 15), fill=GLOW, outline=K)
for y in (18, 20, 22, 24):
    d.line((4, y, 11, y), fill=YEL2)
d.line((2, 31, 13, 31), fill=K)
# fridge
im, d = piece(1, 2)
box(d, 1, 2, 14, 30, GRY3, hi=WHT, lo=GRY); d.line((2, 12, 13, 12), fill=K); d.line((3, 7, 3, 10), fill=GRY2); d.line((3, 14, 3, 19), fill=GRY2)
d.rectangle((8, 5, 10, 7), fill=RED); d.rectangle((7, 16, 11, 20), fill=YEL)
# stove
im, d = piece(1, 1)
box(d, 0, 0, 15, 15, GRY3, hi=WHT)
d.ellipse((2, 1, 6, 4), fill=K); d.ellipse((9, 1, 13, 4), fill=K); d.line((1, 6, 14, 6), fill=GRY2)
box(d, 2, 8, 13, 14, (50, 40, 44)); d.line((4, 11, 11, 11), fill=ORG); dots(im, RED, (3, 6), (6, 6), (9, 6), (12, 6))
# sink
im, d = piece(1, 1)
box(d, 0, 0, 15, 7, GRY3, hi=WHT); box(d, 3, 2, 12, 5, BLU3); d.line((7, 0, 7, 3), fill=GRY2); d.line((8, 0, 8, 2), fill=K)
box(d, 0, 7, 15, 15, WOOD, hi=WOOD3); d.line((7, 8, 7, 14), fill=WOOD2); dots(im, YEL, (5, 10), (10, 10))
# counter
im, d = piece(1, 1)
box(d, 0, 0, 15, 7, CRM, hi=WHT); box(d, 0, 7, 15, 15, WOOD, hi=WOOD3); d.rectangle((3, 9, 12, 13), outline=WOOD2)
# fireplace
im, d = piece(2, 2)
box(d, 2, 4, 29, 31, (150, 84, 70))
for y in range(7, 31, 4):
    d.line((3, y, 28, y), fill=(98, 50, 42))
    for x in range(6 + (y // 4 % 2) * 4, 28, 8):
        d.line((x, y - 3, x, y), fill=(98, 50, 42))
box(d, 0, 1, 31, 5, WOOD3, hi=CRM); box(d, 8, 14, 23, 31, (36, 22, 20))
d.polygon([(10, 30), (12, 20), (15, 24), (17, 16), (20, 24), (22, 30)], fill=ORG); d.polygon([(13, 30), (16, 21), (19, 30)], fill=YEL)
d.line((10, 30, 21, 30), fill=WOOD2)
# crate
im, d = piece(1, 1)
box(d, 0, 0, 15, 15, WOOD3); d.rectangle((2, 2, 13, 13), fill=WOOD, outline=WOOD2); d.line((3, 12, 12, 3), fill=WOOD3, width=2)
# barrel
im, d = piece(1, 1)
d.rounded_rectangle((1, 1, 14, 15), 4, fill=WOOD, outline=K); d.ellipse((2, 0, 13, 5), fill=WOOD3, outline=K)
d.line((1, 7, 14, 7), fill=GRY2); d.line((1, 12, 14, 12), fill=GRY2); d.line((5, 6, 5, 14), fill=WOOD2); d.line((10, 6, 10, 14), fill=WOOD2)
# arcade cabinet
im, d = piece(1, 2)
box(d, 1, 0, 14, 30, BLU2); box(d, 1, 0, 14, 5, PNK); d.line((4, 2, 11, 2), fill=YEL)
box(d, 2, 7, 13, 16, (16, 16, 32)); dots(im, GLOW, (5, 9), (7, 9), (9, 9), (7, 14)); dots(im, YEL, (4, 12), (10, 11))
box(d, 0, 17, 15, 21, GRY); d.line((4, 16, 4, 18), fill=K); dots(im, RED, (4, 16), (9, 19)); dots(im, YEL, (11, 19))
d.line((5, 25, 10, 25), fill=BLU3); d.line((2, 31, 13, 31), fill=K)
# server rack
im, d = piece(1, 2)
box(d, 0, 1, 15, 30, (54, 56, 66), hi=GRY)
for i, y in enumerate(range(4, 28, 4)):
    d.rectangle((2, y, 13, y + 2), fill=(26, 28, 34)); dots(im, GLOW if i % 3 else ORG, (3, y + 1)); dots(im, GRN3, (5, y + 1)); d.line((8, y + 1, 12, y + 1), fill=GRY2)
d.line((1, 31, 14, 31), fill=K)
# workbench
im, d = piece(2, 2)
box(d, 2, 1, 29, 14, WOOD2, hi=WOOD)
d.line((6, 4, 6, 10), fill=GRY3); d.line((5, 4, 7, 4), fill=GRY3); d.line((12, 3, 12, 11), fill=RED); d.line((12, 3, 12, 5), fill=GRY3)
d.ellipse((17, 4, 22, 9), outline=GRY3); d.line((26, 4, 26, 10), fill=YEL)
box(d, 2, 23, 5, 31, WOOD2); box(d, 26, 23, 29, 31, WOOD2); box(d, 5, 27, 26, 29, WOOD2)
box(d, 0, 14, 31, 22, WOOD3, hi=CRM); box(d, 0, 21, 31, 24, WOOD); box(d, 20, 15, 27, 19, RED, hi=RED3); d.line((5, 18, 12, 18), fill=GRY2)
# fountain
im, d = piece(2, 2)
d.ellipse((0, 11, 31, 31), fill=GRY, outline=K); d.ellipse((3, 13, 28, 27), fill=BLU, outline=GRY2); d.arc((7, 16, 24, 24), 0, 360, fill=BLU3)
box(d, 14, 8, 17, 20, GRY3); d.ellipse((9, 5, 22, 11), fill=GRY3, outline=K); d.ellipse((11, 6, 20, 9), fill=BLU3)
d.line((15, 0, 15, 5), fill=WHT); d.line((16, 1, 16, 5), fill=BLU3); d.line((10, 10, 9, 16), fill=BLU3); d.line((21, 10, 22, 16), fill=BLU3)
# fish tank
im, d = piece(2, 2)
box(d, 2, 20, 29, 31, WOOD2, hi=WOOD); d.line((15, 22, 15, 30), fill=K)
box(d, 0, 4, 31, 20, BLU3, hi=WHT); d.rectangle((1, 8, 30, 16), fill=BLU); d.rectangle((1, 17, 30, 19), fill=CRM)
d.line((25, 9, 25, 17), fill=GRN3); d.line((27, 11, 27, 17), fill=GRN); d.line((4, 12, 4, 17), fill=GRN3)
d.ellipse((8, 10, 13, 13), fill=ORG); d.polygon([(8, 11), (5, 9), (5, 14)], fill=ORG); dots(im, K, (12, 11)); d.ellipse((17, 13, 21, 15), fill=YEL); dots(im, YEL, (22, 13), (22, 15)); dots(im, WHT, (15, 9), (16, 7))
# grandfather clock
im, d = piece(1, 2)
box(d, 2, 0, 13, 12, WOOD, hi=WOOD3); box(d, 4, 12, 11, 25, WOOD2); box(d, 2, 25, 13, 31, WOOD, hi=WOOD3)
d.ellipse((4, 2, 11, 9), fill=WHT, outline=K); d.line((7, 4, 7, 6), fill=K); d.line((7, 6, 9, 6), fill=K)
d.line((7, 13, 7, 20), fill=YEL2); d.ellipse((6, 19, 9, 22), fill=YEL)
# chest
im, d = piece(1, 1)
d.rounded_rectangle((0, 1, 15, 14), 3, fill=WOOD, outline=K); box(d, 0, 7, 15, 14, WOOD, lo=WOOD2)
d.line((3, 2, 3, 13), fill=YEL2); d.line((12, 2, 12, 13), fill=YEL2); box(d, 6, 6, 9, 10, YEL)

# checkers table
im, d = piece(1, 1)
box(d, 2, 11, 4, 15, WOOD2); box(d, 11, 11, 13, 15, WOOD2)
box(d, 0, 0, 15, 11, WOOD, hi=WOOD3); d.line((1, 11, 14, 11), fill=WOOD2)
for y in range(4):
    for x in range(6):
        d.rectangle((2 + x * 2, 2 + y * 2, 3 + x * 2, 3 + y * 2), fill=CRM if (x + y) % 2 else (70, 42, 24))
dots(im, RED, (4, 2), (8, 2)); dots(im, WHT, (6, 8), (10, 8))
# filing cabinet
im, d = piece(1, 2)
box(d, 1, 2, 14, 30, GRY, hi=GRY3); d.line((13, 4, 13, 29), fill=GRY2)
for y in (5, 13, 21):
    box(d, 3, y, 12, y + 7, GRY3, edge=GRY2, hi=WHT)
    d.rectangle((6, y + 1, 9, y + 2), fill=CRM, outline=None); d.line((5, y + 5, 10, y + 5), fill=K)
box(d, 3, 0, 11, 3, YEL, hi=CRM); dots(im, K, (2, 31), (13, 31))
# calendar on an easel
im, d = piece(1, 2)
d.line((4, 20, 2, 31), fill=WOOD2); d.line((11, 20, 13, 31), fill=WOOD2); d.line((7, 20, 7, 30), fill=K); d.line((3, 26, 12, 26), fill=WOOD)
box(d, 0, 2, 15, 21, WHT); d.rectangle((1, 3, 14, 7), fill=RED); d.line((1, 7, 14, 7), fill=RED2)
dots(im, K, (4, 1), (4, 2), (11, 1), (11, 2)); d.line((4, 5, 11, 5), fill=WHT)
for y in (10, 13, 16):
    for x in (2, 5, 8, 11):
        d.rectangle((x, y, x + 1, y + 1), fill=GRY)
d.rectangle((8, 13, 9, 14), fill=PNK); d.rectangle((5, 16, 6, 17), fill=TEAL); d.line((1, 20, 14, 20), fill=GRY3)

# chess table
im, d = piece(1, 1)
box(d, 2, 11, 4, 15, WOOD2); box(d, 11, 11, 13, 15, WOOD2)
box(d, 0, 0, 15, 11, WOOD2, hi=WOOD); d.line((1, 11, 14, 11), fill=K)
for y in range(4):
    for x in range(6):
        d.rectangle((2 + x * 2, 2 + y * 2, 3 + x * 2, 3 + y * 2), fill=WHT if (x + y) % 2 else (72, 82, 104))
d.line((4, 1, 4, 4), fill=WHT); dots(im, WHT, (3, 4), (5, 4)); d.line((11, 4, 11, 7), fill=K); dots(im, K, (10, 7), (12, 7))
# card table
im, d = piece(1, 1)
box(d, 2, 11, 4, 15, WOOD2); box(d, 11, 11, 13, 15, WOOD2)
d.rounded_rectangle((0, 0, 15, 11), 3, fill=WOOD, outline=K); d.rounded_rectangle((2, 2, 13, 9), 2, fill=GRN, outline=GRN2)
box(d, 3, 3, 6, 7, WHT, edge=GRY2); dots(im, RED, (4, 5), (5, 5)); box(d, 8, 4, 11, 8, WHT, edge=GRY2); dots(im, K, (9, 6), (10, 6))
# sketching easel
im, d = piece(1, 2)
d.line((5, 18, 2, 31), fill=WOOD2); d.line((10, 18, 13, 31), fill=WOOD2); d.line((7, 18, 7, 29), fill=K); d.line((8, 0, 8, 3), fill=WOOD2)
box(d, 0, 2, 15, 19, WHT); box(d, 0, 19, 15, 22, WOOD, hi=WOOD3)
d.arc((3, 6, 11, 14), 180, 360, fill=PNK); d.arc((5, 8, 9, 14), 180, 360, fill=BLU); d.line((2, 15, 13, 15), fill=GRN); dots(im, YEL, (12, 5), (13, 5), (12, 6), (13, 6))
dots(im, RED, (3, 19), (4, 19)); dots(im, BLU, (7, 19), (8, 19))
# street lamp
im, d = piece(1, 2)
d.line((7, 9, 7, 29), fill=GRY2); d.line((8, 9, 8, 29), fill=K); box(d, 5, 27, 10, 31, GRY2, hi=GRY)
d.polygon([(4, 3), (11, 3), (10, 9), (5, 9)], fill=YEL, outline=K); d.rectangle((6, 5, 9, 7), fill=CRM); d.line((5, 2, 10, 2), fill=K); d.line((7, 0, 8, 0), fill=K); d.line((6, 1, 9, 1), fill=K)
# campfire
im, d = piece(1, 1)
d.ellipse((0, 9, 15, 15), fill=GRY2, outline=K); d.ellipse((2, 10, 13, 14), fill=(60, 40, 30))
d.line((3, 13, 12, 10), fill=WOOD, width=2); d.line((3, 10, 12, 13), fill=WOOD2, width=2)
d.polygon([(4, 11), (5, 6), (7, 8), (8, 1), (10, 6), (12, 5), (11, 11)], fill=ORG); d.polygon([(6, 11), (7, 7), (8, 5), (9, 8), (9, 11)], fill=YEL); dots(im, WHT, (8, 10), (7, 10))
# paving, a square of slabs that joins up on all sides
im, d = piece(3, 3)
d.rectangle((0, 0, 47, 47), fill=(176, 170, 158))
for y in range(6):
    for x in range(-1, 6):
        x0, y0 = x * 8 + (y % 2) * 4, y * 8
        c = [(190, 184, 172), (182, 176, 164), (198, 192, 180), (186, 178, 170)][(x * 3 + y * 5) % 4 if 0 <= x < 5 else (y * 5) % 4]
        d.rectangle((x0, y0, x0 + 6, y0 + 6), fill=c); d.line((x0, y0, x0 + 6, y0), fill=(210, 204, 192)); d.line((x0 + 7, y0, x0 + 7, y0 + 7), fill=(140, 134, 124))
    d.line((0, y * 8 + 7, 47, y * 8 + 7), fill=(140, 134, 124))
# a telephone's dial, laid in the paving
import math
im, d = piece(3, 3)
im.paste(cells[-2])
d.ellipse((0, 0, 47, 47), fill=VIO2, outline=K); d.ellipse((2, 2, 45, 45), fill=TEAL, outline=TEAL3); d.ellipse((5, 5, 42, 42), fill=TEAL2)
for i in range(10):
    a = math.radians(-62 - i * 29)
    x, y = 23.5 + 14.6 * math.cos(a), 23.5 + 14.6 * math.sin(a)
    d.ellipse((x - 3.4, y - 3.4, x + 3.4, y + 3.4), fill=CRM, outline=K)
    dots(im, K, (round(x), round(y)))
d.ellipse((15, 15, 32, 32), fill=YEL, outline=K); d.ellipse((17, 17, 30, 30), outline=YEL2)
d.arc((19, 20, 28, 28), 180, 360, fill=K, width=2); d.rectangle((18, 24, 20, 26), fill=K); d.rectangle((27, 24, 29, 26), fill=K)
d.line((40, 35, 45, 40), fill=GRY3, width=2)
# the board of homes: a window with a list, on two posts
im, d = piece(2, 2)
box(d, 4, 20, 6, 31, WOOD2); box(d, 25, 20, 27, 31, WOOD2)
box(d, 0, 2, 31, 23, GRY3, lo=GRY); d.rectangle((2, 4, 29, 8), fill=VIO2); d.rectangle((26, 5, 28, 7), fill=GRY3); d.rectangle((4, 6, 14, 6), fill=WHT)
d.rectangle((2, 10, 29, 21), fill=WHT)
for i, c in enumerate((RED, TEAL, YEL2)):
    y = 11 + i * 4
    d.polygon([(4, y + 1), (6, y - 1), (8, y + 1)], fill=c); d.rectangle((5, y + 1, 7, y + 2), fill=c); d.line((11, y + 1, 26 - i * 5, y + 1), fill=GRY2)
# the board with a map
im, d = piece(2, 2)
box(d, 4, 20, 6, 31, WOOD2); box(d, 25, 20, 27, 31, WOOD2)
box(d, 0, 2, 31, 23, GRY3, lo=GRY); d.rectangle((2, 4, 29, 8), fill=VIO2); d.rectangle((26, 5, 28, 7), fill=GRY3); d.rectangle((4, 6, 10, 6), fill=WHT)
d.rectangle((2, 10, 29, 21), fill=GRN); d.rectangle((3, 11, 8, 14), fill=BLU); d.line((2, 17, 29, 17), fill=CRM); d.line((16, 10, 16, 21), fill=CRM)
for p in ((11, 12), (20, 12), (25, 13), (10, 19), (22, 19)):
    d.rectangle((p[0], p[1], p[0] + 2, p[1] + 1), fill=RED)
d.rectangle((15, 16, 17, 18), fill=YEL)
# telephone box
im, d = piece(1, 2)
box(d, 1, 3, 14, 31, RED, hi=RED3); d.rectangle((0, 1, 15, 4), fill=RED2, outline=K); d.rectangle((3, 2, 12, 3), fill=WHT)
d.rectangle((3, 7, 12, 27), fill=BLU3, outline=RED2)
box(d, 6, 10, 10, 17, K); d.rectangle((7, 12, 9, 15), fill=GRY3); d.line((5, 9, 5, 17), fill=K); dots(im, YEL, (8, 11))
for y in (13, 20):
    d.line((3, y, 12, y), fill=RED2)
d.line((4, 8, 4, 12), fill=WHT); d.rectangle((2, 29, 13, 30), fill=RED2)


def board(w=2):
    """A window on two posts, as the boards of the square are."""
    im, d = piece(w, 2)
    r = w * 16 - 1
    box(d, 4 if w > 1 else 2, 20, 6 if w > 1 else 4, 31, WOOD2); box(d, r - 6 if w > 1 else r - 4, 20, r - 4 if w > 1 else r - 2, 31, WOOD2)
    box(d, 0, 2, r, 23, GRY3, lo=GRY); d.rectangle((2, 4, r - 2, 8), fill=VIO2); d.rectangle((r - 5, 5, r - 3, 7), fill=GRY3); d.rectangle((4, 6, 9, 6), fill=WHT)
    d.rectangle((2, 10, r - 2, 21), fill=WHT)
    return im, d


# to-do board
im, d = board()
for i, on in enumerate((1, 1, 0)):
    y = 11 + i * 4
    d.rectangle((4, y, 6, y + 2), outline=K)
    d.line((10, y + 1, 27 - i * 4, y + 1), fill=GRY if on else GRY2)
    if on:
        dots(im, GRN, (4, y + 1), (5, y + 2), (6, y), (7, y - 1))
# poll
im, d = board(1)
for x, h, c in ((3, 4, RED), (6, 9, TEAL), (9, 6, YEL2), (12, 3, VIO)):
    d.rectangle((x, 21 - h, x + 1, 21), fill=c)
# noticeboard: cork, with papers pinned to it
im, d = board()
d.rectangle((2, 10, 29, 21), fill=WOOD3)
for x, y, c in ((4, 11, WHT), (12, 12, YEL), (20, 11, BLU3)):
    d.rectangle((x, y, x + 5, y + 7), fill=c); d.line((x + 1, y + 3, x + 4, y + 3), fill=GRY2); d.line((x + 1, y + 5, x + 3, y + 5), fill=GRY2); dots(im, RED, (x + 2, y), (x + 3, y))
# what's on: a page of a calendar and a clock
im, d = board()
for r in range(3):
    for c in range(4):
        d.rectangle((4 + c * 3, 11 + r * 4, 5 + c * 3, 12 + r * 4), fill=PNK if (r, c) == (1, 2) else GRY)
d.ellipse((18, 11, 27, 20), fill=CRM, outline=K); d.line((22, 16, 22, 13), fill=K); d.line((22, 16, 25, 16), fill=K)
# guestbook on a stand
im, d = piece(1, 1)
d.line((7, 9, 7, 14), fill=WOOD2); d.line((8, 9, 8, 14), fill=K); box(d, 4, 13, 11, 15, WOOD2)
d.polygon([(0, 3), (7, 5), (8, 5), (15, 3), (15, 9), (8, 11), (7, 11), (0, 9)], fill=RED2, outline=K)
d.polygon([(1, 2), (7, 4), (7, 9), (1, 7)], fill=WHT, outline=K); d.polygon([(8, 4), (14, 2), (14, 7), (8, 9)], fill=WHT, outline=K)
d.line((3, 4, 5, 5), fill=GRY2); d.line((3, 6, 5, 7), fill=GRY2); d.line((10, 5, 12, 4), fill=GRY2)

# swap shelf: a pigeonhole for each kind of thing
im, d = piece(2, 2)
box(d, 0, 4, 31, 31, WOOD, hi=WOOD3)
for r in range(2):
    d.rectangle((2, 7 + r * 11, 29, 15 + r * 11), fill=WOOD2)
    d.line((2, 16 + r * 11, 29, 16 + r * 11), fill=WOOD3)
for i, c in enumerate((TEAL, PNK, YEL, VIO)):
    box(d, 3 + i * 7, 8, 8 + i * 7, 14, c); d.line((4 + i * 7, 9, 7 + i * 7, 9), fill=WHT)
box(d, 3, 19, 9, 25, BLU); d.rectangle((5, 19, 7, 21), fill=GRY3); d.rectangle((5, 23, 7, 25), fill=WHT)
d.polygon([(13, 18), (13, 25), (15, 23), (18, 23)], fill=WHT, outline=K)
box(d, 21, 19, 28, 25, CRM); d.line((23, 21, 26, 21), fill=RED); d.line((23, 23, 25, 23), fill=GRN)
box(d, 6, 0, 25, 5, YEL, lo=YEL2); d.line((9, 2, 14, 2), fill=K); d.line((17, 3, 22, 3), fill=K)
dots(im, K, (13, 1), (13, 3), (18, 2), (18, 4))
# picture frame, empty: canvas with a pencil line on it
im, d = piece(2, 2)
box(d, 1, 2, 30, 25, YEL2, hi=YEL); d.rectangle((3, 4, 28, 22), fill=CRM, outline=K)
d.line((8, 17, 13, 11), fill=GRY3); d.line((13, 11, 17, 15), fill=GRY3); d.line((17, 15, 21, 9), fill=GRY3); d.line((21, 9, 25, 17), fill=GRY3)
d.line((15, 0, 9, 2), fill=GRY2); d.line((16, 0, 22, 2), fill=GRY2)

# safe: a round handle on a thick door
im, d = piece(1, 2)
box(d, 0, 6, 15, 29, GRY2, hi=GRY); box(d, 2, 9, 13, 26, GRY, hi=GRY3)
d.ellipse((4, 12, 11, 19), fill=GRY3, outline=K); d.line((7, 13, 7, 18), fill=GRY2); d.line((5, 15, 10, 15), fill=GRY2); dots(im, YEL, (7, 15), (8, 15), (7, 16), (8, 16))
box(d, 5, 21, 10, 24, (26, 40, 30)); dots(im, GRN3, (6, 22), (8, 22)); d.line((14, 11, 14, 14), fill=K); d.line((14, 21, 14, 24), fill=K)
d.rectangle((1, 30, 3, 31), fill=K); d.rectangle((12, 30, 14, 31), fill=K)

# shelf with files: folders standing in it, and a box of disks
im, d = piece(2, 2)
box(d, 0, 3, 31, 31, GRY2, hi=GRY)
for y in (6, 18):
    d.rectangle((2, y, 29, y + 9), fill=(54, 56, 66)); d.line((2, y + 10, 29, y + 10), fill=GRY3)
for i, c in enumerate((YEL, TEAL, YEL, RED, CRM)):
    x = 3 + i * 4
    d.rectangle((x, 7, x + 2, 15), fill=c, outline=None); d.line((x + 3, 7, x + 3, 15), fill=K); d.line((x, 9, x + 2, 9), fill=WHT)
d.polygon([(24, 15), (26, 8), (28, 8), (28, 15)], fill=BLU); d.line((26, 10, 27, 10), fill=WHT)
box(d, 3, 22, 13, 27, WOOD, hi=WOOD3)
for x, c in ((4, BLU), (7, RED), (10, TEAL)): d.rectangle((x, 20, x + 2, 23), fill=c); d.line((x, 20, x + 2, 20), fill=WHT)
d.polygon([(16, 21), (20, 21), (21, 22), (28, 22), (28, 27), (16, 27)], fill=YEL, outline=K); d.line((17, 23, 27, 23), fill=CRM)
box(d, 7, 0, 24, 4, WHT); d.line((10, 2, 21, 2), fill=BLU)

# lever, button, plate, lamp, sounder, gate, hidden door, wall, screen; then
# the same while they are on, after everything else
def lever(on):
    im, d = piece(1, 1)
    box(d, 3, 9, 12, 15, GRY2, hi=GRY3); d.line((5, 12, 10, 12), fill=K)
    a = (12, 2) if on else (3, 2)
    d.line((7, 11) + a, fill=K, width=3); d.line((7, 11) + a, fill=GRY3)
    d.ellipse((a[0] - 2, a[1] - 2, a[0] + 2, a[1] + 2), fill=GRN3 if on else RED, outline=K)
def pushbutton(on):
    im, d = piece(1, 1)
    box(d, 6, 8, 9, 15, GRY2, hi=GRY); box(d, 2, 2, 13, 11, GRY, hi=GRY3, lo=GRY2)
    d.ellipse((4, 4, 11, 10) if on else (4, 3, 11, 9), fill=RED2 if on else RED, outline=K)
    if not on: d.line((6, 5, 8, 5), fill=RED3)
def plate(on):
    im, d = piece(1, 1)
    box(d, 1, 1, 14, 14, GRY2 if on else GRY, hi=K if on else GRY3, lo=GRY if on else GRY2)
    box(d, 4, 4, 11, 11, GRY if on else GRY3, edge=GRY2)
    dots(im, YEL if on else GRY2, (7, 7), (8, 7), (7, 8), (8, 8))
def signallamp(on):
    im, d = piece(1, 2)
    if on: d.ellipse((0, 0, 15, 14), fill=(255, 238, 150))
    d.rectangle((7, 13, 8, 28), fill=GRY2, outline=None); d.line((6, 14, 6, 28), fill=K); d.line((9, 14, 9, 28), fill=K); box(d, 3, 28, 12, 31, GRY2, hi=GRY)
    d.ellipse((3, 2, 12, 12), fill=YEL if on else (92, 84, 70), outline=K); d.line((6, 4, 7, 4), fill=WHT if on else GRY); box(d, 5, 11, 10, 14, GRY)
def sounder(on):
    im, d = piece(1, 1)
    box(d, 2, 1, 13, 15, WOOD, hi=WOOD3, lo=WOOD2); d.ellipse((4, 6, 11, 13), fill=(60, 56, 52), outline=K); d.ellipse((6, 8, 9, 11), fill=GRY if on else GRY2, outline=None)
    dots(im, GRN3 if on else RED2, (7, 3), (8, 3))
    if on: d.line((0, 5, 0, 10), fill=TEAL3); d.line((15, 5, 15, 10), fill=TEAL3)
def gate(on):
    im, d = piece(1, 2)
    if on:
        d.rectangle((0, 4, 2, 31), fill=GRY2, outline=K); d.rectangle((13, 4, 15, 31), fill=GRY2, outline=K); d.line((1, 6, 1, 30), fill=GRY3); d.line((14, 6, 14, 30), fill=GRY3)
        return
    for x in (1, 4, 7, 10, 13): d.line((x, 6, x, 31), fill=K); d.line((x + 1, 6, x + 1, 31), fill=GRY); dots(im, GRY3, (x, 4), (x, 5), (x + 1, 5))
    for y in (10, 24): d.rectangle((0, y, 15, y + 2), fill=GRY2, outline=K)
    d.rectangle((6, 16, 10, 20), fill=YEL2, outline=K); dots(im, K, (8, 18))
def hiddendoor(on):
    im, d = piece(2, 2)
    x0 = 24 if on else 0
    box(d, x0, 2, 31, 31, WOOD2, hi=WOOD3)
    if on:
        d.line((27, 5, 27, 29), fill=WOOD3); d.rectangle((0, 28, 23, 31), fill=(44, 34, 28)); d.line((0, 28, 23, 28), fill=K)
        return
    for y in (5, 14, 23):
        d.rectangle((2, y, 29, y + 7), fill=(60, 38, 24))
        x = 3
        for c, w, h in ((RED, 2, 6), (TEAL, 3, 7), (CRM, 2, 5), (VIO, 3, 6), (GRN, 2, 7), (YEL2, 3, 5), (BLU, 2, 6), (RED2, 3, 7)):
            if y == 14: c = {RED: GRN, TEAL: BLU, CRM: RED, VIO: CRM}.get(c, c)
            d.rectangle((x, y + 7 - h + 1, x + w - 1, y + 7), fill=c); x += w + (1 if (x + y) % 3 else 0)
def secretwall(on):
    im, d = piece(1, 1)
    if on:
        d.rectangle((0, 0, 1, 15), fill=(154, 90, 72)); d.rectangle((14, 0, 15, 15), fill=(154, 90, 72)); d.line((2, 0, 2, 15), fill=K); d.line((13, 0, 13, 15), fill=K); d.line((3, 15, 12, 15), fill=(94, 51, 40)); return
    d.rectangle((0, 0, 15, 15), fill=(154, 90, 72))
    for r in range(4):
        d.line((0, r * 4 + 3, 15, r * 4 + 3), fill=(94, 51, 40)); x = 4 if r % 2 == 0 else 12; d.line((x, r * 4, x, r * 4 + 3), fill=(94, 51, 40))
    d.line((0, 0, 15, 0), fill=(192, 122, 100))
def bigscreen(on):
    im, d = piece(3, 2)
    box(d, 0, 0, 47, 26, (44, 46, 54), hi=GRY2); d.rectangle((2, 2, 45, 24), fill=TEAL2 if on else (18, 22, 30))
    if on:
        d.rectangle((2, 2, 45, 5), fill=VIO); d.rectangle((5, 8, 22, 21), fill=WHT, outline=K); d.line((5, 9, 22, 9), fill=VIO3); d.rectangle((26, 9, 41, 19), fill=CRM, outline=K)
        for y in (12, 15, 18): d.line((8, y, 18, y), fill=GRY)
        for i, h in enumerate((3, 6, 4, 8)): d.rectangle((28 + i * 3, 18 - h, 29 + i * 3, 18), fill=RED)
    else:
        d.line((6, 5, 14, 5), fill=(40, 48, 62)); d.line((5, 6, 9, 6), fill=(40, 48, 62))
    dots(im, GRN3 if on else RED2, (44, 25)); d.rectangle((8, 27, 11, 30), fill=GRY2, outline=K); d.rectangle((36, 27, 39, 30), fill=GRY2, outline=K); d.line((5, 31, 14, 31), fill=K); d.line((33, 31, 42, 31), fill=K)
REACT = (lever, pushbutton, plate, signallamp, sounder, gate, hiddendoor, secretwall, bigscreen)
for f in REACT: f(False)

# ---- the seasons ----
LEAF, LEAF2, LEAF3 = (232, 120, 40), (176, 70, 28), (246, 178, 64)
BLO, BLO2, BLO3 = (244, 168, 196), (214, 112, 156), (255, 214, 226)
ICE, ICE2, ICE3 = (196, 224, 240), (150, 190, 218), (236, 246, 252)
SAND, SAND2 = (232, 208, 140), (200, 168, 96)
PUM, PUM2, PUM3 = (236, 126, 34), (184, 84, 20), (250, 170, 80)


def crown(im, d, blobs, c, c2, c3, spots=None):
    """The top of a tree: round heaps with light from the upper left."""
    for x, y, r in blobs:
        d.ellipse((x - r - 1, y - r - 1, x + r + 1, y + r + 1), fill=K)
    for x, y, r in blobs:
        d.ellipse((x - r, y - r, x + r, y + r), fill=c2)
    for x, y, r in blobs:
        d.ellipse((x - r, y - r, x + r - 2, y + r - 3), fill=c)
    for x, y, r in blobs:
        d.ellipse((x - r + 2, y - r + 1, x, y - r // 3), fill=c3)
    for p in spots or ():
        dots(im, c3 if (p[0] + p[1]) % 2 else c2, p)


def tree(c, c2, c3, fallen):
    im, d = piece(2, 2)
    d.rectangle((13, 18, 18, 29), fill=WOOD2, outline=K); d.line((14, 19, 14, 28), fill=WOOD)
    d.line((12, 30, 19, 30), fill=K)
    crown(im, d, [(8, 13, 6), (23, 13, 6), (15, 7, 6), (15, 15, 6)], c, c2, c3, [(5, 15), (11, 17), (20, 17), (26, 14), (18, 5), (22, 8), (9, 9)])
    dots(im, c, *fallen); dots(im, c2, *[(x + 1, y) for x, y in fallen[::2]])


# a counter to sell things over, under a striped awning
im, d = piece(2, 2)
box(d, 1, 6, 3, 30, WOOD2); box(d, 28, 6, 30, 30, WOOD2)
box(d, 1, 19, 30, 30, WOOD, hi=WOOD3, lo=WOOD2)
box(d, 0, 16, 31, 20, WOOD3, lo=WOOD)
for x in (6, 13, 20, 27): d.line((x, 22, x, 28), fill=WOOD2)
box(d, 5, 10, 10, 16, TEAL, hi=TEAL3); box(d, 13, 12, 17, 16, YEL, hi=WHT); d.ellipse((20, 9, 26, 16), fill=VIO, outline=K); dots(im, VIO3, (22, 11), (23, 11))
for i in range(8):
    x = i * 4; d.rectangle((x, 0, x + 3, 7), fill=RED if i % 2 else WHT); d.rectangle((x, 7, x + 3, 9), fill=RED2 if i % 2 else CRM)
d.rectangle((0, 0, 31, 9), outline=K); d.line((1, 1, 30, 1), fill=RED3)
box(d, 11, 22, 20, 28, YEL, lo=YEL2); d.line((15, 23, 15, 27), fill=K); d.line((13, 25, 18, 25), fill=YEL2)

# a glass case for a museum
im, d = piece(2, 2)
box(d, 1, 18, 30, 30, WOOD2, hi=WOOD, lo=K)
box(d, 0, 15, 31, 18, WOOD3, lo=WOOD)
box(d, 2, 3, 29, 15, BLU3, hi=WHT); d.line((4, 5, 8, 5), fill=WHT); d.line((4, 7, 6, 7), fill=WHT)
d.ellipse((6, 9, 12, 13), fill=YEL, outline=K); d.polygon([(17, 13), (20, 7), (23, 13)], fill=GRY3, outline=K); dots(im, RED, (26, 12), (26, 11))
box(d, 11, 21, 20, 26, YEL, lo=YEL2); d.line((13, 23, 18, 23), fill=K); d.line((13, 25, 16, 25), fill=K)

# -- spring
# cherry tree in blossom
tree(BLO, BLO2, BLO3, [(4, 28), (8, 30), (23, 29), (27, 27), (21, 31)])
# a box of tulips
im, d = piece(2, 1)
for i, c in enumerate((RED3, YEL, PNK, VIO3, ORG)):
    x = 3 + i * 6
    d.line((x + 1, 5, x + 1, 9), fill=GRN); dots(im, GRN3, (x - 1, 8), (x + 3, 7), (x, 9))
    d.rectangle((x - 1, 1, x + 3, 5), fill=K); d.rectangle((x, 2, x + 2, 4), fill=c); dots(im, c, (x, 1), (x + 2, 1)); dots(im, WHT, (x, 3))
box(d, 0, 9, 31, 15, WOOD, hi=WOOD3, lo=WOOD2)
for x in (8, 16, 24): d.line((x, 10, x, 14), fill=WOOD2)
# a basket of painted eggs
im, d = piece(1, 1)
d.arc((2, 0, 13, 14), 180, 360, fill=WOOD2); d.arc((3, 1, 12, 13), 180, 360, fill=WOOD3)
for x, c, c2 in ((2, TEAL3, WHT), (6, PNK, YEL), (10, BLU3, VIO)):
    d.ellipse((x, 4, x + 4, 11), fill=c, outline=K); d.line((x + 1, 7, x + 3, 7), fill=c2)
box(d, 1, 9, 14, 15, WOOD3, lo=WOOD2)
for x in range(3, 14, 3): d.line((x, 10, x, 14), fill=WOOD)
d.line((2, 12, 13, 12), fill=WOOD)
# a birdhouse on a pole, and who lives there
im, d = piece(1, 2)
d.rectangle((7, 16, 8, 30), fill=WOOD2); d.line((6, 16, 6, 30), fill=K); d.line((9, 16, 9, 30), fill=K); d.line((4, 31, 11, 31), fill=GRN2)
box(d, 3, 7, 12, 17, BLU3, lo=BLU)
d.polygon([(7, 0), (8, 0), (15, 7), (15, 8), (0, 8), (0, 7)], fill=RED, outline=K); d.line((6, 3, 2, 7), fill=RED3)
d.ellipse((5, 9, 10, 14), fill=K); dots(im, YEL, (7, 11), (8, 11), (7, 12), (8, 12)); dots(im, ORG, (8, 13)); d.line((7, 16, 8, 16), fill=WOOD3)
# a blanket for a picnic
im, d = piece(3, 2)
d.rectangle((1, 1, 46, 30), fill=WHT, outline=RED2)
for y in range(2, 30, 4):
    for x in range(2, 46, 4):
        n = (x // 4) % 2 + (y // 4) % 2
        if n: d.rectangle((x, y, min(x + 3, 45), min(y + 3, 29)), fill=RED if n == 2 else RED3)
box(d, 6, 7, 18, 16, WOOD3, lo=WOOD2); d.line((6, 10, 18, 10), fill=WOOD2); d.arc((8, 3, 16, 11), 180, 360, fill=WOOD2); d.line((12, 11, 12, 15), fill=WOOD)
d.ellipse((28, 16, 38, 24), fill=GRY3, outline=GRY2); d.ellipse((30, 17, 36, 21), fill=RED, outline=RED2); dots(im, GRN, (33, 16), (34, 15))
d.rectangle((26, 5, 30, 11), fill=BLU3, outline=K); d.rectangle((35, 7, 41, 10), fill=YEL, outline=YEL2)
# a watering can
im, d = piece(1, 1)
d.arc((7, 1, 15, 12), 230, 80, fill=TEAL2); d.arc((8, 2, 14, 11), 230, 80, fill=K)
d.line((1, 4, 5, 10), fill=K, width=3); d.line((1, 4, 5, 10), fill=TEAL3); d.line((0, 3, 3, 2), fill=K); d.line((0, 4, 2, 3), fill=GRY3)
box(d, 4, 6, 12, 15, TEAL, hi=TEAL3, lo=TEAL2); d.line((5, 10, 11, 10), fill=TEAL2)
# a rabbit of chocolate
im, d = piece(1, 1)
for x in (5, 9):
    d.ellipse((x - 1, 0, x + 2, 7), fill=WOOD, outline=K); dots(im, WOOD3, (x, 3), (x, 4))
d.ellipse((3, 5, 12, 11), fill=WOOD, outline=K); d.ellipse((2, 9, 13, 15), fill=WOOD, outline=K)
d.rectangle((3, 10, 12, 11), fill=WOOD); d.line((4, 7, 5, 6), fill=WOOD3); dots(im, K, (6, 8), (10, 8)); dots(im, BLO, (8, 9))
d.line((4, 11, 11, 11), fill=YEL); box(d, 6, 11, 9, 13, YEL)
# a swing under flowers
im, d = piece(2, 2)
for x in (1, 28): box(d, x, 5, x + 2, 31, WHT, lo=GRY)
box(d, 0, 2, 31, 6, WHT, lo=GRY)
for i, x in enumerate(range(1, 31, 3)):
    y = 1 + (i * 5) % 4; d.rectangle((x, y, x + 2, y + 2), fill=GRN if i % 3 else GRN3); dots(im, (PNK, BLO3, YEL)[i % 3], (x + 1, y + 1))
for x in (8, 23): d.line((x, 7, x, 21), fill=GRY2)
box(d, 6, 14, 25, 18, WOOD, hi=WOOD3); box(d, 5, 21, 26, 24, WOOD3, lo=WOOD); d.line((7, 25, 24, 25), fill=(0, 0, 0, 60))

# -- summer
# a deck chair
im, d = piece(1, 2)
d.line((7, 20, 12, 30), fill=WOOD2, width=2); d.line((8, 20, 3, 30), fill=WOOD2, width=2)
for i in range(12):
    c = (BLU, WHT)[i % 4 // 2]
    d.line((3, 6 + i, 12, 6 + i), fill=c)
d.rectangle((2, 4, 13, 6), fill=WOOD3, outline=K); d.line((2, 7, 2, 18), fill=K); d.line((13, 7, 13, 18), fill=K)
for i in range(6): d.line((3, 18 + i, 12, 18 + i), fill=(BLU2, GRY3)[i % 4 // 2])
box(d, 1, 23, 14, 25, WOOD3, lo=WOOD); d.line((2, 26, 2, 31), fill=K); d.line((13, 26, 13, 31), fill=K)
# an umbrella for the beach
im, d = piece(2, 2)
d.rectangle((15, 12, 16, 30), fill=WOOD3); d.line((14, 13, 14, 30), fill=K); d.line((17, 13, 17, 30), fill=K); d.ellipse((9, 28, 22, 31), fill=SAND, outline=SAND2)
d.pieslice((0, 0, 31, 28), 180, 360, fill=RED, outline=K)
for a, b, c in ((180, 216, RED), (216, 252, WHT), (252, 288, YEL), (288, 324, WHT), (324, 360, RED)): d.pieslice((1, 1, 30, 27), a, b, fill=c)
d.line((0, 14, 31, 14), fill=K); d.line((15, 0, 16, 0), fill=K)
for x in (3, 9, 15, 21, 27): dots(im, K, (x, 15), (x + 1, 15))
# a paddling pool
im, d = piece(2, 2)
d.ellipse((0, 4, 31, 31), fill=YEL2, outline=K); d.ellipse((0, 2, 31, 27), fill=YEL, outline=K); d.ellipse((4, 5, 27, 23), fill=BLU3, outline=K)
d.ellipse((6, 8, 25, 22), fill=(110, 172, 236)); d.line((8, 12, 12, 12), fill=WHT); d.line((17, 18, 22, 18), fill=WHT); d.line((10, 17, 13, 17), fill=WHT)
for x, y in ((3, 10), (2, 17), (28, 10), (28, 18), (10, 25), (20, 25)): d.rectangle((x, y, x + 1, y + 1), fill=RED)
d.ellipse((17, 8, 23, 13), fill=YEL, outline=K); d.ellipse((20, 5, 24, 10), fill=YEL, outline=K); dots(im, ORG, (25, 8), (25, 7)); dots(im, K, (22, 7))
# a barbecue
im, d = piece(1, 2)
d.line((4, 21, 2, 31), fill=K); d.line((11, 21, 13, 31), fill=K); d.line((7, 22, 7, 30), fill=GRY2); d.line((3, 27, 12, 27), fill=GRY2)
d.pieslice((0, 9, 15, 24), 0, 180, fill=GRY2, outline=K); d.rectangle((0, 14, 15, 17), fill=GRY, outline=K); d.line((1, 15, 14, 15), fill=GRY3)
d.rectangle((3, 12, 7, 14), fill=RED2, outline=K); d.rectangle((9, 12, 13, 14), fill=WOOD, outline=K); dots(im, RED3, (4, 13), (6, 13)); dots(im, ORG, (3, 19), (7, 20), (11, 19))
for x, y in ((4, 9), (5, 7), (4, 5), (10, 10), (11, 8), (10, 6), (11, 4)): dots(im, GRY3, (x, y))
# a cart with ice cream
im, d = piece(2, 2)
for x in (4, 27): d.line((x, 9, x, 17), fill=GRY2)
for i in range(8): d.rectangle((i * 4, 3, i * 4 + 3, 9), fill=(PNK, WHT)[i % 2])
d.rectangle((0, 2, 31, 4), fill=PNK, outline=K); d.line((0, 9, 31, 9), fill=K); d.line((0, 3, 0, 9), fill=K); d.line((31, 3, 31, 9), fill=K)
box(d, 1, 17, 30, 27, WHT, hi=GRY3, lo=GRY3); d.line((1, 20, 30, 20), fill=TEAL)
d.polygon([(13, 22), (18, 22), (16, 26), (15, 26)], fill=WOOD3); d.rectangle((13, 20, 18, 22), fill=PNK)
for x, c in ((6, BLO), (12, WHT), (18, WOOD2), (24, GRN3)): d.ellipse((x - 2, 12, x + 3, 18), fill=c, outline=K)
box(d, 2, 16, 29, 18, GRY3)
for x in (6, 24): d.ellipse((x - 3, 25, x + 3, 31), fill=GRY2, outline=K); dots(im, WHT, (x, 28))
# a surfboard in the sand
im, d = piece(1, 2)
d.ellipse((1, 27, 14, 31), fill=SAND, outline=SAND2)
d.ellipse((3, 0, 12, 34), fill=TEAL3, outline=K); d.rectangle((0, 30, 15, 31), fill=(0, 0, 0, 0)); d.ellipse((2, 27, 13, 31), fill=SAND)
d.line((7, 2, 7, 26), fill=WHT); d.line((8, 2, 8, 26), fill=WHT); d.line((4, 12, 11, 8), fill=ORG, width=2); d.line((4, 17, 11, 13), fill=PNK, width=2); d.line((3, 28, 12, 28), fill=SAND2)
# a towel to lie on
im, d = piece(1, 2)
d.rectangle((1, 1, 14, 30), fill=ORG, outline=K)
for i, y in enumerate(range(2, 30, 4)): d.rectangle((2, y, 13, min(y + 3, 29)), fill=(YEL, ORG)[i % 2])
box(d, 3, 3, 12, 9, WHT, lo=GRY3)
for x in range(2, 14, 2): dots(im, WHT, (x, 0), (x, 31))
# a castle of sand
im, d = piece(1, 1)
d.ellipse((0, 11, 15, 15), fill=SAND2)
for x, y in ((1, 6), (11, 6)): box(d, x, y, x + 3, 14, SAND, edge=K, lo=SAND2); dots(im, SAND, (x + 1, y))
box(d, 4, 4, 11, 14, SAND, edge=K, lo=SAND2); dots(im, SAND, (5, 4), (7, 4), (9, 4)); d.rectangle((7, 10, 8, 14), fill=K)
d.line((8, 0, 8, 4), fill=K); d.polygon([(9, 0), (12, 1), (9, 2)], fill=RED); dots(im, WHT, (3, 9), (13, 10))

# -- autumn
# a maple tree
tree(LEAF, LEAF2, LEAF3, [(3, 27), (7, 30), (10, 28), (22, 30), (26, 28), (28, 30), (24, 27)])
# a carved pumpkin
im, d = piece(1, 1)
d.rectangle((7, 0, 9, 4), fill=GRN2, outline=K); d.ellipse((0, 3, 15, 15), fill=PUM, outline=K)
for x in (4, 11): d.line((x, 4, x, 14), fill=PUM2)
d.line((2, 6, 3, 5), fill=PUM3); d.line((6, 5, 8, 5), fill=PUM3)
d.polygon([(3, 9), (5, 6), (6, 9)], fill=YEL); d.polygon([(9, 9), (10, 6), (12, 9)], fill=YEL)
d.rectangle((4, 11, 11, 12), fill=YEL); dots(im, PUM2, (5, 11), (8, 12), (10, 11))
# a scarecrow
im, d = piece(1, 2)
d.rectangle((7, 14, 8, 31), fill=WOOD2); d.line((0, 15, 15, 15), fill=WOOD2)
box(d, 3, 13, 12, 23, RED, lo=RED2); d.line((7, 14, 7, 22), fill=RED2); d.line((4, 18, 11, 18), fill=RED2); box(d, 8, 19, 10, 21, BLU)
d.rectangle((0, 14, 3, 17), fill=RED, outline=K); d.rectangle((12, 14, 15, 17), fill=RED, outline=K); dots(im, YEL, (0, 18), (1, 19), (14, 18), (15, 19), (4, 24), (6, 25), (9, 24), (11, 25))
d.ellipse((4, 5, 11, 13), fill=CRM, outline=K); dots(im, K, (6, 8), (9, 8), (6, 11), (7, 11), (8, 11), (9, 11)); dots(im, ORG, (7, 9), (8, 9))
d.rectangle((1, 5, 14, 6), fill=WOOD2, outline=K); d.polygon([(4, 5), (6, 0), (10, 1), (11, 5)], fill=WOOD, outline=K); d.line((5, 4, 10, 4), fill=RED)
# a bale of hay
im, d = piece(1, 1)
box(d, 0, 3, 15, 15, SAND2, hi=YEL, lo=YEL2)
for i, (x, y) in enumerate(((2, 6), (6, 8), (10, 6), (3, 11), (8, 12), (12, 10), (5, 5), (11, 13))): d.line((x, y, x + 2, y + (i % 2)), fill=YEL if i % 2 else YEL2)
d.line((4, 3, 4, 15), fill=RED2); d.line((11, 3, 11, 15), fill=RED2); dots(im, YEL, (1, 2), (7, 2), (14, 2))
# leaves that were raked together
im, d = piece(2, 2)
import random
r = random.Random(4)
for i in range(230):
    a, b = r.gauss(0, 5.4), r.gauss(0, 4.4)
    x, y = int(15.5 + max(-14, min(14, a))), int(17 + max(-13, min(12, b)))
    c = (LEAF, LEAF2, LEAF3, RED, YEL2, LEAF)[r.randrange(6)]
    d.rectangle((x, y, x + 1, y + 1), fill=c); dots(im, tuple(v * 3 // 4 for v in c), (x + 1, min(y + 1, 31)))
# a cauldron
im, d = piece(1, 1)
d.ellipse((1, 4, 14, 15), fill=GRY2, outline=K); d.ellipse((1, 2, 14, 8), fill=GRY, outline=K); d.ellipse((3, 3, 12, 7), fill=GRN3, outline=K)
d.line((3, 10, 4, 12), fill=GRY); dots(im, WHT, (6, 4), (9, 5)); d.ellipse((4, 0, 6, 2), fill=GRN3); d.ellipse((9, 1, 11, 3), fill=GRN3); dots(im, GRN3, (8, 0)); dots(im, K, (2, 15), (13, 15))
dots(im, ORG, (5, 15), (8, 15), (10, 15)); dots(im, YEL, (6, 15), (9, 15))
# a gravestone of cardboard
im, d = piece(1, 1)
d.pieslice((2, 0, 13, 11), 180, 360, fill=GRY, outline=K); d.rectangle((2, 6, 13, 14), fill=GRY); d.line((2, 5, 2, 14), fill=K); d.line((13, 5, 13, 14), fill=K); d.line((4, 2, 4, 13), fill=GRY3)
d.line((6, 4, 9, 4), fill=GRY2); d.line((5, 7, 10, 7), fill=GRY2); d.line((6, 9, 9, 9), fill=GRY2); d.line((10, 1, 9, 4), fill=GRY2)
d.rectangle((0, 14, 15, 15), fill=GRN2); dots(im, GRN3, (1, 13), (3, 13), (12, 13), (14, 13), (8, 14))
# a table for the harvest
im, d = piece(3, 1)
box(d, 0, 4, 47, 10, ORG, hi=PUM3); d.rectangle((0, 10, 47, 11), fill=LEAF2, outline=K)
for x in (2, 43): box(d, x, 11, x + 2, 15, WOOD2)
d.ellipse((18, 0, 29, 7), fill=WOOD, outline=K); d.line((20, 2, 24, 1), fill=WOOD3); d.rectangle((16, 6, 31, 7), fill=GRY3); d.line((29, 4, 31, 2), fill=CRM)
d.ellipse((4, 2, 10, 7), fill=PUM, outline=K); dots(im, GRN2, (7, 1)); d.line((7, 3, 7, 6), fill=PUM2)
d.ellipse((36, 3, 44, 7), fill=WHT, outline=K); d.ellipse((38, 3, 42, 5), fill=RED2)
d.rectangle((13, 2, 13, 6), fill=WHT); dots(im, YEL, (13, 1)); d.rectangle((33, 2, 33, 6), fill=WHT); dots(im, YEL, (33, 1))

# -- winter
# a fir with lights
im, d = piece(2, 2)
box(d, 13, 27, 18, 31, WOOD2)
for y0, y1, w in ((2, 11, 7), (8, 19, 10), (15, 28, 14)):
    d.polygon([(15, y0), (16, y0), (16 + w, y1), (15 - w, y1)], fill=GRN, outline=K); d.line((14, y0 + 3, 15 - w + 3, y1 - 1), fill=GRN3)
    d.line((16 - w + 2, y1 - 1, 14 + w, y1 - 1), fill=GRN2)
for i, (x, y) in enumerate(((13, 8), (18, 9), (11, 14), (16, 13), (20, 16), (8, 22), (14, 20), (19, 22), (24, 25), (12, 25), (17, 26))): d.rectangle((x, y, x + 1, y + 1), fill=(RED3, YEL, BLU3, PNK)[i % 4])
d.rectangle((14, 0, 17, 3), fill=YEL); dots(im, YEL, (13, 1), (18, 1)); dots(im, WHT, (15, 1))
# presents
im, d = piece(1, 1)
box(d, 1, 6, 10, 15, RED, hi=RED3); d.rectangle((5, 6, 6, 15), fill=YEL); d.line((1, 9, 10, 9), fill=YEL); d.line((3, 4, 5, 6), fill=YEL); d.line((8, 4, 6, 6), fill=YEL); dots(im, YEL, (3, 5), (8, 5))
box(d, 8, 9, 15, 15, TEAL, hi=TEAL3); d.line((11, 9, 11, 15), fill=WHT); d.line((8, 12, 15, 12), fill=WHT); dots(im, WHT, (10, 8), (12, 8))
# a snowman
im, d = piece(1, 2)
d.ellipse((1, 17, 14, 31), fill=WHT, outline=K); d.ellipse((3, 8, 12, 19), fill=WHT, outline=K); d.arc((2, 18, 13, 30), 20, 100, fill=ICE2); d.rectangle((5, 16, 10, 18), fill=WHT)
d.rectangle((2, 7, 13, 8), fill=K); d.rectangle((4, 1, 11, 7), fill=K); d.line((5, 5, 10, 5), fill=RED)
dots(im, K, (6, 11), (9, 11), (7, 22), (7, 26)); d.line((8, 13, 11, 13), fill=ORG); d.rectangle((3, 16, 12, 17), fill=RED); d.rectangle((10, 17, 11, 21), fill=RED); d.line((3, 17, 12, 17), fill=RED2)
d.line((0, 17, 2, 21), fill=WOOD2); d.line((15, 16, 13, 21), fill=WOOD2)
# a sleigh
im, d = piece(2, 2)
d.line((1, 29, 27, 29), fill=YEL2, width=2); d.arc((22, 18, 31, 30), 300, 90, fill=YEL2, width=2)
for x in (7, 20): d.line((x, 24, x, 28), fill=YEL2, width=2)
d.polygon([(2, 8), (6, 8), (8, 16), (22, 16), (26, 12), (28, 14), (25, 25), (4, 25)], fill=RED, outline=K); d.line((4, 10, 6, 22), fill=RED3); d.line((7, 23, 24, 23), fill=YEL)
box(d, 8, 15, 22, 18, VIO, hi=VIO3); d.line((2, 8, 6, 8), fill=YEL)
# lights along a wall
im, d = piece(3, 2)
for a in range(3): d.arc((a * 16, -9, a * 16 + 15, 11), 0, 180, fill=GRN2, width=1)
for i in range(12):
    x = 1 + i * 4; q = (x % 16 - 7.5) / 8; y = int(1 + 10 * max(0, 1 - q * q) ** .5)
    c = (RED3, YEL, TEAL3, PNK, BLU3)[i % 5]; d.rectangle((x - 1, y + 1, x + 2, y + 4), fill=K); d.rectangle((x, y + 1, x + 1, y + 3), fill=c); dots(im, WHT, (x, y + 2))
# stockings on a wall
im, d = piece(2, 2)
d.line((0, 3, 31, 3), fill=WOOD2); d.line((0, 4, 31, 4), fill=K)
for x, c, c2 in ((2, RED, RED3), (12, GRN, GRN3), (22, TEAL, TEAL3)):
    d.rectangle((x + 1, 6, x + 5, 14), fill=c, outline=K); d.rectangle((x + 2, 13, x + 8, 17), fill=c, outline=K); d.rectangle((x + 2, 12, x + 4, 15), fill=c); d.line((x + 2, 8, x + 2, 13), fill=c2); d.rectangle((x, 4, x + 6, 7), fill=WHT, outline=K); d.line((x + 7, 14, x + 7, 16), fill=c2)
# nine candles
im, d = piece(1, 1)
d.line((7, 6, 7, 13), fill=YEL2); d.line((8, 6, 8, 13), fill=YEL)
for r_ in (2, 4, 6): d.arc((8 - r_ - 1, 9 - r_ - 2, 7 + r_, 9 + r_ // 2), 0, 180, fill=YEL2)
for i in range(9):
    x = i * 2 - (i > 4) * 1 + (0 if i < 4 else 0)
    x = (0, 2, 4, 6, 8, 9, 11, 13, 15)[i] if i != 4 else 7
    y = 3 if i == 4 else 5
    d.line((x, y, x, 8), fill=BLU3 if i % 2 else WHT); dots(im, ORG, (x, y - 1)); dots(im, YEL, (x, y - 2))
box(d, 4, 13, 11, 15, YEL, lo=YEL2)
# paper lanterns
im, d = piece(2, 2)
d.line((0, 1, 31, 1), fill=K)
for x, y in ((0, 3), (11, 6), (22, 3)):
    d.line((x + 4, 1, x + 4, y), fill=K); d.ellipse((x, y + 1, x + 9, y + 11), fill=RED, outline=K)
    for k in (3, 6): d.line((x + k, y + 3, x + k, y + 9), fill=RED3)
    d.rectangle((x + 2, y, x + 7, y + 2), fill=YEL, outline=K); d.rectangle((x + 2, y + 10, x + 7, y + 12), fill=YEL, outline=K); d.line((x + 4, y + 13, x + 4, y + 16), fill=YEL2); d.line((x + 5, y + 13, x + 5, y + 15), fill=YEL)
# ice to skate on
im, d = piece(3, 3)
d.rectangle((0, 0, 47, 47), fill=ICE3); d.rounded_rectangle((2, 2, 45, 45), 8, fill=ICE, outline=ICE2)
for a in ((8, 14, 20, 8), (26, 38, 40, 30), (10, 34, 16, 28), (30, 12, 38, 9), (18, 24, 30, 20)): d.line(a, fill=WHT)
d.arc((14, 12, 36, 34), 200, 330, fill=ICE2); d.arc((8, 22, 24, 40), 20, 140, fill=ICE2); d.line((34, 18, 40, 22), fill=ICE2)
# rockets for midnight
im, d = piece(1, 1)
for x, c, y in ((3, RED, 1), (7, BLU, 0), (11, VIO, 2)):
    d.line((x + 1, y + 7, x + 1, 13), fill=WOOD3); d.rectangle((x, y + 3, x + 2, y + 8), fill=c, outline=None); d.polygon([(x - 1, y + 3), (x + 1, y), (x + 3, y + 3)], fill=YEL); d.line((x, y + 5, x + 2, y + 5), fill=WHT); d.line((x - 1, y + 4, x - 1, y + 8), fill=K); d.line((x + 3, y + 4, x + 3, y + 8), fill=K)
box(d, 1, 10, 14, 15, WOOD, hi=WOOD3); d.line((4, 13, 11, 13), fill=RED); dots(im, YEL, (5, 12), (8, 12), (10, 12))

for f in REACT: f(True)

ROWS = (len(cells) + 7) // 8
sheet = Image.new("RGBA", (8 * 48, ROWS * 64), (0, 0, 0, 0))
for i, c in enumerate(cells):
    sheet.paste(c, (i % 8 * 48, i // 8 * 64))
here = os.path.dirname(os.path.abspath(__file__))
out = os.path.join(here, "..", "crates", "dtnet", "src", "furniture.png")
sheet.save(out)
print(len(cells), "pieces ->", os.path.normpath(out))
