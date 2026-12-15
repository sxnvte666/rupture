#!/usr/bin/env python3
"""Renders the light shafts of the Slint launcher's reef scene to a transparent PNG.

Same three bands, angle and vertical fade as `.reef-rays` in launcher/style.css.
Usage: python3 tools/render-reef-rays.py crates/mako-launcher-slint/assets/reef-rays.png
Needs numpy and Pillow. The PNG is committed; run this only to change the art.
"""
import math
import sys

import numpy as np
from PIL import Image

W, H = 1536, 480
angle = math.radians(100)
dx, dy = math.sin(angle), -math.cos(angle)
length = abs(W * dx) + abs(H * dy)
ys, xs = np.mgrid[0:H, 0:W].astype(np.float64)
t = 0.5 + ((xs - W / 2) * dx + (ys - H / 2) * dy) / length


def band(lo, mid, hi, peak):
    up = np.clip((t - lo) / (mid - lo), 0, 1)
    down = np.clip((hi - t) / (hi - mid), 0, 1)
    return peak * np.minimum(up, down)


alpha = np.zeros_like(t)
for lo, mid, hi, peak in ((0.30, 0.38, 0.44, 0.16), (0.52, 0.58, 0.63, 0.12), (0.66, 0.70, 0.75, 0.10)):
    b = band(lo, mid, hi, peak)
    alpha = alpha + b * (1 - alpha)
alpha *= np.clip(1 - ys / (H * 0.85), 0, 1)
img = np.zeros((H, W, 4), dtype=np.uint8)
img[..., 0], img[..., 1], img[..., 2] = 150, 220, 255
img[..., 3] = np.round(alpha * 255).astype(np.uint8)
Image.fromarray(img, "RGBA").save(sys.argv[1], optimize=True)
