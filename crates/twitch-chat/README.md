# twitch-chat

Twitch channel, accounts, badges, emotes, users, colours, channel-point rewards, built-in commands, live notifications.

- **Replaces (C++):** `providers/twitch/{TwitchChannel,TwitchAccount*,TwitchBadge*,TwitchEmotes,TwitchUser*,UserColor,ChannelPointReward,TwitchHelpers,TwitchCommon,EmoteValue}`, `controllers/twitch/*`, `controllers/commands/builtin/twitch/*`, `util/Twitch.*`
- **Owning WP:** WP-403, WP-404, WP-409, WP-411
- **Tests to port:** `TwitchChannel`, `TwitchUserColor`, `UtilTwitch`, `Commands` (twitch parts)
- **Planned dependencies (plan section 4.2):** twitch-irc, twitch-helix, twitch-eventsub
- **Status:** chat messages (`PRIVMSG`) are built, with highlights and ignores, and match 52 of the 79 `PRIVMSG`
  snapshots of `IrcMessageHandler`. The test lists what the other 27 wait for: replies, cheermotes, channel point rewards and shared chat. The application does not
  use this crate yet.

| Module | Contents |
|---|---|
| `message_builder` | Twitch chat line to message; the application gives images, emotes and badges through `TwitchMessageHost` |
| `ignores` | ignored phrases that replace text, keeping emotes in place |
| `user_color` | the colour of users who chose none |

Core crates must not depend on any UI toolkit (plan section 3.5).
