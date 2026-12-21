# emote-providers

7TV, BTTV, FFZ, pronouns, recent-messages, link resolver, Chatterino badges, colours.

- **Replaces (C++):** `providers/{seventv,bttv,ffz,pronouns,recentmessages,links,chatterino,colors,IvrApi}/*`
- **Owning WP:** WP-407, WP-408
- **Tests to port:** `SeventvEventAPI`, `BttvLiveUpdates`, `LinkInfo`
- **Planned dependencies (plan section 4.2):** chat-net, chat-model, chat-images
- **Status:** empty crate from WP-001; nothing implemented yet

This crate has no dependencies yet so that `Cargo.lock` stays valid. Add each one with the WP that
needs it. Core crates must not depend on any UI toolkit (plan section 3.5).
