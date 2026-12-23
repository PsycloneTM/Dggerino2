# chat-layout

Message layout engine behind a `TextMeasurer` trait (f64 geometry, no toolkit types).

- **Replaces (C++):** `messages/layouts/*`, `common/LastMessageLineStyle`
- **Owning WP:** WP-201
- **Tests to port:** `MessageLayout`, `MessageLayoutContainer`
- **Status:** all 4 steps written; compiles (2026-12-22): `TextMeasurer`, layout elements and the
  container (wrapping, collapse, right-to-left, hit testing, copy, selection rectangles).
- **Tests:** the C++ layout tests are in `tests/layout.rs`. The pixel buffer and overlays belong to `app-ui`.
- **Differences:** selection is returned as rectangles instead of painted; emote copy text is cleaned
  by the caller; right-to-left detection uses script ranges, not full bidi classes.
