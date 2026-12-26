#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Compares C++ and Rust captures (RUST_PORT_PLAN.md section 8.5).

usage: python3 tools/compare_pixels.py [fixtures/pixel] [--diff-dir DIR]

Exit status: 0 all captures match, 1 a difference or a broken capture, 2 there is
nothing to compare. Needs Pillow.

Only antialiasing of glyph edges is forgiven, and only inside the `text_regions`
a capture lists. A pixel counts as a glyph edge when it is a blend (strictly between
the darkest and lightest of its 3x3 neighbourhood) in at least one image, and both
neighbourhoods span the same colours. Solid pixels are never forgiven, so a moved
line, a wrong colour or a changed advance width still shows.
"""
import argparse
import json
import pathlib
import sys

from PIL import Image, ImageDraw

# How far the two neighbourhoods' darkest and lightest values may differ.
SPAN_TOLERANCE = 8
REQUIRED = ("name", "scale", "os", "font", "cpp_commit", "rust_commit")


def neighbourhood(pixels, size, x, y):
    values = [
        pixels[i, j]
        for j in range(max(y - 1, 0), min(y + 2, size[1]))
        for i in range(max(x - 1, 0), min(x + 2, size[0]))
    ]
    return [min(c) for c in zip(*values)], [max(c) for c in zip(*values)]


def glyph_edge(a, b, size, x, y):
    low_a, high_a = neighbourhood(a, size, x, y)
    low_b, high_b = neighbourhood(b, size, x, y)
    if any(abs(p - q) > SPAN_TOLERANCE for p, q in zip(low_a + high_a, low_b + high_b)):
        return False
    return any(
        low[c] < value[c] < high[c]
        for value, low, high in ((a[x, y], low_a, high_a), (b[x, y], low_b, high_b))
        for c in range(3)
    )


def differences(cpp, rust, text_regions=()):
    """The positions that differ and are not forgiven. The images have one size."""
    a, b = cpp.convert("RGB").load(), rust.convert("RGB").load()
    size = cpp.size
    found = []
    for y in range(size[1]):
        for x in range(size[0]):
            if a[x, y] == b[x, y]:
                continue
            in_text = any(
                left <= x < left + w and top <= y < top + h
                for left, top, w, h in text_regions
            )
            if not (in_text and glyph_edge(a, b, size, x, y)):
                found.append((x, y))
    return found


def difference_image(cpp, found):
    """The C++ capture, dimmed, with the differences in red."""
    image = cpp.convert("RGB").point(lambda value: value // 3)
    for position in found:
        image.putpixel(position, (255, 0, 0))
    return image


def side_by_side(cpp, rust, found):
    """C++, Rust and the differences next to each other, each with its name above it."""
    panels = (("C++", cpp), ("Rust", rust), (f"Differences: {len(found)}",
                                              difference_image(cpp, found)))
    gap, label = 16, 20
    width = sum(image.width for _, image in panels) + gap * (len(panels) - 1)
    height = label + max(image.height for _, image in panels)
    picture = Image.new("RGB", (width, height), (90, 0, 90))
    draw = ImageDraw.Draw(picture)
    left = 0
    for name, image in panels:
        draw.text((left + 4, 4), name, fill=(255, 255, 255))
        picture.paste(image.convert("RGB"), (left, label))
        left += image.width + gap
    return picture


def picture_path(diff_dir, name):
    return diff_dir / (name.replace("/", "-") + ".png")


def check(root, capture, diff_dir):
    """None if the capture matches, else what is wrong. Writes the side by side picture."""
    missing = [key for key in REQUIRED if not capture.get(key)]
    if missing:
        return "captures.json lacks " + ", ".join(missing)
    folder = root / capture["name"]
    out = picture_path(diff_dir, capture["name"])
    # So that a picture of an earlier run is never taken for this one's.
    out.unlink(missing_ok=True)
    try:
        cpp = Image.open(folder / "cpp.png").convert("RGB")
        rust = Image.open(folder / "rust.png").convert("RGB")
        # Different sizes still get compared, over the part both have.
        shared = (0, 0, min(cpp.width, rust.width), min(cpp.height, rust.height))
        a, b = cpp.crop(shared), rust.crop(shared)
        found = differences(a, b, capture.get("text_regions", []))
        diff_dir.mkdir(parents=True, exist_ok=True)
        side_by_side(a, b, found).save(out)
    except OSError as error:
        return str(error)
    problems = []
    if cpp.size != rust.size:
        problems.append(f"size: C++ {cpp.size}, Rust {rust.size}")
    if found:
        xs, ys = [p[0] for p in found], [p[1] for p in found]
        share = 100 * len(found) / (a.width * a.height)
        problems.append(
            f"{len(found)} pixels ({share:.2f}%) differ within x {min(xs)}..{max(xs)}, "
            f"y {min(ys)}..{max(ys)}; see {out}"
        )
    return "; ".join(problems) or None


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("root", nargs="?", default="fixtures/pixel", type=pathlib.Path)
    parser.add_argument("--diff-dir", default="target/pixel-diff", type=pathlib.Path)
    args = parser.parse_args(argv)
    captures = json.loads((args.root / "captures.json").read_text("utf-8"))["captures"]
    if not captures:
        print("no captures to compare")
        return 2
    failed = 0
    for capture in captures:
        problem = check(args.root, capture, args.diff_dir)
        failed += problem is not None
        print(f"{'FAIL' if problem else 'ok  '} {capture.get('name')}: {problem or 'matches'}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
