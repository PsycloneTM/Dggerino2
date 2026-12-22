# app-ui

The only crate that depends on the UI toolkit (GPUI): windows, tabs, splits, dialogs, settings pages, themes.

- **Replaces (C++):** `widgets/**`, `singletons/{Theme,Fonts,Resources}`, painting part of `providers/dgg/DggRainbowPaint`
- **Owning WP:** WP-202, WP-203, WP-301, WP-302, WP-303, WP-307, WP-410, WP-501, WP-503 (do not start before WP-004's gates pass)
- **Tests to port:** `Scrollbar`, `NotebookTab`, `SplitInput`, `InputHighlighter` (UI level)
- **Planned dependencies (plan section 4.2):** chat-layout, app-core
- **Status:** GPUI WP-004 spike; WP-202 started with `theme` (loading and fallback). `fonts` (font table and
  GPUI `TextMeasurer`) in use by the preview; WP-203 started with `scrollbar` and `channel_view` (text, static images and wheel scrolling; `cargo run --release -p app -- --channel-view`; plain `cargo run --release -p app` opens the live chat in `live.rs`). Next: resources, scaling and tooltips.

Core crates must not depend on any UI toolkit (plan section 3.5).

## `unsafe`

All of it is in `src/platform.rs`:

- `apply` (Windows): Win32 calls for always-on-top and frameless.
- `apply` (macOS): AppKit messages for the window level and title bar.
- `attachment` and `follow` (Windows): Win32 calls that keep the window on another window's edge.
- `embed_in` and `receive` (Windows): embed in a host window and read its `WM_COPYDATA` messages.
- `keep_animating_on_title_bar_press` (Windows): subclasses the main window.
