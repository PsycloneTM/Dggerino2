# dgg

Destiny.gg provider: websocket chat, frames, manifests, flairs, stream status, messages, chat server.

> **2026-12-21:** the DGG chat-server integration has been repaired against the supplied C++ reference. The current edits add server-level regression tests, but they have **not** been compiled or run in this environment because the Rust toolchain is unavailable. The earlier workspace validation below predates these edits.

- **Replaces (C++):** `providers/dgg/*` except the CSS engine and painting, `controllers/highlights/types/DggEventHighlight.hpp`
- **Owning WP:** WP-106 (protocol and data), WP-107 (messages and chat server)
- **Tests to port:** `DggAccount`, `DggFrame`, `DggLiveSocket`, `DggManifest`, `DggMentions`, `DggMessage`, `DggStream` (101 tests)
- **Planned dependencies (plan section 4.2):** emote-css, chat-net, chat-model, chat-images
- **Status:** WP-106 protocol/data implementation and its parity tests are present. WP-107 now includes message builders, the channel, a server event loop, outbound chat/whisper/poll commands, startup asset/site-image loading, and the C++-matched event state transitions. Application code must supply a real `DggRenderFactory` and `DggChatHost`; compile/runtime verification of the latest server changes remains outstanding. WP-109 (`dgg-cli`) is still separate work.

## Modules

| File | Replaces (C++) | Contents |
|------|----------------|----------|
| `frame.rs` | `DggFrame` | `parse_frame`, `expand_history` |
| `socket.rs` | `DggWebSocket` | `DggWebSocket` supervisor task: cookie auth, PING/PONG, jittered backoff, immediate user-requested reconnect (including after ban / too many connections), restart lifecycle events; cloneable channel-backend control handle |
| `live.rs` | `DggLiveSocket` | anonymous `wss://live.destiny.gg/` socket, embeds and stream info |
| `stream.rs` | `DggStream` | `/api/info/stream` parsing and folding, uptime |
| `mentions.rs` | `DggMentions` | `/mentions` argument parsing, URL, response |
| `manifest.rs` | `DggManifest` | emote/flair manifests, `flairs.css` badge parser (no regex dependency), emote permissions, nick colour flair |
| `assets.rs` | `DggAssets` | CDN download with fallback hosts, emote lookup and per-context styling via `emote-css`, badges, nick style. Yields image *descriptors* (`EmoteImage`); decoding belongs to `chat-images` (WP-105) |
| `account.rs` | `DggAccount`, `DggAccountManager` | accounts and manager over the existing `/dggAccounts` settings JSON; saving is left to `app-core` (WP-108) |
| `message.rs`, `combo.rs` | event parsers of `DggMessage`, `DggCombo` | chat, whisper, death, site events (`DggSiteEvent`, C++ `DggEvent`), X posts, pins, polls, Vestaboard, moderation/error text, message hash, combo rules |
| `links.rs`, `site_images.rs` | parts of `DggMessage` | hash links, platform/Streamlink URLs, markdown links, site image learning (`SiteImages`) and linked stylesheet discovery |
| `user.rs`, `site.rs`, `flairs.rs`, `time.rs` | parts of `DggMessage`, `DggFlairs` | `DggUser`, site URLs (`CHATTERINO_DGG_SITE`/`_LOGS`), tier flairs, date helpers (no date-time dependency) |

## Chat server integration

`chat_server.rs` owns the DGG and live sockets, the channel, the loaded emote/flair assets, learned site images, and typed message/event dispatch. It waits for both manifest and site-image initialization before replaying any frames, preserving arrival order and retaining the earliest frames if the bounded queue fills. It implements combo replacement, moderation/death disabling, Spotlight replacement, pin/poll banner state, presence updates, and the `/embed`, `/postembed`, whisper, poll-vote, `/die`, and `/quit` actions. The channel backend uses a weak server reference to avoid a server → channel → backend → server ownership cycle.

The application supplies `DggRenderFactory` for concrete emote, badge and line-image objects, and `DggChatHost` for local time, nickname/highlight handling, URL opening and application quit. The renderer must be a real implementation; there is no panic-based placeholder. The server can be constructed and tested headlessly with test adapters.

## Current verification limits

The previous Rust 1.100.1 workspace validation recorded below predates the 2026-12-21 chat-server edits. New server and socket regression tests were added for ordered startup-frame replay, pin/poll behavior, moderation, death, Spotlight, user deltas, permanent-error reconnect links and explicit socket reconnect requests. They must be run on the pinned toolchain before treating this repair as build-verified.


## Regression coverage added

`tests/parity.rs` adds 23 cases covering frame parsing/history expansion, account construction and account-manager persistence, account settings shape and secret redaction, live embeds, mentions command parsing and API responses, stream folding/uptime, emote and flair manifests, CSS badge parsing, emote permissions, user fields and date formatting. Unit tests in `socket.rs` cover auth-cookie host restrictions and supervisor reconnect requests; `time.rs` covers strict ISO timestamps. The suite is based on corresponding C++ behaviors. The latest server tests are added but are not yet run.
