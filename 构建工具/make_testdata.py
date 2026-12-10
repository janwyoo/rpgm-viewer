"""Build realistic RPG Maker encrypted test assets.

Implements the MV/MZ scheme exactly like rpgm-enc:
  file = fake_header(16 bytes) + (plain[0..16] XOR key) + plain[16..]
where fake_header = "RPGMV" signature + version + zero padding, and the key is
a 16-byte hex string. Any real PNG starts with the standard PNG header, which
is what lets rpgm-enc recover the key from the file header alone.
"""

import os
import sys

from PIL import Image, ImageDraw

FAKE_HEADER = bytes.fromhex("5250474D56000000" + "000301" + "0000000000")
KEY = bytes.fromhex("0123456789abcdef0123456789abcdef")
OUT_DIR = sys.argv[1] if len(sys.argv) > 1 else "testdata"


def encrypt(plain: bytes) -> bytes:
    body = bytearray(plain)
    for i in range(min(16, len(body), len(KEY))):
        body[i] ^= KEY[i]
    return FAKE_HEADER + bytes(body)


def make_png(path, size, label, color):
    img = Image.new("RGB", size, color)
    draw = ImageDraw.Draw(img)
    for x in range(0, size[0], 40):
        draw.line([(x, 0), (x, size[1])], fill=(255, 255, 255), width=1)
    for y in range(0, size[1], 40):
        draw.line([(0, y), (size[0], y)], fill=(255, 255, 255), width=1)
    draw.rectangle([8, 8, size[0] - 8, size[1] - 8], outline=(0, 0, 0), width=3)
    draw.text((24, 24), label, fill=(0, 0, 0))
    img.save(path)


def main():
    os.makedirs(OUT_DIR, exist_ok=True)
    samples = [
        ("Actor1_2", (320, 320), (90, 140, 200)),
        ("Actor2_1", (320, 320), (200, 120, 90)),
        ("Actor10_5", (320, 320), (110, 180, 120)),
        ("Picture_Big", (900, 620), (230, 210, 120)),
        ("Title_Back", (800, 600), (150, 120, 200)),
    ]
    for name, size, color in samples:
        plain_png = os.path.join(OUT_DIR, name + ".png")
        make_png(plain_png, size, name, color)
        with open(plain_png, "rb") as fh:
            data = fh.read()
        with open(plain_png, "wb") as fh:
            fh.write(encrypt(data))
        os.replace(plain_png, os.path.join(OUT_DIR, name + ".png_"))

    # one MV-style file too
    with open(os.path.join(OUT_DIR, "Actor10_5.png_"), "rb") as fh:
        mv = fh.read()
    with open(os.path.join(OUT_DIR, "Actor10_5.rpgmvp"), "wb") as fh:
        fh.write(mv)

    # a plain, non-encrypted png to confirm viewer still works like a normal viewer
    make_png(os.path.join(OUT_DIR, "plain_photo.png"), (640, 400), "plain png", (120, 120, 130))

    for name in sorted(os.listdir(OUT_DIR)):
        print(name, os.path.getsize(os.path.join(OUT_DIR, name)))


if __name__ == "__main__":
    main()
