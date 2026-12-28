# twitch-irc

Twitch IRC client (replaces libcommuni), tag parsing, read-connection pool, `IrcMessageHandler`.

- **Replaces (C++):** `providers/twitch/{IrcMessageHandler,TwitchIrc,TwitchIrcServer,TwitchReadConnectionPool}`, `providers/irc/*`
- **Owning WP:** WP-401
- **Tests to port:** `IrcMessageHandler` (+120 snapshots), `TwitchIrc`
- **Planned dependencies (plan section 4.2):** chat-net, chat-model
- **Status:** in progress. Done: the line parser and the badge, emote and GIF tags. Left: the
  connection and reconnect, the read-connection pool, and `IrcMessageHandler` with its snapshots.

Core crates must not depend on any UI toolkit (plan section 3.5).

## Modules

| File | Replaces (C++) | Contents |
|------|----------------|----------|
| `message.rs` | libcommuni `IrcMessage`, `IrcPrivateMessage`, `TagsRef` | `IrcMessage::parse`, raw tags, sender, `/me` text |
| `tags.rs` | `TwitchIrc` | `badge-info`, `badges`, `emotes` and `gifs` tags |
| `badge.rs` | `TwitchBadge` | badge name, version and slot |

## Differences from C++

- An emote occurrence holds the emote's ID and name, not a loaded emote. Looking the emote up, and
  skipping one that can't be loaded, belongs to the code that builds the message (WP-404).
- If a tag is sent twice, the last value counts, as IRCv3 says. This was not compared with libcommuni.

## Tests

`tests/twitch_irc.rs` ports the 3 tests of `tests/src/TwitchIrc.cpp` and checks that all 120
`IrcMessageHandler` snapshot inputs parse. It does not compare the snapshot outputs yet.
