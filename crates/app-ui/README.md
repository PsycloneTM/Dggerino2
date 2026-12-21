# app-ui

The only crate that depends on the UI toolkit (egui/eframe, cosmic-text): windows, tabs, splits, dialogs, settings pages, themes.

- **Replaces (C++):** `widgets/**`, `singletons/{Theme,Fonts,Resources}`, painting part of `providers/dgg/DggRainbowPaint`
- **Owning WP:** WP-202, WP-203, WP-301, WP-302, WP-303, WP-307, WP-410, WP-501, WP-503 (do not start before WP-004's gates pass)
- **Tests to port:** `Scrollbar`, `NotebookTab`, `SplitInput`, `InputHighlighter` (UI level)
- **Planned dependencies (plan section 4.2):** chat-layout, app-core
- **Status:** empty crate from WP-001; nothing implemented yet

This crate has no dependencies yet so that `Cargo.lock` stays valid. Add each one with the WP that
needs it. Core crates must not depend on any UI toolkit (plan section 3.5).
