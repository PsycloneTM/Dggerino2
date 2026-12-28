# Pixel captures (WP-205, plan section 8.5)

For each capture, put `<name>/cpp.png` and `<name>/rust.png` here and add an entry to
`captures.json`, then run `python3 tools/compare_pixels.py` (needs Pillow).

```json
{ "captures": [ {
  "name": "windows-100/tabs",
  "scale": "100%", "os": "Windows 11 (build)", "font": "Segoe UI 10",
  "cpp_commit": "...", "rust_commit": "...",
  "text_regions": [[8, 6, 60, 16]]
} ] }
```

`text_regions` are `[x, y, width, height]` rectangles that hold text. Antialiasing is
forgiven only inside them. Both captures must be the same size, with the same theme,
font, window size and scaling. Crop to the client area: the window frames differ.

## Capturing on Windows

Start both applications, then run `py tools/capture_pixels.py tabs`. It puts them side by
side, captures both in one screenshot, compares them and opens a picture of C++, Rust and
the differences. Add `--popup` for dialogs, or `--delay 5` for menus.

## The tour

`py tools/ui_tour.py --cpp DIR --rust DIR` starts a portable test copy of each, puts them in the
states listed in `scenes.json`, photographs the two side by side on the main screen and writes
`target/ui-tour/index.html` with the worst differences first. It needs no control of the mouse.
`SCREENS.md` lists what there is to compare; most of it has no scene yet.

## What can be captured now

Title bar aside, the tab strip, split header, input row and settings pages can be
captured by hand from both applications with the same `window-layout.json`.

Chat scenes cannot be made identical yet. Both applications take history from a fixed
WebSocket address, so a recorded scene can't be replayed to them. That needs an
address override in both, including a hook in the frozen C++ tree, which the project
owner has to approve.
