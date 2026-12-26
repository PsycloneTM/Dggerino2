#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Puts the C++ and Rust applications side by side, captures both and compares them (Windows only).

usage: py tools/capture_pixels.py NAME [--popup] [--delay SECONDS] [--size 800x600]

Start both applications first. Their main windows are given the same client size, placed
next to each other (C++ left, Rust right; one above the other if the screen is too narrow)
and captured in one screenshot, so both show the same moment. The two halves are saved to
fixtures/pixel/NAME/{cpp,rust}.png, listed in captures.json and compared. A picture of
C++, Rust and the differences beside each other is written to target/pixel-diff and opened.

With --delay the two are captured one after the other, as only one can have a menu open.
Needs Pillow.
"""
import argparse
import ctypes
import json
import os
import pathlib
import subprocess
import sys
import time
from ctypes import wintypes

from PIL import ImageGrab

import compare_pixels

# Space between the windows, so that neither one's shadow falls on the other.
GAP = 64
MARGIN = 16

REPO = pathlib.Path(__file__).resolve().parent.parent
ROOT = REPO / "fixtures" / "pixel"


def windows_api():
    user = ctypes.WinDLL("user32", use_last_error=True)
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    enum_proc = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    signatures = [
        (user.EnumWindows, [enum_proc, wintypes.LPARAM]),
        (user.IsWindowVisible, [wintypes.HWND]),
        (user.IsIconic, [wintypes.HWND]),
        (user.IsZoomed, [wintypes.HWND]),
        (user.GetWindow, [wintypes.HWND, wintypes.UINT]),
        (user.GetWindowThreadProcessId, [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]),
        (user.GetClientRect, [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]),
        (user.GetWindowRect, [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]),
        (user.ClientToScreen, [wintypes.HWND, ctypes.POINTER(wintypes.POINT)]),
        (user.ShowWindow, [wintypes.HWND, ctypes.c_int]),
        (user.WindowFromPoint, [wintypes.POINT]),
        (user.GetWindowLongW, [wintypes.HWND, ctypes.c_int]),
        (user.SystemParametersInfoW,
         [wintypes.UINT, wintypes.UINT, ctypes.c_void_p, wintypes.UINT]),
        (user.GetCursorPos, [ctypes.POINTER(wintypes.POINT)]),
        (user.SetCursorPos, [ctypes.c_int, ctypes.c_int]),
        (user.SetWindowPos, [wintypes.HWND, wintypes.HWND] + [ctypes.c_int] * 4 + [wintypes.UINT]),
        (kernel.OpenProcess, [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]),
        (kernel.QueryFullProcessImageNameW,
         [wintypes.HANDLE, wintypes.DWORD, wintypes.LPWSTR, ctypes.POINTER(wintypes.DWORD)]),
        (kernel.CloseHandle, [wintypes.HANDLE]),
    ]
    for function, arguments in signatures:
        function.argtypes = arguments
    user.GetWindow.restype = wintypes.HWND
    user.WindowFromPoint.restype = wintypes.HWND
    kernel.OpenProcess.restype = wintypes.HANDLE
    # Real pixels, whatever the display scaling.
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    return user, kernel, enum_proc


def client_size(user, window):
    rect = wintypes.RECT()
    user.GetClientRect(window, ctypes.byref(rect))
    return rect.right, rect.bottom


def find_window(api, program, popup):
    """The largest visible window of `program`: one with an owner if `popup`, else without."""
    user, kernel, enum_proc = api
    found = []

    def visit(window, _):
        owned = bool(user.GetWindow(window, 4))  # GW_OWNER
        if not user.IsWindowVisible(window) or owned != popup:
            return True
        pid = wintypes.DWORD()
        user.GetWindowThreadProcessId(window, ctypes.byref(pid))
        process = kernel.OpenProcess(0x1000, False, pid.value)  # query limited information
        if not process:
            return True
        path = ctypes.create_unicode_buffer(1024)
        length = wintypes.DWORD(len(path))
        named = kernel.QueryFullProcessImageNameW(process, 0, path, ctypes.byref(length))
        kernel.CloseHandle(process)
        if named and pathlib.PureWindowsPath(path.value).name.lower() == program.lower():
            width, height = client_size(user, window)
            # A minimized window has no size yet, but is still the one wanted.
            found.append((width * height, window))
        return True

    user.EnumWindows(enum_proc(visit), 0)
    if not found:
        kind = "popup or dialog" if popup else "main window"
        sys.exit(f"no {kind} of {program} found; is it running and open?")
    return max(found, key=lambda entry: entry[0])[1]


def resize(user, window, width, height):
    """Gives the client area this size."""
    outer = wintypes.RECT()
    user.GetWindowRect(window, ctypes.byref(outer))
    inner_width, inner_height = client_size(user, window)
    extra_width = outer.right - outer.left - inner_width
    extra_height = outer.bottom - outer.top - inner_height
    # SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE
    user.SetWindowPos(window, None, 0, 0, width + extra_width, height + extra_height, 0x16)


def client_origin(user, window):
    corner = wintypes.POINT(0, 0)
    user.ClientToScreen(window, ctypes.byref(corner))
    return corner.x, corner.y


def move_client(user, window, x, y):
    """Moves the window so that its client area starts here."""
    outer = wintypes.RECT()
    user.GetWindowRect(window, ctypes.byref(outer))
    inner_x, inner_y = client_origin(user, window)
    # SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE
    user.SetWindowPos(window, None, x - (inner_x - outer.left), y - (inner_y - outer.top),
                      0, 0, 0x15)


def layout(area, first, second):
    """Where the two client areas go inside `area` (left, top, right, bottom): next to each
    other, or else one above the other. None if neither fits."""
    left, top, right, bottom = area
    x, y = left + MARGIN, top + MARGIN
    room_x, room_y = right - left - 2 * MARGIN, bottom - top - 2 * MARGIN
    if first[0] + GAP + second[0] <= room_x and max(first[1], second[1]) <= room_y:
        return (x, y), (x + first[0] + GAP, y)
    if first[1] + GAP + second[1] <= room_y and max(first[0], second[0]) <= room_x:
        return (x, y), (x, y + first[1] + GAP)
    return None


def arrange(user, windows):
    """Puts both windows on the main screen without covering each other."""
    area = wintypes.RECT()
    user.SystemParametersInfoW(0x30, 0, ctypes.byref(area), 0)  # SPI_GETWORKAREA
    sizes = [client_size(user, window) for window in windows]
    places = layout((area.left, area.top, area.right, area.bottom), *sizes)
    if places is None:
        sys.exit(f"the windows {sizes} don't fit on the screen beside or above each other; "
                 "use a smaller --size")
    for window, place in zip(windows, places):
        move_client(user, window, *place)
    time.sleep(1.0)


def process_of(user, window):
    pid = wintypes.DWORD()
    user.GetWindowThreadProcessId(window, ctypes.byref(pid))
    return pid.value


def stack(user, window, topmost):
    """Puts the window in front of all others, or back among the ordinary ones. Unlike
    SetForegroundWindow, Windows allows this to a script that isn't in front itself."""
    place = -1 if topmost else -2  # HWND_TOPMOST, HWND_NOTOPMOST
    # SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE
    user.SetWindowPos(window, wintypes.HWND(place), 0, 0, 0, 0, 0x13)


def box_of(user, window):
    x, y = client_origin(user, window)
    width, height = client_size(user, window)
    return x, y, x + width, y + height


def check_uncovered(user, window):
    """The picture is of the screen, so make sure it is this program that is on it there."""
    left, top, right, bottom = box_of(user, window)
    wanted = process_of(user, window)
    for across in (0.02, 0.25, 0.5, 0.75, 0.98):
        for down in (0.02, 0.25, 0.5, 0.75, 0.98):
            point = wintypes.POINT(left + int((right - left - 1) * across),
                                   top + int((bottom - top - 1) * down))
            if process_of(user, user.WindowFromPoint(point)) != wanted:
                sys.exit("another window is in the way; close or move it and run this again")


def capture_together(user, windows):
    """One screenshot holding both windows, cut into their client areas."""
    was_topmost = [user.GetWindowLongW(window, -20) & 0x8 for window in windows]  # WS_EX_TOPMOST
    cursor = wintypes.POINT()
    user.GetCursorPos(ctypes.byref(cursor))
    try:
        for window in windows:
            stack(user, window, True)
        boxes = [box_of(user, window) for window in windows]
        # A pointer over either window would light up what is under it.
        user.SetCursorPos(max(box[2] for box in boxes) + GAP // 2,
                          max(box[3] for box in boxes) + GAP // 2)
        time.sleep(0.6)
        for window in windows:
            check_uncovered(user, window)
        left, top = min(box[0] for box in boxes), min(box[1] for box in boxes)
        right, bottom = max(box[2] for box in boxes), max(box[3] for box in boxes)
        screen = ImageGrab.grab(bbox=(left, top, right, bottom), all_screens=True)
    finally:
        for window, topmost in zip(windows, was_topmost):
            if not topmost:
                stack(user, window, False)
        user.SetCursorPos(cursor.x, cursor.y)
    return [screen.crop((box[0] - left, box[1] - top, box[2] - left, box[3] - top))
            for box in boxes]


def capture_delayed(user, window, delay):
    """One window after a countdown, in which its menu can be opened."""
    for left in range(delay, 0, -1):
        print(f"  capturing in {left} ...", flush=True)
        time.sleep(1)
    check_uncovered(user, window)
    return ImageGrab.grab(bbox=box_of(user, window), all_screens=True)


def commit_of(repo):
    try:
        result = subprocess.run(["git", "-C", str(repo), "rev-parse", "--short", "HEAD"],
                                capture_output=True, text=True, check=True)
    except (OSError, subprocess.CalledProcessError):
        return "unknown"
    return result.stdout.strip()


def record(root, entry):
    """Adds `entry` to captures.json, replacing one of the same name."""
    manifest = root / "captures.json"
    data = json.loads(manifest.read_text("utf-8"))
    others = [c for c in data["captures"] if c.get("name") != entry["name"]]
    # Keep what was added by hand, such as text_regions.
    for old in data["captures"]:
        if old.get("name") == entry["name"]:
            entry = old | entry
    data["captures"] = others + [entry]
    manifest.write_text(json.dumps(data, indent=2) + "\n", "utf-8")
    return entry


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("name", help="for example tabs or settings")
    parser.add_argument("--cpp", default="chatterino.exe", help="the C++ program's file name")
    parser.add_argument("--rust", default="app.exe", help="the Rust program's file name")
    parser.add_argument("--popup", action="store_true",
                        help="capture the open popup or dialog, not the main window")
    parser.add_argument("--delay", default=0, type=int,
                        help="seconds to open a menu before each capture")
    parser.add_argument("--size", default="800x600", help="client size of the main windows")
    parser.add_argument("--scale", default="100%", help="your Windows display scaling")
    parser.add_argument("--font", default="Segoe UI 10")
    parser.add_argument("--cpp-repo", type=pathlib.Path, help="for recording its commit")
    parser.add_argument("--no-open", action="store_true", help="don't open the result picture")
    args = parser.parse_args(argv)
    if sys.platform != "win32":
        sys.exit("capturing only works on Windows")
    width, height = (int(part) for part in args.size.lower().split("x"))

    api = windows_api()
    user = api[0]
    folder = ROOT / args.name
    folder.mkdir(parents=True, exist_ok=True)
    windows = []
    for program in (args.cpp, args.rust):
        window = find_window(api, program, args.popup)
        if user.IsIconic(window) or user.IsZoomed(window):
            user.ShowWindow(window, 9)  # SW_RESTORE
            time.sleep(0.5)
        # A dialog keeps its own size: a different one is a difference worth seeing.
        if not args.popup:
            resize(user, window, width, height)
        windows.append(window)
    time.sleep(0.5)
    arrange(user, windows)

    if args.delay:
        images = []
        for side, window in zip(("C++", "Rust"), windows):
            print(f"{side}:")
            images.append(capture_delayed(user, window, args.delay))
    else:
        images = capture_together(user, windows)
    for side, image in zip(("cpp", "rust"), images):
        image.save(folder / f"{side}.png")

    version = sys.getwindowsversion()
    entry = record(ROOT, {
        "name": args.name,
        "scale": args.scale,
        "os": f"Windows build {version.build}",
        "font": args.font,
        "cpp_commit": commit_of(args.cpp_repo) if args.cpp_repo else "unknown",
        "rust_commit": commit_of(REPO),
    })
    print(f"saved to {folder}")

    diff_dir = REPO / "target" / "pixel-diff"
    problem = compare_pixels.check(ROOT, entry, diff_dir)
    print(f"{'FAIL' if problem else 'ok  '} {args.name}: {problem or 'matches'}")
    picture = compare_pixels.picture_path(diff_dir, args.name)
    if picture.exists():
        print(f"picture: {picture}")
        if not args.no_open:
            os.startfile(picture)
    return 1 if problem else 0


if __name__ == "__main__":
    sys.exit(main())
