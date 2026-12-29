# kick

Kick provider: API, websocket, accounts, channel, emotes, badges, predictions, moderation commands.

- **Replaces (C++):** `providers/kick/**`, `controllers/commands/builtin/kick/*`
- **Owning WP:** WP-501
- **Tests to port:** none exist in C++: write new tests from recorded payloads
- **Planned dependencies (plan section 4.2):** chat-net, chat-model
- **Status:** a split can show a Kick channel's chat, read only: messages, replies, emotes, badges, bans,
  deleted messages and the stream in its header. Accounts, sending, moderation commands, predictions and the
  channel's emote list are not written.

Core crates must not depend on any UI toolkit (plan section 3.5).
