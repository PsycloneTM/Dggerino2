#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""usage: py tools/test_ui_tour.py (needs Pillow; starts no program)"""
import json
import pathlib
import tempfile
import unittest
from unittest.mock import Mock, patch

from PIL import Image

import ui_tour


class UiTourTest(unittest.TestCase):
    def test_the_scenes_file_is_understood(self):
        self.assertTrue(ui_tour.load_scenes(ui_tour.SCENES.read_text("utf-8")))

    def test_a_hover_must_say_it_moves_the_mouse(self):
        scene = {"scenes": [{"name": "a", "steps": [["hover", 1, 2]]}]}
        with self.assertRaises(ValueError):
            ui_tour.load_scenes(json.dumps(scene))

    def test_scene_names_cannot_escape_the_report_folder(self):
        with self.assertRaises(ValueError):
            ui_tour.load_scenes(json.dumps({"scenes": [{"name": "../outside"}]}))

    def test_checkpoint_requires_content_to_change(self):
        steps = [["remember", "content", [0, 0, 8, 8]],
                 ["expect-changed", "content", [0, 0, 8, 8]]]
        before = Image.new("RGB", (12, 12))
        after = before.copy()
        after.putpixel((1, 1), (255, 255, 255))
        with tempfile.TemporaryDirectory() as directory:
            output = pathlib.Path(directory)
            for picture, result in [(after, "passed"), (before, "failed")]:
                trace = []
                with patch.object(ui_tour, "take", side_effect=[before, picture]):
                    if result == "passed":
                        ui_tour.run_steps(Mock(), 1, steps, trace, "cpp", output)
                    else:
                        with self.assertRaisesRegex(RuntimeError, "no visual change"):
                            ui_tour.run_steps(Mock(), 1, steps, trace, "cpp", output)
                self.assertEqual(trace[-1]["result"], result)

    def test_the_layout_has_the_tabs_asked_for(self):
        tabs = json.loads(ui_tour.layout_file(2))["windows"][0]["tabs"]
        self.assertEqual([tab["selected"] for tab in tabs], [True, False])

    def test_one_changed_pixel_is_counted(self):
        a = Image.new("RGB", (4, 4))
        b = a.copy()
        b.putpixel((1, 1), (255, 255, 255))
        exact, solid, resized, _ = ui_tour.judge(a, b)
        self.assertEqual((exact, solid, resized), (1, 1, False))

    def test_only_corner_pixels_are_masked(self):
        picture = Image.new("RGB", (18, 18), (255, 0, 0))
        ui_tour.cover_corners(picture)
        self.assertEqual(picture.getpixel((0, 0)), (90, 0, 90))
        self.assertEqual(picture.getpixel((9, 9)), (255, 0, 0))

    def test_live_images_require_review_and_errors_still_fail(self):
        findings = {"exact": 90, "resized": True}
        self.assertEqual(ui_tour.verdict(findings), "different")
        self.assertEqual(ui_tour.verdict(dict(findings, review="Live")), "review")
        self.assertEqual(ui_tour.verdict({"error": "Popup missing", "review": "Live"}), "failed")
        self.assertEqual(ui_tour.verdict({"skipped": "Needs pointer"}), "skipped")

    def test_the_report_puts_the_worst_first(self):
        rows = [{"name": "small", "exact": 1, "solid": 1, "resized": False},
                {"name": "big", "exact": 9, "solid": 9, "resized": False},
                {"name": "broken", "error": "no window"}]
        page = ui_tour.report(rows)
        self.assertLess(page.index("broken"), page.index("big"))
        self.assertLess(page.index("big"), page.index("small"))


if __name__ == "__main__":
    unittest.main()
