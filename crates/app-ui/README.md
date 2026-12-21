# app-ui

The only crate that depends on the UI toolkit (GPUI): windows, tabs, splits, dialogs, settings pages, themes.

- **Replaces (C++):** `widgets/**`, `singletons/{Theme,Fonts,Resources}`, painting part of `providers/dgg/DggRainbowPaint`
- **Owning WP:** WP-202, WP-203, WP-301, WP-302, WP-303, WP-307, WP-410, WP-501, WP-503 (do not start before WP-004's gates pass)
- **Tests to port:** `Scrollbar`, `NotebookTab`, `SplitInput`, `InputHighlighter` (UI level)
- **Planned dependencies (plan section 4.2):** chat-layout, app-core
- **Status:** GPUI WP-004 spike only

Core crates must not depend on any UI toolkit (plan section 3.5).

## `unsafe`

`apply_window` in `src/lib.rs` (Windows only) calls Win32 to set always-on-top and frameless.
`keep_animating_on_title_bar_press` (Windows only) subclasses the main window.
