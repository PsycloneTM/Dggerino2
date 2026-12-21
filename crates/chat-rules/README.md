# chat-rules

Highlights, filters (+ filter expression language), ignores, nicknames, hotkeys, commands framework, completion, notification logic.

- **Replaces (C++):** `controllers/{highlights,filters,ignores,nicknames,notifications,moderationactions,completion,hotkeys,commands(framework+Misc),pings,userdata,emotes}/*`, `messages/search/*`
- **Owning WP:** WP-304, WP-305, WP-306
- **Tests to port:** `Filters`, `Highlight*`, `IgnoreController`, `InputCompletion`, `Hotkeys`, `ModerationAction`, `NotificationController`, `Commands`
- **Planned dependencies (plan section 4.2):** chat-model
- **Status:** empty crate from WP-001; nothing implemented yet

This crate has no dependencies yet so that `Cargo.lock` stays valid. Add each one with the WP that
needs it. Core crates must not depend on any UI toolkit (plan section 3.5).
