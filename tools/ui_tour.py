#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Drives the C++ and Rust applications through the same scenes and reports what differs
(Windows only, needs Pillow).

usage: py tools/ui_tour.py --cpp DIR --rust DIR [--only NAME ...] [--pointer]

Each DIR is a portable test copy holding DggCompareCpp.exe or DggCompareRust.exe. The two are
captured directly from their own windows, and compared pixel by pixel. Clicks and keys
are posted to those windows. Pointer scenes are skipped unless explicitly requested.
"""
import argparse
import ctypes
import hashlib
import html
import json
import pathlib
import re
import shutil
import subprocess
import tempfile
import sys
import time
from datetime import datetime
from ctypes import wintypes

from PIL import Image, ImageChops, __version__ as pillow_version

import capture_pixels
import capture_ui_parity
import compare_pixels

REPO = pathlib.Path(__file__).resolve().parent.parent
SCENES = REPO / "fixtures" / "pixel" / "scenes.json"
OUT = REPO / "target" / "ui-tour"
PROGRAMS = {"cpp": "DggCompareCpp.exe", "rust": "DggCompareRust.exe"}
SIZE = (800, 600)

# button down, button up, the button held
BUTTONS = {"click": (0x201, 0x202, 1), "right": (0x204, 0x205, 2), "middle": (0x207, 0x208, 0x10)}
STEPS = set(BUTTONS) | {"click-frame"} | {"key", "type", "hover", "wait", "wheel", "chord", "expect-popup", "expect-closed", "close", "remember", "expect-changed"}


def layout_file(tabs, channels=None):
    """The window-layout.json both copies start a scene with."""
    made = []
    channels = channels if channels is not None else [["dgg", "dgg"]] * tabs
    for number, (service, channel) in enumerate(channels):
        split = {"type": "split", "flexh": 1, "flexv": 1,
                 "data": {"type": service, "name": channel}}
        made.append({"selected": number == 0, "splits2": split})
    window = {"type": "main", "x": 40, "y": 40, "width": SIZE[0], "height": SIZE[1], "tabs": made}
    return json.dumps({"windows": [window]}, indent=2)


def load_scenes(text):
    """The scenes of scenes.json, refusing anything the runner would not understand."""
    scenes = json.loads(text)["scenes"]
    names = set()
    for scene in scenes:
        name = scene["name"]
        if not re.fullmatch(r"[a-z0-9][a-z0-9-]*", name):
            raise ValueError(f"unsafe scene name: {name}")
        if name in names:
            raise ValueError(f"two scenes are called {name}")
        names.add(name)
        if scene.get("capture", "main") not in ("main", "popup"):
            raise ValueError(f"{name}: capture is main or popup")
        for relation, reference in scene.get("state_assertion", {}).items():
            if relation == "region":
                continue
            if relation not in ("different_from", "same_as") or not re.fullmatch(r"[a-z0-9][a-z0-9-]*", reference):
                raise ValueError(f"{name}: invalid state assertion")
        routes = scene.get("side_steps", {})
        if not routes.keys() <= PROGRAMS.keys():
            raise ValueError(f"{name}: side routes must use cpp or rust")
        for step in scene.get("steps", []) + [
            step for route in scene.get("side_steps", {}).values() for step in route
        ]:
            if not step or step[0] not in STEPS:
                raise ValueError(f"{name}: unknown step {step!r}")
            if step[0] == "hover" and not scene.get("pointer"):
                raise ValueError(f"{name}: a hover needs \"pointer\": true")
    return scenes


def point(x, y):
    return ((y & 0xFFFF) << 16) | (x & 0xFFFF)


class Copy:
    """One running test copy. Only windows of the process started here are ever touched."""

    def __init__(self, api, folder, program, tabs, channels=None, settings=None, log=None):
        folder = pathlib.Path(folder).resolve()
        modes = folder / "modes"
        if not modes.is_file() or "portable" not in modes.read_text("utf-8", "replace"):
            sys.exit(f"{folder} is not a portable copy; refusing to touch a real profile")
        (folder / "Settings").mkdir(exist_ok=True)
        (folder / "Settings" / "window-layout.json").write_text(layout_file(tabs, channels), "utf-8")
        (folder / "Settings" / "settings.json").write_text(json.dumps(settings or {}), "utf-8")
        self.user, _, self.enum_proc = api
        quiet = subprocess.STARTUPINFO()
        quiet.dwFlags, quiet.wShowWindow = subprocess.STARTF_USESHOWWINDOW, 4  # no activation
        self.log = open(log, "ab") if log else subprocess.DEVNULL
        try:
            self.process = subprocess.Popen([str(folder / program)], cwd=folder, startupinfo=quiet,
                                            stdout=self.log, stderr=subprocess.STDOUT)
        except BaseException:
            if log:
                self.log.close()
            raise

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
        raise RuntimeError(f"no main window appeared; exit code {self.process.poll()}")

    def newest_popup(self, main):
        others = [w for w in self.windows() if w != main]
        if not others:
            raise RuntimeError("no popup, menu or dialog is open")
        return others[0]

    def post(self, window, message, first, second):
        if self.process.poll() is not None or capture_pixels.process_of(self.user, window) != self.process.pid:
            raise RuntimeError("input target is no longer owned by the test copy")
        if not self.user.PostMessageW(window, message, first, second):
            raise ctypes.WinError(ctypes.get_last_error())

    def step(self, window, step):
        kind, *rest = step
        if kind == "wait":
            time.sleep(rest[0])
            return
        if kind == "close":
            self.post(window, 0x10, 0, 0)
        elif kind == "key":
            self.post(window, 0x100, rest[0], 1)
            self.post(window, 0x101, rest[0], 0xC0000001)
        elif kind == "chord":
            modifiers, key = rest
            virtual = {"Ctrl": 0x11, "Shift": 0x10, "Alt": 0x12}
            held = [virtual[name] for name in modifiers]
            for modifier in held:
                self.post(window, 0x100, modifier, 1)
            self.post(window, 0x100, key, 1)
            self.post(window, 0x101, key, 0xC0000001)
            for modifier in reversed(held):
                self.post(window, 0x101, modifier, 0xC0000001)
        elif kind == "type":
            for letter in rest[0]:
                self.post(window, 0x102, ord(letter), 1)
        elif kind == "wheel":
            x, y, delta = rest
            where = wintypes.POINT(x, y)
            self.user.ClientToScreen(window, ctypes.byref(where))
            self.post(window, 0x20A, (delta & 0xFFFF) << 16, point(where.x, where.y))
        elif kind == "hover":
            where = wintypes.POINT(rest[0], rest[1])
            self.user.ClientToScreen(window, ctypes.byref(where))
            self.user.SetCursorPos(where.x, where.y)
        else:
            if kind == "click-frame":
                frame = wintypes.RECT()
                self.user.GetWindowRect(window, ctypes.byref(frame))
                origin = capture_pixels.client_origin(self.user, window)
                rest = [frame.left + rest[0] - origin[0], frame.top + rest[1] - origin[1]]
                kind = "click"
            down, up, held = BUTTONS[kind]
            at = point(*rest)
            self.post(window, 0x200, 0, at)
            time.sleep(0.08)
            self.post(window, down, held, at)
            time.sleep(0.06)
            self.post(window, up, 0, at)
        time.sleep(0.6)

    def close(self):
        try:
            if self.process.poll() is None:
                self.process.terminate()
                self.process.wait(5)
        finally:
            if self.log != subprocess.DEVNULL:
                self.log.close()

    def dismiss_popups(self, main):
        for _ in range(10):
            others = [window for window in self.windows() if window != main]
            if not others:
                return
            self.post(others[0], 0x100, 0x1B, 1)  # Escape closes a menu without choosing an item
            self.post(others[0], 0x101, 0x1B, 0xC0000001)
            time.sleep(0.2)
            if others[0] in self.windows():
                self.post(others[0], 0x10, 0, 0)
                time.sleep(0.2)
        raise RuntimeError("a popup did not close with Escape")


def prepare_api():
    api = capture_pixels.windows_api()
    user = api[0]
    user.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
    user.GetForegroundWindow.restype = wintypes.HWND
    return api


def beside(user, windows):
    """Puts the two windows next to each other on the main screen, without activating them."""
    try:
        capture_pixels.arrange(user, windows)
    except SystemExit as error:
        raise RuntimeError(str(error)) from error


# Windows rounds a window's corners, and what is behind shows through them.
CORNER = 8


def cover_corners(picture):
    width, height = picture.size
    for y in range(min(CORNER, height)):
        for x in range(min(CORNER, width)):
            if (CORNER - x - 0.5) ** 2 + (CORNER - y - 0.5) ** 2 > (CORNER - 1) ** 2:
                for at in ((x, y), (width - 1 - x, y), (x, height - 1 - y),
                           (width - 1 - x, height - 1 - y)):
                    picture.putpixel(at, (90, 0, 90))


def take(user, window):
    try:
        picture = capture_ui_parity.capture(user, window)
    except ValueError as error:
        rect = wintypes.RECT()
        user.GetWindowRect(window, ctypes.byref(rect))
        raise ValueError(f"{error} outer frame {(rect.left, rect.top, rect.right, rect.bottom)}") from error
    cover_corners(picture)
    return picture


def run_steps(copy, main, steps, trace, side, output):
    marks = {}
    for number, raw in enumerate(steps, 1):
        started = time.monotonic()
        event = {"side": side, "step": raw, "result": "failed"}
        trace.append(event)
        popup = raw[-1] == "popup"
        kind, *args = raw[:-1] if popup else raw
        if kind in ("expect-popup", "expect-closed"):
            expected = kind == "expect-popup"
            deadline = time.monotonic() + 3
            while any(window != main for window in copy.windows()) != expected:
                if time.monotonic() >= deadline:
                    raise RuntimeError(f"{side}: {kind} timed out")
                time.sleep(0.1)
        else:
            window = copy.newest_popup(main) if popup else main
            if kind in ("remember", "expect-changed"):
                label, box = args
                picture = take(copy.user, window)
                left, top, right, bottom = box
                if not (0 <= left < right <= picture.width and 0 <= top < bottom <= picture.height):
                    raise RuntimeError(f"{side}: checkpoint crop exceeds window bounds")
                region = picture.crop(box)
                region.save(output / f"{side}-{number}.png")
                if kind == "remember":
                    marks[label] = region
                elif label not in marks or ImageChops.difference(marks[label], region).getbbox() is None:
                    raise RuntimeError(f"{side}: no visual change at checkpoint {label}")
            else:
                copy.step(window, [kind, *args])
        event["result"] = "passed" if kind.startswith("expect-") else "completed"
        event["seconds"] = round(time.monotonic() - started, 3)


def run_scene(api, folders, scene, copies, settings_open=False, *, trace, output):
    """Capture one scene independently in each app."""
    user = api[0]
    try:
        fresh = not copies
        if fresh:
            for side, program in PROGRAMS.items():
                channels = scene.get("channels", {}).get(side)
                copies.append(Copy(api, folders[side], program, scene.get("tabs", 1), channels, scene.get("settings"), output.parent / f"{side}.log"))
        mains = [copy.main_window() for copy in copies]
        if not fresh and not settings_open:
            for copy, main in zip(copies, mains):
                copy.dismiss_popups(main)
        for window in mains:
            capture_pixels.resize(user, window, *SIZE)
            x, y = ((user.GetSystemMetrics(axis) - size) // 2 for axis, size in enumerate(SIZE))
            capture_pixels.move_client(user, window, x, y)
        if scene.get("pointer"):
            beside(user, mains)
        # Both load the same live history; give emotes time to arrive.
        if fresh:
            time.sleep(scene.get("settle", 6))
        cursor = wintypes.POINT()
        user.GetCursorPos(ctypes.byref(cursor))
        pictures = []
        try:
            for side, copy, main in zip(PROGRAMS, copies, mains):
                steps = scene.get("side_steps", {}).get(side, scene.get("steps", []))
                if settings_open:
                    copy.newest_popup(main)
                    steps = steps[2:]
                run_steps(copy, main, steps, trace, side, output)
                popup = scene.get("capture", "main") == "popup"
                target = copy.newest_popup(main) if popup else main
                box = capture_pixels.box_of(user, target)
                parent = capture_pixels.box_of(user, main)
                trace.append({"side": side, "capture": scene.get("capture", "main"),
                              "frame": box, "client_size": capture_pixels.client_size(user, target),
                              "offset_from_main": [box[0] - parent[0], box[1] - parent[1]]})
                active = user.GetForegroundWindow()
                trace.append({"side": side, "foreground": bool(active and
                              capture_pixels.process_of(user, active) == copy.process.pid)})
                pictures.append(take(user, target))
        finally:
            if scene.get("pointer"):
                user.SetCursorPos(cursor.x, cursor.y)
        return pictures
    except BaseException:
        for copy in copies:
            copy.close()
        copies.clear()
        raise


def judge(cpp, rust):
    """(pixels that differ, pixels left after forgiving glyph edges, sizes differ, picture)."""
    shared = (0, 0, min(cpp.width, rust.width), min(cpp.height, rust.height))
    a, b = cpp.crop(shared), rust.crop(shared)
    exact = compare_pixels.differences(a, b)
    solid = compare_pixels.differences(a, b, [(0, 0, a.width, a.height)])
    return len(exact), len(solid), cpp.size != rust.size, compare_pixels.side_by_side(a, b, solid)


def verdict(row):
    if row.get("error"):
        return "failed"
    if row.get("skipped"):
        return "skipped"
    if row.get("review") or row.get("visual_only") or row.get("focus_mismatch"):
        return "review"
    return "different" if row["exact"] or row["resized"] else "identical"


def report(rows):
    """The page listing every scene, the worst first. A failed scene leads."""
    def weight(row):
        return (0, 0) if row.get("error") or row.get("skipped") else (1, -(row["solid"] + row["resized"] * 10**9))

    parts = ["<!doctype html><meta charset=utf-8><title>UI tour</title>",
             "<style>body{background:#111;color:#ddd;font:14px sans-serif}img{max-width:100%}"
             "</style>", '<p><a href="results.json">Run metadata and action traces</a></p>']
    for row in sorted(rows, key=weight):
        name = html.escape(row["name"])
        if row.get("skipped"):
            parts.append(f"<h2>{name}: skipped</h2><p>{html.escape(row['skipped'])}</p>")
            continue
        if row.get("error"):
            # A failed assertion still has its pictures; a failed capture has none.
            captured = "exact" in row
            parts.append(f"<h2>{name}: {'failed' if captured else 'not captured'}</h2>"
                         f"<p>{html.escape(row['error'])}</p>")
            if captured:
                parts.append(f'<img src="{name}.cpp.png"><img src="{name}.rust.png">')
            continue
        if row.get("focus_mismatch"):
            parts.append(f"<p>{name}: window focus differed during capture.</p>")
        if row.get("review"):
            parts.append(f"<p>{name}: {html.escape(row['review'])}</p>")
        if row.get("visual_only"):
            parts.append(f'<h2>{name}</h2><p>Different channel fixtures. Review titles visually.</p>'
                         f'<img src="{name}.cpp.png"><img src="{name}.rust.png">')
            continue
        same = not row["exact"] and not row["resized"]
        verdict = "identical" if same else (
            f"{row['solid']} pixels differ ({row['exact']} with text edges)"
            + (f", sizes {row['sizes']}" if row["resized"] else ""))
        parts.append(f"<h2>{name}: {html.escape(verdict)}</h2>")
        parts.append(f'<p><a href="{name}.cpp.png">C++ original</a> | '
                     f'<a href="{name}.rust.png">Rust original</a></p>')
        if not same:
            parts.append(f"<img src=\"{html.escape(row['name'])}.png\">")
    return "\n".join(parts)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--scenes", type=pathlib.Path, default=SCENES, help="scene manifest JSON")
    parser.add_argument("--list", action="store_true", help="list the available scenes without launching apps")
    parser.add_argument("--cpp", type=pathlib.Path)
    parser.add_argument("--rust", type=pathlib.Path)
    parser.add_argument("--rust-exe", type=pathlib.Path,
                        help="current Rust build to place in the disposable runtime copy")
    parser.add_argument("--only", nargs="+", help="scene names")
    parser.add_argument("--pointer", action="store_true", help="also the scenes that move the mouse")
    parser.add_argument("--out", type=pathlib.Path, default=OUT, help="parent folder for timestamped reports")
    parser.add_argument("--appearance-service", choices=("dgg", "twitch", "kick"), default="dgg",
                        help="select this service in the multi-tab appearance presets")
    parser.add_argument("--twitch-channel", help="override the Twitch login in channel scenes")
    parser.add_argument("--kick-channel", help="override the Kick slug in channel scenes")
    parser.add_argument("--twitch-settle", type=float, default=10, help="seconds to wait in Twitch scenes")
    args = parser.parse_args(argv)
    scenes = load_scenes(args.scenes.read_text("utf-8"))
    if args.list:
        for scene in scenes:
            print(scene["name"])
        return 0
    if args.cpp is None or args.rust is None:
        parser.error("--cpp and --rust are required for capture")
    if sys.platform != "win32":
        sys.exit("the tour only works on Windows")
    if args.twitch_settle < 0:
        parser.error("--twitch-settle must be nonnegative")
    for scene in scenes:
        if "channels" not in scene:
            continue
        scene["settle"] = args.twitch_settle
        overrides = {"twitch": args.twitch_channel, "kick": args.kick_channel}
        for channels in scene["channels"].values():
            if scene["name"].startswith("appearance-"):
                channels.sort(key=lambda channel: channel[0] != args.appearance_service)
            for channel in channels:
                if name := overrides.get(channel[0]):
                    channel[1] = name.lower()
    if args.only:
        missing = set(args.only) - {scene["name"] for scene in scenes}
        if missing:
            parser.error(f"unknown scenes: {', '.join(sorted(missing))}")
        scenes = [scene for scene in scenes if scene["name"] in args.only]
    for side in PROGRAMS:
        folder = getattr(args, side)
        modes = folder / "modes"
        if (not modes.is_file() or "portable" not in modes.read_text("utf-8-sig").split()
                or not (folder / PROGRAMS[side]).is_file()):
            parser.error(f"{folder} needs a portable modes file and {PROGRAMS[side]}")
    if args.cpp.resolve() == args.rust.resolve():
        parser.error("use separate portable profiles for C++ and Rust")
    # Keep scenes with the same startup layout together to avoid extra launches.
    groups = {}
    for scene in scenes:
        key = json.dumps([scene.get("tabs", 1), scene.get("channels"), scene.get("settings"), scene.get("fresh", False)], sort_keys=True)
        groups.setdefault(key, []).append(scene)
    scenes = [scene for group in groups.values() for scene in group]
    api = prepare_api()
    output = args.out / datetime.now().strftime("%Y%m%d-%H%M%S-%f")
    output.mkdir(parents=True)
    index = output / "index.html"
    rows = []
    traces = {}
    metadata = {
        "windows": str(sys.getwindowsversion()),
        "primary_resolution": [api[0].GetSystemMetrics(axis) for axis in (0, 1)],
        "dpi": api[0].GetDpiForSystem(),
        "executables": {},
        "python": sys.version.split()[0],
        "pillow": pillow_version,
        "portable_plugins": {},
        "rust_source_commit": capture_pixels.commit_of(REPO),
        "scenes": scenes,
    }

    def save_report():
        index.write_text(report(rows), "utf-8")
        (output / "results.json").write_text(json.dumps({
            "environment": metadata,
            "results": [dict(row, verdict=verdict(row)) for row in rows],
            "traces": traces,
        }, indent=2), "utf-8")

    stage = tempfile.TemporaryDirectory(prefix="dgg-ui-tour-")
    folders = {}
    copies = []
    previous_layout = None
    previous_settings = False
    print(f"report: {index}", flush=True)
    # The copies are closed however the tour ends, Ctrl+C included.
    try:
        for side, program in PROGRAMS.items():
            source = getattr(args, side).resolve()
            destination = pathlib.Path(stage.name) / side
            plugin_folder = source / "Plugins"
            metadata["portable_plugins"][side] = sorted(
                item.name for item in plugin_folder.iterdir()) if plugin_folder.is_dir() else []
            shutil.copytree(source, destination, ignore=shutil.ignore_patterns(
                "Settings", "Cache", "Logs", "Crashes", "Profiles", "Misc", "IPC"
            ))
            if side == "rust" and args.rust_exe:
                if not args.rust_exe.is_file():
                    parser.error(f"missing Rust build: {args.rust_exe}")
                shutil.copy2(args.rust_exe, destination / program)
            folders[side] = destination
            with (destination / program).open("rb") as executable:
                metadata["executables"][side] = hashlib.file_digest(executable, "sha256").hexdigest()
        for scene in scenes:
            name = scene["name"]
            if scene.get("requires_physical_keys"):
                rows.append({"name": name, "skipped": "Windows does not deliver modifier state through posted key messages; requires a physical-key test"})
                continue
            if scene.get("pointer") and not args.pointer:
                rows.append({"name": name, "skipped": "requires explicit --pointer permission"})
                continue
            traces[name] = []
            checkpoints = output / name
            checkpoints.mkdir()
            print(f"Capturing {name}", flush=True)
            layout = (scene.get("tabs", 1), scene.get("channels"), scene.get("settings"),
                      name if scene.get("fresh") else None)
            if layout != previous_layout:
                for copy in copies:
                    copy.close()
                copies.clear()
            previous_layout = layout
            settings_scene = name.startswith("settings-") and not scene.get("fresh")
            try:
                cpp, rust = run_scene(
                    api, folders, scene, copies, trace=traces[name], output=checkpoints,
                    settings_open=bool(copies and previous_settings and settings_scene
                                       and name != "settings-general"),
                )
            except (RuntimeError, OSError, ValueError) as error:
                previous_settings = False
                rows.append({"name": name, "error": str(error)})
                print(f"FAIL {name}: {error}")
                save_report()
                continue
            previous_settings = settings_scene
            exact, solid, resized, picture = judge(cpp, rust)
            cpp.save(output / f"{name}.cpp.png")
            rust.save(output / f"{name}.rust.png")
            picture.save(output / f"{name}.png")
            state = scene.get("state_assertion", {})
            assertion_error = None
            for relation, reference in state.items():
                if relation == "region":
                    continue
                reference_file = output / f"{reference}.cpp.png"
                if not reference_file.is_file():
                    traces[name].append({"assertion": relation, "reference": reference,
                                         "result": "skipped: reference was not selected"})
                    continue
                for side, current in (("cpp", cpp), ("rust", rust)):
                    with Image.open(output / f"{reference}.{side}.png") as prior:
                        crop = state.get("region", [0, 0, min(current.width, prior.width), min(current.height, prior.height)])
                        changed = current.size != prior.size or ImageChops.difference(
                            current.crop(crop), prior.crop(crop)).getbbox() is not None
                    passed = changed if relation == "different_from" else not changed
                    traces[name].append({"side": side, "assertion": relation,
                                         "reference": reference, "result": "passed" if passed else "failed"})
                    if not passed:
                        assertion_error = f"{side}: {name} did not meet {relation} {reference}"
            focused = [entry["foreground"] for entry in traces[name] if "foreground" in entry]
            focus_mismatch = len(focused) == 2 and focused[0] != focused[1]
            rows.append({"name": name, "exact": exact, "solid": solid, "resized": resized,
                         "focus_mismatch": focus_mismatch,
                         "sizes": f"C++ {cpp.size}, Rust {rust.size}",
                         "visual_only": scene.get("visual_only", False), "review": scene.get("review"),
                         "error": assertion_error})
            print(f"{verdict(rows[-1])}: {name}: {solid} ({exact})")
            save_report()
    finally:
        for copy in copies:
            copy.close()
        stage.cleanup()
        save_report()
    return int(any(verdict(row) in {"failed", "different"} for row in rows))


if __name__ == "__main__":
    sys.exit(main())
