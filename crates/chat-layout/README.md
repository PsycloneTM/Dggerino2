# chat-layout

Message layout engine behind a `TextMeasurer` trait (f64 geometry, no toolkit types).

- **Replaces (C++):** `messages/layouts/*`, `common/LastMessageLineStyle`
- **Owning WP:** WP-201
- **Tests to port:** `MessageLayout`, `MessageLayoutContainer`
- **Status:** steps 1 to 3 of 4 written, not yet compiled: `TextMeasurer`, layout elements and the
  container (wrapping, collapse, right-to-left, hit testing, copy, selection rectangles).
- **Next:** 4. port the C++ layout tests. The pixel buffer and overlays belong to `app-ui`.
- **Differences:** selection is returned as rectangles instead of painted; emote copy text is cleaned
  by the caller; right-to-left detection uses script ranges, not full bidi classes.
