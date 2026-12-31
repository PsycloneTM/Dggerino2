#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
import unittest
import audit_hotkeys


class HotkeyAuditTest(unittest.TestCase):
    def test_removed_cpp_binding_is_not_counted(self):
        cpp = '''tryRemoveDefault(added, HotkeyCategory::Window,
                    QKeySequence("Ctrl+P"), "openSettings");'''
        self.assertEqual(audit_hotkeys.bindings(cpp, audit_hotkeys.CPP_PATTERN), {})

    def test_mismatch_is_reported_by_category_and_key(self):
        cpp = '''tryAddDefault(added, HotkeyCategory::Window,
                    QKeySequence("Ctrl+P"), "openSettings");'''
        rust = 'add(Window, "Ctrl+P", "newTab", &[], "new tab");'
        self.assertEqual(audit_hotkeys.compare(cpp, rust), [{
            "category": "window", "sequence": "ctrl+p",
            "cpp": ["openSettings"], "rust": ["newTab"]}])


if __name__ == "__main__":
    unittest.main()
