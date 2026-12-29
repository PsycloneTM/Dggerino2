# emote-providers

7TV, BTTV, FFZ, pronouns, link resolver, Chatterino badges, colours.

- **Replaces (C++):** `providers/{seventv,bttv,ffz,pronouns,links,chatterino,colors,IvrApi}/*`; `providers/recentmessages` is in `twitch-chat`
- **Owning WP:** WP-407, WP-408
- **Tests to port:** `SeventvEventAPI`, `BttvLiveUpdates` and `LinkInfo` (all ported)
- **Dependencies (plan section 4.2):** chat-net, chat-model, chat-util
- **Status:** emotes, badges, live updates and personal emotes of the three providers work, and paints are read. Tested
  against local servers, not the real ones. So are Chatterino badges, pronouns, subscription age and link info.

| Module | Contents |
|---|---|
| `providers` | `EmoteProviders`: loads, keeps what is the same everywhere, and reports what changes |
| `bttv`, `ffz`, `seventv` | read what each provider answers, and change a channel's emotes |
| `bttv_events`, `seventv::events` | read live updates |
| `seventv::personal`, `seventv::paints` | emotes and name colours that users have everywhere |
| `chatterino` | Chatterino's badges |
| `pronouns`, `ivr` | pronouns of users, and how long they are subscribed |
| `links` | what is behind a link |
| `badges` | badges that don't come from the chat platform |
| `cache` | the last answers, in the same files as the C++ app |

Images are only addresses here; the application makes its image sets of them.

Core crates must not depend on any UI toolkit (plan section 3.5).
