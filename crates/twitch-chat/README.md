# twitch-chat

Twitch channel, accounts, badges, emotes, users, colours, channel-point rewards, built-in commands, live notifications.

- **Replaces (C++):** `providers/twitch/{TwitchChannel,TwitchAccount*,TwitchBadge*,TwitchEmotes,TwitchUser*,UserColor,ChannelPointReward,TwitchHelpers,TwitchCommon,EmoteValue}`, `controllers/twitch/*`, `controllers/commands/builtin/twitch/*`, `util/Twitch.*`
- **Owning WP:** WP-403, WP-404, WP-409, WP-411
- **Tests to port:** `TwitchChannel`, `TwitchUserColor`, `UtilTwitch`, `Commands` (twitch parts)
- **Planned dependencies (plan section 4.2):** twitch-irc, twitch-helix, twitch-eventsub
- **Status:** empty crate from WP-001; nothing implemented yet

This crate has no dependencies yet so that `Cargo.lock` stays valid. Add each one with the WP that
needs it. Core crates must not depend on any UI toolkit (plan section 3.5).
