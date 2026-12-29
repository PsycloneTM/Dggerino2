# kick

Kick provider: API, websocket, accounts, channel, emotes, badges, predictions, moderation commands.

- **Replaces (C++):** `providers/kick/**`, `controllers/commands/builtin/kick/*`
- **Owning WP:** WP-501
- **Tests to port:** none exist in C++: write new tests from recorded payloads
- **Planned dependencies (plan section 4.2):** chat-net, chat-model
- **Status:** a split can show a Kick channel's chat: messages, replies, emotes, badges, bans, deleted messages,
  subscriptions, gifts, rewards, hosts, pins, chat modes, predictions and the stream in its header. With an
  account it can send messages and run `/ban`, `/timeout`, `/unban` and `/delete`. Signing in, sending and
  moderating are tested against a stand-in server, not yet against Kick itself. Answering a message, the
  messages from before joining, the wait in slow mode, the Kick user card, 7TV emotes and the connection
  preference are not written.

Core crates must not depend on any UI toolkit (plan section 3.5).
