# twitch-irc

Twitch IRC client (replaces libcommuni), tag parsing, read-connection pool, `IrcMessageHandler`.

- **Replaces (C++):** `providers/twitch/{IrcMessageHandler,TwitchIrc,TwitchIrcServer,TwitchReadConnectionPool}`, `providers/irc/*`
- **Owning WP:** WP-401
- **Tests to port:** `IrcMessageHandler` (+120 snapshots), `TwitchIrc`
- **Planned dependencies (plan section 4.2):** chat-net, chat-model
- **Status:** empty crate from WP-001; nothing implemented yet

This crate has no dependencies yet so that `Cargo.lock` stays valid. Add each one with the WP that
needs it. Core crates must not depend on any UI toolkit (plan section 3.5).
