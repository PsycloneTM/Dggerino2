# twitch-eventsub

Twitch EventSub: what moderators and AutoMod do in a channel.

- **Replaces (C++):** `lib/twitch-eventsub-ws/**`, `providers/twitch/eventsub/*`
- **Owning WP:** WP-405
- **Status:** the 7 kinds of events that the application subscribes to, and the connections with their subscriptions,
  keepalives and reconnects. Tested against a local server, not Twitch.

| Module | What it does |
| --- | --- |
| `events` | reads events |
| `controller` | connections and subscriptions |

The chat lines are built in `twitch-chat` (`eventsub_messages`), whose tests compare them with the 82 snapshots of
`EventSubMessages`. The other 20 payloads of the C++ library are left out, since the application never asked for them.
