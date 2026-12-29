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

ROWS = (len(cells) + 7) // 8
sheet = Image.new("RGBA", (8 * 48, ROWS * 64), (0, 0, 0, 0))
for i, c in enumerate(cells):
    sheet.paste(c, (i % 8 * 48, i // 8 * 64))
here = os.path.dirname(os.path.abspath(__file__))
out = os.path.join(here, "..", "crates", "dtnet", "src", "furniture.png")
sheet.save(out)
print(len(cells), "pieces ->", os.path.normpath(out))
