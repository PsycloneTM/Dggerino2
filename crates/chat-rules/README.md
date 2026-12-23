# chat-rules

Highlights, filters (+ filter expression language), ignores, nicknames, hotkeys, commands framework, completion, notification logic.

- **Replaces (C++):** `controllers/{highlights,filters,ignores,nicknames,notifications,moderationactions,completion,hotkeys,commands(framework+Misc),pings,userdata,emotes}/*`, `messages/search/*`
- **Owning WP:** WP-304, WP-305, WP-306
- **Tests to port:** `Filters`, `Highlight*`, `IgnoreController`, `InputCompletion`, `Hotkeys`, `ModerationAction`, `NotificationController`, `Commands`
- **Planned dependencies (plan section 4.2):** chat-model
- **Status:** ignored phrases and nicknames (WP-304, compiles). The chat shows nicknames and
  highlights messages (the user's name, phrases, senders, whispers, own messages and destiny.gg
  events), with a sound and window alert (`highlights`,
  `app-ui`; not compiled). Ignored phrases wait for Twitch (WP-404): the C++ does not apply them
  to destiny.gg chat. Highlights use the built-in sounds and
  muted channels of WP-306; its notification logic is not called yet.

Core crates must not depend on any UI toolkit (plan section 3.5).
