"""Builds the Windows icon: the plain "m" up to 24 pixels, the full logo above.

Run `pnpm tauri icon <svg> -o <folder>` for moult-small.svg and moult-icon.svg,
then `python scripts/icon.py <small folder> <full folder>`.
"""
import struct, sys


def images(path):
    data = open(path, "rb").read()
    for i in range(struct.unpack_from("<H", data, 4)[0]):
        width, height, colours, _, planes, bits, size, at = struct.unpack_from("<BBBBHHII", data, 6 + 16 * i)
        yield width or 256, (width, height, colours, 0, planes, bits), data[at : at + size]


small, full = (list(images(f"{folder}/icon.ico")) for folder in sys.argv[1:3])
chosen = [i for i in small if i[0] <= 24] + [i for i in full if i[0] > 24]
at, head, body = 6 + 16 * len(chosen), struct.pack("<HHH", 0, 1, len(chosen)), b""
for _, entry, data in sorted(chosen, key=lambda i: i[0]):
    head += struct.pack("<BBBBHHII", *entry, len(data), at + len(body))
    body += data
open("src-tauri/icons/icon.ico", "wb").write(head + body)
print("sizes", sorted(i[0] for i in chosen))
