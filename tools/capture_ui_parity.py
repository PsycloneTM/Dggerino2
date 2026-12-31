#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Capture two portable Windows app windows without moving or focusing them."""
import argparse
import ctypes as c
import json
import re
from ctypes import wintypes as win
from datetime import datetime
from pathlib import Path

from PIL import Image, ImageDraw

from capture_pixels import windows_api


def find(api, executable, title):
    user, kernel, callback = api
    matches = []

    @callback
    def visit(hwnd, _):
        if not user.IsWindowVisible(hwnd) or user.IsIconic(hwnd):
            return True
        caption = c.create_unicode_buffer(user.GetWindowTextLengthW(hwnd) + 1)
        user.GetWindowTextW(hwnd, caption, len(caption))
        if title.casefold() not in caption.value.casefold():
            return True
        pid = win.DWORD()
        user.GetWindowThreadProcessId(hwnd, c.byref(pid))
        process = kernel.OpenProcess(0x1000, False, pid.value)
        if process:
            try:
                path = c.create_unicode_buffer(32768)
                length = win.DWORD(len(path))
                if (kernel.QueryFullProcessImageNameW(process, 0, path, c.byref(length))
                        and Path(path.value).resolve() == executable):
                    matches.append((hwnd, caption.value))
            finally:
                kernel.CloseHandle(process)
        return True

    user.GetWindowTextLengthW.argtypes = [win.HWND]
    user.GetWindowTextW.argtypes = [win.HWND, win.LPWSTR, c.c_int]
    if not user.EnumWindows(visit, 0):
        raise OSError("Could not enumerate windows")
    if len(matches) != 1:
        captions = [caption for _, caption in matches]
        raise ValueError(f"Expected one visible window for {executable}, title {title!r}. Found {captions}.")
    return matches[0]


def capture(user, hwnd):
    gdi = c.WinDLL("gdi32", use_last_error=True)
    handle = win.HANDLE
    for function, args, result in [
        (gdi.CreateCompatibleDC, [handle], handle),
        (gdi.CreateDIBSection, [handle, c.c_void_p, win.UINT, c.c_void_p, handle, win.DWORD], handle),
        (gdi.SelectObject, [handle, handle], handle),
        (gdi.DeleteObject, [handle], win.BOOL),
        (gdi.DeleteDC, [handle], win.BOOL),
        (user.PrintWindow, [win.HWND, handle, win.UINT], win.BOOL),
    ]:
        function.argtypes = args
        function.restype = result
    rect = win.RECT()
    if not user.GetWindowRect(hwnd, c.byref(rect)):
        raise c.WinError(c.get_last_error())
    if not (0 <= rect.left < rect.right <= user.GetSystemMetrics(0)
            and 0 <= rect.top < rect.bottom <= user.GetSystemMetrics(1)):
        raise ValueError("The entire target window must be on the primary monitor.")
    width, height = rect.right - rect.left, rect.bottom - rect.top
    # A top-down 32-bit BITMAPINFOHEADER. PrintWindow draws only into this bitmap.
    import struct
    header = c.create_string_buffer(struct.pack("<IiiHHIIiiII", 40, width, -height, 1, 32, 0, 0, 0, 0, 0, 0))
    dc = gdi.CreateCompatibleDC(None)
    if not dc:
        raise OSError("Could not create a capture DC")
    bitmap = previous = None
    try:
        pixels = c.c_void_p()
        bitmap = gdi.CreateDIBSection(dc, header, 0, c.byref(pixels), None, 0)
        if not bitmap or not pixels.value:
            raise OSError("Could not allocate a capture bitmap")
        previous = gdi.SelectObject(dc, bitmap)
        if not previous or not user.PrintWindow(hwnd, dc, 2):
            raise OSError("The window did not render into the capture bitmap")
        picture = Image.frombytes("RGB", (width, height), c.string_at(pixels, width * height * 4), "raw", "BGRX")
        if all(low == high for low, high in picture.getextrema()):
            raise ValueError("The capture is blank. Bring the target window into view and retry.")
        return picture
    finally:
        if previous:
            gdi.SelectObject(dc, previous)
        if bitmap:
            gdi.DeleteObject(bitmap)
        gdi.DeleteDC(dc)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("case", help="Checklist item and state, e.g. WIN-04-bahnschrift")
    for name in ("cpp", "rust"):
        parser.add_argument(f"--{name}", type=Path, required=True, help="Exact portable executable path")
        parser.add_argument(f"--{name}-title", required=True, help="Unique window title substring")
    parser.add_argument("--cpp-live", action="store_true", help="Capture an already-running C++ executable")
    parser.add_argument("--out", type=Path, default=Path("target/ui-parity-captures"))
    args = parser.parse_args()
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]*", args.case):
        parser.error("Use letters, digits, underscores or hyphens for the case name.")
    try:
        api = windows_api()
        pictures = {}
        metadata = {}
        paths = [args.cpp.resolve(strict=True), args.rust.resolve(strict=True)]
        if paths[0] == paths[1]:
            raise ValueError("Supply two different portable executables.")
        for name, path in zip(("cpp", "rust"), paths):
            modes = path.with_name("modes")
            if not path.is_file():
                raise ValueError(f"Executable not found: {path}")
            if name == "cpp" and args.cpp_live:
                hwnd, title = find(api, path, getattr(args, f"{name}_title"))
            elif not modes.is_file() or "portable" not in modes.read_text(encoding="utf-8-sig").split():
                raise ValueError(f"Expected an executable with a portable modes file beside it: {path}")
            else:
                hwnd, title = find(api, path, getattr(args, f"{name}_title"))
            picture = capture(api[0], hwnd)
            pictures[name] = picture
            metadata[name] = {"exe": str(path), "title": title, "pixels": list(picture.size)}
        taken = datetime.now().astimezone()
        folder = args.out / f"{args.case}-{taken:%Y%m%d-%H%M%S-%f}"
        folder.mkdir(parents=True)
        cpp, rust = pictures.values()
        pair = Image.new("RGB", (cpp.width + rust.width + 16, max(cpp.height, rust.height) + 24), "#202020")
        draw = ImageDraw.Draw(pair)
        for name, picture, x in [("C++ Chatterino DGG", cpp, 0), ("Rust Dggerino", rust, cpp.width + 16)]:
            draw.text((x + 4, 5), name, fill="white")
            pair.paste(picture, (x, 24))
        for name, picture in pictures.items():
            picture.save(folder / f"{name}.png")
        pair.save(folder / "pair.png")
        (folder / "capture.json").write_text(json.dumps({
            "case": args.case, "captured_at": taken.isoformat(), **metadata,
        }, indent=2) + "\n", encoding="utf-8")
        print(folder.resolve())
    except (OSError, ValueError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
