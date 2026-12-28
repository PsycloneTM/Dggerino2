# twitch-irc

Twitch IRC client (replaces libcommuni), tag parsing, read-connection pool, `IrcMessageHandler`.

- **Replaces (C++):** `providers/twitch/{IrcMessageHandler,TwitchIrc,TwitchIrcServer,TwitchReadConnectionPool}`, `providers/irc/*`
- **Owning WP:** WP-401
- **Tests to port:** `IrcMessageHandler` (+120 snapshots), `TwitchIrc`
- **Planned dependencies (plan section 4.2):** chat-net, chat-model
- **Status:** in progress. Done: the line parser, the badge, emote and GIF tags, and the connection
  with login, pings and reconnect. Left: the read-connection pool, and `IrcMessageHandler` with its
  snapshots. Nothing uses the crate yet.

Core crates must not depend on any UI toolkit (plan section 3.5).

## Modules

| File | Replaces (C++) | Contents |
|------|----------------|----------|
| `message.rs` | libcommuni `IrcMessage`, `IrcPrivateMessage`, `TagsRef` | `IrcMessage::parse`, raw tags, sender, `/me` text |
| `tags.rs` | `TwitchIrc` | `badge-info`, `badges`, `emotes` and `gifs` tags |
| `connection.rs` | `IrcConnection2`, `TwitchIrcServer::initializeConnection`, libcommuni `IrcConnection` | `IrcConnection`: a task that logs in, answers and sends pings, and reconnects after 1, 2, 4, 8 and then 16 s |
| `badge.rs` | `TwitchBadge` | badge name, version and slot |

## Differences from C++

- An emote occurrence holds the emote's ID and name, not a loaded emote. Looking the emote up, and
  skipping one that can't be loaded, belongs to the code that builds the message (WP-404).
- If a tag is sent twice, the last value counts, as IRCv3 says. This was not compared with libcommuni.
- The connection reconnects by itself. In C++ each owner had to ask for it, and all of them did.
- Connecting and logging in together may take 30 s. C++ sets no such limit itself.
- Closing cancels a scheduled reconnect. In C++ its timer still opened the connection again.
- Line breaks in a sent line become spaces.

## Tests

`tests/connection.rs` runs the connection against a local server without TLS. TLS is tested in
`chat-net` (`stream.rs`). It has not been run against Twitch.

`tests/twitch_irc.rs` ports the 3 tests of `tests/src/TwitchIrc.cpp` and checks that all 120
`IrcMessageHandler` snapshot inputs parse. It does not compare the snapshot outputs yet.
