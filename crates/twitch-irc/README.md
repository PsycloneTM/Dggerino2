# twitch-irc

Twitch IRC client (replaces libcommuni), tag parsing, read-connection pool, `IrcMessageHandler`.

- **Replaces (C++):** `providers/twitch/{IrcMessageHandler,TwitchIrc,TwitchIrcServer,TwitchReadConnectionPool}`, `providers/irc/*`
- **Owning WP:** WP-401
- **Tests to port:** `IrcMessageHandler` (+120 snapshots), `TwitchIrc`
- **Planned dependencies (plan section 4.2):** chat-net, chat-model
- **Status:** in progress. Done: the line parser, the badge, emote and GIF tags, the connection with
  login, pings and reconnect, and the read-connection pool. Left: reading the
  `twitchReadConnectionMode` setting, and `IrcMessageHandler` with its snapshots. Nothing uses the
  crate yet.

Core crates must not depend on any UI toolkit (plan section 3.5).

## Modules

| File | Replaces (C++) | Contents |
|------|----------------|----------|
| `message.rs` | libcommuni `IrcMessage`, `IrcPrivateMessage`, `TagsRef` | `IrcMessage::parse`, raw tags, sender, `/me` text |
| `tags.rs` | `TwitchIrc` | `badge-info`, `badges`, `emotes` and `gifs` tags |
| `connection.rs` | `IrcConnection2`, `TwitchIrcServer::initializeConnection`, libcommuni `IrcConnection` | `IrcConnection`: a task that logs in, answers and sends pings, and reconnects after 1, 2, 4, 8 and then 16 s |
| `pool.rs` | `TwitchReadConnectionPool` | `ReadConnectionPool`: joins channels, on one connection with a join limit or on several anonymous ones |
| `badge.rs` | `TwitchBadge` | the slot of a badge; `chat-model` has the type |

## Differences from C++

- An emote occurrence holds the emote's ID and name, not a loaded emote. Looking the emote up, and
  skipping one that can't be loaded, belongs to the code that builds the message (WP-404).
- If a tag is sent twice, the last value counts, as IRCv3 says. This was not compared with libcommuni.
- The connection reconnects by itself. In C++ each owner had to ask for it, and all of them did.
- Connecting and logging in together may take 30 s. C++ sets no such limit itself.
- Closing cancels a scheduled reconnect. In C++ its timer still opened the connection again.
- The pool knows channels by name and reports what happened to them (`PoolEvent::Channels`). Showing
  "connected" and similar messages belongs to the channels (WP-404).
- A channel that still waits for its join when the connection comes back is not queued twice.
- After the pool is closed, a new channel doesn't open a connection. In C++ it could.
- Line breaks in a sent line become spaces.

## Tests

`tests/connection.rs` and `tests/pool.rs` run against a local server without TLS. TLS is tested in
`chat-net` (`stream.rs`). Neither has been run against Twitch.

`tests/twitch_irc.rs` ports the 3 tests of `tests/src/TwitchIrc.cpp` and checks that all 120
`IrcMessageHandler` snapshot inputs parse. It does not compare the snapshot outputs yet.
