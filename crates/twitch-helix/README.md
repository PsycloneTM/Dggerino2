# twitch-helix

Typed Twitch Helix REST client (about 78 methods), rate limiting, error mapping.

- **Replaces (C++):** `providers/twitch/api/*`
- **Owning WP:** WP-402
- **Tests to port:** `Helix`
- **Planned dependencies (plan section 4.2):** chat-net, chat-model
- **Status:** empty crate from WP-001; nothing implemented yet

This crate has no dependencies yet so that `Cargo.lock` stays valid. Add each one with the WP that
needs it. Core crates must not depend on any UI toolkit (plan section 3.5).
