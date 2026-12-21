# app

The application binary.

- **Replaces (C++):** `src/main.cpp` wiring (the logic lives in `app-core`)
- **Owning WP:** WP-108 (entry point), WP-507 (packaging)
- **Tests to port:** -
- **Planned dependencies (plan section 4.2):** app-ui, app-core, twitch-chat, kick, dgg, emote-providers, chat-rules, platform
- **Status:** empty crate from WP-001; nothing implemented yet

This crate has no dependencies yet so that `Cargo.lock` stays valid. Add each one with the WP that
needs it. Core crates must not depend on any UI toolkit (plan section 3.5).
