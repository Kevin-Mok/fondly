#!/usr/bin/env python3
"""Writes heic-named.jpg: a 320x240 HEIC still with a .jpg name. Needs ffmpeg with libx265."""
import os
import struct
import subprocess
import sys
import tempfile

here = os.path.dirname(os.path.abspath(__file__))


def box(kind, *parts):
    body = b"".join(parts)
    return struct.pack(">I", len(body) + 8) + kind + body


def full(kind, version, flags, *parts):
    return box(kind, struct.pack(">I", version << 24 | flags), *parts)


def find(data, kind):
    at = data.index(kind)
    size = struct.unpack(">I", data[at - 4 : at])[0]
    return data[at + 4 : at - 4 + size]


with tempfile.TemporaryDirectory() as tmp:
    mp4 = os.path.join(tmp, "still.mp4")
    subprocess.run(
        ["ffmpeg", "-v", "error", "-i", os.path.join(here, "gradient.png"), "-frames:v", "1",
         "-c:v", "libx265", "-x265-params", "log-level=none", "-pix_fmt", "yuv420p", "-tag:v", "hvc1", mp4],
        check=True,
    )
    movie = open(mp4, "rb").read()

hvcc, frame = find(movie, b"hvcC"), find(movie, b"mdat")


def meta(offset):
    return full(
        b"meta", 0, 0,
        full(b"hdlr", 0, 0, struct.pack(">I4s12x", 0, b"pict"), b"\0"),
        full(b"pitm", 0, 0, struct.pack(">H", 1)),
        full(b"iloc", 0, 0, struct.pack(">BBHHHHII", 0x44, 0, 1, 1, 0, 1, offset, len(frame))),
        full(b"iinf", 0, 0, struct.pack(">H", 1), full(b"infe", 2, 0, struct.pack(">HH4s", 1, 0, b"hvc1"), b"\0")),
        box(b"iprp",
            box(b"ipco", box(b"hvcC", hvcc), full(b"ispe", 0, 0, struct.pack(">II", 320, 240))),
            full(b"ipma", 0, 0, struct.pack(">IHBBB", 1, 1, 2, 0x81, 0x02))),
    )


head = box(b"ftyp", b"heic", struct.pack(">I", 0), b"mif1heic")
offset = len(head) + len(meta(0)) + 8
with open(os.path.join(here, "heic-named.jpg"), "wb") as out:
    out.write(head + meta(offset) + box(b"mdat", frame))
sys.exit(0)
