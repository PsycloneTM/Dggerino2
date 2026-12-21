# chat-layout

Message layout engine behind a `TextMeasurer` trait (f64 geometry, no toolkit types).

- **Replaces (C++):** `messages/layouts/*`, `common/LastMessageLineStyle`
- **Owning WP:** WP-201
- **Tests to port:** `MessageLayout`, `MessageLayoutContainer`
- **Planned dependencies (plan section 4.2):** chat-model, chat-images
- **Status:** empty crate from WP-001; nothing implemented yet

This crate has no dependencies yet so that `Cargo.lock` stays valid. Add each one with the WP that
needs it. Core crates must not depend on any UI toolkit (plan section 3.5).
