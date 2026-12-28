#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""usage: py tools/test_ui_tour.py (needs Pillow; starts no program)"""
import json
import unittest

from PIL import Image

import ui_tour


class UiTourTest(unittest.TestCase):
    def test_the_scenes_file_is_understood(self):
        self.assertTrue(ui_tour.load_scenes(ui_tour.SCENES.read_text("utf-8")))

    def test_a_hover_must_say_it_moves_the_mouse(self):
        scene = {"scenes": [{"name": "a", "steps": [["hover", 1, 2]]}]}
        with self.assertRaises(ValueError):
            ui_tour.load_scenes(json.dumps(scene))

    def test_the_layout_has_the_tabs_asked_for(self):
        tabs = json.loads(ui_tour.layout_file(2))["windows"][0]["tabs"]
        self.assertEqual([tab["selected"] for tab in tabs], [True, False])

    def test_one_changed_pixel_is_counted(self):
        a = Image.new("RGB", (4, 4))
        b = a.copy()
        b.putpixel((1, 1), (255, 255, 255))
        exact, solid, resized, _ = ui_tour.judge(a, b)
        self.assertEqual((exact, solid, resized), (1, 1, False))

    def test_the_report_puts_the_worst_first(self):
        rows = [{"name": "small", "exact": 1, "solid": 1, "resized": False},
                {"name": "big", "exact": 9, "solid": 9, "resized": False},
                {"name": "broken", "error": "no window"}]
        page = ui_tour.report(rows)
        self.assertLess(page.index("broken"), page.index("big"))
        self.assertLess(page.index("big"), page.index("small"))


if __name__ == "__main__":
    unittest.main()
