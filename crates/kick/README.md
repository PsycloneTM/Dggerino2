# kick

Kick provider: API, websocket, accounts, channel, emotes, badges, predictions, moderation commands.

- **Replaces (C++):** `providers/kick/**`, `controllers/commands/builtin/kick/*`
- **Owning WP:** WP-501
- **Tests to port:** none exist in C++: write new tests from recorded payloads
- **Planned dependencies (plan section 4.2):** chat-net, chat-model
- **Status:** the channel lookup, the chat socket's frames and the chat and ban lines are written and
  tested on recorded frames. Nothing connects yet and the app does not use this crate.

Core crates must not depend on any UI toolkit (plan section 3.5).
