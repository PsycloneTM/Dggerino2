# SPDX-License-Identifier: MIT
"""python3 -m unittest discover -s tools"""
import contextlib
import io
import json
import pathlib
import tempfile
import unittest

from PIL import Image

import compare_pixels as cp

BG, FG = (25, 25, 25), (238, 238, 238)
ALL = [(0, 0, 8, 8)]


def picture(columns):
    """An 8x8 image; `columns` maps x to the colour of that column."""
    image = Image.new("RGB", (8, 8), BG)
    for x, colour in columns.items():
        for y in range(8):
            image.putpixel((x, y), colour)
    return image


class Compare(unittest.TestCase):
    def test_identical(self):
        self.assertEqual(cp.differences(picture({3: FG}), picture({3: FG})), [])

    def test_moved_line(self):
        self.assertEqual(len(cp.differences(picture({3: FG}), picture({4: FG}), ALL)), 16)

    def test_wrong_colour(self):
        other = picture({3: (200, 0, 0), 4: (200, 0, 0)})
        self.assertEqual(len(cp.differences(picture({3: FG, 4: FG}), other, ALL)), 16)

    def test_antialiasing_only_in_text(self):
        one = picture({2: (90, 90, 90), 3: FG})
        two = picture({2: (140, 140, 140), 3: FG})
        self.assertEqual(cp.differences(one, two, ALL), [])
        self.assertEqual(len(cp.differences(one, two)), 8)

    def test_side_by_side(self):
        result = cp.side_by_side(picture({3: FG}), picture({4: FG}), [(3, 0)])
        self.assertEqual(result.size, (8 * 3 + 16 * 2, 8 + 20))
        self.assertEqual(result.getpixel((2 * (8 + 16) + 3, 20)), (255, 0, 0))

    def test_other_size(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            (root / "a").mkdir()
            picture({3: FG}).save(root / "a" / "cpp.png")
            picture({3: FG}).crop((0, 0, 8, 6)).save(root / "a" / "rust.png")
            entry = dict.fromkeys(cp.REQUIRED, "x") | {"name": "a"}
            problem = cp.check(root, entry, root / "diff")
            self.assertEqual(problem, "size: C++ (8, 8), Rust (8, 6)")
            self.assertTrue((root / "diff" / "a.png").exists())

    def test_runner(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            (root / "a").mkdir()
            picture({3: FG}).save(root / "a" / "cpp.png")
            entry = dict.fromkeys(cp.REQUIRED, "x") | {"name": "a"}

            def run(captures):
                (root / "captures.json").write_text(json.dumps({"captures": captures}))
                with contextlib.redirect_stdout(io.StringIO()):
                    return cp.main([tmp, "--diff-dir", str(root / "diff")])

            self.assertEqual(run([]), 2)
            self.assertEqual(run([entry]), 1)  # no Rust capture
            picture({3: FG}).save(root / "a" / "rust.png")
            self.assertEqual(run([entry]), 0)
            picture({4: FG}).save(root / "a" / "rust.png")
            self.assertEqual(run([entry]), 1)
            self.assertTrue((root / "diff" / "a.png").exists())


if __name__ == "__main__":
    unittest.main()
