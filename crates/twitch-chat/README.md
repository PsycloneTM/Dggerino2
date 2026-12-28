# twitch-chat

Twitch channel, accounts, badges, emotes, users, colours, channel-point rewards, built-in commands, live notifications.

- **Replaces (C++):** `providers/twitch/{TwitchChannel,TwitchAccount*,TwitchBadge*,TwitchEmotes,TwitchUser*,UserColor,ChannelPointReward,TwitchHelpers,TwitchCommon,EmoteValue}`, `controllers/twitch/*`, `controllers/commands/builtin/twitch/*`, `util/Twitch.*`, `providers/twitch/{PubSub*,pubsubmessages/*}`
- **Owning WP:** WP-403, WP-404, WP-406, WP-409, WP-411
- **Tests to port:** `TwitchChannel`, `TwitchUserColor`, `UtilTwitch`, `TwitchPubSubClient`, `Commands` (twitch parts); all ported
- **Dependencies (plan section 4.2):** twitch-irc, twitch-helix, twitch-eventsub, emote-providers, chat-model, chat-net, chat-rules, chat-util
- **Status:** channels work without the application: joining, messages with highlights, ignores, replies, cheermotes,
  rewards and shared chat, events, timeouts and notices, whispers, sending, message history, live status, pins, clips,
  commands and accounts. All 120 snapshots of `IrcMessageHandler` match. Tested against local servers, not Twitch. The application does
  not use this crate yet.

| Module | Contents |
|---|---|
| `server` | the connection to Twitch, the open channels, sending, and everything that is asked of Twitch |
| `server::commands` | the built-in commands |
| `channel` | what is known about a channel, and its messages |
| `host` | what the server needs from the application |
| `accounts` | accounts, login info and permissions |
| `blocks` | the users that the user blocked |
| `emotes` | Twitch's emotes, and those that the user can send |
| `badges` | Twitch's badges, of all channels or of one |
| `users` | names and pictures of users by ID |
| `handler` | reads the lines of a channel, live or from its history, into a `MessageSink` |
| `message_builder` | Twitch chat line to message; the application gives images, emotes and badges through `TwitchMessageHost` |
| `ignores` | ignored phrases that replace text, keeping emotes in place |
| `replies` | what a message replies to, and the reply threads of a channel |
| `cheermotes` | words such as `Cheer100` that spend bits |
| `rewards` | reads the channel point rewards that Twitch reports |
| `user_notice` | subscriptions, raids, announcements and other events |
| `pubsub` | channel point rewards and pins, as Twitch reports them |
| `history` | messages from before the channel was joined |
| `names` | names of users, channels and colours as people type them |
| `channel_messages` | live status, joins, emote updates, pins and clips |
| `eventsub_messages` | what moderators and AutoMod do |
| `system_messages` | timeouts, cleared chats, deleted messages and notices |
| `images` | addresses of images, which the application makes image sets from |
| `user_color` | the colour of users who chose none |

Core crates must not depend on any UI toolkit (plan section 3.5).
