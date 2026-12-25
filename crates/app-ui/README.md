# app-ui

The only crate that depends on the UI toolkit (GPUI): windows, tabs, splits, dialogs, settings pages, themes.

- **Replaces (C++):** `widgets/**`, `singletons/{Theme,Fonts,Resources}`, painting part of `providers/dgg/DggRainbowPaint`
- **Owning WP:** WP-202, WP-203, WP-301, WP-302, WP-303, WP-307, WP-410, WP-501, WP-503 (do not start before WP-004's gates pass)
- **Tests to port:** `Scrollbar`, `NotebookTab`, `SplitInput`, `InputHighlighter` (UI level)
- **Planned dependencies (plan section 4.2):** chat-layout, app-core
- **Status:** `cargo run --release -p app` opens the live chat (`live.rs`, WP-204). WP-202 has `theme`, `fonts` and `appearance` (saved theme, chat font, UI scale, always on top, emoji set) and `icons`; WP-203 has `scrollbar` and `channel_view` (text, images, scrolling, scrollbar with highlights, selection, links, emote and badge tooltips, context menu; compiles). `overlay_text` draws the text of emote overlays with `cosmic-text` (WP-105). The WP-004 spike has been removed; it is in the git history.

Core crates must not depend on any UI toolkit (plan section 3.5).

**Unsafe code:** `src/topmost.rs` calls `SetWindowPos` (Windows) and sends `setLevel:` to the `NSWindow` (macOS) to keep the window on top.
