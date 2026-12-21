# twitch-eventsub

Twitch EventSub websocket: serde payload structs (27 types), session and subscription management.

- **Replaces (C++):** `lib/twitch-eventsub-ws/**`, `providers/twitch/eventsub/*`
- **Owning WP:** WP-405
- **Tests to port:** `EventSubMessages` (+82 snapshots)
- **Planned dependencies (plan section 4.2):** chat-net, chat-model
- **Status:** empty crate from WP-001; nothing implemented yet

This crate has no dependencies yet so that `Cargo.lock` stays valid. Add each one with the WP that
needs it. Core crates must not depend on any UI toolkit (plan section 3.5).
