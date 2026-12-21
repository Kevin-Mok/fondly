#!/usr/bin/env python3
"""Writes embedded-preview.jpg: a red photo, EXIF orientation 6, whose stored preview is blue."""
import io
import os
import struct

from PIL import Image

here = os.path.dirname(os.path.abspath(__file__))


def jpeg(size, colour, **extra):
    out = io.BytesIO()
    Image.new("RGB", size, colour).save(out, "JPEG", quality=90, **extra)
    return out.getvalue()


def ifd(entries, following):
    body = b"".join(struct.pack("<HHII", tag, kind, 1, value) for tag, kind, value in entries)
    return struct.pack("<H", len(entries)) + body + struct.pack("<I", following)


preview = jpeg((160, 120), (30, 60, 220))
first = 8 + 2 + 12 + 4  # IFD1 starts after the header and the one-entry IFD0
start = first + 2 + 3 * 12 + 4
tiff = (
    b"II*\0" + struct.pack("<I", 8)
    + ifd([(0x0112, 3, 6)], first)
    + ifd([(0x0103, 3, 6), (0x0201, 4, start), (0x0202, 4, len(preview))], 0)
    + preview
)
with open(os.path.join(here, "embedded-preview.jpg"), "wb") as out:
    out.write(jpeg((640, 480), (220, 30, 30), exif=b"Exif\0\0" + tiff))
