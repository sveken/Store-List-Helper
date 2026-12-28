"""Rebuild the offline digit recogniser using only synthetic pen strokes.

Optional development tool. Run from the repository root with Python 3,
Pillow and NumPy. No scans, external training sets or downloads are used.
The portable app reads the resulting weights at compile time.
"""

import os
from pathlib import Path
import random

os.environ.setdefault("OPENBLAS_NUM_THREADS", "2")
import numpy as np
from PIL import Image, ImageDraw

# Unit-square polylines. Use several common ways of writing each digit.
STROKES = [
    ["50 81 93 96 79 49 18 06 03 21 50", "50 80 92 97 79 39 07 02 20 50",
     "90 70 30 03 07 39 89 96 91", "02 30 80 92 97 79 29 07 02"],
    ["50 59", "34 50 59", "23 50 59/39 79", "40 49", "30 49"],
    ["02 30 70 91 93 76 19 99", "02 20 70 92 09 99",
     "02 40 80 92 65 09 49 98", "02 30 91 93 46 18 09 29 98", "00 60 62 28 99", "01 30 51 63 29 99",
     "01 20 60 52 17 19 88", "02 30 50 51 44 17 18 48 98", "01 20 60 19 88",
     "00 70 26 08 99", "02 20 61 54 38 98", "01 60 42 19 99",
     "03 41 50 54 49 99", "01 50 64 39 78 98", "00 80 82 66 29 79",
     "03 40 62 49 98", "00 21 80 93 47 29 99", "01 30 50 53 39 69 97",
     "04 31 40 51 54 49 99", "02 20 50 62 47 49 98", "02 20 40 51 44 19 49 87 98",
     # Cursive twos with a loop on the baseline.
     "13 31 60 81 82 74 39 19 08 07 26 46 99", "23 41 70 90 93 67 39 19 07 25 45 99",
     "22 51 80 92 84 49 19 08 17 37 99", "13 30 60 82 75 49 29 08 06 25 45 99",
     "22 40 70 92 74 39 19 07 16 36 79", "12 31 70 81 84 77 49 19 08 06 25 45 88 99"],
    ["00 90 44 75 97 89 39 18", "01 90 34 75 96 98 69 29 08",
     "02 30 81 93 54 34 65 97 89 59 08", "01 70 32 24 65 98 59 09",
     "00 90 44 97 29", "01 90 44 85 96 88 69 19",
     "00 80 54 75 88 39", "01 70 34 74 95 98 69", "00 50 63 44 77 79 59", "01 90 44 95 98 79",
     "01 20 80 54 84 95 79", "02 00 80 55 75 96 79", "00 60 34 77 69 39"],
    ["10 15 95/70 79", "00 05 85 89", "80 06 96/80 89",
     "10 05 75/72 79", "00 05 25 84 89", "00 17 77/72 79",
     "00 17 46 86/72 79", "10 17 86/71 79", "00 16 66/63 69", "10 05 73 79",
     "00 13 23 93/80 89", "00 02 13 63 73/60 70 89",
     "00 03 14 94/81 89", "00 13 33 83/60 71 79", "00 11 12 23 93/80 89",
     "00 20 32 37 76/75 89", "50 31 26 37 87/85 89"],
    ["90 10 04 44 74 96 88 59 18", "90 10 04 55 96 78 49 09",
     "90 30 05 43 84 97 69 19 08", "91 10 04 75 97 79 29 08",
     "90 00 04 84 96 98 69 19", "90 20 03 65 86 69 29 09",
     "90 31 12 13 66 78 59 19", "90 31 02 04 66 88 39 08", "90 20 02 85 98 69 29",
     "90 30 03 75 96 77 49 09", "90 31 03 34 85 96 79 29 08", "90 41 13 54 86 78 39 19"],
    ["80 30 12 05 08 39 79 97 95 64 34 06",
     "20 05 17 49 79 97 95 74 45 38 59", "10 07 19 49 88 95 74 45 29",
     "60 12 05 18 49 89 96 85 55 17",
     "60 12 05 08 39 79 98 87 57 29", "70 23 05 07 39 69 98 86 56 29",
     "50 12 04 07 29 89 98 87 57 39", "70 33 06 18 49 79 98 96 66 47 38"],
    ["00 90 55 39", "01 90 49/25 85", "00 90 29", "01 91 49"],
    ["50 81 92 84 26 07 19 69 98 96 43 12 21 50",
     "50 90 93 06 08 39 79 98 96 34 02 10 50",
     "00 90 09 99 00", "90 04 89 59 17 56 85 51 10",
     "90 56 19 69 86 33 02 20 70", "40 80 93 57 29 18 26 94 42 01 30 60",
     "80 01 13 75 87 68 39 08 04 73 91 80", "20 04 56 88 69 09 16 83 80 50 20",
     "00 36 69 39 07 44 90", "20 41 95 98 69 18 06 43 82 91 50 21",
     "00 30 80 91 84 36 19 59 88 97 85 43 02 20", "01 20 80 92 74 28 19 49 89 97 85 13 01",
     "20 60 82 74 27 19 59 88 97 74 33 02 20"],
    ["85 55 24 02 20 70 91 95 79 39",
     "93 45 05 02 20 70 92 89", "81 63 34 04 01 30 90 79"],
]
SEED = 95371
SIDE = 16


def example(label):
    # Perturb pen width, aspect, slant, angle, individual strokes and scan edges.
    bitmap = Image.new("L", (140, 140))
    pen = ImageDraw.Draw(bitmap)
    thickness = random.randint(5, 15)
    width = random.uniform(0.56, 1.95)
    slope = random.uniform(-0.37, 0.28)
    tilt = random.uniform(-0.21, 0.15)
    jitter = random.uniform(0.12, 0.62)
    for stroke in random.choice(STROKES[label]).split("/"):
        points = []
        for pt in stroke.split():
            x, y = (int(n) - 4.5 + random.uniform(-jitter, jitter) for n in pt)
            points.append((round(70 + (width * x + slope * y) * 7),
                           round(70 + (y + tilt * x) * 7)))
        pen.line(points, fill=255, width=thickness, joint="curve")
        rad = thickness // 2
        for x, y in points:
            pen.ellipse((x-rad, y-rad, x+rad, y+rad), fill=255)

    ink = bitmap.crop(bitmap.getbbox())
    # Handwriting sometimes touches a grid rule.
    if random.random() < 0.48:
        trim = min(ink.height // 5, random.randrange(1, 11))
        top = random.randrange(trim + 1)
        ink = ink.crop((0, top, ink.width, ink.height - trim + top))
    w, h = ink.size
    w = min(w, round(h * random.uniform(0.82, 1.02)))
    scale = random.uniform(13.0, 15.8) / max(w, h)
    ink = ink.resize((max(1, round(w*scale)), max(1, round(h*scale))), Image.Resampling.BOX)
    padded = Image.new("L", (SIDE, SIDE))
    padded.paste(ink, (round((SIDE-ink.width) * 0.5 + random.uniform(-0.7, 0.7)),
                       round((SIDE-ink.height) * 0.5 + random.uniform(-0.7, 0.7))))
    return np.asarray(padded, dtype=np.float32).reshape(-1) / 255.0


def train():
    random.seed(SEED)
    rng = np.random.default_rng(SEED)
    labels = rng.integers(0, 10, 120000)
    data = np.stack([example(y) for y in labels])
    targets = np.eye(10, dtype=np.float32)[labels]
    n = len(labels) - 3000
    print("Generated pen strokes", flush=True)

    # One hidden layer and a small softmax classifier. Only the fitted
    # parameters are needed at runtime. Storage order matches digits.rs.
    def weights(inputs, outputs):
        return rng.normal(0, (2 / inputs) ** 0.5, (inputs, outputs)).astype("f")

    w = weights(SIDE * SIDE, 80)
    b = np.zeros(80, "f")
    v = weights(80, 10)
    c = np.zeros(10, "f")
    params = [w, b, v, c]
    velocity = [np.zeros_like(p) for p in params]
    for epoch in range(45):
        order = rng.permutation(n)
        speed = 0.042 * (0.96 ** epoch)
        for start in range(0, n, 256):
            batch = order[start:start+256]
            x = data[batch] * rng.uniform(0.76, 1.10, (len(batch), 1)).astype("f")
            x += 0.055 * rng.standard_normal(x.shape, dtype="f")
            hidden = np.maximum(0, x @ w + b)
            logits = hidden @ v + c
            out = np.exp(logits - logits.max(axis=1, keepdims=True))
            delta = (out / out.sum(axis=1, keepdims=True) - targets[batch]) / len(batch)
            grad = (delta @ v.T) * (hidden > 0)
            gradients = [x.T @ grad, grad.sum(axis=0), hidden.T @ delta, delta.sum(axis=0)]
            for p, g, velocity_p in zip(params, gradients, velocity):
                velocity_p *= 0.9
                velocity_p += g + 0.0001 * p
                p -= speed * velocity_p
    held = np.maximum(0, data[n:] @ w + b) @ v + c
    acc = (held.argmax(axis=1) == labels[n:]).mean()
    print(f"Held-out synthetic accuracy {acc:.2%}")
    if acc < 0.97:
        raise ValueError("Unexpected training result")
    path = Path("assets") / "digits.bin"
    path.parent.mkdir(exist_ok=True)
    with path.open("wb") as out:
        for p in (w.T, b, v.T, c):
            out.write(p.astype("<f4").tobytes())


if __name__ == "__main__":
    train()
