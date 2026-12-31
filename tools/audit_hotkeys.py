#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Compare the C++ and Rust built-in shortcut bindings without launching either app."""
import argparse
import json
import pathlib
import re

REPO = pathlib.Path(__file__).resolve().parent.parent
CPP_PATTERN = re.compile(r'tryAddDefault\([^;]*?HotkeyCategory::(\w+),\s*QKeySequence\("([^"]+)"\),\s*"([^"]+)"', re.S)
RUST_PATTERN = re.compile(r'add\(\s*(\w+),\s*"([^"]+)",\s*"([^"]+)"', re.S)


def bindings(source, pattern):
    result = {}
    for category, sequence, action in pattern.findall(source):
        key = (category.lower(), sequence.lower().replace("enter", "return"))
        result.setdefault(key, set()).add(action)
    return result


def compare(cpp_text, rust_text):
    cpp = bindings(cpp_text, CPP_PATTERN)
    rust = bindings(rust_text, RUST_PATTERN)
    # Qt standard keys are declared without a literal QKeySequence string.
    if 'QKeySequence::ZoomIn' in cpp_text:
        cpp[("window", "ctrl++")] = {"zoom"}
    if 'QKeySequence::ZoomOut' in cpp_text:
        cpp[("window", "ctrl+-")] = {"zoom"}
    return [{"category": category, "sequence": sequence,
             "cpp": sorted(cpp.get((category, sequence), ())),
             "rust": sorted(rust.get((category, sequence), ())) }
            for category, sequence in sorted(cpp.keys() | rust.keys())
            if cpp.get((category, sequence)) != rust.get((category, sequence))]


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cpp-source", type=pathlib.Path, required=True,
                        help="C++ HotkeyController.cpp")
    parser.add_argument("--out", type=pathlib.Path,
                        default=REPO / "target" / "ui-tour" / "hotkeys.json")
    args = parser.parse_args(argv)
    cpp = args.cpp_source.read_text(encoding="utf-8-sig")
    rust = (REPO / "crates/chat-rules/src/keymap.rs").read_text(encoding="utf-8")
    differences = compare(cpp, rust)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps({"cpp_source": str(args.cpp_source),
                                   "rust_source": "crates/chat-rules/src/keymap.rs",
                                   "differences": differences}, indent=2), encoding="utf-8")
    print(f"{len(differences)} binding differences; report: {args.out}")
    return bool(differences)


if __name__ == "__main__":
    raise SystemExit(main())
