#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Drives the C++ and Rust applications through the same scenes and reports what differs
(Windows only, needs Pillow).

usage: py tools/ui_tour.py --cpp DIR --rust DIR [--only NAME ...] [--pointer]

Each DIR is a portable test copy holding DggCompareCpp.exe or DggCompareRust.exe. Clicks and
keys are posted to the copies' own windows and each window draws itself into a picture, so
the mouse stays free and other windows may cover them. Scenes marked "pointer" move the real
mouse and only run with --pointer. The report is target/ui-tour/index.html.
"""
import argparse
import ctypes
import html
import json
import pathlib
import subprocess
import sys
import time
from ctypes import wintypes

from PIL import Image

import capture_pixels
import compare_pixels

REPO = pathlib.Path(__file__).resolve().parent.parent
SCENES = REPO / "fixtures" / "pixel" / "scenes.json"
OUT = REPO / "target" / "ui-tour"
PROGRAMS = {"cpp": "DggCompareCpp.exe", "rust": "DggCompareRust.exe"}
SIZE = (800, 600)

# button down, button up, the button held
BUTTONS = {"click": (0x201, 0x202, 1), "right": (0x204, 0x205, 2), "middle": (0x207, 0x208, 0x10)}
STEPS = set(BUTTONS) | {"key", "type", "hover", "wait"}


def layout_file(tabs):
    """The window-layout.json both copies start a scene with."""
    made = []
    for number in range(tabs):
        split = {"type": "split", "flexh": 1, "flexv": 1, "data": {"type": "dgg", "name": "dgg"}}
        made.append({"selected": number == 0, "splits2": split})
    window = {"type": "main", "x": 40, "y": 40, "width": SIZE[0], "height": SIZE[1], "tabs": made}
    return json.dumps({"windows": [window]}, indent=2)


def load_scenes(text):
    """The scenes of scenes.json, refusing anything the runner would not understand."""
    scenes = json.loads(text)["scenes"]
    names = set()
    for scene in scenes:
        name = scene["name"]
        if name in names:
            raise ValueError(f"two scenes are called {name}")
        names.add(name)
        if scene.get("capture", "main") not in ("main", "popup"):
            raise ValueError(f"{name}: capture is main or popup")
        for step in scene.get("steps", []):
            if step[0] not in STEPS:
                raise ValueError(f"{name}: unknown step {step[0]}")
            if step[0] == "hover" and not scene.get("pointer"):
                raise ValueError(f"{name}: a hover needs \"pointer\": true")
    return scenes


def point(x, y):
    return ((y & 0xFFFF) << 16) | (x & 0xFFFF)


class Copy:
    """One running test copy. Only windows of the process started here are ever touched."""

    def __init__(self, api, folder, program, tabs):
        folder = pathlib.Path(folder).resolve()
        modes = folder / "modes"
        if not modes.is_file() or "portable" not in modes.read_text("utf-8", "replace"):
            sys.exit(f"{folder} is not a portable copy; refusing to touch a real profile")
        (folder / "Settings").mkdir(exist_ok=True)
        (folder / "Settings" / "window-layout.json").write_text(layout_file(tabs), "utf-8")
        self.user, _, self.enum_proc = api
        self.gdi = ctypes.WinDLL("gdi32")
        quiet = subprocess.STARTUPINFO()
        quiet.dwFlags, quiet.wShowWindow = subprocess.STARTF_USESHOWWINDOW, 4  # no activation
        self.process = subprocess.Popen([str(folder / program)], cwd=folder, startupinfo=quiet)

    def windows(self):
        """Visible windows of this process, front first."""
        found = []

        def visit(window, _):
            pid = wintypes.DWORD()
            self.user.GetWindowThreadProcessId(window, ctypes.byref(pid))
            if pid.value == self.process.pid and self.user.IsWindowVisible(window):
                if min(capture_pixels.client_size(self.user, window)) > 1:
                    found.append(window)
            return True

        self.user.EnumWindows(self.enum_proc(visit), 0)
        return found

    def main_window(self, timeout=20.0):
        end = time.time() + timeout
        while time.time() < end:
            plain = [w for w in self.windows() if not self.user.GetWindow(w, 4)]  # GW_OWNER
            if plain:
                return max(plain, key=lambda w: capture_pixels.client_size(self.user, w)[0])
            time.sleep(0.25)
        raise RuntimeError("no main window appeared")

    def newest_popup(self, main):
        others = [w for w in self.windows() if w != main]
        if not others:
            raise RuntimeError("no popup, menu or dialog is open")
        return others[0]

    def post(self, window, message, first, second):
        self.user.PostMessageW(window, message, first, second)

    def step(self, window, step):
        kind, *rest = step
        if kind == "wait":
            time.sleep(rest[0])
            return
        if kind == "key":
            self.post(window, 0x100, rest[0], 1)
            self.post(window, 0x101, rest[0], 0xC0000001)
        elif kind == "type":
            for letter in rest[0]:
                self.post(window, 0x102, ord(letter), 1)
        elif kind == "hover":
            where = wintypes.POINT(rest[0], rest[1])
            self.user.ClientToScreen(window, ctypes.byref(where))
            self.user.SetCursorPos(where.x, where.y)
        else:
            down, up, held = BUTTONS[kind]
            at = point(*rest)
            self.post(window, 0x200, 0, at)
            time.sleep(0.08)
            self.post(window, down, held, at)
            time.sleep(0.06)
            self.post(window, up, 0, at)
        time.sleep(0.6)

    def picture(self, window):
        """What the window draws, even if another covers it."""
        width, height = capture_pixels.client_size(self.user, window)
        user, gdi = self.user, self.gdi
        screen = user.GetDC(None)
        memory = gdi.CreateCompatibleDC(screen)
        bitmap = gdi.CreateCompatibleBitmap(screen, width, height)
        old = gdi.SelectObject(memory, bitmap)
        try:
            if not user.PrintWindow(window, memory, 3):  # client area, composed content
                raise RuntimeError("the window would not draw itself")
            header = (ctypes.c_uint32 * 10)(40, width, ctypes.c_uint32(-height), 0x200001)
            bits = ctypes.create_string_buffer(width * height * 4)
            gdi.GetDIBits(memory, bitmap, 0, height, bits, header, 0)
            return Image.frombuffer("RGB", (width, height), bits, "raw", "BGRX", 0, 1).copy()
        finally:
            gdi.SelectObject(memory, old)
            gdi.DeleteObject(bitmap)
            gdi.DeleteDC(memory)
            user.ReleaseDC(None, screen)

    def close(self):
        for window in self.windows():
            self.post(window, 0x10, 0, 0)  # WM_CLOSE
        try:
            self.process.wait(5)
        except subprocess.TimeoutExpired:
            self.process.kill()


def prepare_api():
    api = capture_pixels.windows_api()
    user = api[0]
    handle, pointer = wintypes.HANDLE, ctypes.c_void_p
    user.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
    user.PrintWindow.argtypes = [wintypes.HWND, handle, wintypes.UINT]
    user.GetDC.argtypes, user.GetDC.restype = [wintypes.HWND], handle
    user.ReleaseDC.argtypes = [wintypes.HWND, handle]
    gdi = ctypes.WinDLL("gdi32")
    for name, arguments, result in (
        ("CreateCompatibleDC", [handle], handle),
        ("CreateCompatibleBitmap", [handle, ctypes.c_int, ctypes.c_int], handle),
        ("SelectObject", [handle, handle], handle),
        ("DeleteObject", [handle], wintypes.BOOL),
        ("DeleteDC", [handle], wintypes.BOOL),
        ("GetDIBits", [handle, handle, wintypes.UINT, wintypes.UINT, pointer, pointer,
                       wintypes.UINT], ctypes.c_int),
    ):
        function = getattr(gdi, name)
        function.argtypes, function.restype = arguments, result
    return api


def run_scene(api, folders, scene):
    """The C++ and Rust pictures of one scene."""
    user = api[0]
    copies = []
    try:
        for side, program in PROGRAMS.items():
            copies.append(Copy(api, folders[side], program, scene.get("tabs", 1)))
        mains = [copy.main_window() for copy in copies]
        for window in mains:
            capture_pixels.resize(user, window, *SIZE)
        # Both load the same live history; give emotes time to arrive.
        time.sleep(scene.get("settle", 6))
        cursor = wintypes.POINT()
        user.GetCursorPos(ctypes.byref(cursor))
        targets = []
        try:
            for copy, main in zip(copies, mains):
                window = main
                for step in scene.get("steps", []):
                    # "popup" after the position aims the step at the window last opened
                    if step[-1] == "popup":
                        window, step = copy.newest_popup(main), step[:-1]
                    if step[0] == "hover":
                        capture_pixels.stack(user, window, True)
                    copy.step(window, step)
                popup = scene.get("capture", "main") == "popup"
                target = copy.newest_popup(main) if popup else main
                targets.append(target)
                if scene.get("pointer"):
                    # the pointer can only be over one of them at a time
                    targets[-1] = copy.picture(target)
                    capture_pixels.stack(user, main, False)
        finally:
            if scene.get("pointer"):
                user.SetCursorPos(cursor.x, cursor.y)
        if scene.get("pointer"):
            return targets
        return [copy.picture(target) for copy, target in zip(copies, targets)]
    finally:
        for copy in copies:
            copy.close()


def judge(cpp, rust):
    """(pixels that differ, pixels left after forgiving glyph edges, sizes differ, picture)."""
    shared = (0, 0, min(cpp.width, rust.width), min(cpp.height, rust.height))
    a, b = cpp.crop(shared), rust.crop(shared)
    exact = compare_pixels.differences(a, b)
    solid = compare_pixels.differences(a, b, [(0, 0, a.width, a.height)])
    return len(exact), len(solid), cpp.size != rust.size, compare_pixels.side_by_side(a, b, solid)


def report(rows):
    """The page listing every scene, the worst first. A failed scene leads."""
    def weight(row):
        return (0, 0) if row.get("error") else (1, -(row["solid"] + row["resized"] * 10**9))

    parts = ["<!doctype html><meta charset=utf-8><title>UI tour</title>",
             "<style>body{background:#111;color:#ddd;font:14px sans-serif}img{max-width:100%}"
             "</style>"]
    for row in sorted(rows, key=weight):
        name = html.escape(row["name"])
        if row.get("error"):
            parts.append(f"<h2>{name}: not captured</h2><p>{html.escape(row['error'])}</p>")
            continue
        same = not row["exact"] and not row["resized"]
        verdict = "identical" if same else (
            f"{row['solid']} pixels differ ({row['exact']} with text edges)"
            + (f", sizes {row['sizes']}" if row["resized"] else ""))
        parts.append(f"<h2>{name}: {html.escape(verdict)}</h2>")
        if not same:
            parts.append(f"<img src=\"{html.escape(row['name'])}.png\">")
    return "\n".join(parts)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--cpp", required=True, type=pathlib.Path)
    parser.add_argument("--rust", required=True, type=pathlib.Path)
    parser.add_argument("--only", nargs="+", help="scene names")
    parser.add_argument("--pointer", action="store_true", help="also the scenes that move the mouse")
    args = parser.parse_args(argv)
    if sys.platform != "win32":
        sys.exit("the tour only works on Windows")
    scenes = load_scenes(SCENES.read_text("utf-8"))
    if args.only:
        scenes = [scene for scene in scenes if scene["name"] in args.only]
    api = prepare_api()
    OUT.mkdir(parents=True, exist_ok=True)
    rows = []
    for scene in scenes:
        name = scene["name"]
        if scene.get("pointer") and not args.pointer:
            continue
        try:
            cpp, rust = run_scene(api, {"cpp": args.cpp, "rust": args.rust}, scene)
        except (RuntimeError, OSError) as error:
            rows.append({"name": name, "error": str(error)})
            print(f"FAIL {name}: {error}")
            continue
        exact, solid, resized, picture = judge(cpp, rust)
        cpp.save(OUT / f"{name}.cpp.png")
        rust.save(OUT / f"{name}.rust.png")
        picture.save(OUT / f"{name}.png")
        rows.append({"name": name, "exact": exact, "solid": solid, "resized": resized,
                     "sizes": f"C++ {cpp.size}, Rust {rust.size}"})
        print(f"{'ok  ' if not exact and not resized else 'DIFF'} {name}: {solid} ({exact})")
    (OUT / "index.html").write_text(report(rows), "utf-8")
    print(f"report: {OUT / 'index.html'}")
    return 1 if any(row.get("error") or row["exact"] or row["resized"] for row in rows) else 0


if __name__ == "__main__":
    sys.exit(main())
