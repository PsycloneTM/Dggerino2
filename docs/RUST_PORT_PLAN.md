# Dggerino → Rust: Full Port Plan

> **Audience:** autonomous coding agents (and humans) executing the port.
> **Status of this document:** living. Update the status columns and the ADR table as work lands.
> **Coverage & parity:** every source file, setting, command, hotkey action, DGG event and test case has an owner in **§13 and Appendices A–G**; the checker in Appendix G keeps that true.
> **Source snapshot:** `Dggerino-dgg` (Chatterino DGG, a fork of Chatterino 7 / Chatterino 2), archive dated 2026-12-14.
> **Last reviewed:** 2026-12-24, against the Rust tree and the C++ archive: by reading the code, then by building and testing the same code. Findings are in §7.1.

---

## Contents

- [0. TL;DR for agents](#0-tldr-for-agents) · [1. Mission and scope](#1-mission-and-scope) · [2. Source snapshot facts](#2-source-snapshot-facts)
- [3. Ground rules](#3-ground-rules-for-agents) · [4. Target architecture](#4-target-architecture) · [5. Technology decisions](#5-technology-decisions) (incl. [5.1 UI toolkit](#51-ui-toolkit-decision-and-research-dec-2026--adr-001--adr-002--adr-013))
- [6. Porting conventions](#6-porting-conventions) · [7. Roadmap and work packages](#7-roadmap-and-work-packages) · [8. Testing](#8-testing-and-parity-verification) · [9. Definition of Done](#9-definition-of-done-per-wp)
- [10. Risks](#10-risks-and-mitigations) · [11. Open decisions](#11-open-decisions-and-assumptions) · [12. Reference](#12-reference)
- [13. Coverage map and parity inventory](#13-coverage-map-and-parity-inventory-nothing-missed) · Appendices: [A files](#appendix-a--file-ownership-rules-complete) · [B settings](#appendix-b--settings-inventory-249) · [C commands](#appendix-c--built-in-command-inventory-96-registrations) · [D hotkeys](#appendix-d--hotkey-action-inventory-76) · [E DGG](#appendix-e--dgg-protocol-inventory-wp-106--wp-107) · [F tests](#appendix-f--test-inventory-549-cases-and-where-each-is-ported) · [G checker](#appendix-g--coverage-checker)

**Decisions at a glance:** scope = everything, Lua plugins last (M7) · order = DGG → Twitch → Kick/long tail · UI and text = GPUI 0.3.0 (ADR-014, supersedes 001/002), **no hybrid** (ADR-013) · licence = MIT (ADR-010) · WP-004 signed off 2026-12-21 · M0 still has WP-003 open · other open decisions: Twitch PubSub (ADR-007, kept for now), credential storage (ADR-008), `chatterino-embed` (ADR-009, assumed dropped).

---

## 0. TL;DR for agents

1. **Goal:** replace the C++/Qt 6 application with a Rust application, with **full feature parity and pixel parity** (§8.5). The Lua plugin system comes last, after everything else (WP-701).
2. **The C++ code is the specification.** When unsure what something should do, read the C++ and its tests. Do not invent behaviour.
3. **Work in vertical slices called Work Packages (WPs)** from §7. Pick a WP whose dependencies are `DONE`, set it to `IN PROGRESS`, finish it, set it to `DONE`.
4. **Port tests with the code.** A WP is not done until the C++ tests that cover its code have Rust equivalents that pass (§8, §9).
5. **Stay inside your crate.** Cross-crate API changes need the process in §3.5.
6. **Decisions marked `OPEN` in §5 and §11 are not yours to make.** Work around them behind a trait, or stop and report.
7. **Core crates must not depend on any UI toolkit.** Only `app-ui` may.
8. **Find your scope in §13.** Appendix A lists which files your WP owns; Appendices B–F list the settings, commands, hotkeys, DGG events and tests it must cover. Run the Appendix G checker before opening a PR that touches those tables.

---

## 1. Mission and scope

### 1.1 In scope (everything in the C++ tree except §1.2)

| Area | Notes |
|---|---|
| Destiny.gg (DGG) chat | Native provider: websocket chat, history, reconnect, live stream status, emotes (incl. animated, CSS-effect, combos), flairs, nick colours, rainbow nicks, pinned messages, polls, site events, mutes/bans, user card, viewer list, whispers, login by login key, `/mentions`. |
| Twitch | IRC, Helix API, EventSub, accounts/OAuth, badges, emotes, moderation, commands, channel points, predictions/polls, whispers, live notifications, followed channels. (PubSub: see ADR-007.) |
| Kick | Chat, accounts, emotes, badges, live updates, predictions, moderation commands. |
| 7TV, BTTV, FFZ | Emotes, badges, paints, personal emotes, live-update sockets. |
| Other providers/services | Pronouns, recent-messages, link resolver, Chatterino badges, image uploader, emoji. |
| Controllers | Accounts, commands, highlights, filters (+ filter expression language), ignores, nicknames, hotkeys, notifications, sound, logging, user data, moderation actions, completion, spellcheck. |
| Rendering | Message layout engine, virtualised message list (`ChannelView`), animated images, selection, hit-testing, scrollbar. |
| App shell | Windows, tabs (notebook), splits, split container, dialogs, settings pages, themes, fonts, popups, overlay/attached windows. |
| Platform | Single-instance/IPC, native messaging (browser extension), crash handler, updater, toasts/notifications, clipboard, stream-link launching, incognito browser, XDG integration, macOS/Windows helpers. |
| Build/release | Packaging for Windows, macOS, Linux (AppImage, deb, Flatpak, installer, DMG), CI. |
| Lua plugins | Running existing Lua plugins, as the C++ does. Last on the roadmap, after everything else (owner, 2026-12-28; WP-701). |

### 1.2 Out of scope

| Item | Why |
|---|---|
| `tools/chatterino-embed` | *Assumption, not confirmed.* A ~470-line Qt library for embedding a split in other Qt apps. See ADR-009. |
| Upstream Chatterino merges | After cutover the C++ tree is retired; upstream fixes must be re-implemented by hand. |

> **Do not build plugin hooks before WP-701.** Until then, port only the non-plugin path of each `#ifdef CHATTERINO_HAVE_PLUGINS` branch (~80 sites in ~73 files), and keep the command registry and message-construction pipeline as plain traits, which leaves room for it.

### 1.3 Non-goals

- Identical glyph antialiasing and hinting between the Qt and GPUI text renderers. Everything else is covered by pixel parity (§8.5).
- Refactoring behaviour "while we're here". Port first; improve later via a recorded deviation (§3.4).

---

## 2. Source snapshot facts

Measured on the archive. Line counts are `.cpp`/`.hpp`/`.mm` only; numbers are approximate.

| Directory | Files | Lines | Maps mostly to |
|---|---|---|---|
| `src/widgets/` | 270 | 56.3k | `app-ui` |
| `src/providers/` | 208 | 55.3k | `dgg`, `emote-css`, `twitch-*`, `kick`, `emote-providers` |
| `src/controllers/` | 286 | 33.5k | `chat-rules`, `app-core`, `platform` (minus ~8.5k plugins) |
| `src/messages/` | 56 | 16.6k | `chat-model`, `chat-images`, `chat-layout` |
| `src/util/` | 103 | 9.5k | `chat-util`, `platform` (much of it is Qt-only and disappears) |
| `src/singletons/` | 32 | 8.9k | `app-core`, `platform`, `app-ui` |
| `src/common/` | 63 | 8.4k | `chat-model`, `chat-net`, `app-core` |
| `lib/twitch-eventsub-ws/` | — | ~11k (mostly generated) | `twitch-eventsub` (serde structs; generator disappears) |
| `tests/` | 91 | 23.3k | ported alongside each WP (549 `TEST*` cases) |

Specifics worth knowing:

- `src/providers/dgg/` is 18.9k lines. ~8.2k of that is `DggEmoteCss.cpp` (5.0k) + `DggCssAnimation.cpp` (3.2k): an engine that evaluates DGG's `emotes.css` and "bakes" CSS animations into image frames. `DggCssAnimation.*` has **zero Qt dependency**.
- `src/providers/twitch/` is 20.9k lines; `Helix.hpp` declares ~78 API methods; `lib/twitch-eventsub-ws` has 27 payload types.
- `src/widgets/helper/ChannelView.cpp` (4.1k lines) is **custom painted with `QPainter`**, not stock Qt widgets. `src/messages/layouts/*` uses `QPainter`, `QRectF`, `QColor`, `QPixmap` heavily.
- Settings: ~242 settings declared in `src/singletons/Settings.hpp` (pajlada settings, JSON-backed).
- Threads: ~52 files touch `QThread`/`std::thread`/`QtConcurrent`/post-to-thread; many DGG comments say "GUI thread only".
- Boost.Beast/Asio is used for websockets (`src/common/websockets/**`), EventSub, miniaudio sound backend, the local HTTP server.
- Third-party libs (vcpkg/conan): Boost, libavif/dav1d, hunspell, OpenSSL, Qt (base, imageformats/webp, svg), plus `lib/` submodules (libcommuni, rapidjson, pajlada settings/signals/serialize, magic_enum, miniaudio, WinToast, certify, expected-lite, lrucache, semver, kimageformats, date, fmt). **The `lib/` submodule directories are empty in the archive** — only their names and `.gitmodules` URLs are known.

---

## 3. Ground rules for agents

### 3.1 Source of truth
- C++ behaviour + C++ tests = spec. Cite the C++ source path in a doc comment on every non-trivial Rust item you port (`/// Ported from src/providers/dgg/DggFrame.cpp`).
- If C++ behaviour looks like a bug, **port it faithfully** and record it in `docs/rust-port/DEVIATIONS.md` as "suspected C++ bug" with a failing/passing test that pins the current behaviour. Do not silently fix.
- Comments in the C++ often encode hard-won knowledge (e.g. DGG login keys are never logged; `strtod` is locale-dependent). Read them and carry the intent over.

### 3.2 Scope discipline
- One WP per branch/PR. Keep PRs reviewable (aim < ~1,500 changed lines excluding fixtures/generated code).
- Do not edit the C++ tree except to add fixture-export hooks approved under WP-003, or security/DGG-protocol-breakage fixes under the freeze policy (WP-006).
- No new features, no UI redesigns, no dependency swaps beyond §5.

### 3.3 Code quality bar
- Stable Rust, edition 2024 (see ADR-011). `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace` must pass.
- `unsafe_code = "deny"` for the workspace. A crate may `allow` it locally where the block is justified in a `// SAFETY:` comment and listed in the crate README (today: `app-ui/src/topmost.rs`).
- **Never panic on data from the network, disk, or users.** No `unwrap()`/`expect()` outside tests and provably-infallible static data. Malformed frames/JSON produce typed errors and are logged, not crashes.
- Public items are documented. Each crate has a README stating what it owns and which C++ paths it replaces.
- Secrets (DGG login key, OAuth tokens): wrap in a redacting type (e.g. `secrecy::SecretString`), never log, never include in `Debug` output.
- Use `tracing` for logging; no `println!` outside the CLI binary.

### 3.4 Deviations
Any intentional difference from C++ behaviour goes in `docs/rust-port/DEVIATIONS.md` with: C++ path, what differs, why, and the test that locks it.

### 3.5 Cross-crate API changes
1. Crate APIs are owned by the WP that created the crate until it is `DONE`, then by the crate README's listed owner (a human or a lead agent).
2. If you need a change in a crate you don't own: add a minimal, backwards-compatible extension if trivial; otherwise open an issue/PR titled `API: <crate>: <change>` describing the need and **stop**, working against a trait/stub in your own crate meanwhile.
3. Never put a UI-toolkit type in a core-crate public API.

### 3.6 When blocked
Write the blocker into the WP's notes, mark the WP `BLOCKED`, and move to another WP. Do not guess around `OPEN` decisions.

---

## 4. Target architecture

### 4.1 Workspace layout (ADR-006)

```
<repository root>/            # Cargo workspace; the C++ tree is a separate reference checkout
  Cargo.toml
  crates/                     # Reusable library crates; one package per directory
    chat-util/                 # small pure helpers
    chat-net/                  # HTTP + websocket + live-update plumbing
    chat-model/                # Message, Channel, elements, flags, emotes (data only)
    chat-images/               # image decode, animation clock, sprite sheets
    chat-layout/               # message layout engine behind a TextMeasurer trait
    emote-css/                 # DGG emotes.css engine + animation baking
    dgg/                       # Destiny.gg provider
    twitch-irc/  twitch-helix/  twitch-eventsub/  twitch-chat/
    kick/
    emote-providers/           # 7TV, BTTV, FFZ, pronouns, recent-messages, link resolver, badges
    chat-rules/                # highlights, filters(+lang), ignores, nicknames, hotkeys, commands, completion, notifications logic
    app-core/                  # settings, paths, accounts, app context, window descriptors, logging
    platform/                  # sound, toasts, clipboard, IPC, native messaging, updater, crash, spellcheck, uploader, OS glue
    app-ui/                    # the only crate that depends on the UI toolkit
  apps/                        # executable workspace members; binaries compose library crates
    app/                       # desktop application binary
    dgg-cli/                   # headless DGG client (M1 deliverable, kept for diagnostics)
  tools/                       # migration and fixture-generation utilities
  fixtures/                    # golden fixtures extracted from the C++ tests/snapshots (WP-003)
  docs/rust-port/              # PARITY.md, DEVIATIONS.md, ADRs/
```

### 4.2 Dependency direction (no cycles)

Current path dependencies, read from each `Cargo.toml` (dev-dependencies excluded):

| Crate | Depends on |
|---|---|
| `chat-util`, `emote-css` | nothing in the workspace |
| `chat-model`, `chat-net`, `platform` | `chat-util` |
| `chat-layout`, `chat-rules` | `chat-model`, `chat-util` |
| `chat-images` | `chat-model`, `chat-util`, `emote-css` |
| `dgg` | `chat-model`, `chat-net`, `chat-util`, `emote-css` |
| `app-core` | `chat-layout`, `chat-model`, `chat-rules`, `chat-util`, `dgg` |
| `app-ui` | `app-core`, `chat-images`, `chat-layout`, `chat-model`, `chat-net`, `chat-rules`, `chat-util`, `dgg`, `platform` |
| `dgg-cli` | `chat-model`, `chat-net`, `dgg` |
| `emote-providers` | `chat-net`, `chat-model`, `chat-util` |
| `kick` | `chat-net` (placeholder) |

`dgg` does not depend on `chat-images`: the application supplies images through factory traits. Every crate except `app-ui` must build and test with **no GUI**. `chat-layout` knows only the `TextMeasurer` trait; its GPUI implementation lives in `app-ui`.

### 4.3 Crate ownership map (C++ → Rust)

| Crate | Replaces (C++ paths under `src/` unless noted) | Tests to port (`tests/src/`) |
|---|---|---|
| `chat-util` | `util/{FormatTime,FuzzyConvert,ExponentialBackoff,RatelimitBucket,Helpers,IrcHelpers,Twitch,CancellationToken,OnceFlag,TabHistory,BadgeRegistry,MultiChannel}`, `common/{LinkParser,Aliases,FlagsEnum}`, `messages/{AsciiArt}` | `FormatTime, ExponentialBackoff, RatelimitBucket, Helpers, IrcHelpers, UtilTwitch, UtilSerializeList, LinkParser, AsciiArt, CancellationToken, OnceFlag, FlagsEnum, TabHistory, Aliases, FunctionRef` |
| `chat-net` | `common/network/*`, `common/websockets/**`, `providers/liveupdates/*`, `util/HttpServer`, retry/backoff glue | `NetworkCommon, NetworkRequest, NetworkResult, WebSocketPool, BalancedResolverResults, BasicPubSub` |
| `chat-model` | `messages/{Message,MessageElement,MessageFlag,MessageColor,MessageParseArgs,MessageSink,MessageThread,MessageSimilarity,Emote,Link,Selection,LimitedQueue}`, `common/{Channel,ChannelChatters,ChatterSet,SignalVector}`, `util/VectorMessageSink` | `ChannelChatters, ChatterSet, ChannelHelpers, LimitedQueue, MessageSimilarity, Selection, SignalVector` |
| `chat-images` | `messages/{Image,ImageSet,ApngDecoder,SpriteSheet}`, `util/LoadPixmap`, `providers/emoji/*` | `Image, ApngDecoder (+Fixtures), SpriteSheet, Emojis` |
| `chat-layout` | `messages/layouts/*` | `MessageLayout, MessageLayoutContainer` |
| `emote-css` | `providers/dgg/DggEmoteCss.*`, `providers/dgg/DggCssAnimation.*` | `DggEmoteCss` (51 tests) |
| `dgg` | rest of `providers/dgg/*`, `controllers/highlights/types/DggEventHighlight.hpp` | `DggAccount, DggFrame, DggLiveSocket, DggManifest, DggMentions, DggMessage, DggStream` (101 tests) |
| `twitch-irc` | `providers/twitch/{IrcMessageHandler,TwitchIrc,TwitchIrcServer,TwitchReadConnectionPool}`, `providers/irc/*` | `IrcMessageHandler` (+120 snapshots), `TwitchIrc` |
| `twitch-helix` | `providers/twitch/api/*` | `Helix` |
| `twitch-eventsub` | `lib/twitch-eventsub-ws/**`, `providers/twitch/eventsub/*` | `EventSubMessages` (+82 snapshots) |
| `twitch-chat` (module `pubsub`, ADR-007) | `providers/twitch/{PubSub*,pubsubmessages/*}` | `TwitchPubSubClient` |
| `twitch-chat` | `providers/twitch/{TwitchChannel,TwitchAccount*,TwitchBadge*,TwitchEmotes,TwitchUser*,UserColor,ChannelPointReward,TwitchHelpers,TwitchCommon,EmoteValue}`, `controllers/twitch/*`, `controllers/commands/builtin/twitch/*` | `TwitchChannel, TwitchUserColor, Commands (twitch parts)` |
| `kick` | `providers/kick/**`, `controllers/commands/builtin/kick/*` | *(none exist — write new tests)* |
| `emote-providers` | `providers/{seventv,bttv,ffz,pronouns,recentmessages,links,chatterino,colors}/*` | `SeventvEventAPI, BttvLiveUpdates, LinkInfo` |
| `chat-rules` | `controllers/{highlights,filters,ignores,nicknames,notifications,moderationactions,completion,hotkeys,commands(framework+Misc),pings,userdata}/*` | `Filters, HighlightCommon, HighlightController, HighlightOutcome, HighlightSounds, IgnoreController, InputCompletion, Hotkeys, ModerationAction, NotificationController, Commands` |
| `app-core` | `Application.*`, `main.cpp`, `RunGui.*`, `singletons/{Settings,Paths,Logging,FileLogger,StreamerMode,WindowManager(data)}`, `common/{Args,Env,Modes,Version,WindowDescriptors,ChatterinoSetting}`, `controllers/{accounts,logging,userdata}` | `Settings` (+26 snapshots), `Updates` (partly) |
| `platform` | `controllers/sound/*`, `singletons/{Toasts,Updates,CrashHandler,NativeMessaging,ImageUploader}`, `util/{Clipboard,StreamLink,IncognitoBrowser,IpcQueue,XDG*,UnixSignalHandler,WindowsHelper,MacOsHelpers,AttachToConsole,SelfCheck,Backup,RenameThread}`, `controllers/spellcheck/*`, `BrowserExtension.*` | `NativeMessaging, ImageUploader` (+16 snapshots), `IncognitoBrowser, XDGDesktopFile, XDGDirectory, XDGHelper, Updates` |
| `app-ui` | `widgets/**`, `singletons/{Theme,Fonts,Resources}`, `providers/dgg/DggRainbowPaint` (painting part) | `Scrollbar, NotebookTab, SplitInput, InputHighlighter` (UI-level) |

`platform` was added by WP-306. PubSub is a module of `twitch-chat`, not a crate of its own.

Qt-only utilities with **no Rust equivalent needed**: `FunctionEventFilter`, `LayoutCreator`, `StandardItemHelper`, `RemoveScrollAreaBackground`, `Q*Hash/QCompareTransparent/QMagicEnum*`, `RapidJson*Serialize*`, `BoostJsonWrap`, `PostToThread`, `SignalListener`, `ThreadGuard`.

---

## 5. Technology decisions

Legend: **DECIDED** (by the project owner), **PROPOSED** (default; deviate only via an ADR), **OPEN** (do not pick; see §11).

| Concern | Choice | Status |
|---|---|---|
| Language/toolchain | Rust 1.101.0, edition 2024, pinned via `rust-toolchain.toml` (MSRV 1.101) | PROPOSED (ADR-011) |
| Async runtime | `tokio` (multi-thread) | PROPOSED |
| HTTP | `reqwest` with `rustls` | PROPOSED |
| WebSocket | `tokio-tungstenite` (+ own pool/backoff to mirror `WebSocketPool`) | PROPOSED |
| JSON / serialisation | `serde`, `serde_json` (typed structs wherever C++ hand-parses) | PROPOSED |
| Errors | `thiserror` in libs, `anyhow` only in binaries | PROPOSED |
| Logging | `tracing` + `tracing-subscriber` | PROPOSED |
| Time | `jiff` (replaced `chrono`, RUSTSEC-2026-0543) | PROPOSED |
| URL | `url` | PROPOSED |
| Enums ↔ strings | `strum` (replaces `magic_enum`) | PROPOSED |
| Flags | `bitflags` (replaces `FlagsEnum`, `MessageFlag`) | PROPOSED |
| Regex | PCRE2 semantics via the safe Rust `pcre2` wrapper; per-feature UTF/UCP/caseless flags | **DECIDED** (ADR-004 / WP-007) |
| Images | `image` + `png`(APNG) + `gif` + `webp` + AVIF decoder | PROPOSED; AVIF: own HEIF reader + `re_rav1d` |
| Audio | `rodio`/`cpal` (replaces miniaudio) | PROPOSED |
| Notifications | `notify-rust` + platform glue (replaces WinToast/libnotify) | PROPOSED |
| Clipboard | `arboard` | PROPOSED |
| Paths | `directories` + XDG logic ported from `util/XDG*` | PROPOSED |
| Spellcheck | `ferrolex-hunspell` (pure Rust, Apache-2.0) | Implemented in WP-502 |
| Snapshot/property tests | `insta`, `proptest` | PROPOSED |
| Secrets | `secrecy` | PROPOSED |
| **UI toolkit** | **GPUI** and `gpui_platform` `=0.3.0`, see §5.1 | **DECIDED** (ADR-014) |
| **Text shaping & rendering** | GPUI's own, behind `TextMeasurer` | **DECIDED** (ADR-014) |
| State/concurrency model | see §6.3 | PROPOSED (ADR-005) |
| Credential storage | mirror C++ first; OS keychain later | **OPEN** (ADR-008) |
| Scope | everything, with the Lua plugin system last (M7) | **DECIDED** (owner, 2026-12-28) |
| Order | DGG first, then Twitch, then Kick/long tail | **DECIDED** |

### 5.1 UI toolkit decision — ADR-014 / ADR-013

1. **Toolkit and text: GPUI 0.3.0** (ADR-014, project owner). It replaces the earlier egui + `cosmic-text` choice (ADR-001, ADR-002). The WP-004 gates were signed off for GPUI on 2026-12-21.
2. **No hybrid (ADR-013).** No Qt widget layer and no cxx-qt stepping stone.
3. **Only `app-ui` uses the toolkit.** Core crates stay toolkit-free.
4. **Known limit:** what GPUI lacks or does differently is recorded per item in `DEVIATIONS.md`.

The December 2026 comparison of egui, iced, Slint, GPUI, Xilem and WebView options is in this file's history.

---

## 6. Porting conventions

### 6.1 Type and idiom map

| C++ / Qt | Rust |
|---|---|
| `QString`, `QStringView` | `String`, `&str` (see UTF-16 pitfall below) |
| `QStringList`, `QList<T>`, `std::vector` | `Vec<T>` |
| `QHash`, `std::unordered_map` | `HashMap` (use `BTreeMap` where iteration order is observable) |
| `QJsonObject/Array/Value`, rapidjson, boost::json | `serde_json::Value` at boundaries; **typed `serde` structs** for known schemas |
| `QDateTime`, `QTime` | `jiff` types; store UTC, format at the edge |
| `QUrl`, `QUrlQuery` | `url::Url` |
| `QColor` | own `Color { r,g,b,a }` in `chat-model`; hex parsing ported with tests |
| `QPointer`, `std::weak_ptr` | `Weak<T>` / handles with liveness checks |
| `std::shared_ptr<T>` | `Arc<T>` (or `Rc<T>` if single-threaded by design) |
| `QTimer` | `tokio::time` (core) / toolkit timer (UI only) |
| Qt signals / `pajlada::Signals` | `tokio::sync::{broadcast,watch,mpsc}`; reactive setting = `watch` |
| `QObject` parent/child ownership | plain ownership / `Arc` |
| `std::optional`, `tl::expected`/`Outcome` | `Option`, `Result` |
| `magic_enum` | `strum` |
| `SignalVector<T>` | a change-notifying collection type in `chat-model` |
| `getApp()` singleton | explicit `Arc<AppContext>` passed in; traits replace `IApplication` mocks |

### 6.2 Known pitfalls (write tests for each)

1. **UTF-16 vs UTF-8 indices.** `QString` indexes are UTF-16 code units; Twitch IRC emote ranges are in Unicode code points; Rust slices are UTF-8 bytes. Use explicit index-conversion helpers, and include astral-plane characters (emoji) in tests.
2. **Regexes.** User-supplied highlight/ignore/filter patterns were written for PCRE (`QRegularExpression`). Rust's `regex` lacks look-around and back-references. See ADR-004; test with real-world patterns from the fixtures.
3. **Locale.** Parsing/formatting must be locale-independent (the CSS engine's comment on `strtod` explains the C++ reason). Rust's `parse::<f64>()` is already locale-independent; keep it that way.
4. **Floating-point layout.** C++ uses `qreal` = `double`. Use `f64` inside `chat-layout` so differential tests match; convert at the render boundary.
5. **Case folding.** `QString::toLower`/`compare(CaseInsensitive)` use Unicode rules; mirror with `to_lowercase` and test non-ASCII nicks.
6. **Ordering and equality of emotes/messages** may be observable (sorting, combos, similarity). Port comparison semantics exactly.
7. **Thread annotations.** "GUI thread only" in C++ comments become "owned by one task/actor" in Rust. Do not paper over with blanket `Mutex`.
8. **Frame/timing behaviour** (backoff, jitter, retry intervals, timeouts such as DGG's 60 s stream poll) must keep the same constants; copy them, with a comment.

### 6.3 State and concurrency model (PROPOSED — ADR-005)

- Core state (channels, accounts, caches) is owned by async tasks; the UI talks to them via typed command channels and receives events via `broadcast`/`watch`.
- A `Channel` exposes a read-only snapshot API plus an event stream (message added/replaced/removed, flags changed). Internal locking uses `parking_lot` only where a snapshot is required.
- Network I/O and frame parsing run off the UI thread (mirrors DGG's "parse on websocket thread, callbacks on GUI thread" design).
- Settings are a tree of reactive values backed by a JSON file with unknown-key preservation (ADR-003).

### 6.4 Test naming and layout

- Unit tests live beside code. Ported C++ tests go in the crate's `tests/` directory. Name each Rust test after the original `TEST(Suite, Name)` in `snake_case` (e.g. `TEST(DggFrame, ParsesMsg)` → `fn dgg_frame_parses_msg()`), with a comment such as `// from tests/src/DggFrame.cpp`.
- Fixtures are read from `fixtures/` — never copy-paste large JSON into source.

---

## 7. Roadmap and work packages

**Status values:** `TODO` · `IN PROGRESS` · `BLOCKED` · `DONE`. Update the table when you change state.
**State (2026-12-28):** the workspace tests pass on Windows (961) with Clippy clean, and CI builds and tests Ubuntu, Arch and Windows.

**Compile state (2026-12-27):** the owner reports that everything written up to and including
that day's settings compiles. Test code and behaviour on screen are not covered by that.

**Compile state (2026-12-24):** the whole workspace compiles. Clippy (`-D warnings`) is clean for Linux and `x86_64-pc-windows-gnu`, the workspace tests pass on Linux (697) and `cargo deny check` passes (Rust 1.100.1; the pinned 1.101 was not available). The owner reported on 2026-12-24 that all CI workflows ran and pass; changes made after that run are noted as not compiled. Compiling does not mean the §9 checks have passed or that a feature was tried in the running app.
**Deps** lists WP IDs that must be `DONE` first (a WP may start against a stub if its dependency is only an *API* you can fake via a trait — say so in the PR).
**Sizes** are rough single-agent effort: S ≈ days, M ≈ 1–2 weeks, L ≈ 3–6 weeks, XL ≈ 6+ weeks.

### Milestones

| ID | Milestone | Exit criteria |
|---|---|---|
| **M0** | Foundations | Workspace builds in CI on Linux/macOS/Windows; coverage checker green in CI; `PARITY.md` split out; fixtures exported; WP-004 gates passed (ADR-014 validated); ADR-003 and ADR-004 decided. |
| **M1** | Headless DGG core (complete) | `dgg-cli` connects (guest and logged-in), shows history, receives/sends chat, handles reconnects; all 8 DGG test files ported and green. |
| **M2** | Rendering alpha | A window shows one live DGG split: virtualised scrolling, static + animated + CSS-effect emotes, selection, link/emote hit-testing, usable at high message rates. |
| **M3** | DGG beta | Full app shell (tabs, splits, windows, settings, themes), cross-cutting controllers, all DGG UI, settings migration. **First shippable build.** |
| **M4** | Twitch parity | All Twitch + 7TV/BTTV/FFZ features working; Twitch tests ported. |
| **M5** | Kick + long tail | Kick, spellcheck, native messaging, uploader, updater, crash handler, platform extras, packaging on all OSes. |
| **M6** | Cutover | Parity audit passed, release-candidate channel, docs, C++ tree retired. |
| **M7** | Lua plugins | Existing Lua plugins run as in the C++; plugin tests ported and green. |

### M0 — Foundations

| WP | Title | Size | Deps | Output / exit criteria | Status |
|---|---|---|---|---|---|
| WP-001 | Workspace bootstrap + CI | S | — | Cargo workspace with empty crates from §4.1; `rust-toolchain.toml`, `rustfmt.toml`, `clippy` config, `deny.toml` (licences/advisories); CI matrix (Linux/macOS/Windows) running fmt, clippy, test. SPDX/REUSE headers consistent with the repo's `REUSE.toml`. Also: commit the Appendix G checker as `tools/check_port_coverage.py` and run it in CI against the frozen C++ tree. | DONE (all workflows passed on Linux/macOS/Windows at `77e74a3`) |
| WP-002 | Parity checklist | S | — | **Largely done — see §13 and Appendices A–F** (file ownership, 249 settings, 96 commands, 76 hotkey actions, DGG events, 549 test cases, other inventories). `PARITY.md` is split from Appendices B–F. Changelog/README traceability index and Appendix G checker must be regenerated and checked in CI. Plugin features are listed under WP-701. | DONE (all 1,405 traceability rows reviewed by Claude; owner delegated sign-off, see `M0-STATUS.md`) |
| WP-003 | Fixture extraction | M | WP-001 | Script + `fixtures/` containing: all in-scope snapshot dirs (`tests/snapshots/{EventSub(82),IrcMessageHandler(120),Settings(26),ImageUploader(16)}` = 244 files; `PluginMessageCtor` is left to WP-701), plus the current inline vectors (APNG, DGG frame, link parser). Document how fixtures were produced and how to regenerate. Any other inline vector belongs to the WP that ports its C++ test. | DONE (owner approved this scope, 2026-12-24: 244 snapshots, 8 APNG byte arrays, 5 DGG frame inputs and 70 link-parser cases with a SHA-256 manifest; CI regenerates and byte-compares them) |
| WP-004 | UI validation spike (egui plan, run on GPUI) | M | WP-001 | Time-boxed (~1–2 weeks) prototype of a `ChannelView` slice (written for egui; passed with GPUI, ADR-014; the spike code has since been removed). **Pass/fail gates** (all must pass, else open an ADR proposing iced as fallback and stop): (1) scrolls smoothly with a 500-message backlog and ≥200 animated emotes at 60 fps on a mid-range laptop, repainting only when needed; (2) cross-element mouse text selection and copy that matches the C++ rules; (3) text input incl. IME composition on Windows, macOS and Linux (X11 + Wayland) in the input box; (4) AccessKit screen-reader support for the non-chat widgets, or a credible plan; (5) multi-window, always-on-top and frameless/embedded window behaviours from `AttachedWindow`/`OverlayWindow` feasible via the winit/eframe layer; (6) editable-table and colour-picker widgets for settings pages achievable with `egui_extras` + small custom widgets; (7) licences pass `cargo deny`. Output: ADR-001/002 validation note. **Core crates must not wait on this.** | DONE (GPUI gates, owner sign-off 2026-12-21) |
| WP-005 | Settings compatibility spec | S | WP-003 | ADR-003: how the existing settings JSON (paths like `/x-dggerino/...`) is read, migrated, written; unknown-key preservation; backup behaviour (`util/Backup`, `RestoreBackupsDialog`). | DONE (ADR-003 and `SETTINGS_COMPATIBILITY.md` specify paths, unknown-key preservation, migration versioning, nine-slot backups, account secret handling and conformance tests; implementation is WP-108/WP-308) |
| WP-006 | C++ freeze + baseline | S | — | Freeze policy documented (security + DGG protocol breakage only). A reproducible C++ build recipe (for differential testing, §8.3) checked in or documented. | DONE (pinned commit builds and passes CTest 970/970 in the `C++ baseline` workflow; recorded in `BASELINE.md`) |
| WP-007 | Regex decision | S | WP-003 | ADR-004: collect every user-facing regex use (highlights, ignores, filters, nicknames, link rules) and decide engine; include a compatibility test corpus. | DONE (ADR-004 chooses PCRE2 semantics, inventories highlight blacklist/ignore/nickname/filter-language patterns, distinguishes the non-regex link parser, and adds an 11-case UTF/UCP/case-sensitivity/backreference/lookaround corpus; regex implementation remains WP-304) |

### M1 — Headless DGG core

| WP | Title | Size | Deps | Scope | Tests to port | Status |
|---|---|---|---|---|---|---|
| WP-101 | `chat-util` | M | WP-001 | Pure helpers listed in §4.3. | see §4.3 | DONE (ten C++ test files ported; `AccessGuard`, `FlagsEnum`, `FunctionRef`, `QMagicEnum` and `UtilSerializeList` dropped, as std, serde and bitflags replace their types. The ported cases have not been recorded as run) |
| WP-102 | `chat-net` | L | WP-001 | HTTP client wrapper (`NetworkRequest/Result`, retrying GET), websocket pool with balanced DNS results, exponential backoff + jitter, generic live-update pub/sub client. | `NetworkCommon, NetworkRequest, NetworkResult, WebSocketPool, BalancedResolverResults, BasicPubSub` | DONE (HTTP, WebSocket with balanced DNS and proxies, backoff and pub/sub. C++ cases ported or covered by crate tests; new tests written 2026-12-24, not compiled or run. Not checked against a real proxy. Multipart image bodies are implemented in WP-504; binary WebSocket sends are only used by plugins) |
| WP-103 | `chat-model` | L | WP-101 | `Message`, all `MessageElement` kinds, flags, colours, links, `Emote`, `MessageThread`, similarity, `Channel`, chatters, `LimitedQueue`, selection model, change-notifying collection. No painting. | see §4.3 | DONE |
| WP-104 | `emote-css` | XL | WP-101 | Parse DGG `emotes.css`; evaluate per-emote style in context (`DggEmoteContext`); the animation engine (keyframes, timing functions, `calc()`, transforms, filters, `clip-path`); "bake" frames. Qt-free. Port in two steps: (a) `DggCssAnimation` (no Qt), (b) `DggEmoteCss`. Preserve the documented *unsupported* list and its reporting. | `DggEmoteCss` (51) | DONE |
| WP-105 | `chat-images` (headless) | L | WP-103 | Image decode (PNG, JPEG, GIF, WebP, AVIF), **built-in APNG decoder** (C++ does not rely on Qt's APNG), `ImageSet` (1x/2x/3x), shared animation clock, frame scheduling, cache with memory cap (`Image::maxBytesRam`), sprite-sheet/“pose” specs, emoji set. | `Image, ApngDecoder, SpriteSheet, Emojis` | DONE (decode incl. AVIF, confirmed complete and working by the owner 2026-12-24; APNG, sprite sheets, emoji, image loader. `Image`, `SpriteSheet` and `Emojis` cases ported; new tests written 2026-12-24, not compiled or run. `grid` AVIF is a recorded gap) |
| WP-106 | `dgg` protocol + data | L | WP-102, WP-103 | `DggFrame`, `DggWebSocket` (cookie auth, PING/PONG, jittered backoff, give-up on ban/too-many-connections), `DggLiveSocket`, `DggManifest` + `DggAssets` (emote/flair manifests, site images), `DggStream`, `DggMentions`, `DggAccount/AccountManager`. Frame parsing runs off the UI thread. | `DggAccount, DggFrame, DggLiveSocket, DggManifest, DggMentions, DggStream` | DONE (C++ cases ported; live site checked on Windows, 2026-12-21; CI passed on all platforms, reported by the owner 2026-12-24. The never-panic tests in `tests/robustness.rs` were added afterwards and await their first CI run) |
| WP-107 | `dgg` messages + chat server | XL | WP-104, WP-105, WP-106 | `DggMessage`, `DggMessageBuilder`, `DggCombo`, `DggChannel`, `DggChatServer` handlers (MSG, moderation, DEATH, BROADCAST, XPOST, VESTABOARD_*, site events, PIN, polls, NAMES, ME, pre-ready frame buffering), channel send/reconnect, whispers, poll votes, `/embed`, `/postembed`, and application integration. | `DggMessage` (55) plus server regressions | DONE (builders, channel, server handlers and the `app-ui` host and image factories; the 55 `DggMessage` cases and server regressions; CI passed, reported by the owner 2026-12-24. `tests/robustness.rs` awaits its first CI run. `openLinksIncognito` is shared with WP-301/305/307 and still open) |
| WP-108 | `app-core` minimal | M | WP-005 | Paths, args, env/modes, version, logging, settings load/save with reactive values, account storage. | `Settings` (partial) | DONE (implemented; the check against a real C++ settings file is tracked in WP-308) |
| WP-109 | `dgg-cli` | S | WP-107, WP-108 | Headless client: connect, print history/live chat, send messages, `/mentions`, `/w`. Acts as the M1 acceptance harness. | — | DONE (text front end of `DggChatServer` with a session test; run against the live site on Windows, 2026-12-21; CI passed, reported by the owner 2026-12-24) |

### M2 — Rendering alpha

| WP | Title | Size | Deps | Scope | Status |
|---|---|---|---|---|---|
| WP-201 | `chat-layout` | XL | WP-103, WP-105 | Port `MessageLayout`, `MessageLayoutContainer` (word wrap, line breaking, element placement, overflow/“collapse”, badges, timestamps, last-read/separator lines), `MessageLayoutElement` hit regions, behind a `TextMeasurer` trait; `f64` geometry. Port `MessageLayout*` tests with a fake deterministic measurer. | DONE (compiles; owner sign-off) |
| WP-202 | `app-ui` skeleton | L | WP-004, WP-108 | Window, event loop, theme (colours/themes JSON, `docs/ChatterinoTheme.schema.json`), fonts, scaling/DPI, resources (icons, emoji, badges), tooltip widget. | DONE (builds. Always-on-top can't be asked for on Wayland. Applying settings changes while running moved to WP-303) |
| WP-203 | `ChannelView` | XL | WP-201, WP-202 | Virtualised list, scrollbar (+highlights on the bar), selection across elements, link/emote/user hit-testing, hover tooltips, animated-image repaint scheduling, “scroll lock”, message limits/overflow, context menus. Port `Scrollbar`, `Selection` UI tests. | DONE (compiles; owner sign-off. Since 2026-12-28 the tooltip of emotes and badges works as `TooltipWidget`: a window of its own (on Windows) that follows the pointer, takes no clicks, shows the 3x image in its own pixels times `emoteTooltipScale`, and lists the layers of a stacked emote; tests in `tooltip.rs` and `live/ui_tests.rs`, the window tried off-screen only, not yet in the running app. macOS and Linux draw the same box inside the chat. Expanding collapsed messages moved to WP-303, the user card to WP-307, `SearchPopup` to WP-301) |
| WP-204 | DGG split alpha | L | WP-107, WP-203 | One split bound to the DGG channel: input box + send, connection state, reconnect button, basic banners. Performance check at high message rate with many animated emotes. | DONE (live chat, input box, connection bar, reconnect button, performance counters, pinned message banner with emotes and links, and poll banner. PageUp/PageDown, poll emotes and countdown bar. The poll size setting and remembering a dismissed pin. The pin button closes and reopens the banner. The performance check passed on 2026-12-25, see `docs/rust-port/M2_PERF_CHECK.md`) |

### M3 — App shell, cross-cutting features, DGG beta

| WP | Title | Size | Deps | Scope | Tests to port | Status |
|---|---|---|---|---|---|---|
| WP-301 | Notebook, tabs, splits, windows | XL | WP-204 | `Notebook`, `NotebookTab`, `SplitContainer`, `Split`, `SplitHeader`, `DraggedSplit`, `ClosedSplits`, multi-window, drag-and-drop, `WindowDescriptors` persistence, tab history. `SearchPopup` (from WP-203). | `NotebookTab, TabHistory` | IN PROGRESS (reading and writing `window-layout.json`; tab history is in `chat-util` (all 15 C++ `TabHistory` cases are ported and pass, beside 17 regression tests); the split tree and the tab list are in `app-core`; the `Notebook` model now has 13 unit tests covering add/defaults, selection, history branches, close cleanup, stable sorting and reordering (pass). The four scroll cases of `NotebookTab.cpp` run as GPUI interaction tests in `live/ui_tests.rs` and pass; the five tab-mark cases were covered before. All compile. The main window's saved tabs show in a strip and can be clicked (compiles); they can be added, closed and renamed by double-click, which saves `window-layout.json`. Selecting a tab saves at once (compiles). The selected tab's splits are laid out as saved, and each destiny.gg split has its own chat view, input box and input history (compiles). New tabs are empty; a click or Ctrl+T adds a destiny.gg split, and Ctrl+W closes the chat split (compiles). Window hotkeys work from any focus: new split, close split, reopen the closed split (Ctrl+G), new tab, close tab, and switching tabs by number, last, next and previous (compiles). A split is selected by a click or Alt+arrows, and Ctrl+W closes that one (compiles). With Ctrl held, the dividers between splits can be dragged, and a right or double click evens them out (compiles). The main window's position, size and maximized state are restored and saved (compiles). A window saved off every screen asks before it is moved (compiles; not checked on screen). A tab's × and a middle click ask before closing it (compiles). With Ctrl+Alt held, each split has four arrows that add a destiny.gg split beside it (written 2026-12-24, compiles). A split can be moved by dragging it, and tabs can be reordered by dragging; tabs have highlight and live marks (compiles). Search on a split opens `SearchPopup`, where text and the C++ filters (`from:`, `has:link`, `is:`, `regex:`, `badge:`, `subtier:`, `in:`, negated with `-` or `!`) pick from the recent messages (filters written 2026-12-26, compiles). The split menu has Add Split, Popup, Search, Set filters, Viewer List, DGG Embeds, Open in Browser, the bigscreen, stream page and Streamlink links, Reconnect, Clear Messages and Close Split. DGG Embeds is a separate popup backed by the live socket's current embed list; a click opens the destiny.gg bigscreen player. It is a searchable table, most watched first, with offline embeds greyed, a right-click menu to open or copy the links, a tooltip with the thumbnail, sorting by a clicked column, keyboard row selection and a connection status line (compiles; not checked on screen). The tab menu has Rename, Close, Close Multiple Tabs, Duplicate, Popup Tab, highlights, Show tab while offline, Lock Tab Layout, Top most window (every window), Sort Tabs Alphabetically and Tab visibility (all, only live, or none, also on Ctrl+U); empty tab-strip space has its last four (compiles; not checked on screen). Popup windows are whole chat windows with their own tabs, saved in `window-layout.json`. Ctrl+K opens the quick switcher inside the window, which scrolls past ten rows and can open destiny.gg in a new tab or popup (compiles; not checked on screen). Split filters: "Set filters" (and the `pickFilters` hotkey) picks saved filters for a split; they apply to new messages, so to its search and its tab's marks too, add " - filtered" to the header, and `excludeUserMessagesFromFilter` has its checkbox on the Filters page (written 2026-12-27, compiles). Streamlink reads `/external/streamlink` from `settings.json`; its quality popup is missing, so `Choose` plays the best quality. Combined channels (`MultiChannel`, "Multi" in Change channel) show destiny.gg, Twitch and Kick in one split, with the four indicator modes, Set Context and `changeMultichannelContext` (written 2026-12-30; `live/ui_tests.rs` covers context switching, the saved hint and repeated channels; seen on screen beside C++ on Windows with three live chats; the dialog, the menu, replies and moderation from a combined split are not checked on screen). Missing: popup overlay (WP-503)) |
| WP-302 | Input + completion | L | WP-301 | `SplitInput`, `InputCompletionPopup/Item`, `InputHighlighter`, tab-completion sources/strategies. | `SplitInput, InputCompletion, InputHighlighter` | DONE (the 11 reply cases of `SplitInput` moved to WP-410, owner, 2026-12-28. Tab and Shift+Tab complete emotes and users who are online, in `app-core` and the chat input; compiles. Up and Down recall sent messages. `:` and `@` at the start of a word open a list of emotes or users, picked with Up, Down, Enter, Tab or a click (written 2026-12-22, compiles). Shift+Enter starts a new line, and line breaks are sent as spaces; long lines don't wrap, and Up, Down, Home and End don't move by line (compiles; not checked on screen). History search (`incremental-search-history`) is ported (written 2026-12-24, compiles), without the highlight of the match in the input box. Spell checking and the InputHighlighter tests are covered by WP-502. The C++ does not keep the history across restarts) |
| WP-303 | Settings UI | XL | WP-301, WP-108 | `SettingsDialog` + pages (General, Accounts, Commands, Filters, Highlighting, Ignores, Keyboard, Moderation, Nicknames, Notification, External tools, About…) and the editable-table infrastructure. The Plugins page is WP-701. Make every setting that applies to common application behaviour or DGG chat reachable and functional for the DGG beta. Provider-specific, Twitch/Kick, browser-integration, overlay, updater and upload settings are deferred to their owning post-M3 packages; see `docs/SETTINGS_STATUS.md` for the exhaustive item-by-item triage. Applying changes to open windows (from WP-202). Settings pages and list models for sounds, notifications and logging (from WP-306). | — | — | DONE (compiles; owner sign-off 2026-12-27. Pages and M3 settings are written; `docs/SETTINGS_STATUS.md` lists what later packages own. Last gaps, the Highlighting page checkboxes, the two tab-bar button settings on macOS and Linux and a wrong right-click key, are fixed, not tried on screen) |
| WP-304 | `chat-rules` I | L | WP-103 | Highlights (all types incl. DGG event highlights), ignores, nicknames, user data, **filter expression language** (`controllers/filters/lang`) as its own module with exhaustive tests. Playing highlight sounds and flashing the taskbar (from WP-306). | `Filters, Highlight*, IgnoreController` | IN PROGRESS (nicknames and ignored phrases, blocking and replacing, are in `chat-rules` with PCRE2; they compile. The chat shows nicknames, read from `/nicknames` when the window opens (written 2026-12-22, compiles). Ignored phrases are not connected: the C++ does not apply them to destiny.gg chat, so that belongs to WP-404. Highlights for the username, phrases, senders, whispers, own messages and the seven destiny.gg events (colour, mentions flag, blacklist, sound, window alert, muted channel) are connected (written 2026-12-22, compiles). Filter highlights, the filter language (with filter records and sets), the user data model and streamer mode muting are written (compiles; only the filter language has ported tests). `cargo deny` passes. The `Filters` `Validity`, `TypeSynthesis` and `Evaluation` cases are ported and pass. The DGG cases of the `HighlightCommon`, `HighlightController`, `HighlightOutcome` and `IgnoreController` tests are ported. Long alerts work on Windows; elsewhere GPUI decides how long an alert lasts. Moved on: blocked users and badge highlights are Twitch only (WP-404); user data and filter sets have no UI yet (WP-303)) |
| WP-305 | `chat-rules` II | L | WP-304 | Hotkeys (model + dispatch), command framework + `Misc` builtins, moderation actions, completion models. | `Hotkeys, Commands, ModerationAction, InputCompletion` | IN PROGRESS (the user's own commands, with their variables, are in `chat-rules` (compiles); `commands.json` is read at start and the chat input runs them. Hotkeys are dispatched: `/hotkeys` and the C++ defaults, in the chat window and its popups (written 2026-12-23, compiles). Not handled, as the application lacks the feature or it is not wired: see `live/hotkeys.rs`. Built-in commands of `Misc` that act in a destiny.gg chat are in `chat-rules` (`builtins`) and connected (written 2026-12-24, compiles); `/usercard` by name is now wired to the DGG user-card window; `/popup` is connected too (written 2026-12-27, compiles); `/streamlink <target>` came with WP-506 and the debug commands with WP-409. Moderation actions, message search predicates and channel action parsing are in `chat-rules`; `app-ui` uses them. The completion strategies and the Tab model are in `chat-rules` (`completion`), and destiny.gg completion in `app-core` uses them (written 2026-12-24, compiles). Commands are completed too. As in `EmoteSource.cpp`, destiny.gg only lists its own emotes. The shared strategies are tested with the embedded emoji table. The C++ `EmoteController`'s emoji table and shared animation clock are covered by WP-105; Twitch emotes came with WP-410. The `parse…Actions` and `ModerationAction` tests are ported (2026-12-23) and pass; the 15 completion strategy cases pass with the popup Enter case covered at the key-routing level. `Commands` E2E came with WP-409, custom commands now accept caller context, including the trimmed copy text under the pointer in the message menu) |
| WP-306 | Sound, notifications, logging | M | WP-108 | `platform` sound (rodio), toasts, `NotificationController` logic, channel logging to disk. | `HighlightSounds, NotificationController` | DONE (compiles; owner sign-off. `platform`: sound (rodio) and notifications (notify-rust). `chat-rules`: notification logic, built-in sounds, muted channels. `app-core`: chat logs. The application now plays highlight sounds; desktop notifications (WP-411) and logging Twitch chats (WP-404) are connected since 2026-12-29. C++ does not log destiny.gg chat (`Channel.cpp` sets no platform name for it), so logging is not needed for M3.) |
| WP-307 | DGG UI | XL | WP-204, WP-303 | `DggLoginPage`, `DggAccountSwitchWidget`, `DggViewerListWidget`, user card, `DggPollBanner` (1.0k lines), `DggPinnedBanner`, `DggEmbedsWindow` (0.6k), rainbow-nick painting, `dggPollSize` setting, “no HTTP/2” setting. The user card was also listed under WP-203. | — | IN PROGRESS (a viewer list in its own window, grouped by flair, with search; clicking a name puts it in the input. A DGG emote menu with Subs, Channel and Emojis tabs also exists, although `EmotePopup` is listed under WP-410. The account menu, adding an account by login key, the poll banner, rainbow nicks and `dggPollSize` are in (compile; not compared with C++ on screen). The pinned banner is under WP-204. The "no HTTP/2" setting needs no code while HTTP/2 is not built in (`h2` is not a dependency). The user card is implemented in `live/user_card.rs`: name and ID, profile details and bio, watcher link, avatar with open/copy menu, Profile and Logs, Whisper, ignore highlights, notes, pinning and recent messages. The site-image parser now has a regression test for the Buddy, Alien and MMMM stock-photo URLs. A DGG Embeds popup is also implemented: it displays the live socket's embed list and opens selected entries in the site's bigscreen player. Compared on screen with the C++ on 2026-12-28, without an account: both windows hold the same content in the same order. The differences found (the embeds table's rows, headers, frame and column widths; the user card's spacing, icons and scrollbar; the split menu opening at the pointer) are fixed in code from measured captures, with tests in `live/ui_tests.rs`, `live/embeds.rs` and `live/menus.rs`; they have not been looked at on screen since. The login dialog was compared on 2026-12-28 with captures of the C++ one, drawn off-screen; a real login was not tried) |
| WP-308 | Settings migration + backups | M | WP-005, WP-303 | Read existing `settings.json`, window layout, accounts, hotkeys, commands; preserve unknown keys; backup/restore. Validate against `tests/snapshots/Settings`, comparing all 26 `output` values (WP-108 only checks that inputs survive a save). | `Settings` (26 snapshots) | DONE (all written; workspace tests pass on Linux. `app-core`: the version 0 to 1 highlight migration, highlight clean-up and the unlisted-emote rename, run at start-up. The 26 snapshots are ported and pass. Backups and restoring are in `SettingsStore` (WP-108). Hotkeys and commands are read and can be edited (WP-305, WP-303). `app-ui`: the restore-backups dialog, asked before the chat opens (written 2026-12-22, builds). It covers `settings.json` and, since 2026-12-28, `window-layout.json` (the owner clicked through that prompt on Windows on 2026-12-28: Restore Backup, reopening, Abort, Ignore with Back and Discard all behaved as expected; its Show button was not tried, and Linux and macOS are untested). Checked 2026-12-28 against a login-free copy of the owner's installed C++ settings, window layout and commands: they load, and settings and layout are written back without loss. That ran the loading and saving code only, not the application, and the data had no nicknames, ignored phrases, filters, popup windows or upgrade from an old version) |
| WP-309 | DGG beta packaging | M | WP-308 | Installable build for Windows/macOS/Linux; beta channel. | — | IN PROGRESS (Build workflow has separate beta artifacts for Inno Setup, macOS pkg and Debian packages. The Debian package asks for the glibc and libgcc it was built against. CI builds and publishes, as nightlies, the Windows installers and portable zips (x86-64, ARM64), the Debian packages (Ubuntu 22.04, 24.04, 26.04), an AppImage and a Flatpak; the macOS disk image often fails for want of a runner. The Windows installer has been installed by the owner (2026-12-28). An installed copy has updated itself to a newer nightly, and the owner has tried the Linux build (2026-12-28). Updating a portable copy, a release from a version tag, and installing on macOS have not been tried.) |

#### M3 checklist (2026-12-27)

Checked against the code. A tick means it is written and compiles, not that it was tried in the running app.

- [x] WP-306 sound, notifications, logging (already `DONE`)
- [x] WP-301 tabs, splits, windows
  - [x] Tabs, splits, drag and drop, search popup, quick switcher (including New Tab), saved layout, tab selection, off-screen question
  - [x] Channel dialog (popup and extra windows and Popup Tab are done)
  - [x] Split menu: Change channel, moderation mode (saved with the selected split; regression tested), Popup and Set filters are done; How to compiles. Popup overlay is done (`app-ui/src/live/overlay.rs`).
    - [x] DGG Embeds popup backed by live-socket data (build checks passed; compared on screen; the owner accepted the styling fixes in a test copy on 2026-12-28)
  - [x] `NotebookTab` tests (tab-mark upgrades cover the five C++ highlight-state cases; the strip switches tabs on wheel input and accumulates partial precise deltas; GPUI tests for scrolling over a tab, strip background and page pass; they use GPUI's `test-support` feature as a dev-dependency, which adds 41 packages to `Cargo.lock` and none to the app; the `Notebook` model has 13 unit tests, and all 15 C++ `TabHistory` cases are ported and pass)
- [x] WP-302 input and completion
  - [x] Completion, name popup, input history and history search, multi-line input
  - [x] Tests: the popup, send and undo cases of `SplitInput.cpp` pass with keys sent through GPUI (`live/ui_tests.rs`). The 11 reply cases need Twitch replies and moved to WP-410 in M4 (owner, 2026-12-28); input highlighting moved to WP-502
- [x] WP-303 settings (owner sign-off)
  - [x] General, Accounts, Nicknames, Commands, Highlights, Ignores, Filters, Hotkeys, Moderation, About, Live Notifications, External tools, Plugins notice
  - [x] M3 General controls (tab options, header tooltip and stream thumbnails compile; live-notification and `/mentions` settings are deferred)
- [x] WP-304 highlights, ignores, filters
  - [x] Highlights, nicknames, filter language
  - [x] Remaining DGG tests and long alerts (Windows); run the new tests in CI
- [x] WP-305 hotkeys and commands
  - [x] Hotkeys, user commands, destiny.gg built-ins
  - [x] `EmoteController` startup responsibilities (emoji table and shared animation clock) are covered by WP-105
  - [x] Tests: `Hotkeys`, `ModerationAction`, `InputCompletion` strategies and all 5 `Commands` cases pass. `/streamlink <target>` moved to WP-506, debug commands to WP-409 (`/usercard` by name is wired in the current tree; custom commands in the message menu compile)
- [x] Event headers: header timestamps, announcement headers and subscription headers are wired to their settings and rendering flags (written 2026-12-27, compiles)
- [x] WP-307 destiny.gg UI
  - [x] Viewer list, emote menu, account menu, poll banner, rainbow nicks, poll size, no HTTP/2
  - [x] User card builds. Login compared with DggLoginPage.cpp and key editing disabled during verification. The card was compared on screen and its differences fixed (see WP-307), and the owner accepted the card in a test copy on 2026-12-28. The login dialog was drawn off-screen on 2026-12-28 and compared with captures of the C++ one: the Dgg tab matches to about a pixel and the other tabs open (`every_login_tab_opens`); a real login was not tried. The account menu below the name was compared the same day with a small Qt rebuild of `AccountSwitchPopup` (`the_account_menu_opens_below_the_name`). The `@` and `:` list was compared the same way with a rebuild of `InputCompletionPopup` (`the_name_list_has_the_cpp_popups_size`). The owner accepted the account menu and both lists on 2026-12-28.
    - [x] DGG Embeds popup backed by live-socket data (build checks passed; compared on screen; the owner accepted the styling fixes in a test copy on 2026-12-28)
- [x] WP-308 settings migration
  - [x] Migration, 26 snapshots, backups and restore, hotkeys and commands read
  - [x] Check against a real C++ settings file (2026-12-28, on a login-free copy; loading and saving code only, not in the running application)
- [ ] WP-309 beta packaging (installers and beta channel)

### M4 — Twitch parity

| WP | Title | Size | Deps | Scope | Tests to port | Status |
|---|---|---|---|---|---|---|
| WP-401 | `twitch-irc` | L | WP-102, WP-103 | IRC client (replacing libcommuni), Twitch tag parsing, read-connection pool, reconnect logic, `IrcMessageHandler` incl. USERNOTICE/CLEARCHAT/etc., UTF-16/code-point emote ranges. | `IrcMessageHandler` (120 snapshots), `TwitchIrc` | DONE (2026-12-29: line parser, badge, emote and GIF tags, the connection with login, pings and reconnect, the read-connection pool with the `twitchReadConnectionMode` setting, and `IrcMessageHandler` in `twitch-chat`. The `TwitchIrc` tests and all 120 snapshots pass. Tested against a local server, not Twitch) |
| WP-402 | `twitch-helix` | L | WP-102 | Typed client for ~78 Helix methods, error mapping. | `Helix` | DONE (2026-12-28, `twitch-helix`: all methods of `Helix.cpp` with their error kinds, paging and the token check, tested against a local server. Not tried against real Twitch. Like the C++, it reports rate limits but does not wait for them) |
| WP-403 | Twitch accounts + login | M | WP-108, WP-402 | OAuth/token flow, account manager, `LoginDialog` backend. | — | DONE (2026-12-29: accounts and login info as in C++, in the same settings, with the check for missing permissions, blocked users and the emotes an account can send in `twitch-chat`; the login window, the account lists, the list of blocked users and `--login` in `app-ui` and `apps/app`. The owner logged in on real Twitch on Windows) |
| WP-404 | `twitch-chat` | XL | WP-401, WP-402, WP-105 | `TwitchChannel` (~2.8k lines of behaviour incl. roomstate, chatters, live status, reply threads), badges, emotes, users, colours, channel-point rewards, Twitch `MessageBuilder` (~3.1k lines shared with the generic builder). Logging Twitch channels (from WP-306). Expanding collapsed messages (from WP-303; only Twitch sets `Collapsed`). Keeping emotes in place through ignore replacements, and badge and subscribed-thread highlight tests (from WP-304). | `TwitchChannel, TwitchUserColor, UtilTwitch` | DONE (2026-12-29, `twitch-chat`: the messages of `IrcMessageHandler`, whose 120 snapshots match, the channel, the server, whispers, replies, history, live status, chatters, shared chat, pins, clips and badge highlights, and the emotes and badges of other providers. Twitch chats are logged. Tested against local servers, not Twitch) |
| WP-405 | `twitch-eventsub` | L | WP-102 | Replace the Python AST codegen with hand-written/derived serde structs for the 27 payload types; session, subscription management, message handlers/builders. | `EventSubMessages` (82 snapshots) | DONE (2026-12-28; only the 7 events that the application subscribes to, and all 82 snapshots match. Connections and subscriptions were tested against a local server, not Twitch) |
| WP-406 | PubSub (conditional) | M | WP-102, ADR-007 | Only if ADR-007 says keep. | `TwitchPubSubClient` | DONE (2026-12-28, `twitch-chat`, tested against a local server, not Twitch) |
| WP-407 | `emote-providers` | XL | WP-102, WP-105 | 7TV (REST, EventAPI, paints, badges, personal emotes), BTTV (+live), FFZ (+badges), shared live-update plumbing. | `SeventvEventAPI, BttvLiveUpdates` | DONE (2026-12-29: loading with the C++ app's cache files, live updates, badges, personal emotes and activity; paints are drawn and the settings are read in `app-ui`. Tested against local servers, not the real ones) |
| WP-408 | Misc providers | M | WP-102 | Pronouns, recent-messages API, link resolver/`LinkInfo`, Chatterino badges, colour provider. | `LinkInfo` | DONE (2026-12-29: Chatterino badges, pronouns, subscription age and link info in `emote-providers`, message history in `twitch-chat`; link previews, unshortened links and pronouns are shown in `app-ui`. Tested against local servers, not the real ones) |
| WP-409 | Twitch commands | L | WP-305, WP-402 | ~30 builtins in `controllers/commands/builtin/twitch/*`. Debug commands and the `Commands` end-to-end test (from WP-305). | `Commands` | DONE (2026-12-29: all commands of `builtin/twitch/` and those of `Misc` that need Twitch, in `twitch-chat` (`server::commands`), with the end-to-end test against a local server; the chat input runs them, and the debug commands (`live/debug.rs`). `/debug-test set-watching` waits for WP-503 and `/debug-kick-raw-event` for WP-501) |
| WP-410 | Twitch UI | XL | WP-404, WP-303 | `SelectChannelDialog` (0.8k), `UserInfoPopup` (2.3k), `EmotePopup` (1.4k), `ReplyThreadPopup`, `FollowedChannelsWindow`, `QualityPopup`, moderation buttons/UI, `ChatterListWidget`, split header live indicators, banners/predictions/polls. The 11 reply cases of the `SplitInput` tests (from WP-302). | — | DONE (2026-12-29 in `app-ui`: Twitch channels, whispers, mentions, AutoMod and the live list in splits, sending and commands, the channel dialog, split header, live tabs, highlights, login, user card, emote menu, completion, replies and threads, chatter list, followed channels, stream quality, moderation buttons, room modes, pins and the Twitch settings. The reply cases of `SplitInput` pass; the GPUI tests stay offline. Differences are in `DEVIATIONS.md`. The owner used login, chat, emotes, badges and the emote menu with real Twitch on Windows; the other parts, and Linux and macOS, were not tried one by one) |
| WP-411 | Twitch live notifications | S | WP-404, WP-306 | `TwitchLiveController`, notification hooks. Connecting notifications, stream polling and avatar download; notification clicks on Windows and macOS (from WP-306). Acting on the Live Notifications settings (from WP-303). `StatusMessagesRespectUsernameStyle` (from WP-306). | — | DONE (2026-12-29: `live/notifications.rs` and `twitch/streams.rs` in `app-ui`, `toasts` in `platform`, with avatars, clicks on Windows, Linux and macOS, sounds, the taskbar and `/live`. `StatusMessagesRespectUsernameStyle` is ported in `twitch-chat` for the lines, not through a whole channel. The owner saw a notification on Windows; not seen on Linux and macOS) |

### M5 — Kick and long tail

| WP | Title | Size | Deps | Scope | Status |
|---|---|---|---|---|---|
| WP-501 | `kick` | XL | WP-102, WP-404 (patterns) | API, websocket (`providers/kick/ws`), accounts + `KickLoginPage`, channel, emotes, badges, live updates, predictions + `KickPredictionWidget`, message builder, moderation commands, `KickRawEvent`. **No C++ tests exist — write new ones from recorded payloads.** | IN PROGRESS (reading a channel's chat: lookup, socket, messages, replies, bans, deleted messages, other events, emotes, badges, the stream in the header, predictions and the emote list; tested on recorded and made-up frames and tried on Linux under WSL2. Accounts with both ways to sign in, sending, the moderation commands and `KickRawEvent`; tested against a stand-in server, with no real sign-in yet. Answering a message, message history, the wait in slow mode, the user card, 7TV and the connection preference are left) |
| WP-502 | Spellcheck | M | WP-302 | Hunspell-compatible spellcheck in the input box; dictionary handling. Input highlighting and the `InputHighlighter` tests (from WP-302). | Implemented. Offline GPUI tests cover split overrides, underlines, menu corrections and undo. Manual checks with installed dictionaries remain. |
| WP-503 | Native messaging + single instance | M | WP-108 | `NativeMessaging`, `BrowserExtension`, IPC queue/single-instance, `AttachedWindow`/`FramelessEmbedWindow`/`OverlayWindow` behaviours where the platform allows. | Overlay window done (not yet checked on screen); native messaging, browser extension, single instance and attached windows left |
| WP-504 | Image uploader | S | WP-102 | `ImageUploader` + paste/drag integration. Snapshots in fixtures. Acting on the image uploader settings (from WP-303). | IN PROGRESS. Implemented and tested on Windows with 16 fixture snapshots, loopback HTTP and offline GPUI events. Native clipboard and drop checks and three-OS CI remain. See `DEVIATIONS.md` for differences. |
| WP-505 | Updater + crash handler | M | WP-108 | Update check/apply (`Updates`), crash reporting (replaces Crashpad), `LastRunCrashDialog`. | IN PROGRESS (the update check, its button and the Windows installer are done, in `app-ui`; the crash handler writes a report for a Rust panic and, from a second copy of the program, a minidump for a memory fault, with a restart if "Restart on crash" is ticked, and the "last run crashed" window after it, see `DEVIATIONS.md`; the restart after a memory fault has not been tried) |
| WP-506 | Platform extras | M | WP-101 | Stream-link launching, incognito browser, XDG desktop file/directory helpers, Windows/macOS helpers, Unix signal handler, console attach. Acting on the custom player URI setting, and `/streamlink <target>` (from WP-303, WP-305). | IN PROGRESS. Console attach is wired before version/verbose output; Unix SIGINT/SIGTERM request normal GUI shutdown. Windows startup uses one platform implementation. All 15 listed C++ test cases are ported; XDG MIME lookup, escaping and custom-player encoding gaps are fixed. The Streamlink quality and error windows and the Flatpak launch are written but not run with Streamlink. Native three-OS verification, X11 PRIMARY mirroring and the macOS window helpers remain. See `crates/platform/README.md` for checks and limits. |
| WP-507 | Packaging for all OSes | L | WP-309 | AppImage, deb, Flatpak (`.CI/com.chatterino.chatterino.yml`), Windows installer (Inno), portable bundle, macOS DMG + signing/notarisation, nightly build. Port `.CI/*` and `.github/workflows/*` equivalents. | TODO |

### Settings explicitly deferred beyond M3

The DGG beta does not require settings whose only effect is on providers or clients that are not in
M3. They remain in the inventory with their future owner rather than being counted as missing DGG
beta work:

| Future owner | Deferred settings/features |
|---|---|
| WP-401 / WP-404 / WP-405 / WP-410 | Twitch reply context and threads, slow mode, duplicate-send behaviour, Twitch GIFs, inline whispers, automod/restricted-user features, Twitch history/shared-chat/read protocol, provider-specific message headers and moderation UI |
| WP-407 / WP-408 / WP-410 | BTTV/FFZ/7TV emotes and badges, 7TV paints/animated profile pictures, AVIF provider preference, pronouns, link previews and unshortened links |
| WP-501 | Kick connection preference and Kick-only history/transport behaviour |
| WP-503 / WP-504 / WP-505 / WP-506 | Overlay configuration, native browser integration, image uploader, beta updater/crash restart, custom player URI and private/incognito browser launching |
| WP-701 | Plugin enablement, the Plugins page and the REPL font |

The exact setting labels and their NOT DONE status are maintained in `docs/SETTINGS_STATUS.md`.
The four settings with no effect on DGG (message-height collapse, comma mentions, `@`-only
completion and timeout stacking) are compatibility keys, not M3 implementation work. So are the
seven similarity settings: the C++ flags similar messages only in Twitch and Kick chat.

### M6 — Cutover

| WP | Title | Size | Deps | Scope | Status |
|---|---|---|---|---|---|
| WP-205 | Pixel parity harness and audit | L | WP-006, WP-203 | §8.5: capture reference images from the C++ build, render the same scenes in Rust, compare them in CI, and audit the UI that already exists (title bar, header, chat, banners, input, lists, menus). | IN PROGRESS (`tools/compare_pixels.py` compares captures and has tests; see `fixtures/pixel/README.md`. From a source audit, tab geometry and colours and the scrollbar's background, hover width and pressed colour were changed to match the C++ (written 2026-12-24, compiles). Missing: captures, a Rust capture runner, a way to replay one chat scene to both applications (needs owner approval for a C++ hook), the CI comparison, and the audit of the title bar, header, chat, banners, input, lists and menus) |
| WP-601 | Parity audit | M | all but WP-701 | Appendix G checker is green against the frozen C++ tree, **and** every row in §13/Appendices B–F except WP-701's is `DONE` or has an accepted deviation, **and** the pixel comparisons of §8.5 pass. | TODO |
| WP-602 | RC channel + docs | M | WP-601 | Release candidate, migration guide (call out that plugins don't work until WP-701), updated README/BUILDING docs. | TODO |
| WP-603 | Retire C++ | S | WP-602 | Archive or remove the C++ tree; keep a tag for reference. | TODO |

### M7 — Lua plugins (last)

The owner decided on 2026-12-28 that the application should run existing Lua plugins, as the very last item. Nothing beyond what the C++ does (§8.6).

| WP | Title | Size | Deps | Scope | Status |
|---|---|---|---|---|---|
| WP-701 | Lua plugin host | XL | all others | `src/controllers/plugins/**`: the loader (`init.lua` and `info.json` in each folder of `Plugins`), the sandbox and permissions (`FilesystemRead`, `FilesystemWrite`, `Network`), and the Lua API as documented in `docs/wip-plugins.md` and `docs/lua-meta`. Plugin commands and completions. `PluginsPage` in place of the notice that is there now, `PluginRepl`, the `/plugins/*` settings, and the plugin part of `--safe-mode`. The `CHATTERINO_HAVE_PLUGINS` branches left out elsewhere. Tests: `Plugins` (36 cases), `LuaUtilitiesTest` (6), `tests/lua`, and the `PluginMessageCtor` snapshots. Choose the crate and the Lua binding first, in an ADR. The specification is the tagged C++ tree that WP-603 keeps. | TODO |

### 7.1 Open findings from the code review (2026-12-24)

Found by reading the code. None was reproduced in the running app. R1 (emote overlay text) is fixed in `app-ui/src/overlay_text.rs` with `cosmic-text`, as GPUI does not offer glyph rasterising to other threads; written 2026-12-24, compiles. Two other findings of this date are fixed: custom commands were saved and matched untrimmed (`Command.cpp` trims), and a partly off-screen main window was re-centred (`WindowManager.cpp` keeps one that touches a screen).

| # | Finding | Where | Owner | Suggested fix |
|---|---|---|---|---|
| R3 | Fixed, compiles: HTTP bodies had no size cap. Every request now stops at 32 MiB unless it sets `max_body_bytes`. C++ (`NetworkTask.cpp`) reads the whole reply, so this is a deviation. | `chat-net/src/request.rs` | WP-102 | Run the tests. |
| R5 | `app-ui` is about 11k lines with 22 tests, and the WP-205 pixel harness does not exist, so UI rows marked `DONE` rest on compiling and owner sign-off. | `app-ui` | WP-205 | Accepted until M6 (owner, 2026-12-25): differences are found and fixed there. |
| R6 | `app-core` depends on `dgg`, `chat-layout` and `chat-rules`, which the original diagram did not allow (§4.2 now shows the real edges). | `app-core/Cargo.toml` | project owner | Accept, or move the DGG-specific parts out. |
| R7 | Tab rename is an inline box, which §8.6 does not allow without a deviation. The old name is selected and the placeholder is the default title, as in `NotebookTab::showRenameDialog`; it is still not a dialog. | `app-ui/src/live/tabs.rs` | WP-301 | Port the dialog, or record a deviation. |
| R9 | Window position on mixed-DPI monitors is unverified against a C++ layout file. | `app-ui/src/live/geometry.rs` | WP-301 | Open a C++ `window-layout.json` on such a setup. |

Checked and found sound: settings are written through a synced temporary file with backups and owner-only permissions on Unix; the filter parser has a depth limit.

### Parallelism hints
- **WP-401, WP-402, WP-405, WP-407** can run in parallel on `chat-net`, using fixture tests, though M3 comes first in the agreed order.
- **WP-205** (pixel parity) comes at the end, in M6, before the parity audit (owner, 2026-12-25). It does not block earlier work.

---

## 8. Testing and parity verification

### 8.1 Layers
1. **Ported unit tests** — every C++ test that covers in-scope code is ported; keep the original names and cite the source file.
2. **Fixture tests** — drive the Rust code with the exported fixtures (`fixtures/`): IRC snapshots (120), EventSub (82), Settings (26), ImageUploader (16), plus inline vectors from the C++ tests.
3. **Differential tests** — for logic-heavy modules (`emote-css`, message builders, filter language, link parser, layout with a deterministic measurer), run identical inputs through the C++ build and the Rust crate and diff the normalised output. Requires the baseline C++ build (WP-006).
4. **Property tests** (`proptest`) — parsers (DGG frames, IRC tags, CSS numbers/`calc()`, link parser) must never panic and must round-trip where applicable.
5. **Recorded-payload tests** — for areas without C++ tests (Kick, FFZ): capture real payloads (sanitised) and assert on resulting `Message`s.
6. **UI screenshot tests** (M2+) — fixed font/theme/scale, compared with C++ captures as §8.5 describes.
7. **Soak/perf tests** — message flood with many animated emotes; memory-cap behaviour of the image cache; reconnect storms.
8. **Coverage check** — the Appendix G script runs in CI; it fails if any C++ file, setting, command, hotkey action, DGG event or test case has no owner row (§13).

### 8.2 Fixture rules
- Fixtures are **data**, committed under `fixtures/<area>/…` with a `README` explaining the C++ origin and how to regenerate.
- Never edit a fixture to make a test pass. If a fixture seems wrong, record it in `DEVIATIONS.md` and raise it.
- `tests/snapshots/PluginMessageCtor` and `tests/lua` are left out until WP-701.

### 8.3 C++ baseline for differential testing
The C++ build needs Qt 6, Boost, OpenSSL, etc. (see `BUILDING_ON_*.md`, `conanfile.py`, `vcpkg.json`). Because the `lib/` submodules are empty in the archive, a real checkout with submodules is required (`git submodule update --init --recursive`). Keep the baseline build reproducible (container or CI job).

### 8.4 Coverage expectation
Ported modules should match or exceed C++ test coverage. Areas with **no** C++ tests (Kick, FFZ, most dialogs) need new tests as part of their WP.

### 8.5 Pixel parity
The Rust UI must look like the C++ application, pixel for pixel. The C++ build is the reference.

**What must match**

| Item | Tolerance |
|---|---|
| Position and size of every element (frame, tabs, headers, banners, messages, input, scrollbar, menus, dialogs) | 0 px |
| Line breaks, and the placement of badges, emotes and emoji | 0 px |
| Theme colours, borders and icon choice | exact |
| Images and emotes (same animation time) | exact, apart from differences from resampling |
| Glyph edges | antialiasing and hinting may differ; advance widths and baselines may not |

**How it is checked**
- Both applications render the same recorded messages with the same settings, theme, font, window size and animation time.
- Reference captures are taken on Windows first, at 100%, 125%, 150% and 200% scaling. Each is stored with its OS, font and commit.
- The comparison masks glyph edges only, and writes a difference image for every failure.
- A difference that can't be removed is recorded in `DEVIATIONS.md` with both captures, and the owner accepts or rejects it.

**Existing UI.** UI work marked `DONE` or built before this rule is not yet verified for pixel parity. WP-205 audits it in M6.

### 8.6 No additions
The Rust application does only what the C++ application does. Do not add a button, menu item, shortcut, setting or behaviour that the C++ build does not have. Before adding a control, find it in the C++ source and cite that path. Anything else needs the owner's approval first and is then recorded in `DEVIATIONS.md`.

---

## 9. Definition of Done (per WP)

A WP may be marked `DONE` only if **all** hold:

- [ ] Implements everything in its Scope row; any omission is listed in the WP notes and in `PARITY.md` as a gap.
- [ ] Adds nothing that the C++ application does not have (§8.6).
- [ ] Ported tests listed for the WP exist and pass; fixture tests pass.
- [ ] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` pass on Linux, macOS, Windows (CI).
- [ ] No `unwrap/expect/panic` on external data; fuzz/property tests exist for new parsers.
- [ ] No secret is logged or `Debug`-printed.
- [ ] Public API documented; crate README updated (what it owns, which C++ paths it replaces, owner).
- [ ] Every ported item cites its C++ source path.
- [ ] Deviations recorded in `DEVIATIONS.md`; parity rows updated in `PARITY.md`.
- [ ] For UI work: match the C++ source. The pixel comparison of §8.5 is done for all UI in WP-205 (M6), not per WP.
- [ ] No UI-toolkit types in core-crate public APIs.
- [ ] WP status updated in §7.
- [ ] The changes are also delivered as a `.patch` file that applies with `git apply` from the repository root.
- [ ] Rows owned by the WP in §13 / Appendices B–F are marked `DONE` (or listed as gaps); the Appendix G checker passes.

### PR checklist (copy into PR description)
```
WP: WP-XXX
C++ sources ported: …
Tests ported (count): …   Fixtures used: …
Deviations: none | see DEVIATIONS.md#…
Parity rows updated: …
Follow-ups / blockers: …
Patch file: <name>.patch
```

---

## 10. Risks and mitigations

| # | Risk | Impact | Mitigation |
|---|---|---|---|
| 0 | **Pixel parity** across two UI toolkits (Qt and GPUI differ in text shaping, rounding and image scaling) | High | Port sizes and colours from the C++ source; WP-205 compares captures in M6, so rework found there is an accepted risk. |
| 1 | **Text rendering quality** (colour emoji, font fallback, IME, selection) differs by OS | High | Keep `chat-layout` behind `TextMeasurer`; WP-205 screenshot comparisons in M6; record limits in `DEVIATIONS.md`. |
| 2 | **Animated-emote performance** (hundreds of animated images, CSS-baked frames, memory cap) | High | Shared animation clock; frame cache with byte cap (mirror `Image::maxBytesRam`); soak tests in WP-204. |
| 3 | **CSS emote engine fidelity** (≈8k lines written against browser behaviour) | High | Port as isolated crate; 51 existing tests + differential tests; keep the “unsupported” reporting. |
| 4 | **Regex semantic drift** for user highlight/ignore/filter patterns | Medium | ADR-004 with corpus; prefer PCRE-compatible engine if the corpus needs it. |
| 5 | **Settings/layout back-compat** — users expect their config to survive | High | WP-005/WP-308; unknown-key preservation; snapshot tests; backup before first write. |
| 6 | **Parity drift** while C++ keeps changing | Medium | Freeze policy (WP-006); `PARITY.md` as the single checklist. |
| 7 | **Platform packaging/signing** underestimated | Medium | Start WP-507 groundwork at M3; reuse `.CI` scripts as the reference. |
| 8 | **Untested areas** (Kick, FFZ, many dialogs) hide behaviour | Medium | Write recorded-payload tests; manual QA checklist in `PARITY.md`. |
| 9 | **Concurrency regressions** when replacing Qt thread affinity | Medium | ADR-005; single-owner actors; `tracing` spans; stress tests. |
| 10 | **AVIF/WebP decoding** needs native deps or pure-Rust coverage gaps | Low–Med | Decide in ADR (see §11); mirror C++'s "optional AVIF plugin" behaviour. |
| 11 | **Loss of upstream merges** | Medium | Track relevant upstream changes manually in `PARITY.md` until cutover. |
| 12 | **Licence compliance** (MIT + REUSE; sound files under `LicenseRef-fourtf-chatterino-sound-license`) | Low | Keep SPDX headers and `LICENSES/`; WP-001 adds a REUSE check to CI. |
| 13 | **GPUI limits** — young toolkit pinned at `=0.3.0`; some widgets, key-binding order and notification attention differ from Qt | Medium | Record each in `DEVIATIONS.md`; upgrade only deliberately; only `app-ui` depends on it. |
| 14 | **Coverage tables rot** while the C++ tree moves | Medium | Freeze policy (WP-006) + the Appendix G checker in CI; update rows in the same PR as the code. |

---

## 11. Open decisions and assumptions

| ADR | Decision | Status | Owner | Blocks |
|---|---|---|---|---|
| ADR-001 | UI toolkit: egui | **SUPERSEDED by ADR-014** | project owner | — |
| ADR-002 | Text stack: `cosmic-text` | **SUPERSEDED by ADR-014** | project owner | — |
| ADR-003 | Settings JSON compatibility + unknown-key preservation | **DECIDED** — extensible JSON tree; preserve unknown keys; versioned/idempotent migrations; nine backups; see `docs/rust-port/ADRs/ADR-003-settings.md` | project owner | WP-108, WP-308 |
| ADR-004 | Regex engine | **DECIDED** — PCRE2 semantics with per-feature UTF/UCP/caseless flags; see `docs/rust-port/ADRs/ADR-004-regex.md` | project owner | WP-304 |
| ADR-005 | State/concurrency model (§6.3) | PROPOSED | project owner | WP-103+ |
| ADR-006 | Repo layout (Cargo workspace at the repository root) | **DECIDED** — reusable libraries in flat `crates/`; executable packages in `apps/`; shared tools/docs/fixtures at workspace root | project owner | WP-001 |
| ADR-007 | Keep Twitch PubSub? | PROPOSED: keep it for channel point rewards and pinned messages, the only things that the C++ app still uses it for, without a login. It is one small module and easy to remove. Not checked: whether Twitch still runs the service | project owner | WP-406 |
| ADR-008 | Credential storage (mirror C++ vs OS keychain) | **OPEN** | project owner | WP-108, WP-403 |
| ADR-009 | `tools/chatterino-embed` | **ASSUMED dropped (needs confirmation)** | project owner | — |
| ADR-010 | Licensing: the Rust port stays **MIT**, original copyright/SPDX headers kept; dependencies must be MIT-compatible (enforced by `deny.toml`) | **DECIDED** | project owner | WP-001 |
| ADR-011 | Toolchain/MSRV/edition | PROPOSED: 1.101.0, edition 2024, pinned | project owner | WP-001 |
| ADR-012 | AVIF/WebP decode strategy | **DECIDED**: `image` for WebP; own HEIF reader + `re_rav1d` for AVIF | project owner | WP-105 |
| ADR-013 | **No hybrid**: no Qt/C++ widget layer and no cxx-qt stepping stone; the final app is Rust-only (§5.1) | **DECIDED** | project owner | WP-004, WP-202+ |
| ADR-014 | UI toolkit and text stack: **GPUI 0.3.0** | **DECIDED**; WP-004 gates signed off 2026-12-21 | project owner | WP-202+ |

**ADR format:** `docs/rust-port/ADRs/ADR-NNN-title.md` with *Context · Options · Decision · Consequences*. Agents may draft an ADR; only the project owner sets it to `DECIDED`.

---

## 12. Reference

### 12.1 Where to look in the C++ tree
- Coverage/parity: §13 and Appendices A–G (file owners, settings, commands, hotkeys, DGG events, tests, checker).
- Entry points: `src/main.cpp`, `src/RunGui.cpp`, `src/Application.{hpp,cpp}` (the `IApplication` interface lists every service).
- Message pipeline: `src/messages/MessageBuilder.cpp` → `MessageElement` → `layouts/*` → `widgets/helper/ChannelView.cpp`.
- DGG: `src/providers/dgg/` (`DggChatServer.hpp` documents the event handlers and threading contract).
- Twitch: `src/providers/twitch/` (+ `api/Helix.hpp`, `eventsub/`).
- Settings: `src/singletons/Settings.hpp`; DGG-specific settings live under `/x-dggerino/...`.
- Feature inventory: `CHANGELOG.md` (very large, the best source for PARITY.md), `CHANGELOG.c7.md`.
- Build/release knowledge: `.CI/`, `.github/workflows/`, `BUILDING_ON_*.md`, `docs/make-release.md`, `docs/make-beta.md`.

### 12.2 Glossary
- **DGG** — Destiny.gg, the chat platform this fork adds.
- **chat-gui** — DGG's web chat client; many C++ comments say "as chat-gui does" — it is the behavioural reference for DGG details.
- **Helix** — Twitch's REST API. **EventSub** — Twitch's websocket event API.
- **Sprite sheet / pose** — image strips and CSS-driven poses used by DGG emotes; baked into frames by `emote-css`.
- **Combo** — consecutive identical emote lines in DGG chat collapsed into a counter.
- **Split / Notebook** — a chat pane / the tab container holding split containers.

### 12.3 Suggested first moves for a new agent
1. Read §0–§3, the §7 tables and §7.1.
2. Pick one `IN PROGRESS` gap or a §7.1 finding; the WP's notes say what is missing.
3. Before adding UI, find it in the C++ source (§8.6).
4. Run the Appendix G checker against the C++ tree.

---

---

## 13. Coverage map and parity inventory (nothing missed)

> **Status:** generated from the archive `Dggerino-dgg` (2,000 files) and cross-checked by the script in Appendix G. This section **replaces the “build PARITY.md later” part of WP-002**: the inventories below *are* the parity checklist. Agents update status here (or in the generated `PARITY.md` once WP-002 splits it out) — they do not re-derive it.

### 13.1 How completeness is guaranteed

1. **Every file has exactly one owner.** Appendix A is an ordered rule table (first match wins; `**` = any depth, `{a,b}` = alternatives). The checker walks the tree and fails if any file matches no rule, if a rule references a WP or crate that does not exist in §4/§7, or if a rule matches nothing (stale).
2. **Every feature row has an owner.** Appendices B–F are extracted mechanically from the C++ (settings, commands, hotkey actions, DGG protocol events, tests). The checker re-extracts them from the tree and fails if the C++ has an item that is missing from the table — so a new setting/command/hotkey/test added to C++ during the freeze cannot be forgotten.
3. **Out-of-scope is explicit.** `tools/chatterino-embed` is a row with disposition `OUT`, not silently absent.
4. **WP-601 (parity audit)** passes only when the checker is green *and* every row below except WP-701's is `DONE` or has an accepted deviation.

### 13.2 Dispositions

| Code | Meaning |
|---|---|
| `PORT` | Behaviour is re-implemented in the named crate (WP). |
| `TEST` | A C++ test whose cases must be ported (§8) into the named crate. |
| `FIXTURE` | Data exported to `fixtures/` (WP-003). |
| `ASSET` | Binary/data asset carried over unchanged (or regenerated) for the named crate. |
| `REPLACED` | Qt/C++-only mechanism with no Rust counterpart; the owning WP must confirm no *behaviour* is lost. |
| `BUILD` | Build-system/tooling file replaced by Cargo/cargo-fmt/clippy equivalents. |
| `CI` | CI/packaging script to be re-created for the Rust build. |
| `DOCS` | Documentation to keep, rewrite, or harvest. |
| `VENDOR` | Vendored third-party code replaced by a crate. |
| `OUT` | Explicitly out of scope (§1.2). |

### 13.3 Coverage summary

Total files: **2000**. In scope or accounted for: **1989**. Out of scope (`OUT`): **11**. Unmapped: **0**.

| Disposition | Files |
|---|---|
| `PORT` | 1081 |
| `TEST` | 132 |
| `FIXTURE` | 262 |
| `ASSET` | 284 |
| `REPLACED` | 110 |
| `BUILD` | 44 |
| `CI` | 38 |
| `DOCS` | 31 |
| `VENDOR` | 7 |
| `OUT` | 11 |

Files and C++ lines (`.cpp/.hpp/.mm/.inc`) owned per work package (`-` = out of scope):

| WP | Files | C++ lines | Breakdown |
|---|---|---|---|
| - | 34 | 2,806 | OUT 11, REPLACED 23 |
| WP-001 | 91 | 2,829 | BUILD 35, CI 21, DOCS 6, REPLACED 18, TEST 10, VENDOR 1 |
| WP-002 | 3 | 0 | DOCS 3 |
| WP-003 | 255 | 407 | FIXTURE 252, PORT 3 |
| WP-101 | 61 | 8,062 | ASSET 1, PORT 37, REPLACED 3, TEST 15, VENDOR 5 |
| WP-102 | 39 | 4,972 | PORT 32, TEST 7 |
| WP-103 | 46 | 8,566 | PORT 37, REPLACED 2, TEST 7 |
| WP-104 | 5 | 11,006 | PORT 4, TEST 1 |
| WP-105 | 21 | 5,708 | ASSET 1, FIXTURE 1, PORT 15, TEST 4 |
| WP-106 | 25 | 4,082 | PORT 19, TEST 6 |
| WP-107 | 11 | 7,256 | PORT 10, TEST 1 |
| WP-108 | 31 | 6,263 | PORT 30, REPLACED 1 |
| WP-201 | 11 | 3,949 | PORT 9, TEST 2 |
| WP-202 | 214 | 8,482 | ASSET 157, BUILD 6, DOCS 1, PORT 50 |
| WP-203 | 17 | 7,037 | PORT 16, TEST 1 |
| WP-301 | 44 | 14,104 | PORT 42, TEST 2 |
| WP-302 | 13 | 5,699 | PORT 10, TEST 3 |
| WP-303 | 120 | 13,045 | ASSET 2, PORT 116, TEST 2 |
| WP-304 | 102 | 11,506 | PORT 97, TEST 5 |
| WP-305 | 73 | 9,256 | PORT 70, TEST 3 |
| WP-306 | 30 | 2,686 | ASSET 5, PORT 23, TEST 2 |
| WP-307 | 14 | 3,367 | PORT 14 |
| WP-308 | 5 | 734 | PORT 4, TEST 1 |
| WP-401 | 12 | 5,041 | PORT 10, TEST 2 |
| WP-402 | 5 | 6,605 | PORT 4, TEST 1 |
| WP-403 | 6 | 1,652 | PORT 6 |
| WP-404 | 28 | 9,713 | PORT 25, TEST 3 |
| WP-405 | 178 | 14,851 | DOCS 1, PORT 86, REPLACED 63, TEST 28 |
| WP-406 | 17 | 1,308 | PORT 16, TEST 1 |
| WP-407 | 51 | 6,042 | PORT 49, TEST 2 |
| WP-408 | 25 | 1,628 | ASSET 4, PORT 20, TEST 1 |
| WP-409 | 52 | 5,307 | PORT 52 |
| WP-410 | 22 | 7,281 | ASSET 2, PORT 20 |
| WP-411 | 2 | 293 | PORT 2 |
| WP-501 | 119 | 8,029 | ASSET 80, PORT 39 |
| WP-502 | 2 | 323 | PORT 2 |
| WP-503 | 13 | 2,373 | PORT 12, TEST 1 |
| WP-504 | 5 | 1,199 | PORT 4, TEST 1 |
| WP-505 | 11 | 1,369 | PORT 10, TEST 1 |
| WP-506 | 30 | 2,119 | PORT 26, TEST 4 |
| WP-507 | 50 | 0 | ASSET 30, BUILD 1, CI 17, DOCS 2 |
| WP-602 | 12 | 0 | DOCS 12 |
| WP-701 | 95 | 12,120 | ASSET 2, BUILD 2, DOCS 6, FIXTURE 9, PORT 60, TEST 15, VENDOR 1 |

WPs in §7 with **no** file rows (work that is not tied to a C++ file): WP-004, WP-005, WP-006, WP-007, WP-109, WP-204, WP-205, WP-309, WP-601, WP-603.

### 13.4 Gaps found in the original crate map (§4.3) — now resolved

The coverage pass found C++ areas that §4.3 did not name. They are owned as follows (see Appendix A for the rules):

| C++ path | Owner | Note |
|---|---|---|
| `src/messages/search/*` (9 predicate types) | `chat-rules`, WP-305 | Message search (`SearchPopup` UI is WP-203) |
| `src/messages/MessageBuilder.*` | `chat-model`, WP-404 | Generic builder; DGG/Kick/EventSub builders stay with their providers |
| `src/controllers/emotes/EmoteController.*` | `chat-rules`, WP-305 | |
| `src/controllers/pings/*` (muted channels) | `chat-rules`, WP-306 | |
| `src/util/CustomPlayer.*` | `platform`, WP-506 | Custom stream player launch |
| `src/util/ImageUploader.*` + `singletons/ImageUploader.*` | `platform`, WP-504 | Two copies of the area |
| `src/singletons/helper/GifTimer.*` | `chat-images`, WP-105 | The shared animation clock |
| `src/providers/NetworkConfigurationProvider.*` | `chat-net`, WP-102 | Proxy configuration |
| `src/providers/IvrApi.*` | `emote-providers`, WP-408 | |
| `src/widgets/helper/{EditableModelView,ColorInput,…}` | `app-ui`, WP-303 | Table/colour widgets used by settings pages |
| `tests/src/{ColorInput,Contributors,AccessGuard,QMagicEnum}.cpp` | WP-303 / WP-101 | Not in the §4.3 test list |
| `benchmarks/**` (10 files) | per-crate `criterion` benches | WP-001 sets up the harness |
| `mocks/**` | traits + test doubles per crate | Replaces `IApplication` mocks |

### 13.5 Other inventories (hand-verified against the code)

**Command-line arguments** (`src/common/Args.cpp`, WP-108): `-h/--help`, `-V/--version`, `-v/--verbose`, `-c/--channels`, `-a/--activate`, `--login <user>`, `--safe-mode`, `--use-old-scaling`, `--portable`, `--portable-dir <dir>`, `--use-local-eventsub`; hidden: `--crash-recovery`, `--cr-exception-code`, `--cr-exception-message`, `--parent-window`, `--x-attach-split-to-window`. (`--safe-mode` also disables plugins in C++; that part is WP-701.)

**Environment variables** (WP-108 unless noted): `CHATTERINO2_RECENT_MESSAGES_URL`, `CHATTERINO2_LINK_RESOLVER_URL`, `CHATTERINO2_TWITCH_SERVER_HOST`, `CHATTERINO2_TWITCH_SERVER_PORT`, `CHATTERINO2_TWITCH_SERVER_SECURE`, `CHATTERINO2_PROXY_URL`, `CHATTERINO_LOG_TO_FILE`, `CHATTERINO_HTTP_ALWAYS_SHOW_REQUEST_BODY` (WP-102), `CHATTERINO_DGG_SITE` and `CHATTERINO_DGG_LOGS` (WP-107), `XDG_CONFIG_HOME/XDG_CONFIG_DIRS/XDG_DATA_HOME/XDG_DATA_DIRS/XDG_CURRENT_DESKTOP` (WP-506), `QT_LOGGING_RULES`/`QT_WIN_DEBUG_CONSOLE` (Qt-only; map to `RUST_LOG`/console attach).

**Message flags** (`src/messages/MessageFlag.hpp`, 52 flags, WP-103; DGG-specific ones `DggSubscription, DggGift, DggDonation, DggSpotlight, DggBroadcast, DggXPost, DggVestaboard` are exercised by WP-107): None, System, Timeout, Highlighted, DoNotTriggerNotification, Centered, Disabled, DisableCompactEmotes, Collapsed, ConnectedMessage, DisconnectedMessage, Untimeout, PubSub, Subscription, DoNotLog, AutoMod, RecentMessage, Whisper, Debug, Similar, RedeemedHighlight, RedeemedChannelPointReward, ShowInMentions, FirstMessage, ReplyMessage, SubscribedThread, CheerMessage, LiveUpdatesAdd, LiveUpdatesRemove, LiveUpdatesUpdate, AutoModOffendingMessageHeader, AutoModOffendingMessage, LowTrustUsers, RestrictedMessage, MonitoredMessage, Action, SharedMessage, AutoModBlockedTerm, ClearChat, EventSub, ModerationAction, InvalidReplyTarget, WatchStreak, Announcement, UncategorizedNotification, AsciiArt, DggSubscription, DggGift, DggDonation, DggSpotlight, DggBroadcast, DggXPost, DggVestaboard.

**Highlight types** (`controllers/highlights/types/`, WP-304): AnnouncementsHighlight, AnyHighlight, AutomodCaughtHighlight, BadgeHighlight, ChannelPointsHighlight, DggEventHighlight, FilterHighlight, FirstMessageHighlight, InvalidHighlight, LowTrustUserHighlight, MessageHighlight, SubscribedThreadHighlight, SubscriptionsHighlight, UncategorizedNotificationHighlight, UserHighlight, WatchStreakHighlight, WhispersHighlight, YourMessagesHighlight, YourUsernameHighlight.

**Settings pages** (WP-303; `PluginsPage` is WP-701): AboutPage, AccountsPage, CommandPage, ExternalToolsPage, FiltersPage, GeneralPage, HighlightingPage, IgnoresPage, ModerationPage, NicknamesPage, NotificationPage.

**Dialogs/popups** (`src/widgets/dialogs/`, owner per Appendix A): BadgePickerDialog, ChannelFilterEditorDialog, ColorPickerDialog, DggLoginPage, EditHotkeyDialog, EditUserNotesDialog, EmotePopup, KickLoginPage, LastRunCrashDialog, LoginDialog, QualityPopup, ReplyThreadPopup, RestoreBackupsDialog, SelectChannelDialog, SelectChannelFiltersDialog, SettingsDialog, StreamLinkErrorPopup, UpdateDialog, UserInfoPopup, WelcomeDialog; plus font dialog widgets (`dialogs/font/*`) and the quick switcher (`dialogs/switcher/*`).

**Platform behaviours** (each needs an explicit test or manual-QA line in its WP):

| Behaviour | C++ source | Owner |
|---|---|---|
| Single instance / IPC | `util/IpcQueue`, `RunGui` | WP-503 |
| Browser-extension native messaging + manifest install | `singletons/NativeMessaging`, `BrowserExtension` | WP-503 |
| Attach split to foreign window / frameless embed / overlay window | `widgets/{AttachedWindow,FramelessEmbedWindow,OverlayWindow}` | WP-503 |
| Crash handler + crash-recovery relaunch + last-run dialog | `singletons/CrashHandler`, `Args`, `LastRunCrashDialog` | WP-505 |
| Auto-update check/download/apply | `singletons/Updates`, `UpdateDialog` | WP-505 |
| Self check, settings backup/restore | `util/SelfCheck`, `util/Backup`, `RestoreBackupsDialog` | WP-505 / WP-308 |
| Desktop toasts / notifications | `singletons/Toasts` (WinToast, libnotify) | WP-306 |
| Sounds (miniaudio backend, null backend, custom sound files) | `controllers/sound/*` | WP-306 |
| Clipboard | `util/Clipboard` | WP-506 |
| Streamlink / custom player / incognito browser launch | `util/{StreamLink,CustomPlayer,IncognitoBrowser}` | WP-506 |
| XDG desktop file/directory/mime handling | `util/XDG*` | WP-506 |
| macOS and Windows helpers, console attach, Unix signals, thread naming | `util/{MacOsHelpers,WindowsHelper,AttachToConsole,UnixSignalHandler,RenameThread}` | WP-506 |
| Image uploader (paste/drag) | `singletons/ImageUploader`, `util/ImageUploader` | WP-504 |
| Spellcheck dictionaries | `controllers/spellcheck/SpellChecker` | WP-502 |
| Proxy / network configuration | `providers/NetworkConfigurationProvider` | WP-102 |
| Streamer mode (hide on detected streaming software) | `singletons/StreamerMode` | WP-108 |
| Portable mode | `Args`, `Paths` | WP-108 |
| High-DPI / legacy scaling | `--use-old-scaling`, `uiScale` | WP-202 |

**Not yet inventoried by script:** the 1,396 user-facing entries in `CHANGELOG.md` / `CHANGELOG.c7.md` and `README.md` feature claims. WP-002 is narrowed to *this* job: map each changelog line to an existing row in this section (or add a row), then mark rows `TODO/DONE`. The file/setting/command/hotkey/test inventories above do not depend on it.

---

## Appendix A — File ownership rules (complete)

Ordered; first matching row wins. Parsed by the checker between the markers. `Files` is the count matched at generation time.

<!-- coverage-rules:start -->
| Glob | Crate | WP | Disp | Files | Note |
|---|---|---|---|---|---|
| `src/controllers/plugins/**` | - | WP-701 | PORT | 56 | Lua plugin system; crate chosen in WP-701 |
| `src/widgets/PluginRepl.*` | app-ui | WP-701 | PORT | 2 | Lua plugin REPL |
| `src/widgets/settingspages/PluginsPage.*` | app-ui | WP-701 | PORT | 2 | Lua plugin settings page |
| `tests/lua/**` | - | WP-701 | TEST | 10 | Lua plugin tests |
| `tests/src/Plugins.cpp` | - | WP-701 | TEST | 1 | Lua plugin tests |
| `tests/src/controllers/plugins/**` | - | WP-701 | TEST | 4 | Lua plugin test helpers |
| `tests/snapshots/PluginMessageCtor/**` | fixtures | WP-701 | FIXTURE | 9 | Lua plugin snapshots |
| `docs/lua-meta/**` | - | WP-701 | DOCS | 2 | Lua plugin docs |
| `docs/wip-plugins.md` | - | WP-701 | DOCS | 1 | Lua plugin docs |
| `docs/chatterino.d.ts` | - | WP-701 | DOCS | 1 | Lua plugin typings |
| `docs/plugin-info.schema.json` | - | WP-701 | DOCS | 1 | Lua plugin schema |
| `docs/resources/window-graph.lua` | - | WP-701 | DOCS | 1 | Lua plugin doc helper |
| `scripts/make_luals_meta.py` | - | WP-701 | BUILD | 1 | Generates Lua meta files |
| `lib/lua/**` | - | WP-701 | VENDOR | 1 | Lua submodule dir |
| `cmake/FindSol2.cmake` | - | WP-701 | BUILD | 1 | Lua binding lib |
| `resources/settings/plugins.svg` | app-ui | WP-701 | ASSET | 1 | Plugins settings page icon |
| `resources/licenses/lua.txt` | app-ui | WP-701 | ASSET | 1 | Lua licence |
| `tools/chatterino-embed/**` | - | - | OUT | 11 | ADR-009 (assumed dropped, needs confirmation) |
| `src/main.cpp` | app-core | WP-108 | PORT | 1 |  |
| `src/RunGui.*` | app-core | WP-108 | PORT | 2 |  |
| `src/Application.*` | app-core | WP-108 | PORT | 2 | service wiring -> AppContext |
| `src/BrowserExtension.*` | platform | WP-503 | PORT | 2 |  |
| `src/PrecompiledHeader.hpp` | - | WP-001 | REPLACED | 1 | C++ build detail |
| `src/ForwardDecl.hpp` | - | WP-001 | REPLACED | 1 | C++ build detail |
| `src/CMakeLists.txt` | - | WP-001 | BUILD | 1 | replaced by Cargo manifests |
| `src/debug/AssertInGuiThread.*` | - | WP-108 | REPLACED | 1 | thread contract -> ADR-005 |
| `src/debug/Benchmark.*` | chat-util | WP-101 | PORT | 2 | timing helper -> tracing spans |
| `src/common/network/**` | chat-net | WP-102 | PORT | 14 |  |
| `src/common/websockets/**` | chat-net | WP-102 | PORT | 10 |  |
| `src/common/Channel.*` | chat-model | WP-103 | PORT | 2 |  |
| `src/common/ChannelChatters.*` | chat-model | WP-103 | PORT | 2 |  |
| `src/common/ChatterSet.*` | chat-model | WP-103 | PORT | 2 |  |
| `src/common/SignalVector*` | chat-model | WP-103 | PORT | 2 | change-notifying collection (+ Qt model adapter in app-ui, WP-303) |
| `src/common/LinkParser.*` | chat-util | WP-101 | PORT | 2 |  |
| `src/common/Aliases.hpp` | chat-util | WP-101 | PORT | 1 |  |
| `src/common/FlagsEnum.hpp` | chat-util | WP-101 | PORT | 1 | -> bitflags |
| `src/common/Args.*` | app-core | WP-108 | PORT | 2 |  |
| `src/common/Env.*` | app-core | WP-108 | PORT | 2 |  |
| `src/common/Modes.*` | app-core | WP-108 | PORT | 2 |  |
| `src/common/Version.*` | app-core | WP-108 | PORT | 2 |  |
| `src/common/WindowDescriptors.*` | app-core | WP-301 | PORT | 2 | layout persistence |
| `src/common/ChatterinoSetting.*` | app-core | WP-108 | PORT | 2 | reactive setting type |
| `src/common/StreamerModeSetting.hpp` | app-core | WP-108 | PORT | 1 |  |
| `src/common/QLogging.*` | app-core | WP-108 | PORT | 2 | -> tracing targets |
| `src/common/ProviderId.hpp` | chat-model | WP-103 | PORT | 1 |  |
| `src/common/enums/**` | chat-model | WP-103 | PORT | 3 | shared enums |
| `src/common/LastMessageLineStyle.hpp` | chat-layout | WP-201 | PORT | 1 |  |
| `src/common/ThumbnailPreviewMode.hpp` | app-ui | WP-203 | PORT | 1 |  |
| `src/common/TimeoutStackStyle.hpp` | app-ui | WP-203 | PORT | 1 |  |
| `src/common/Common.hpp` | chat-model | WP-103 | PORT | 1 |  |
| `src/common/Atomic.hpp` | - | WP-103 | REPLACED | 1 | Arc/ArcSwap |
| `src/common/UniqueAccess.hpp` | - | WP-103 | REPLACED | 1 | Mutex wrapper; ADR-005 |
| `src/common/Literals.hpp` | - | WP-101 | REPLACED | 1 | Qt string literals |
| `src/common/Outcome.hpp` | - | WP-101 | REPLACED | 1 | Result |
| `src/messages/layouts/**` | chat-layout | WP-201 | PORT | 8 |  |
| `src/messages/search/**` | chat-rules | WP-305 | PORT | 17 | search predicates used by SearchPopup (not in original crate map) |
| `src/messages/MessageBuilder.*` | chat-model | WP-404 | PORT | 2 | generic builder; DGG/Kick/EventSub builders live with providers |
| `src/messages/Image.*` | chat-images | WP-105 | PORT | 2 |  |
| `src/messages/ImageSet.*` | chat-images | WP-105 | PORT | 2 |  |
| `src/messages/ApngDecoder.*` | chat-images | WP-105 | PORT | 2 |  |
| `src/messages/SpriteSheet.*` | chat-images | WP-105 | PORT | 2 |  |
| `src/messages/AsciiArt.*` | chat-util | WP-101 | PORT | 2 |  |
| `src/messages/**` | chat-model | WP-103 | PORT | 19 |  |
| `src/util/serialize/**` | chat-util | WP-101 | PORT | 2 | serialize helpers (UtilSerializeList test) |
| `src/util/{FormatTime,FuzzyConvert,ExponentialBackoff,RatelimitBucket,Helpers,IrcHelpers,CancellationToken,OnceFlag,FilesystemHelpers,CombinePath,DistanceBetweenPoints,TypeName,Variant,SharedPtrElementLess,WeakPtrHelpers,DebugCount,SampleData}.*` | chat-util | WP-101 | PORT | 25 |  |
| `src/util/Twitch.*` | chat-util | WP-404 | PORT | 2 | has Twitch tests (UtilTwitch) |
| `src/util/TabHistory.*` | chat-util | WP-301 | PORT | 2 |  |
| `src/util/BadgeRegistry.*` | chat-util | WP-101 | PORT | 2 |  |
| `src/util/MultiChannel*` | chat-util | WP-301 | PORT | 3 |  |
| `src/util/DisplayBadge.*` | chat-model | WP-103 | PORT | 2 |  |
| `src/util/ChannelHelpers.hpp` | chat-model | WP-103 | PORT | 1 |  |
| `src/util/VectorMessageSink.*` | chat-model | WP-103 | PORT | 2 |  |
| `src/util/Expected.hpp` | - | WP-101 | REPLACED | 1 | Result |
| `src/util/HttpServer.*` | chat-net | WP-102 | PORT | 2 |  |
| `src/util/LoadPixmap.*` | chat-images | WP-105 | PORT | 2 |  |
| `src/util/ImageUploader.*` | platform | WP-504 | PORT | 2 |  |
| `src/util/Clipboard.*` | platform | WP-506 | PORT | 2 |  |
| `src/util/StreamLink.*` | platform | WP-506 | PORT | 2 |  |
| `src/util/IncognitoBrowser.*` | platform | WP-506 | PORT | 2 |  |
| `src/util/IpcQueue.*` | platform | WP-503 | PORT | 2 |  |
| `src/util/XDG*` | platform | WP-506 | PORT | 6 |  |
| `src/util/UnixSignalHandler.*` | platform | WP-506 | PORT | 2 |  |
| `src/util/WindowsHelper.*` | platform | WP-506 | PORT | 2 |  |
| `src/util/MacOsHelpers.*` | platform | WP-506 | PORT | 2 |  |
| `src/util/AttachToConsole.*` | platform | WP-506 | PORT | 2 |  |
| `src/util/SelfCheck.*` | platform | WP-505 | PORT | 2 |  |
| `src/util/Backup.*` | platform | WP-308 | PORT | 2 |  |
| `src/util/RenameThread.*` | platform | WP-506 | PORT | 2 |  |
| `src/util/CustomPlayer.*` | platform | WP-506 | PORT | 2 | custom stream player launch (not in original crate map) |
| `src/util/WidgetHelpers.*` | app-ui | WP-202 | PORT | 2 |  |
| `src/util/LayoutHelper.*` | app-ui | WP-202 | PORT | 2 |  |
| `src/util/{FunctionEventFilter,LayoutCreator,StandardItemHelper,RemoveScrollAreaBackground,QCompareTransparent,QMagicEnum,QMagicEnumQJsonValue,QMagicEnumTagged,QStringHash,QByteArrayBuffer,RapidJsonSerializeQSize,RapidJsonSerializeQString,RapidJsonSerializeQStringView,RapidjsonHelpers,BoostJsonWrap,PostToThread,SignalListener,ThreadGuard,AbandonObject,FunctionRef}.*` | - | - | REPLACED | 23 | Qt/rapidjson-only helper; no Rust equivalent needed (FunctionRef -> closures) |
| `src/singletons/Settings.*` | app-core | WP-108 | PORT | 2 | 249 settings -> Appendix B |
| `src/singletons/Paths.*` | app-core | WP-108 | PORT | 2 |  |
| `src/singletons/Logging.*` | app-core | WP-306 | PORT | 2 |  |
| `src/singletons/FileLogger.*` | app-core | WP-306 | PORT | 2 |  |
| `src/singletons/helper/LoggingChannel.*` | app-core | WP-306 | PORT | 2 |  |
| `src/singletons/helper/GifTimer.*` | chat-images | WP-105 | PORT | 2 | shared animation clock |
| `src/singletons/StreamerMode.*` | app-core | WP-108 | PORT | 2 |  |
| `src/singletons/WindowManager.*` | app-ui | WP-301 | PORT | 2 |  |
| `src/singletons/Theme.*` | app-ui | WP-202 | PORT | 2 |  |
| `src/singletons/Fonts.*` | app-ui | WP-202 | PORT | 2 |  |
| `src/singletons/Resources.*` | app-ui | WP-202 | PORT | 2 |  |
| `src/singletons/Toasts.*` | platform | WP-306 | PORT | 2 |  |
| `src/singletons/Updates.*` | platform | WP-505 | PORT | 2 |  |
| `src/singletons/CrashHandler.*` | platform | WP-505 | PORT | 2 |  |
| `src/singletons/NativeMessaging.*` | platform | WP-503 | PORT | 2 |  |
| `src/singletons/ImageUploader.*` | platform | WP-504 | PORT | 2 |  |
| `src/controllers/accounts/**` | app-core | WP-108 | PORT | 6 |  |
| `src/controllers/logging/**` | app-core | WP-306 | PORT | 4 |  |
| `src/controllers/userdata/**` | chat-rules | WP-304 | PORT | 3 |  |
| `src/controllers/highlights/types/DggEventHighlight.hpp` | dgg | WP-304 | PORT | 1 |  |
| `src/controllers/highlights/**` | chat-rules | WP-304 | PORT | 56 | incl. ConfigureDialog model parts; UI in WP-303 |
| `src/controllers/ignores/**` | chat-rules | WP-304 | PORT | 6 |  |
| `src/controllers/nicknames/**` | chat-rules | WP-304 | PORT | 3 |  |
| `src/controllers/filters/**` | chat-rules | WP-304 | PORT | 28 | filter expression language |
| `src/controllers/hotkeys/**` | chat-rules | WP-305 | PORT | 11 | 76 actions -> Appendix D |
| `src/controllers/commands/builtin/twitch/**` | twitch-chat | WP-409 | PORT | 52 |  |
| `src/controllers/commands/builtin/kick/**` | kick | WP-501 | PORT | 4 |  |
| `src/controllers/commands/builtin/chatterino/**` | chat-rules | WP-305 | PORT | 2 | debug commands |
| `src/controllers/commands/builtin/Misc.*` | chat-rules | WP-305 | PORT | 2 |  |
| `src/controllers/commands/**` | chat-rules | WP-305 | PORT | 9 | command framework |
| `src/controllers/moderationactions/**` | chat-rules | WP-305 | PORT | 4 |  |
| `src/controllers/completion/**` | chat-rules | WP-305 | PORT | 23 |  |
| `src/controllers/emotes/**` | chat-rules | WP-305 | PORT | 2 | EmoteController (not in original crate map) |
| `src/controllers/pings/**` | chat-rules | WP-306 | PORT | 2 | muted channels |
| `src/controllers/notifications/**` | chat-rules | WP-306 | PORT | 4 |  |
| `src/controllers/sound/**` | platform | WP-306 | PORT | 5 |  |
| `src/controllers/spellcheck/**` | platform | WP-502 | PORT | 2 |  |
| `src/controllers/twitch/**` | twitch-chat | WP-411 | PORT | 2 | TwitchLiveController |
| `src/providers/dgg/DggEmoteCss.*` | emote-css | WP-104 | PORT | 2 |  |
| `src/providers/dgg/DggCssAnimation.*` | emote-css | WP-104 | PORT | 2 |  |
| `src/providers/dgg/DggRainbowPaint.*` | app-ui | WP-307 | PORT | 2 |  |
| `src/providers/dgg/{DggFrame,DggWebSocket,DggLiveSocket,DggManifest,DggAssets,DggStream,DggMentions,DggAccount,DggAccountManager,DggFlairs}.*` | dgg | WP-106 | PORT | 19 |  |
| `src/providers/dgg/**` | dgg | WP-107 | PORT | 10 |  |
| `src/providers/twitch/api/**` | twitch-helix | WP-402 | PORT | 4 |  |
| `src/providers/twitch/eventsub/**` | twitch-eventsub | WP-405 | PORT | 12 |  |
| `src/providers/twitch/{PubSub*,pubsubmessages}/**` | twitch-chat | WP-406 | PORT | 11 | conditional on ADR-007 |
| `src/providers/twitch/PubSub*` | twitch-chat | WP-406 | PORT | 5 | conditional on ADR-007 |
| `src/providers/twitch/{IrcMessageHandler,TwitchIrc,TwitchIrcServer,TwitchReadConnectionPool}.*` | twitch-irc | WP-401 | PORT | 8 |  |
| `src/providers/twitch/TwitchAccount*` | twitch-chat | WP-403 | PORT | 4 |  |
| `src/providers/twitch/**` | twitch-chat | WP-404 | PORT | 21 |  |
| `src/providers/irc/**` | twitch-irc | WP-401 | PORT | 2 |  |
| `src/providers/kick/**` | kick | WP-501 | PORT | 29 |  |
| `src/providers/{seventv,bttv,ffz}/**` | emote-providers | WP-407 | PORT | 49 |  |
| `src/providers/{pronouns,recentmessages,links,chatterino,colors,IvrApi}/**` | emote-providers | WP-408 | PORT | 18 |  |
| `src/providers/IvrApi.*` | emote-providers | WP-408 | PORT | 2 |  |
| `src/providers/emoji/**` | chat-images | WP-105 | PORT | 3 |  |
| `src/providers/liveupdates/**` | chat-net | WP-102 | PORT | 4 |  |
| `src/providers/NetworkConfigurationProvider.*` | chat-net | WP-102 | PORT | 2 | proxy config |
| `src/widgets/settingspages/**` | app-ui | WP-303 | PORT | 33 |  |
| `src/widgets/dialogs/{SettingsDialog,font,ColorPickerDialog,BadgePickerDialog,EditHotkeyDialog,EditUserNotesDialog,ChannelFilterEditorDialog,SelectChannelFiltersDialog,WelcomeDialog}*` | app-ui | WP-303 | PORT | 17 |  |
| `src/widgets/dialogs/font/**` | app-ui | WP-303 | PORT | 14 |  |
| `src/widgets/dialogs/switcher/**` | app-ui | WP-301 | PORT | 11 | quick switcher |
| `src/widgets/dialogs/{DggLoginPage}.*` | app-ui | WP-307 | PORT | 2 |  |
| `src/widgets/dialogs/KickLoginPage.*` | app-ui | WP-501 | PORT | 2 |  |
| `src/widgets/dialogs/LoginDialog.*` | app-ui | WP-403 | PORT | 2 |  |
| `src/widgets/dialogs/RestoreBackupsDialog.*` | app-ui | WP-308 | PORT | 2 |  |
| `src/widgets/dialogs/{LastRunCrashDialog,UpdateDialog}.*` | app-ui | WP-505 | PORT | 4 |  |
| `src/widgets/dialogs/StreamLinkErrorPopup.*` | app-ui | WP-506 | PORT | 2 |  |
| `src/widgets/dialogs/{EmotePopup,QualityPopup,ReplyThreadPopup,SelectChannelDialog,UserInfoPopup}.*` | app-ui | WP-410 | PORT | 10 |  |
| `src/widgets/splits/{DggPinnedBanner,DggPollBanner}.*` | app-ui | WP-307 | PORT | 4 |  |
| `src/widgets/splits/KickPredictionWidget.*` | app-ui | WP-501 | PORT | 2 |  |
| `src/widgets/splits/{InputCompletionItem,InputCompletionPopup,InputHighlighter,SplitInput}.*` | app-ui | WP-302 | PORT | 8 |  |
| `src/widgets/splits/{PinnedMessageWidget,SplitBanner}.*` | app-ui | WP-410 | PORT | 4 |  |
| `src/widgets/splits/**` | app-ui | WP-301 | PORT | 13 |  |
| `src/widgets/helper/{ChannelView,MessageView,ScrollbarHighlight,SearchPopup,DebugPopup,InvisibleSizeGrip}.*` | app-ui | WP-203 | PORT | 12 |  |
| `src/widgets/helper/{NotebookTab,MicroNotebook,SizedNotebook}.*` | app-ui | WP-301 | PORT | 6 |  |
| `src/widgets/helper/{DggAccountSwitchWidget}.*` | app-ui | WP-307 | PORT | 2 |  |
| `src/widgets/helper/KickAccountSwitchWidget.*` | app-ui | WP-501 | PORT | 2 |  |
| `src/widgets/helper/LiveIndicator.*` | app-ui | WP-410 | PORT | 2 |  |
| `src/widgets/helper/ResizingTextEdit.*` | app-ui | WP-302 | PORT | 2 |  |
| `src/widgets/helper/**` | app-ui | WP-303 | PORT | 40 | table/model view helpers, colour widgets, delegates |
| `src/widgets/listview/**` | app-ui | WP-303 | PORT | 8 |  |
| `src/widgets/layout/**` | app-ui | WP-202 | PORT | 2 |  |
| `src/widgets/buttons/**` | app-ui | WP-202 | PORT | 20 |  |
| `src/widgets/{BaseWidget,BaseWindow,BasePopup,DraggablePopup,Label,MarkdownLabel,TooltipWidget,TooltipEntryWidget,Window}.*` | app-ui | WP-202 | PORT | 18 |  |
| `src/widgets/Scrollbar.*` | app-ui | WP-203 | PORT | 2 |  |
| `src/widgets/Notebook*` | app-ui | WP-301 | PORT | 3 |  |
| `src/widgets/{AccountSwitchPopup,AccountSwitchWidget}.*` | app-ui | WP-303 | PORT | 4 |  |
| `src/widgets/{DggEmbedsWindow,DggViewerListWidget}.*` | app-ui | WP-307 | PORT | 4 |  |
| `src/widgets/{ChatterListWidget,FollowedChannelsWindow}.*` | app-ui | WP-410 | PORT | 4 |  |
| `src/widgets/{AttachedWindow,FramelessEmbedWindow,OverlayWindow}.*` | app-ui | WP-503 | PORT | 6 |  |
| `tests/snapshots/{EventSub,IrcMessageHandler,Settings,ImageUploader}/**` | fixtures | WP-003 | FIXTURE | 244 |  |
| `tests/snapshots/REUSE.toml` | fixtures | WP-003 | FIXTURE | 1 |  |
| `tests/src/DggEmoteCss.cpp` | emote-css | WP-104 | TEST | 1 |  |
| `tests/src/Dgg{Account,Frame,LiveSocket,Manifest,Mentions,Stream}.cpp` | dgg | WP-106 | TEST | 6 |  |
| `tests/src/{Dgg*}.cpp` | dgg | WP-107 | TEST | 1 |  |
| `tests/src/{FormatTime,ExponentialBackoff,RatelimitBucket,Helpers,IrcHelpers,UtilSerializeList,LinkParser,AsciiArt,CancellationToken,OnceFlag,FlagsEnum,Aliases,FunctionRef,QMagicEnum,AccessGuard}.cpp` | chat-util | WP-101 | TEST | 15 |  |
| `tests/src/{UtilTwitch,TwitchChannel,TwitchUserColor}.cpp` | twitch-chat | WP-404 | TEST | 3 |  |
| `tests/src/TabHistory.cpp` | chat-util | WP-301 | TEST | 1 |  |
| `tests/src/{NetworkCommon,NetworkRequest,NetworkResult,WebSocketPool,BalancedResolverResults,BasicPubSub}.cpp` | chat-net | WP-102 | TEST | 6 |  |
| `tests/src/NetworkHelpers.hpp` | chat-net | WP-102 | TEST | 1 | test helper |
| `tests/src/{ChannelChatters,ChatterSet,ChannelHelpers,LimitedQueue,MessageSimilarity,Selection,SignalVector}.cpp` | chat-model | WP-103 | TEST | 7 |  |
| `tests/src/{Image,ApngDecoder,SpriteSheet,Emojis}.cpp` | chat-images | WP-105 | TEST | 4 |  |
| `tests/src/ApngDecoderFixtures.inc` | fixtures | WP-105 | FIXTURE | 1 | APNG vectors |
| `tests/src/{MessageLayout,MessageLayoutContainer}.cpp` | chat-layout | WP-201 | TEST | 2 |  |
| `tests/src/{IrcMessageHandler,TwitchIrc}.cpp` | twitch-irc | WP-401 | TEST | 2 |  |
| `tests/src/Helix.cpp` | twitch-helix | WP-402 | TEST | 1 |  |
| `tests/src/EventSubMessages.cpp` | twitch-eventsub | WP-405 | TEST | 1 |  |
| `tests/src/TwitchPubSubClient.cpp` | twitch-chat | WP-406 | TEST | 1 | conditional on ADR-007 |
| `tests/src/{SeventvEventAPI,BttvLiveUpdates}.cpp` | emote-providers | WP-407 | TEST | 2 |  |
| `tests/src/LinkInfo.cpp` | emote-providers | WP-408 | TEST | 1 |  |
| `tests/src/{Filters,HighlightCommon,HighlightController,HighlightOutcome,IgnoreController}.cpp` | chat-rules | WP-304 | TEST | 5 |  |
| `tests/src/{Hotkeys,Commands,ModerationAction}.cpp` | chat-rules | WP-305 | TEST | 3 |  |
| `tests/src/{HighlightSounds,NotificationController}.cpp` | chat-rules | WP-306 | TEST | 2 |  |
| `tests/src/InputCompletion.cpp` | chat-rules | WP-302 | TEST | 1 |  |
| `tests/src/{SplitInput,InputHighlighter}.cpp` | app-ui | WP-302 | TEST | 2 |  |
| `tests/src/{Scrollbar}.cpp` | app-ui | WP-203 | TEST | 1 |  |
| `tests/src/NotebookTab.cpp` | app-ui | WP-301 | TEST | 1 |  |
| `tests/src/Settings.cpp` | app-core | WP-308 | TEST | 1 |  |
| `tests/src/Updates.cpp` | platform | WP-505 | TEST | 1 |  |
| `tests/src/{NativeMessaging}.cpp` | platform | WP-503 | TEST | 1 |  |
| `tests/src/ImageUploader.cpp` | platform | WP-504 | TEST | 1 |  |
| `tests/src/{IncognitoBrowser,XDGDesktopFile,XDGDirectory,XDGHelper}.cpp` | platform | WP-506 | TEST | 4 |  |
| `tests/src/{ColorInput,Contributors}.cpp` | app-ui | WP-303 | TEST | 2 | colour input widget / About-page contributors |
| `tests/src/{Test,main}.cpp` | - | WP-001 | REPLACED | 2 | gtest harness -> cargo test |
| `tests/src/{Test.hpp,SignalSpy.hpp}` | - | WP-001 | REPLACED | 2 | gtest helpers |
| `tests/src/lib/**` | fixtures | WP-003 | FIXTURE | 2 | snapshot loader -> insta/fixtures loader |
| `tests/resources/**` | fixtures | WP-003 | FIXTURE | 2 |  |
| `tests/{CMakeLists.txt,docker-compose.yml,.clang-tidy}` | - | WP-001 | BUILD | 3 |  |
| `tests/README.md` | - | WP-602 | DOCS | 1 |  |
| `mocks/include/mocks/**` | - | WP-001 | REPLACED | 12 | IApplication mocks -> traits + test doubles per crate |
| `mocks/CMakeLists.txt` | - | WP-001 | BUILD | 1 |  |
| `benchmarks/src/**` | - | WP-001 | TEST | 10 | criterion benchmarks, one per file, owned by the matching crate WP |
| `benchmarks/resources/**` | fixtures | WP-003 | FIXTURE | 3 | benchmark inputs |
| `benchmarks/CMakeLists.txt` | - | WP-001 | BUILD | 1 |  |
| `lib/twitch-eventsub-ws/{ast,cmake,docs,example,benchmarks,pyproject.toml,.isort.cfg,CMakeLists.txt,.prettierignore,.gitignore}/**` | - | WP-405 | REPLACED | 57 | Python AST codegen disappears; serde structs replace it |
| `lib/twitch-eventsub-ws/{pyproject.toml,.isort.cfg,CMakeLists.txt,.prettierignore,.gitignore,TODO.md}` | - | WP-405 | REPLACED | 6 | codegen/build files |
| `lib/twitch-eventsub-ws/tests/**` | twitch-eventsub | WP-405 | TEST | 27 | payload tests/fixtures |
| `lib/twitch-eventsub-ws/{include,src}/**` | twitch-eventsub | WP-405 | PORT | 74 |  |
| `lib/twitch-eventsub-ws/README.md` | twitch-eventsub | WP-405 | DOCS | 1 |  |
| `lib/{lrucache,semver}/**` | - | WP-101 | VENDOR | 5 | replace with crates (lru, semver) |
| `lib/README.md` | - | WP-602 | DOCS | 1 |  |
| `resources/themes/**` | app-ui | WP-202 | ASSET | 4 | theme JSON (schema in docs/ChatterinoTheme.schema.json) |
| `resources/sounds/**` | platform | WP-306 | ASSET | 5 | keep licence LicenseRef-fourtf-chatterino-sound-license |
| `resources/emoji.json` | chat-images | WP-105 | ASSET | 1 |  |
| `resources/tlds.txt` | chat-util | WP-101 | ASSET | 1 | link parser TLD list |
| `resources/twitch-badges.json` | emote-providers | WP-408 | ASSET | 1 |  |
| `resources/contributors.txt` | app-ui | WP-303 | ASSET | 1 | About page |
| `resources/kick/**` | kick | WP-501 | ASSET | 80 |  |
| `resources/badges/**` | emote-providers | WP-408 | ASSET | 3 |  |
| `resources/twitch/**` | app-ui | WP-410 | ASSET | 2 |  |
| `resources/qss/**` | app-ui | WP-303 | ASSET | 1 | Qt style sheet; re-express in GPUI |
| `resources/raw/**` | app-ui | WP-202 | ASSET | 14 | source art for generated assets |
| `resources/licenses/**` | app | WP-507 | ASSET | 22 | third-party licences shown in About; update for Rust deps |
| `resources/{com.chatterino.chatterino.desktop,com.chatterino.chatterino.appdata.xml}` | platform | WP-507 | ASSET | 2 | Linux packaging metadata |
| `resources/{icon.*,chatterino.icns,dggerino.icns,streamerMode.png}` | app | WP-507 | ASSET | 6 | app icons |
| `resources/.gitignore` | - | WP-001 | BUILD | 1 |  |
| `resources/**` | app-ui | WP-202 | ASSET | 139 | icons/art/avatars/buttons/etc. |
| `docs/ChatterinoTheme.schema.json` | app-ui | WP-202 | DOCS | 1 | keep; theme loader must validate against it |
| `docs/{make-release,make-beta}.md` | - | WP-507 | DOCS | 2 | release process |
| `docs/test-and-benchmark.md` | - | WP-602 | DOCS | 1 |  |
| `docs/resources/**` | - | WP-602 | DOCS | 2 |  |
| `CHANGELOG*.md` | - | WP-002 | DOCS | 2 | harvested into PARITY.md |
| `README.md` | - | WP-002 | DOCS | 1 | harvested into PARITY.md |
| `{BUILDING_ON_*.md,CONTRIBUTING.md}` | - | WP-602 | DOCS | 6 | rewrite for Rust |
| `{CMakeLists.txt,QtCreatorPackageManager.cmake,conanfile.py,vcpkg.json}` | - | WP-001 | BUILD | 4 | -> Cargo.toml / Cargo.lock |
| `cmake/{AVIF,FindBoostCertify,FindLRUCache,FindLibCommuni,FindMagicEnum}.cmake` | - | WP-001 | BUILD | 5 |  |
| `cmake/{CodeCoverage,EnableSegmentHeap,GIT}.cmake` | - | WP-001 | BUILD | 3 | coverage -> cargo-llvm-cov; Windows heap opt reviewed in WP-507 |
| `cmake/resources/**` | - | WP-202 | BUILD | 6 | resource autogeneration -> include_bytes!/rust-embed |
| `cmake/MacOSXBundleInfo.plist.in` | - | WP-507 | BUILD | 1 |  |
| `{LICENSE,LICENSES/**,REUSE.toml}` | - | WP-001 | DOCS | 6 | keep; REUSE check in CI |
| `.CI/**` | - | WP-507 | CI | 15 | packaging scripts |
| `.github/workflows/{build,test,test-macos,test-windows,test-arch-linux,build-freebsd,lint,check-formatting,clang-tidy,post-clang-tidy-review,reuse,eventsub-test}.yml` | - | WP-001 | CI | 12 |  |
| `.github/workflows/{create-installer,winget}.yml` | - | WP-507 | CI | 2 |  |
| `.github/**` | - | WP-001 | CI | 5 | templates/dependabot/funding |
| `.patches/**` | - | WP-001 | VENDOR | 1 | Qt5/gcc patch; obsolete |
| `.sanitizers/**` | - | WP-001 | CI | 4 | -> miri/sanitizer jobs |
| `scripts/{update-badges.py,update-emoji-data.sh,get-tlds-update.sh}` | - | WP-003 | PORT | 3 | data refresh scripts kept |
| `scripts/{check-clang-tidy,check-format,clang-format-all,get-vcpkg-package-versions,run-and-kill,check-line-endings}.sh` | - | WP-001 | BUILD | 6 | -> cargo fmt/clippy |
| `scripts/README.md` | - | WP-602 | DOCS | 1 |  |
| `{.clang-format,.clang-tidy,.codecov.yml,.dockerignore,.git-blame-ignore-revs,.gitattributes,.gitignore,.gitmodules,.prettierignore,.prettierrc}` | - | WP-001 | BUILD | 10 | tooling config |
<!-- coverage-rules:end -->

---

## Appendix B — Settings inventory (249)

Extracted from `src/singletons/Settings.hpp`. **Path** is the on-disk JSON path and must be preserved (ADR-003). **Used by** = work packages owning C++ files that read the setting (computed from the source; WP-303 additionally owns the UI control). `WP-701` = plugin setting. Platform: *non-Win* = only declared when `Q_OS_WIN` is not defined.

<!-- settings:start -->
| # | Name | Path | Type | Default | Used by | Status |
|---|---|---|---|---|---|---|
| 1 | `uiScale` | `/appearance/uiScale2` | `FloatSetting` | `1` | WP-202, WP-303 (+UI: GeneralPage) | TODO |
| 2 | `windowTopMost` | `/appearance/windowAlwaysOnTop` | `BoolSetting` | `false` | WP-202 (+UI: GeneralPage) | TODO |
| 3 | `showTimestamps` | `/appearance/messages/showTimestamps` | `BoolSetting` | `true` | WP-301, WP-307, WP-410 (+UI: GeneralPage) | TODO |
| 4 | `showHeaderTimestamps` | `/appearance/messages/header/showTimestamps` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 5 | `showAnnouncementHeader` | `/appearance/messages/announcements/showHeader` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 6 | `showSubscriptionHeader` | `/appearance/messages/subscriptions/showHeader` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 7 | `showWatchStreakHeader` | `/appearance/messages/watchstreaks/showHeader` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 8 | `animationsWhenFocused` | `/appearance/enableAnimationsWhenFocused` | `BoolSetting` | `false` | WP-105 (+UI: GeneralPage) | TODO |
| 9 | `hideMessageTimestampsWhenLive` | `/appearance/messages/hideMessageTimestampsWhenLive` | `BoolSetting` | `false` | WP-203, WP-301 (+UI: GeneralPage) | TODO |
| 10 | `timestampFormat` | `/appearance/messages/timestampFormat` | `QStringSetting` | `"h:mm"` | WP-103, WP-301, WP-307, WP-410 (+UI: GeneralPage) | TODO |
| 11 | `showLastMessageIndicator` | `/appearance/messages/showLastMessageIndicator` | `BoolSetting` | `false` | WP-203 (+UI: GeneralPage) | TODO |
| 12 | `lastMessagePattern` | `/appearance/messages/lastMessagePattern` | `EnumSetting<LastMessageLineStyle>` | `LastMessageLineStyle::Solid` | WP-201 (+UI: GeneralPage) | TODO |
| 13 | `lastMessageColor` | `/appearance/messages/lastMessageColor` | `QStringSetting` | `"#7f2026"` | WP-201, WP-203 (+UI: GeneralPage) | TODO |
| 14 | `showEmptyInput` | `/appearance/showEmptyInputBox` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 15 | `showMessageLength` | `/appearance/messages/showMessageLength` | `BoolSetting` | `false` | WP-302 (+UI: GeneralPage) | TODO |
| 16 | `showSendWaitTimer` | `/appearance/messages/showSendWaitTimer` | `BoolSetting` | `false` | WP-302 (+UI: GeneralPage) | TODO |
| 17 | `messageOverflow` | `/appearance/messages/messageOverflow` | `EnumSetting<MessageOverflow>` | `MessageOverflow::Highlight` | WP-302 (+UI: GeneralPage) | TODO |
| 18 | `wrapAsciiArt` | `/appearance/messages/wrapAsciiArt` | `BoolSetting` | `false` | WP-404 (+UI: GeneralPage) | TODO |
| 19 | `showTwitchGifs` | `/appearance/messages/showTwitchGifs` | `BoolSetting` | `true` | WP-404 (+UI: GeneralPage) | TODO |
| 20 | `twitchGifScale` | `/appearance/messages/twitchGifScale` | `FloatSetting` | `1.F` | WP-103, WP-301 (+UI: GeneralPage) | TODO |
| 21 | `separateMessages` | `/appearance/messages/separateMessages` | `BoolSetting` | `false` | WP-201, WP-301 (+UI: GeneralPage) | TODO |
| 22 | `fadeMessageHistory` | `/appearance/messages/fadeMessageHistory` | `BoolSetting` | `true` | WP-201, WP-301 (+UI: GeneralPage) | TODO |
| 23 | `hideModerated` | `/appearance/messages/hideModerated` | `BoolSetting` | `false` | WP-201, WP-401, WP-405, WP-301 (+UI: GeneralPage) | TODO |
| 24 | `hideModerationActions` | `/appearance/messages/hideModerationActions` | `BoolSetting` | `false` | WP-201 (+UI: GeneralPage) | TODO |
| 25 | `hideDeletionActions` | `/appearance/messages/hideDeletionActions` | `BoolSetting` | `false` | WP-501, WP-401, WP-405 (+UI: GeneralPage) | TODO |
| 26 | `colorizeNicknames` | `/appearance/messages/colorizeNicknames` | `BoolSetting` | `true` | WP-404 (+UI: GeneralPage) | TODO |
| 27 | `usernameDisplayMode` | `/appearance/messages/usernameDisplayMode` | `EnumSetting<UsernameDisplayMode>` | `UsernameDisplayMode::UsernameAndLoc…` | WP-404, WP-501, WP-405, WP-410 (+UI: GeneralPage) | TODO |
| 28 | `tabDirection` | `/appearance/tabDirection` | `EnumSetting<NotebookTabLocation>` | `NotebookTabLocation::Top` | WP-202, WP-301 (+UI: GeneralPage) | TODO |
| 29 | `tabVisibility` | `/appearance/tabVisibility` | `EnumSetting<NotebookTabVisibility>` | `NotebookTabVisibility::AllTabs` | WP-301 (+UI: GeneralPage) | TODO |
| 30 | `growWrappedNotebookLines` | `/appearance/growWrappedNotebookLines` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 31 | `chatFontFamily` | `/appearance/currentFontFamily` | `QStringSetting` | `DEFAULT_FONT_FAMILY` | WP-202 (+UI: GeneralPage) | TODO |
| 32 | `chatFontSize` | `/appearance/currentFontSize` | `IntSetting` | `DEFAULT_FONT_SIZE` | WP-202 (+UI: GeneralPage) | TODO |
| 33 | `chatFontWeight` | `/appearance/currentFontWeight` | `IntSetting` | `QFont::Normal` | WP-202 (+UI: GeneralPage) | TODO |
| 34 | `hideReplyContext` | `/appearance/hideReplyContext` | `BoolSetting` | `false` | WP-401, WP-306, WP-203 (+UI: GeneralPage) | TODO |
| 35 | `showReplyButton` | `/appearance/showReplyButton` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 36 | `stripReplyMention` | `/appearance/stripReplyMention` | `BoolSetting` | `true` | WP-401, WP-306 (+UI: GeneralPage) | TODO |
| 37 | `collpseMessagesMinLines` | `/appearance/messages/collapseMessagesMinLines` | `IntSetting` | `0` | WP-201, WP-301 (+UI: GeneralPage) | TODO |
| 38 | `alternateMessages` | `/appearance/messages/alternateMessageBackground` | `BoolSetting` | `false` | WP-201, WP-301 (+UI: GeneralPage) | TODO |
| 39 | `boldScale` | `/appearance/boldScale` | `FloatSetting` | `63` | WP-202 (+UI: GeneralPage) | TODO |
| 40 | `showTabCloseButton` | `/appearance/showTabCloseButton` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 41 | `showTabLive` | `/appearance/showTabLiveButton` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 42 | `tabStyle` | `/appearance/tabStyle` | `EnumStringSetting<TabStyle>` | `TabStyle::Normal` | WP-301 (+UI: GeneralPage) | TODO |
| 43 | `hidePreferencesButton` | `/appearance/hidePreferencesButton` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 44 | `hideUserButton` | `/appearance/hideUserButton` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 45 | `enableSmoothScrolling` | `/appearance/smoothScrolling` | `BoolSetting` | `true` | WP-203 (+UI: GeneralPage) | TODO |
| 46 | `enableSmoothScrollingNewMessages` | `/appearance/smoothScrollingNewMessages` | `BoolSetting` | `false` | WP-203, WP-301 (+UI: GeneralPage) | TODO |
| 47 | `displaySevenTVPaints` | `/misc/displaySevenTVPaints` | `BoolSetting` | `true` | WP-201 (+UI: GeneralPage) | TODO |
| 48 | `displaySevenTVPaintShadows` | `/misc/displaySevenTVPaintShadows` | `BoolSetting` | `true` | WP-407 (+UI: GeneralPage) | TODO |
| 49 | `largeSevenTVPaintShadows` | `/misc/largeSevenTVPaintShadows` | `BoolSetting` | `true` | WP-407 (+UI: GeneralPage) | TODO |
| 50 | `boldUsernames` | `/appearance/messages/boldUsernames` | `BoolSetting` | `true` | WP-103, WP-301 (+UI: GeneralPage) | TODO |
| 51 | `colorUsernames` | `/appearance/messages/colorUsernames` | `BoolSetting` | `true` | WP-103, WP-301 (+UI: GeneralPage) | TODO |
| 52 | `findAllUsernames` | `/appearance/messages/findAllUsernames` | `BoolSetting` | `false` | WP-404 (+UI: GeneralPage) | TODO |
| 53 | `headerViewerCount` | `/appearance/splitheader/showViewerCount` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 54 | `headerStreamTitle` | `/appearance/splitheader/showTitle` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 55 | `headerGame` | `/appearance/splitheader/showGame` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 56 | `headerUptime` | `/appearance/splitheader/showUptime` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 57 | `customThemeMultiplier` | `/appearance/customThemeMultiplier` | `FloatSetting` | `-0.5f` | WP-108 (no direct reader found; verify when porting) | TODO |
| 58 | `overlayScaleFactor` | `/appearance/overlay/scaleFactor` | `FloatSetting` | `1` | WP-503 (+UI: GeneralPage) | Implemented |
| 59 | `overlayBackgroundOpacity` | `/appearance/overlay/backgroundOpacity` | `IntSetting` | `50` | WP-503, WP-203 (+UI: GeneralPage) | Implemented |
| 60 | `enableOverlayShadow` | `/appearance/overlay/shadow` | `BoolSetting` | `true` | WP-503 (+UI: GeneralPage) | Implemented |
| 61 | `overlayShadowOpacity` | `/appearance/overlay/shadowOpacity` | `IntSetting` | `255` | WP-503 (+UI: GeneralPage) | Implemented |
| 62 | `overlayShadowColor` | `/appearance/overlay/shadowColor` | `QStringSetting` | `"#000"` | WP-503 (+UI: GeneralPage) | Implemented |
| 63 | `overlayShadowOffsetX` | `/appearance/overlay/shadowOffsetX` | `IntSetting` | `2` | WP-503 (+UI: GeneralPage) | Implemented |
| 64 | `overlayShadowOffsetY` | `/appearance/overlay/shadowOffsetY` | `IntSetting` | `2` | WP-503 (+UI: GeneralPage) | Implemented |
| 65 | `overlayShadowRadius` | `/appearance/overlay/shadowRadius` | `IntSetting` | `8` | WP-503 (+UI: GeneralPage) | TODO |
| 66 | `showBadgesGlobalAuthority` | `/appearance/badges/GlobalAuthority` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 67 | `showBadgesPredictions` | `/appearance/badges/predictions` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 68 | `showBadgesChannelAuthority` | `/appearance/badges/ChannelAuthority` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 69 | `showBadgesSubscription` | `/appearance/badges/subscription` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 70 | `showBadgesVanity` | `/appearance/badges/vanity` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 71 | `showBadgesChatterino` | `/appearance/badges/chatterino` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 72 | `showBadgesFfz` | `/appearance/badges/ffz` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 73 | `useCustomFfzModeratorBadges` | `/appearance/badges/useCustomFfzModeratorBadges` | `BoolSetting` | `true` | WP-404 (+UI: GeneralPage) | TODO |
| 74 | `useCustomFfzVipBadges` | `/appearance/badges/useCustomFfzVipBadges` | `BoolSetting` | `true` | WP-404 (+UI: GeneralPage) | TODO |
| 75 | `showBadgesBttv` | `/appearance/badges/bttv` | `BoolSetting` | `true` | WP-108, WP-301 (+UI: GeneralPage) | TODO |
| 76 | `showBadgesSevenTV` | `/appearance/badges/seventv` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 77 | `animateSevenTVBadges` | `/appearance/badges/animateSeventv` | `BoolSetting` | `true` | WP-407 (+UI: GeneralPage) | TODO |
| 78 | `lastPopupSize` | `/appearance/lastPopup/size` | `QSizeSetting` | `{300, 500}` | WP-202 | TODO |
| 79 | `hideScrollbarThumb` | `/appearance/scrollbar/hideThumb` | `BoolSetting` | `false` | WP-203 (+UI: GeneralPage) | TODO |
| 80 | `hideScrollbarHighlights` | `/appearance/scrollbar/hideHighlights` | `BoolSetting` | `false` | WP-203 (+UI: GeneralPage) | TODO |
| 81 | `pulseTextInputOnSelfMessage` | `/appearance/pulseTextInputOnSelfMessage` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 82 | `alwaysShowPinnedMessage` | `/behaviour/alwaysShowPinnedMessage` | `BoolSetting` | `false` | WP-410 (+UI: GeneralPage) | TODO |
| 83 | `allowDuplicateMessages` | `/behaviour/allowDuplicateMessages` | `BoolSetting` | `true` | WP-404 (+UI: GeneralPage) | TODO |
| 84 | `mentionUsersWithAt` | `/behaviour/mentionUsersWithAt` | `BoolSetting` | `false` | WP-108 (no direct reader found; verify when porting) | TODO |
| 85 | `showJoins` | `/behaviour/showJoins` | `BoolSetting` | `false` | WP-401 (+UI: GeneralPage) | TODO |
| 86 | `showParts` | `/behaviour/showParts` | `BoolSetting` | `false` | WP-401 (+UI: GeneralPage) | TODO |
| 87 | `mouseScrollMultiplier` | `/behaviour/mouseScrollMultiplier` | `FloatSetting` | `1.0` | WP-203 (+UI: GeneralPage) | TODO |
| 88 | `autoCloseUserPopup` | `/behaviour/autoCloseUserPopup` | `BoolSetting` | `true` | WP-305, WP-203 (+UI: GeneralPage) | TODO |
| 89 | `autoCloseThreadPopup` | `/behaviour/autoCloseThreadPopup` | `BoolSetting` | `false` | WP-203 (+UI: GeneralPage) | TODO |
| 90 | `searchEnabled` | `/behaviour/search/enabled` | `BoolSetting` | `false` | WP-203 (+UI: GeneralPage) | TODO |
| 91 | `searchEngineUrl` | `/behaviour/search/engineUrl` | `QStringSetting` | `""` | WP-203 (+UI: GeneralPage) | TODO |
| 92 | `searchEngineName` | `/behaviour/search/engineName` | `QStringSetting` | `""` | WP-203 (+UI: GeneralPage) | TODO |
| 93 | `searchIncognito` | `/behaviour/search/incognito` | `BoolSetting` | `false` | WP-203 (+UI: GeneralPage) | TODO |
| 94 | `usernameRightClickBehavior` | `/behaviour/usernameRightClickBehavior` | `EnumSetting<UsernameRightClickBehavior>` | `UsernameRightClickBehavior::Mention` | WP-203 (+UI: GeneralPage) | TODO |
| 95 | `usernameRightClickModifierBehavior` | `/behaviour/usernameRightClickBehaviorWithModifier` | `EnumSetting<UsernameRightClickBehavior>` | `UsernameRightClickBehavior::Reply` | WP-203 (+UI: GeneralPage) | TODO |
| 96 | `usernameRightClickModifier` | `/behaviour/usernameRightClickModifier` | `EnumSetting<Qt::KeyboardModifier>` | `Qt::KeyboardModifier::ShiftModifier` | WP-203 (+UI: GeneralPage) | TODO |
| 97 | `autoSubToParticipatedThreads` | `/behaviour/autoSubToParticipatedThreads` | `BoolSetting` | `true` | WP-501, WP-401 (+UI: GeneralPage) | TODO |
| 98 | `deletedMessageLengthLimit` | `/behaviour/deletedMessageLengthLimit` | `IntSetting` | `50` | WP-404, WP-501, WP-405 (+UI: GeneralPage) | TODO |
| 99 | `onlyFetchChattersForSmallerStreamers` | `/behaviour/autocompletion/onlyFetchChattersForSmallerStreamers` | `BoolSetting` | `true` | WP-404 | TODO |
| 100 | `smallStreamerLimit` | `/behaviour/autocompletion/smallStreamerLimit` | `IntSetting` | `1000` | WP-404 | TODO |
| 101 | `prefixOnlyEmoteCompletion` | `/behaviour/autocompletion/prefixOnlyCompletion` | `BoolSetting` | `true` | WP-305, WP-302 (+UI: GeneralPage) | TODO |
| 102 | `userCompletionOnlyWithAt` | `/behaviour/autocompletion/userCompletionOnlyWithAt` | `BoolSetting` | `false` | WP-305 (+UI: GeneralPage) | TODO |
| 103 | `emoteCompletionWithColon` | `/behaviour/autocompletion/emoteCompletionWithColon` | `BoolSetting` | `true` | WP-302 (+UI: GeneralPage) | TODO |
| 104 | `showUsernameCompletionMenu` | `/behaviour/autocompletion/showUsernameCompletionMenu` | `BoolSetting` | `true` | WP-302 (+UI: GeneralPage) | TODO |
| 105 | `alwaysIncludeBroadcasterInUserCompletions` | `/behaviour/autocompletion/alwaysIncludeBroadcasterInUserCompletions` | `BoolSetting` | `true` | WP-305, WP-302 (+UI: GeneralPage) | TODO |
| 106 | `useSmartEmoteCompletion` | `/experiments/useSmartEmoteCompletion` | `BoolSetting` | `false` | WP-305, WP-302 (+UI: GeneralPage) | TODO |
| 107 | `enableSpellChecking` | `/behaviour/spellChecking/enabled` | `BoolSetting` | `false` | WP-302 (+UI: ExternalToolsPage) | DONE |
| 108 | `spellCheckingDefaultDictionary` | `/behaviour/spellChecking/defaultDictionary` | `QStringSetting` | `""` | WP-502 (+UI: ExternalToolsPage) | DONE |
| 109 | `nSpellCheckingSuggestions` | `/behaviour/spellChecking/suggestions/count` | `IntSetting` | `-1` | WP-302 (+UI: ExternalToolsPage) | DONE |
| 110 | `pauseOnHoverDuration` | `/behaviour/pauseOnHoverDuration` | `FloatSetting` | `0` | WP-203 (+UI: GeneralPage) | TODO |
| 111 | `pauseChatModifier` | `/behaviour/pauseChatModifier` | `EnumSetting<Qt::KeyboardModifier>` | `Qt::KeyboardModifier::NoModifier` | WP-301 (+UI: GeneralPage) | TODO |
| 112 | `autorun` | `/behaviour/autorun` | `BoolSetting` | `false` | WP-108 (no direct reader found; verify when porting) (+UI: GeneralPage) | TODO |
| 113 | `mentionUsersWithComma` | `/behaviour/mentionUsersWithComma` | `BoolSetting` | `true` | WP-302, WP-305, WP-101, WP-203 (+UI: GeneralPage) | TODO |
| 114 | `disableTabRenamingOnClick` | `/behaviour/disableTabRenamingOnClick` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 115 | `sharedChatSessionRefreshInterval` | `/behaviour/sharedChatSessionRefreshInterval` | `IntSetting` | `60` | WP-404 (+UI: GeneralPage) | TODO |
| 116 | `sharedChatAlwaysShowBadge` | `/behaviour/sharedChatAlwaysShowBadge` | `BoolSetting` | `true` | WP-404 (+UI: GeneralPage) | TODO |
| 117 | `scaleEmotesByLineHeight` | `/emotes/scaleEmotesByLineHeight` | `BoolSetting` | `false` | WP-108 (no direct reader found; verify when porting) | TODO |
| 118 | `enableEmoteImages` | `/emotes/enableEmoteImages` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 119 | `animateEmotes` | `/emotes/enableGifAnimations` | `BoolSetting` | `true` | WP-301, WP-105 (+UI: GeneralPage) | TODO |
| 120 | `enableZeroWidthEmotes` | `/emotes/enableZeroWidthEmotes` | `BoolSetting` | `true` | WP-404 (+UI: GeneralPage) | TODO |
| 121 | `emoteScale` | `/emotes/scale` | `FloatSetting` | `1.f` | WP-105, WP-103, WP-301 (+UI: GeneralPage) | TODO |
| 122 | `gigantifiedEmoteScale` | `/emotes/gigantifiedScale` | `FloatSetting` | `4.F` | WP-103, WP-301 (+UI: GeneralPage) | TODO |
| 123 | `emoteTooltipScale` | `/emotes/tooltipScale` | `EnumStringSetting<EmoteTooltipScale>` | `EmoteTooltipScale::Medium` | WP-203 (+UI: GeneralPage) | TODO |
| 124 | `showUnlistedSevenTVEmotes` | `/emotes/showUnlistedSevenTVEmotes` | `BoolSetting` | `false` | WP-407 (+UI: GeneralPage) | TODO |
| 125 | `showUnlistedEmotesDontUse` | `/emotes/showUnlistedEmotes` | `BoolSetting` | `false` | WP-108 (no direct reader found; verify when porting) | TODO |
| 126 | `emojiSet` | `/emotes/emojiSet` | `EnumStringSetting<EmojiStyle>` | `EmojiStyle::Twitter` | WP-105 (+UI: GeneralPage) | TODO |
| 127 | `stackBits` | `/emotes/stackBits` | `BoolSetting` | `false` | WP-404 (+UI: GeneralPage) | TODO |
| 128 | `removeSpacesBetweenEmotes` | `/emotes/removeSpacesBetweenEmotes` | `BoolSetting` | `false` | WP-201, WP-301 (+UI: GeneralPage) | TODO |
| 129 | `enableBTTVGlobalEmotes` | `/emotes/bttv/global` | `BoolSetting` | `true` | WP-407, WP-410 (+UI: GeneralPage) | TODO |
| 130 | `enableBTTVChannelEmotes` | `/emotes/bttv/channel` | `BoolSetting` | `true` | WP-108, WP-404, WP-401, WP-410 (+UI: GeneralPage) | TODO |
| 131 | `enableBTTVLiveUpdates` | `/emotes/bttv/liveupdates` | `BoolSetting` | `true` | WP-108 (+UI: GeneralPage) | TODO |
| 132 | `sendBTTVActivity` | `/emotes/bttv/sendActivity` | `BoolSetting` | `true` | WP-108 (no direct reader found; verify when porting) (+UI: GeneralPage) | TODO |
| 133 | `enableFFZGlobalEmotes` | `/emotes/ffz/global` | `BoolSetting` | `true` | WP-407, WP-410 (+UI: GeneralPage) | TODO |
| 134 | `enableFFZChannelEmotes` | `/emotes/ffz/channel` | `BoolSetting` | `true` | WP-404, WP-401, WP-410 (+UI: GeneralPage) | TODO |
| 135 | `enableSevenTVGlobalEmotes` | `/emotes/seventv/global` | `BoolSetting` | `true` | WP-407, WP-410 (+UI: GeneralPage) | TODO |
| 136 | `enableSevenTVChannelEmotes` | `/emotes/seventv/channel` | `BoolSetting` | `true` | WP-404, WP-401, WP-410 (+UI: GeneralPage) | TODO |
| 137 | `enableSevenTVPersonalEmotes` | `/emotes/seventv/personal` | `BoolSetting` | `true` | WP-407 (+UI: GeneralPage) | TODO |
| 138 | `enableSevenTVEventAPI` | `/emotes/seventv/eventapi` | `BoolSetting` | `true` | WP-108, WP-501, WP-404 (+UI: GeneralPage) | TODO |
| 139 | `sendSevenTVActivity` | `/emotes/seventv/sendActivity` | `BoolSetting` | `true` | WP-501, WP-404 (+UI: GeneralPage) | TODO |
| 140 | `allowAvifImages` | `/emotes/allowAvif` | `BoolSetting` | `true` | WP-407 (+UI: GeneralPage) | TODO |
| 141 | `favouriteEmotes` | `/emotes/favouriteEmotes` | `ChatterinoSetting<QStringList>` | `{}` | WP-410 | TODO |
| 142 | `favouriteEmojis` | `/emotes/favouriteEmojis` | `ChatterinoSetting<QStringList>` | `{}` | WP-410 | TODO |
| 143 | `linksDoubleClickOnly` | `/links/doubleClickToOpen` | `BoolSetting` | `false` | WP-203 (+UI: GeneralPage) | TODO |
| 144 | `linkInfoTooltip` | `/links/linkInfoTooltip` | `BoolSetting` | `false` | WP-408, WP-203 (+UI: GeneralPage) | TODO |
| 145 | `thumbnailSize` | `/appearance/thumbnailSize` | `IntSetting` | `0` | WP-203 (+UI: GeneralPage) | TODO |
| 146 | `thumbnailSizeStream` | `/appearance/thumbnailSizeStream` | `IntSetting` | `2` | WP-301 (+UI: GeneralPage) | TODO |
| 147 | `unshortLinks` | `/links/unshortLinks` | `BoolSetting` | `false` | WP-408 (+UI: GeneralPage) | TODO |
| 148 | `lowercaseDomains` | `/links/linkLowercase` | `BoolSetting` | `true` | WP-404, WP-103, WP-301 (+UI: GeneralPage) | TODO |
| 149 | `enableStreamerMode` | `/streamerMode/enabled` | `EnumSetting<StreamerModeSetting>` | `StreamerModeSetting::DetectStreamin…` | WP-108, WP-202 (+UI: GeneralPage) | TODO |
| 150 | `streamerModeHideUsercardAvatars` | `/streamerMode/hideUsercardAvatars` | `BoolSetting` | `true` | WP-410 (+UI: GeneralPage) | TODO |
| 151 | `streamerModeHideLinkThumbnails` | `/streamerMode/hideLinkThumbnails` | `BoolSetting` | `true` | WP-203 (+UI: GeneralPage) | TODO |
| 152 | `streamerModeHideViewerCountAndDuration` | `/streamerMode/hideViewerCountAndDuration` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 153 | `streamerModeHideModActions` | `/streamerMode/hideModActions` | `BoolSetting` | `true` | WP-108, WP-301 (+UI: GeneralPage) | TODO |
| 154 | `streamerModeHideRestrictedUsers` | `/streamerMode/hideRestrictedUsers` | `BoolSetting` | `true` | WP-108, WP-301 (+UI: GeneralPage) | TODO |
| 155 | `streamerModeMuteMentions` | `/streamerMode/muteMentions` | `BoolSetting` | `true` | WP-404 (+UI: GeneralPage) | TODO |
| 156 | `streamerModeSuppressLiveNotifications` | `/streamerMode/supressLiveNotifications` | `BoolSetting` | `false` | WP-306 (+UI: GeneralPage) | TODO |
| 157 | `streamerModeSuppressInlineWhispers` | `/streamerMode/suppressInlineWhispers` | `BoolSetting` | `true` | WP-409, WP-401 (+UI: GeneralPage) | TODO |
| 158 | `streamerModeHideBlockedTermText` | `/streamerMode/hideBlockedTermText` | `BoolSetting` | `true` | WP-405 (+UI: GeneralPage) | TODO |
| 159 | `streamerModeHideUserNotes` | `/streamerMode/hideUserNotes` | `BoolSetting` | `true` | WP-410 (+UI: GeneralPage) | TODO |
| 160 | `enableTwitchBlockedUsers` | `/ignore/enableTwitchBlockedUsers` | `BoolSetting` | `true` | WP-304 (+UI: IgnoresPage) | TODO |
| 161 | `showBlockedUsersMessages` | `/ignore/showBlockedUsers` | `IntSetting` | `0` | WP-304 (+UI: IgnoresPage) | TODO |
| 162 | `timeoutAction` | `/moderation/timeoutAction` | `QStringSetting` | `"Disable"` | WP-305 (via controller model) (+UI: ModerationPage) | TODO |
| 163 | `timeoutStackStyle` | `/moderation/timeoutStackStyle` | `IntSetting` | `static_cast<int>(TimeoutStackStyle:…` | WP-103 (+UI: GeneralPage) | TODO |
| 164 | `showBlockedTermAutomodMessages` | `/moderation/showBlockedTermAutomodMessages` | `EnumStringSetting<ShowModerationState>` | `ShowModerationState::Always` | WP-201, WP-301 (+UI: GeneralPage) | TODO |
| 165 | `longAlerts` | `/highlighting/alerts` | `BoolSetting` | `false` | WP-301 (+UI: HighlightingPage) | TODO |
| 166 | `highlightMentions` | `/highlighting/mentions` | `BoolSetting` | `true` | WP-203, WP-301 (+UI: GeneralPage) | TODO |
| 167 | `excludeUserMessagesFromFilter` | `/filtering/excludeUserMessages` | `BoolSetting` | `false` | WP-203 (+UI: FiltersPage) | TODO |
| 168 | `enableLogging` | `/logging/enabled` | `BoolSetting` | `false` | WP-306 (+UI: ModerationPage) | TODO |
| 169 | `onlyLogListedChannels` | `/logging/onlyLogListedChannels` | `BoolSetting` | `false` | WP-306 (+UI: ModerationPage) | TODO |
| 170 | `separatelyStoreStreamLogs` | `/logging/separatelyStoreStreamLogs` | `BoolSetting` | `false` | WP-306 (+UI: ModerationPage) | TODO |
| 171 | `logTimestampFormat` | `/logging/logTimestampFormat` | `QStringSetting` | `"hh:mm:ss"` | WP-306 (+UI: ModerationPage) | TODO |
| 172 | `tryUseTwitchTimestamps` | `/logging/tryUseTwitchTimestamps` | `BoolSetting` | `false` | WP-306 (+UI: ModerationPage) | TODO |
| 173 | `logPath` | `/logging/path` | `QStringSetting` | `""` | WP-504, WP-306 (+UI: ModerationPage) | Implemented, CI pending |
| 174 | `highlightAlwaysPlaySound` | `/highlighting/alwaysPlaySound` | `BoolSetting` | `false` | WP-404 (+UI: HighlightingPage) | TODO |
| 175 | `inlineWhispers` | `/whispers/enableInlineWhispers` | `BoolSetting` | `true` | WP-409, WP-401 (+UI: GeneralPage) | TODO |
| 176 | `notificationFlashTaskbar` | `/notifications/enableFlashTaskbar` | `BoolSetting` | `false` | WP-306 (+UI: NotificationPage) | TODO |
| 177 | `notificationPlaySound` | `/notifications/enablePlaySound` | `BoolSetting` | `false` | WP-306 (+UI: NotificationPage) | TODO |
| 178 | `notificationCustomSound` | `/notifications/customPlaySound` | `BoolSetting` | `false` | WP-306 (+UI: NotificationPage) | TODO |
| 179 | `notificationPathSound` | `/notifications/highlightSoundPath` | `QStringSetting` | `"qrc:/sounds/ping3.wav"` | WP-306 (+UI: NotificationPage) | TODO |
| 180 | `notificationOnAnyChannel` | `/notifications/onAnyChannel` | `BoolSetting` | `false` | WP-306 (+UI: NotificationPage) | TODO |
| 181 | `suppressInitialLiveNotification` | `/notifications/suppressInitialLive` | `BoolSetting` | `false` | WP-306 (+UI: NotificationPage) | TODO |
| 182 | `notificationToast` | `/notifications/enableToast` | `BoolSetting` | `false` | WP-306 (+UI: NotificationPage) | TODO |
| 183 | `openFromToast` | `/notifications/openFromToast` | `IntSetting` | `static_cast<int>(ToastReaction::Ope…` | WP-306 (+UI: NotificationPage) | TODO |
| 184 | `streamlinkUseCustomPath` | `/external/streamlink/useCustomPath` | `BoolSetting` | `false` | WP-506 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 185 | `streamlinkPath` | `/external/streamlink/customPath` | `QStringSetting` | `""` | WP-506 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 186 | `preferredQuality` | `/external/streamlink/quality` | `EnumStringSetting<StreamLinkPreferredQuality>` | `StreamLinkPreferredQuality::Choose` | WP-506 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 187 | `streamlinkOpts` | `/external/streamlink/options` | `QStringSetting` | `""` | WP-506 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 188 | `customURIScheme` | `/external/urischeme` | `QStringSetting` | `` | WP-306, WP-506, WP-410, WP-203 (+UI: ExternalToolsPage) | TODO |
| 189 | `imageUploaderEnabled` | `/external/imageUploader/enabled` | `BoolSetting` | `false` | WP-302, WP-504, WP-301 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 190 | `imageUploaderUrl` | `/external/imageUploader/url` | `QStringSetting` | `""` | WP-504 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 191 | `imageUploaderFormField` | `/external/imageUploader/formField` | `QStringSetting` | `""` | WP-504 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 192 | `imageUploaderHeaders` | `/external/imageUploader/headers` | `QStringSetting` | `""` | WP-504 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 193 | `imageUploaderLink` | `/external/imageUploader/link` | `QStringSetting` | `""` | WP-504 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 194 | `imageUploaderDeletionLink` | `/external/imageUploader/deletionLink` | `QStringSetting` | `""` | WP-504 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 195 | `betaUpdates` | `/misc/beta` | `BoolSetting` | `false` | WP-505 (+UI: GeneralPage) | DONE |
| 196 | `startUpNotification` | `/misc/startUpNotification` | `IntSetting` | `0` | WP-108 (no direct reader found; verify when porting) | TODO |
| 197 | `currentVersion` | `/misc/currentVersion` | `QStringSetting` | `""` | WP-108 | TODO |
| 198 | `overlayKnowledgeLevel` | `/misc/overlayKnowledgeLevel` | `IntSetting` | `0` | WP-503 | Implemented |
| 199 | `loadTwitchMessageHistoryOnConnect` | `/misc/twitch/loadMessageHistoryOnConnect` | `BoolSetting` | `true` | WP-501, WP-404 (+UI: GeneralPage) | TODO |
| 200 | `messageHistoryUrl` | `/misc/twitch/messageHistoryUrl` | `QStringSetting` | `""` | WP-408 (+UI: GeneralPage) | TODO |
| 201 | `twitchMessageHistoryLimit` | `/misc/twitch/messageHistoryLimit` | `IntSetting` | `800` | WP-404 (+UI: GeneralPage) | TODO |
| 202 | `scrollbackSplitLimit` | `/misc/scrollback/splitLimit` | `IntSetting` | `1000` | WP-103, WP-203, WP-301 (+UI: GeneralPage) | TODO |
| 203 | `scrollbackUsercardLimit` | `/misc/scrollback/usercardLimit` | `IntSetting` | `1000` | WP-410 (+UI: GeneralPage) | TODO |
| 204 | `displaySevenTVAnimatedProfile` | `/misc/displaySevenTVAnimatedProfile` | `BoolSetting` | `true` | WP-410 (+UI: GeneralPage) | TODO |
| 205 | `twitchReadConnectionMode` | `/misc/x-7tv/twitchReadConnectionMode` | `EnumStringSetting<TwitchReadConnectionMode>` | `TwitchReadConnectionMode::Authentic…` | WP-401 (+UI: GeneralPage) | TODO |
| 206 | `kickConnectionPreference` | `/misc/x-7tv/kick/connectionPreference` | `EnumStringSetting<KickConnectionPreference>` | `KickConnectionPreference::Default` | WP-501 (+UI: GeneralPage) | TODO |
| 207 | `chatSendProtocol` | `/misc/chatSendProtocol` | `EnumStringSetting<ChatSendProtocol>` | `ChatSendProtocol::Default` | WP-108 (no direct reader found; verify when porting) (+UI: GeneralPage) | TODO |
| 208 | `openLinksIncognito` | `/misc/openLinksIncognito` | `BoolSetting` | `0` | WP-307, WP-301, WP-305, WP-107 (+UI: GeneralPage) | TODO |
| 209 | `openStreamsIncognito` | `/misc/openStreamsIncognito` | `BoolSetting` | `true` | WP-410, WP-301 (+UI: GeneralPage) | TODO |
| 210 | `emotesTooltipPreview` | `/misc/emotesTooltipPreview` | `EnumSetting<ThumbnailPreviewMode>` | `ThumbnailPreviewMode::AlwaysShow` | WP-203 (+UI: GeneralPage) | TODO |
| 211 | `cachePath` | `/cache/path` | `QStringSetting` | `""` | WP-108 (no direct reader found; verify when porting) (+UI: GeneralPage) | TODO |
| 212 | `attachExtensionToAnyProcess` | `/misc/attachExtensionToAnyProcess` | `BoolSetting` | `false` | WP-503 (+UI: GeneralPage) | TODO |
| 213 | `askOnImageUpload` | `/misc/askOnImageUpload` | `BoolSetting` | `true` | WP-302 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 214 | `informOnTabVisibilityToggle` | `/misc/askOnTabVisibilityToggle` | `BoolSetting` | `true` | WP-301 | TODO |
| 215 | `lockNotebookLayout` | `/misc/lockNotebookLayout` | `BoolSetting` | `false` | WP-301 | TODO |
| 216 | `showPronouns` | `/misc/showPronouns` | `BoolSetting` | `false` | WP-410 (+UI: GeneralPage) | TODO |
| 217 | `showTitleInLiveMessage` | `/extraChannels/live/showTitle` | `BoolSetting` | `false` | WP-404 (+UI: GeneralPage) | TODO |
| 218 | `showSendButton` | `/ui/showSendButton` | `BoolSetting` | `false` | WP-302 (+UI: GeneralPage) | TODO |
| 219 | `enabled` | `/plugins/repl/enabled` | `BoolSetting` | `false` | WP-701 | TODO |
| 220 | `fontFamily` | `/plugins/repl/fontFamily` | `QStringSetting` | `{}` | WP-701 | TODO |
| 221 | `fontStyle` | `/plugins/repl/fontStyle` | `QStringSetting` | `"Regular"` | WP-701 | TODO |
| 222 | `fontSize` | `/plugins/repl/fontSize` | `IntSetting` | `10` | WP-701 | TODO |
| 223 | `similarityEnabled` | `/similarity/similarityEnabled` | `BoolSetting` | `false` | WP-103 (+UI: GeneralPage) | TODO |
| 224 | `colorSimilarDisabled` | `/similarity/colorSimilarDisabled` | `BoolSetting` | `true` | WP-103 (+UI: GeneralPage) | TODO |
| 225 | `hideSimilar` | `/similarity/hideSimilar` | `BoolSetting` | `false` | WP-201, WP-501, WP-401, WP-202 (+UI: GeneralPage) | TODO |
| 226 | `hideSimilarBySameUser` | `/similarity/hideSimilarBySameUser` | `BoolSetting` | `true` | WP-103 (+UI: GeneralPage) | TODO |
| 227 | `hideSimilarMyself` | `/similarity/hideSimilarMyself` | `BoolSetting` | `false` | WP-103 (+UI: GeneralPage) | TODO |
| 228 | `shownSimilarTriggerHighlights` | `/similarity/shownSimilarTriggerHighlights` | `BoolSetting` | `false` | WP-501, WP-401 (+UI: GeneralPage) | TODO |
| 229 | `similarityPercentage` | `/similarity/similarityPercentage` | `FloatSetting` | `0.9f` | WP-103 (+UI: GeneralPage) | TODO |
| 230 | `hideSimilarMaxDelay` | `/similarity/hideSimilarMaxDelay` | `IntSetting` | `5` | WP-103 (+UI: GeneralPage) | TODO |
| 231 | `hideSimilarMaxMessagesToCheck` | `/similarity/hideSimilarMaxMessagesToCheck` | `IntSetting` | `3` | WP-103 (+UI: GeneralPage) | TODO |
| 232 | `timeoutButtons` | `/timeouts/timeoutButtons` | `ChatterinoSetting<std::vector<TimeoutButton>>` | `{{"s", 1}, {"s", 30}, {"m", 1}, {"m…` | WP-410 (+UI: ModerationPage) | TODO |
| 233 | `pluginsEnabled` | `/plugins/supportEnabled` | `BoolSetting` | `false` | WP-701 | TODO |
| 234 | `enabledPlugins` | `/plugins/enabledPlugins` | `ChatterinoSetting<QStringList>` | `{}` | WP-701 | TODO |
| 235 | `soundBackend` | `/sound/backend` | `EnumStringSetting<SoundBackend>` | `SoundBackend::Miniaudio` | WP-108 (+UI: GeneralPage) | TODO |
| 236 | `soundMiniaudioKeepEngineAlive` | `/sound/miniaudio/keepEngineAlive` | `BoolSetting` | `false` | WP-108 (+UI: GeneralPage) | TODO |
| 237 | `additionalExtensionIDs` | `/misc/additionalExtensionIDs` | `QStringSetting` | `""` | WP-503 (+UI: GeneralPage) | TODO |
| 238 | `customNativeMessagingManifestPath` | `/misc/extension/customManifestPath` | `QStringSetting` | `""` | WP-503 (+UI: GeneralPage) *non-Win* | TODO |
| 239 | `customNativeMessagingManifestFormat` | `/misc/extension/customManifestFormat` | `EnumStringSetting<BrowserManifestFormat>` | `BrowserManifestFormat::Chrome` | WP-503 (+UI: GeneralPage) *non-Win* | TODO |
| 240 | `xDggerinoNoHttp2` | `/x-dggerino/no-http2` | `BoolSetting` | `false` | WP-102 | TODO |
| 241 | `dggPollSize` | `/x-dggerino/poll-size` | `EnumStringSetting<DggPollSize>` | `DggPollSize::Large` | WP-307 (+UI: GeneralPage) | TODO |
| 242 | `blacklistedUsersSetting` | `/highlighting/blacklist` | `ChatterinoSetting<std::vector<HighlightBlacklistUser>>` | `` | WP-304 (via controller model) | TODO |
| 243 | `ignoredMessagesSetting` | `/ignore/phrases` | `ChatterinoSetting<std::vector<IgnorePhrase>>` | `` | WP-304 (via controller model) | TODO |
| 244 | `mutedChannelsSetting` | `/pings/muted` | `ChatterinoSetting<std::vector<QString>>` | `` | WP-306 (via controller model) | TODO |
| 245 | `filterRecordsSetting` | `/filtering/filters` | `ChatterinoSetting<std::vector<FilterRecordPtr>>` | `` | WP-304 (via controller model) | TODO |
| 246 | `nicknamesSetting` | `/nicknames` | `ChatterinoSetting<std::vector<Nickname>>` | `` | WP-304 (via controller model) | TODO |
| 247 | `moderationActionsSetting` | `/moderation/actions` | `ChatterinoSetting<std::vector<ModerationAction>>` | `` | WP-305 (via controller model) | TODO |
| 248 | `loggedChannelsSetting` | `/logging/channels` | `ChatterinoSetting<std::vector<ChannelLog>>` | `` | WP-306 (via controller model) | TODO |
| 249 | `settingsVersion` | `/misc/settingsVersion` | `IntSetting` | `0` | WP-108 (no direct reader found; verify when porting) | TODO |
<!-- settings:end -->

---

## Appendix C — Built-in command inventory (96 registrations)

From `CommandController.cpp` (`registerCommand`). Plus: `/w` and `.w` (the `TWITCH_WHISPER_COMMANDS` loop → `sendWhisper`), user-defined commands (`/commands` setting, WP-305), and command aliases/`$(…)` variable substitution handled by the framework (WP-305). `ban`, `timeout`, `unban`/`untimeout` and `delete` also dispatch to Kick via `builtin/kick/ModerationActions` (WP-501). `debug` = developer-only; port unless WP notes say otherwise. In **DGG channels** the commands in `isDggOwnCommand` (`/w /whisper /msg /message /tell /t /notify /ignore /unignore /unignoreall /mentions /m /die /suicide /bitly /embed /e /postembed /pe`) are handled by `DggChatServer::sendChatMessage`, not by the built-ins; any other slash command except `/me` is refused with a system message (WP-107).

<!-- commands:start -->
| # | Command | Handler | Defined in | Owner WP | Debug | Status |
|---|---|---|---|---|---|---|
| 1 | `/ignore` | `ignoreUser` | `builtin/twitch/Block.cpp` | WP-409 |  | PORTED |
| 2 | `/unignore` | `unignoreUser` | `builtin/twitch/Block.cpp` | WP-409 |  | PORTED |
| 3 | `/follow` | `follow` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 4 | `/unfollow` | `unfollow` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 5 | `/debug-args` | `listArgs` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 6 | `/debug-env` | `listEnvironmentVariables` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 7 | `/uptime` | `uptime` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 8 | `/block` | `blockUser` | `builtin/twitch/Block.cpp` | WP-409 |  | PORTED |
| 9 | `/unblock` | `unblockUser` | `builtin/twitch/Block.cpp` | WP-409 |  | PORTED |
| 10 | `/user` | `user` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 11 | `/usercard` | `openUsercard` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 12 | `/requests` | `requests` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 13 | `/lowtrust` | `lowtrust` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 14 | `/chatters` | `chatters` | `builtin/twitch/Chatters.cpp` | WP-409 |  | PORTED |
| 15 | `/test-chatters` | `testChatters` | `builtin/twitch/Chatters.cpp` | WP-409 | yes | PORTED |
| 16 | `/mods` | `getModerators` | `builtin/twitch/GetModerators.cpp` | WP-409 |  | PORTED |
| 17 | `/clip` | `clip` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 18 | `/marker` | `marker` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 19 | `/streamlink` | `streamlink` | `builtin/Misc.cpp` | WP-506 |  | Implemented, CI pending |
| 20 | `/popout` | `popout` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 21 | `/popup` | `popup` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 22 | `/clearmessages` | `clearmessages` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 23 | `/settitle` | `setTitle` | `builtin/twitch/UpdateChannel.cpp` | WP-409 |  | PORTED |
| 24 | `/setgame` | `setGame` | `builtin/twitch/UpdateChannel.cpp` | WP-409 |  | PORTED |
| 25 | `/openurl` | `openURL` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 26 | `/raw` | `sendRawMessage` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 27 | `/reply` | `sendReply` | `builtin/twitch/SendReply.cpp` | WP-409 |  | PORTED |
| 28 | `/fakemsg` | `injectFakeMessage` | `builtin/Misc.cpp` | WP-305 | yes | PORTED |
| 29 | `/debug-update-to-no-stream` | `injectStreamUpdateNoStream` | `builtin/Misc.cpp` | WP-305 | yes | PORTED |
| 30 | `/copy` | `copyToClipboard` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 31 | `/color` | `updateUserColor` | `builtin/twitch/UpdateColor.cpp` | WP-409 |  | PORTED |
| 32 | `/clear` | `deleteAllMessages` | `builtin/twitch/DeleteMessages.cpp` | WP-409 |  | PORTED |
| 33 | `/delete` | `deleteOneMessage` | `builtin/twitch/DeleteMessages.cpp` | WP-409 |  | PORTED |
| 34 | `/mod` | `addModerator` | `builtin/twitch/AddModerator.cpp` | WP-409 |  | PORTED |
| 35 | `/unmod` | `removeModerator` | `builtin/twitch/RemoveModerator.cpp` | WP-409 |  | PORTED |
| 36 | `/announce` | `sendAnnouncement` | `builtin/twitch/Announce.cpp` | WP-409 |  | PORTED |
| 37 | `/announceblue` | `sendAnnouncementBlue` | `builtin/twitch/Announce.cpp` | WP-409 |  | PORTED |
| 38 | `/announcegreen` | `sendAnnouncementGreen` | `builtin/twitch/Announce.cpp` | WP-409 |  | PORTED |
| 39 | `/announceorange` | `sendAnnouncementOrange` | `builtin/twitch/Announce.cpp` | WP-409 |  | PORTED |
| 40 | `/announcepurple` | `sendAnnouncementPurple` | `builtin/twitch/Announce.cpp` | WP-409 |  | PORTED |
| 41 | `/vip` | `addVIP` | `builtin/twitch/AddVIP.cpp` | WP-409 |  | PORTED |
| 42 | `/unvip` | `removeVIP` | `builtin/twitch/RemoveVIP.cpp` | WP-409 |  | PORTED |
| 43 | `/unban` | `unbanUser` | `builtin/twitch/Unban.cpp` | WP-409 |  | PORTED |
| 44 | `/untimeout` | `unbanUser` | `builtin/twitch/Unban.cpp` | WP-409 |  | PORTED |
| 45 | `/raid` | `startRaid` | `builtin/twitch/Raid.cpp` | WP-409 |  | PORTED |
| 46 | `/unraid` | `cancelRaid` | `builtin/twitch/Raid.cpp` | WP-409 |  | PORTED |
| 47 | `/emoteonly` | `emoteOnly` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 48 | `/emoteonlyoff` | `emoteOnlyOff` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 49 | `/subscribers` | `subscribers` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 50 | `/subscribersoff` | `subscribersOff` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 51 | `/slow` | `slow` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 52 | `/slowoff` | `slowOff` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 53 | `/followers` | `followers` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 54 | `/followersoff` | `followersOff` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 55 | `/uniquechat` | `uniqueChat` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 56 | `/r9kbeta` | `uniqueChat` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 57 | `/uniquechatoff` | `uniqueChatOff` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 58 | `/r9kbetaoff` | `uniqueChatOff` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 59 | `/timeout` | `sendTimeout` | `builtin/twitch/Ban.cpp` | WP-409 |  | PORTED |
| 60 | `/ban` | `sendBan` | `builtin/twitch/Ban.cpp` | WP-409 |  | PORTED |
| 61 | `/banid` | `sendBanById` | `builtin/twitch/Ban.cpp` | WP-409 |  | PORTED |
| 62 | `/warn` | `sendWarn` | `builtin/twitch/Warn.cpp` | WP-409 |  | PORTED |
| 63 | `/monitor` | `monitorUser` | `builtin/twitch/LowTrust.cpp` | WP-409 |  | PORTED |
| 64 | `/restrict` | `restrictUser` | `builtin/twitch/LowTrust.cpp` | WP-409 |  | PORTED |
| 65 | `/unmonitor` | `unmonitorUser` | `builtin/twitch/LowTrust.cpp` | WP-409 |  | PORTED |
| 66 | `/unrestrict` | `unrestrictUser` | `builtin/twitch/LowTrust.cpp` | WP-409 |  | PORTED |
| 67 | `/vips` | `getVIPs` | `builtin/twitch/GetVIPs.cpp` | WP-409 |  | PORTED |
| 68 | `/commercial` | `startCommercial` | `builtin/twitch/StartCommercial.cpp` | WP-409 |  | PORTED |
| 69 | `/unstable-set-user-color` | `unstableSetUserClientSideColor` | `builtin/Misc.cpp` | WP-305 | yes | PORTED |
| 70 | `/debug-force-image-gc` | `forceImageGarbageCollection` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 71 | `/debug-force-image-unload` | `forceImageUnload` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 72 | `/debug-force-layout-channel-views` | `forceLayoutChannelViews` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 73 | `/debug-increment-image-generation` | `incrementImageGeneration` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 74 | `/debug-invalidate-buffers` | `invalidateBuffers` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 75 | `/debug-kick-raw-event` | `debugKickRawEvent` | `builtin/kick/KickRawEvent.cpp` | WP-501 | yes | TODO |
| 76 | `/debug-eventsub` | `eventsub` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 77 | `/debug-test` | `debugTest` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 78 | `/debug-relaunch-with-console` | `relaunchWithConsole` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 79 | `/debug-disable-logfile` | `disableLogfile` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 80 | `/debug-enable-logfile` | `enableLogfile` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 81 | `/debug-relaunch-with-logfile` | `relaunchWithLogfile` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 82 | `/debug-seventv-presence` | `seventvPresence` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | PORTED |
| 83 | `/shield` | `shieldModeOn` | `builtin/twitch/ShieldMode.cpp` | WP-409 |  | PORTED |
| 84 | `/shieldoff` | `shieldModeOff` | `builtin/twitch/ShieldMode.cpp` | WP-409 |  | PORTED |
| 85 | `/shoutout` | `sendShoutout` | `builtin/twitch/Shoutout.cpp` | WP-409 |  | PORTED |
| 86 | `/poll` | `createPoll` | `builtin/twitch/Poll.cpp` | WP-409 |  | PORTED |
| 87 | `/cancelpoll` | `cancelPoll` | `builtin/twitch/Poll.cpp` | WP-409 |  | PORTED |
| 88 | `/endpoll` | `endPoll` | `builtin/twitch/Poll.cpp` | WP-409 |  | PORTED |
| 89 | `/prediction` | `createPrediction` | `builtin/twitch/Prediction.cpp` | WP-409 |  | PORTED |
| 90 | `/lockprediction` | `lockPrediction` | `builtin/twitch/Prediction.cpp` | WP-409 |  | PORTED |
| 91 | `/cancelprediction` | `cancelPrediction` | `builtin/twitch/Prediction.cpp` | WP-409 |  | PORTED |
| 92 | `/completeprediction` | `completePrediction` | `builtin/twitch/Prediction.cpp` | WP-409 |  | PORTED |
| 93 | `/pin` | `pin` | `builtin/twitch/Pin.cpp` | WP-409 |  | PORTED |
| 94 | `/unpin` | `unpin` | `builtin/twitch/Pin.cpp` | WP-409 |  | PORTED |
| 95 | `/c2-set-logging-rules` | `setLoggingRules` | `builtin/chatterino/Debugging.cpp` | WP-305 |  | TODO |
| 96 | `/c2-theme-autoreload` | `toggleThemeReload` | `builtin/chatterino/Debugging.cpp` | WP-305 |  | TODO |
<!-- commands:end -->

---

## Appendix D — Hotkey action inventory (76)

From `controllers/hotkeys/ActionNames.hpp` (WP-305 model/dispatch; action implementations live in the handler file shown). Default bindings are in `HotkeyController.cpp` (WP-305) and must be ported verbatim.

<!-- hotkeys:start -->
| # | Category | Action | Display name | Handled in | Status |
|---|---|---|---|---|---|
| 1 | PopupWindow | `reject` | Confirmable popups: Cancel | ChatterListWidget, DggEmbedsWindow, DggViewerListWidget | TODO |
| 2 | PopupWindow | `accept` | Confirmable popups: Confirm | ChatterListWidget, DggEmbedsWindow, DggViewerListWidget | TODO |
| 3 | PopupWindow | `delete` | Close | ChatterListWidget, DggEmbedsWindow, DggViewerListWidget | TODO |
| 4 | PopupWindow | `openTab` | Select Tab | ChatterListWidget, DggEmbedsWindow, DggViewerListWidget | TODO |
| 5 | PopupWindow | `scrollPage` | Scroll | ChatterListWidget, DggEmbedsWindow, DggViewerListWidget | TODO |
| 6 | PopupWindow | `search` | Focus search box | ChatterListWidget, DggEmbedsWindow, DggViewerListWidget | TODO |
| 7 | PopupWindow | `execModeratorAction` | Usercard: execute moderation action | ReplyThreadPopup, UserInfoPopup | TODO |
| 8 | PopupWindow | `pin` | Usercard, reply thread: pin window | ReplyThreadPopup, UserInfoPopup | TODO |
| 9 | Split | `changeChannel` | Change channel | Split, SplitHeader | TODO |
| 10 | Split | `clearMessages` | Clear messages | Split, SplitHeader | TODO |
| 11 | Split | `createClip` | Create a clip | Split, SplitHeader | TODO |
| 12 | Split | `delete` | Close | ChatterListWidget, DggEmbedsWindow, DggViewerListWidget | TODO |
| 13 | Split | `focus` | Focus neighbouring split | Split | TODO |
| 14 | Split | `openInBrowser` | Open channel in browser | Split, SplitHeader | TODO |
| 15 | Split | `openPlayerInBrowser` | Open stream in browser player | Split, SplitHeader | TODO |
| 16 | Split | `openInCustomPlayer` | Open stream in custom player | Split, SplitHeader | TODO |
| 17 | Split | `openInStreamlink` | Open stream in streamlink | Split, SplitHeader | TODO |
| 18 | Split | `openModView` | Open mod view in browser | Split, SplitHeader | TODO |
| 19 | Split | `openViewerList` | Open chatter list | Split, SplitHeader | TODO |
| 20 | Split | `pickFilters` | Pick filters | Split, SplitHeader | TODO |
| 21 | Split | `reconnect` | Reconnect to chat | Split, SplitHeader | TODO |
| 22 | Split | `reloadEmotes` | Reload emotes | Split, SplitHeader | TODO |
| 23 | Split | `runCommand` | Run a command | Split | TODO |
| 24 | Split | `scrollPage` | Scroll | ChatterListWidget, DggEmbedsWindow, DggViewerListWidget | TODO |
| 25 | Split | `scrollToBottom` | Scroll to the bottom | Split | TODO |
| 26 | Split | `scrollToTop` | Scroll to the top | Split | TODO |
| 27 | Split | `setChannelNotification` | Set channel live notification | Split, SplitHeader | TODO |
| 28 | Split | `setModerationMode` | Set moderation mode | Split, SplitHeader | TODO |
| 29 | Split | `showSearch` | Search current channel | Split, SplitHeader | TODO |
| 30 | Split | `showGlobalSearch` | Search all channels | Split | TODO |
| 31 | Split | `debug` | Show debug popup | Split | TODO |
| 32 | Split | `popupOverlay` | New overlay popup | Split, SplitHeader | Implemented |
| 33 | Split | `toggleOverlayInertia` | Toggle overlay click-through | OverlayWindow, Split | Implemented |
| 34 | Split | `setHighlightSounds` | Set highlight sounds | Split, SplitHeader | TODO |
| 35 | Split | `openSubscriptionPage` | Open subscription page | Split, SplitHeader | TODO |
| 36 | Split | `changeMultichannelContext` | Change multi channel context | Split | TODO |
| 37 | SplitInput | `cancelReply` | Cancel reply | SplitInput | TODO |
| 38 | SplitInput | `clear` | Clear message | SplitInput | TODO |
| 39 | SplitInput | `copy` | Copy | SplitInput | TODO |
| 40 | SplitInput | `cursorToStart` | To start of message | SplitInput | TODO |
| 41 | SplitInput | `cursorToEnd` | To end of message | SplitInput | TODO |
| 42 | SplitInput | `nextMessage` | Choose next sent message | SplitInput | TODO |
| 43 | SplitInput | `openEmotesPopup` | Open emotes list | SplitInput | TODO |
| 44 | SplitInput | `paste` | Paste | SplitInput | TODO |
| 45 | SplitInput | `previousMessage` | Choose previously sent message | SplitInput | TODO |
| 46 | SplitInput | `redo` | Redo | SplitInput | TODO |
| 47 | SplitInput | `selectReplyTarget` | Select message to reply to | SplitInput | TODO |
| 48 | SplitInput | `selectAll` | Select all | SplitInput | TODO |
| 49 | SplitInput | `selectWord` | Select word | SplitInput | TODO |
| 50 | SplitInput | `sendMessage` | Send message | SplitInput | TODO |
| 51 | SplitInput | `undo` | Undo | SplitInput | TODO |
| 52 | SplitInput | `incremental-search-history` | Incrementally search through the input history | SplitInput | TODO |
| 53 | Window | `addCheerMessage` | Debug: Add cheer test message | Window | TODO |
| 54 | Window | `addEmoteMessage` | Debug: Add emote test message | Window | TODO |
| 55 | Window | `addLinkMessage` | Debug: Add test message with a link | Window | TODO |
| 56 | Window | `addMiscMessage` | Debug: Add misc test message | Window | TODO |
| 57 | Window | `addRewardMessage` | Debug: Add reward test message | Window | TODO |
| 58 | Window | `addSubMessage` | Debug: Add sub test message | Window | TODO |
| 59 | Window | `moveTab` | Move tab | Window | TODO |
| 60 | Window | `newSplit` | Create a new split | Window | TODO |
| 61 | Window | `newTab` | Create a new tab | Window | TODO |
| 62 | Window | `openSettings` | Open settings | GeneralPage, Window | TODO |
| 63 | Window | `openAccountSelector` | Open account selector | Window | TODO |
| 64 | Window | `openFollowedChannels` | Open Following window | SplitHeader, Window | TODO |
| 65 | Window | `openTab` | Select tab | ChatterListWidget, DggEmbedsWindow, DggViewerListWidget | TODO |
| 66 | Window | `openQuickSwitcher` | Open the quick switcher | Window | TODO |
| 67 | Window | `popup` | New popup | NotebookTab, SplitHeader, Window | TODO |
| 68 | Window | `quit` | Quit Chatterino | Window | TODO |
| 69 | Window | `removeTab` | Remove current tab | GeneralPage, NotebookTab, Window | TODO |
| 70 | Window | `reopenSplit` | Reopen closed split | Window | TODO |
| 71 | Window | `selectTabHistoryBack` | Select previous tab from visit history | Window | TODO |
| 72 | Window | `selectTabHistoryForward` | Select next tab from visit history | Window | TODO |
| 73 | Window | `setStreamerMode` | Set streamer mode | Window | TODO |
| 74 | Window | `toggleLocalR9K` | Toggle local unique chat (R9K) | GeneralPage, Window | TODO |
| 75 | Window | `zoom` | Zoom in/out | OverlayWindow, Window | TODO |
| 76 | Window | `setTabVisibility` | Set tab visibility | Notebook, Window | TODO |
<!-- hotkeys:end -->

---

## Appendix E — DGG protocol inventory (WP-106 / WP-107)

Server events routed by `DggChatServer` (handler table, `DggChatServer.cpp`):

<!-- dgg-events:start -->
| Event | C++ handler | Owner |
|---|---|---|
| `MSG` | `onChatMessage` | WP-107 |
| `MUTE` | `onModeration` | WP-107 |
| `UNMUTE` | `onModeration` | WP-107 |
| `BAN` | `onModeration` | WP-107 |
| `UNBAN` | `onModeration` | WP-107 |
| `SUBONLY` | `onModeration` | WP-107 |
| `DEATH` | `onDeath` | WP-107 |
| `BROADCAST` | `onBroadcast` | WP-107 |
| `XPOST` | `onXPost` | WP-107 |
| `PIN` | `onPin` | WP-107 |
| `POLLSTART` | `onPoll` | WP-107 |
| `POLLSTOP` | `onPoll` | WP-107 |
| `VOTECAST` | `onPoll` | WP-107 |
| `VOTECOUNTED` | `onPoll` | WP-107 |
| `NAMES` | `onNames` | WP-107 |
| `ME` | `onMe` | WP-107 |
| `PRIVMSG` | `onWhisper` | WP-107 |
| `PRIVMSGSENT` | `ignored (nullptr)` | WP-107 |
| `ERR` | `onError` | WP-107 |
| `REFRESHCHATASSETS` | `onRefreshAssets` | WP-107 |
| `UPDATEUSER` | `onUserUpdated` | WP-107 |
| `JOIN` | `onUserPresence` | WP-107 |
| `QUIT` | `onUserPresence` | WP-107 |
| `USERSDELTA` | `onUserPresence` | WP-107 |
<!-- dgg-events:end -->

Client → server frames sent: `CASTVOTE`, `DIE`, `MSG`, `PRIVMSG` (`MSG`, `PRIVMSG` whisper, `CASTVOTE`, `DIE`). Other DGG behaviours that must have explicit rows in PARITY when split out: history hold-back until manifests load, `/mentions` (disabled by server — keep the explanatory message), stream polling every 60 s vs live-socket freshness, login-key auth (never logged), combos, flairs, rainbow nicks, pinned message, polls (+`dggPollSize`), site embeds window, viewer list, `no-http2` workaround (`x-dggerino/no-http2`).

---

## Appendix F — Test inventory (549 cases) and where each is ported

Every C++ test **case** (`TEST/TEST_F/TEST_P`) is in scope for porting unless its file is `OUT`. Counts are extracted from the source; the checker re-counts them. Rust test names follow §6.4.

**Status (2026-12-24):** `DONE` and other earlier notes are kept as recorded. `TODO` rows were re-checked by test name only, which says nothing about passing: `PORTED` means every case has a same-named Rust test. A row still `TODO` may have renamed Rust tests.

<!-- tests:start -->
| C++ test file | Cases | Crate | WP | Status |
|---|---|---|---|---|
| `tests/src/AccessGuard.cpp` | 2 | chat-util | WP-101 | DROPPED (no Rust type: std, serde or bitflags replace it) |
| `tests/src/Aliases.cpp` | 4 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/ApngDecoder.cpp` | 7 | chat-images | WP-105 | PORTED (covered by `apng_parity`) |
| `tests/src/AsciiArt.cpp` | 3 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/BalancedResolverResults.cpp` | 14 | chat-net | WP-102 | PORTED (covered by crate tests) |
| `tests/src/BasicPubSub.cpp` | 3 | chat-net | WP-102 | PORTED (covered by `chat-net/src/pubsub.rs` tests) |
| `tests/src/BttvLiveUpdates.cpp` | 1 | emote-providers | WP-407 | PORTED (`tests/providers.rs`; the test server is written in Rust) |
| `tests/src/CancellationToken.cpp` | 11 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/ChannelChatters.cpp` | 5 | chat-model | WP-103 | DONE |
| `tests/src/ChannelHelpers.cpp` | 2 | chat-model | WP-103 | DONE |
| `tests/src/ChatterSet.cpp` | 3 | chat-model | WP-103 | DONE |
| `tests/src/ColorInput.cpp` | 1 | app-ui | WP-303 | PORTED (the case as a unit test in `live/dialogs.rs`) |
| `tests/src/Commands.cpp` | 5 | chat-rules | WP-305 | PORTED (`E2E` is `commands::end_to_end` in `twitch-chat/tests/server.rs`) |
| `tests/src/Contributors.cpp` | 1 | app-ui | WP-303 | PORTED (the case as a unit test in `live/pages.rs`) |
| `tests/src/DggAccount.cpp` | 2 | dgg | WP-106 | DONE |
| `tests/src/DggEmoteCss.cpp` | 51 | emote-css | WP-104 | DONE |
| `tests/src/DggFrame.cpp` | 8 | dgg | WP-106 | DONE |
| `tests/src/DggLiveSocket.cpp` | 3 | dgg | WP-106 | DONE |
| `tests/src/DggManifest.cpp` | 8 | dgg | WP-106 | DONE |
| `tests/src/DggMentions.cpp` | 11 | dgg | WP-106 | DONE |
| `tests/src/DggMessage.cpp` | 55 | dgg | WP-107 | DONE |
| `tests/src/DggStream.cpp` | 14 | dgg | WP-106 | DONE |
| `tests/src/Emojis.cpp` | 2 | chat-images | WP-105 | PORTED (written 2026-12-24, not run) |
| `tests/src/EventSubMessages.cpp` | 2 | twitch-eventsub | WP-405 | DONE |
| `tests/src/ExponentialBackoff.cpp` | 3 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/Filters.cpp` | 5 | chat-rules | WP-304 | TODO (3/5 matched by name; the 3 pass) |
| `tests/src/FlagsEnum.cpp` | 12 | chat-util | WP-101 | DROPPED (no Rust type: std, serde or bitflags replace it) |
| `tests/src/FormatTime.cpp` | 6 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/FunctionRef.cpp` | 6 | chat-util | WP-101 | DROPPED (no Rust type: std, serde or bitflags replace it) |
| `tests/src/Helix.cpp` | 1 | twitch-helix | WP-402 | DONE |
| `tests/src/Helpers.cpp` | 15 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/HighlightCommon.cpp` | 3 | chat-rules | WP-304 | TODO |
| `tests/src/HighlightController.cpp` | 3 | chat-rules | WP-304 | DONE |
| `tests/src/HighlightOutcome.cpp` | 6 | chat-rules | WP-304 | TODO |
| `tests/src/HighlightSounds.cpp` | 1 | chat-rules | WP-306 | PORTED (passes) |
| `tests/src/Hotkeys.cpp` | 1 | chat-rules | WP-305 | PORTED (all 12 argument examples pass) |
| `tests/src/IgnoreController.cpp` | 1 | chat-rules | WP-304 | DONE |
| `tests/src/Image.cpp` | 4 | chat-images | WP-105 | PORTED (written 2026-12-24, not run) |
| `tests/src/ImageUploader.cpp` | 9 | platform | WP-504 | Implemented, CI pending |
| `tests/src/IncognitoBrowser.cpp` | 1 | platform | WP-506 | DONE (Windows unit tests, 2026-12-28) |
| `tests/src/InputCompletion.cpp` | 16 | chat-rules | WP-302 | 15 strategy cases covered by chat-rules and app-ui tests. EmptyPopupDoesNotConsumeEnter is covered through GPUI key delivery in app-ui |
| `tests/src/InputHighlighter.cpp` | 3 | app-ui | WP-302 | DONE |
| `tests/src/IrcHelpers.cpp` | 1 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/IrcMessageHandler.cpp` | 4 | twitch-irc | WP-401 | DONE in twitch-chat (all 120 snapshots match) |
| `tests/src/LimitedQueue.cpp` | 6 | chat-model | WP-103 | DONE |
| `tests/src/LinkInfo.cpp` | 3 | emote-providers | WP-408 | PORTED |
| `tests/src/LinkParser.cpp` | 4 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/MessageLayout.cpp` | 1 | chat-layout | WP-201 | PORTED |
| `tests/src/MessageLayoutContainer.cpp` | 4 | chat-layout | WP-201 | TODO (3/4 matched by name) |
| `tests/src/MessageSimilarity.cpp` | 1 | chat-model | WP-103 | DONE |
| `tests/src/ModerationAction.cpp` | 1 | chat-rules | WP-305 | PORTED (six parsing examples pass. Checks the custom icon URL only, without image comparison) |
| `tests/src/NativeMessaging.cpp` | 4 | platform | WP-503 | TODO |
| `tests/src/NetworkCommon.cpp` | 4 | chat-net | WP-102 | PORTED (written 2026-12-24, not run) |
| `tests/src/NetworkRequest.cpp` | 11 | chat-net | WP-102 | PORTED (with `src/request.rs` tests; no `finally` or multipart cases; written 2026-12-24, not run) |
| `tests/src/NetworkResult.cpp` | 3 | chat-net | WP-102 | DROPPED (no Qt error codes; `format_error` differs, see `DEVIATIONS.md`) |
| `tests/src/NotebookTab.cpp` | 9 | app-ui | WP-301 | PORTED (five tab-mark cases as unit tests, four scroll cases as GPUI interaction tests) |
| `tests/src/NotificationController.cpp` | 2 | chat-rules | WP-306 | PORTED (passes; `StatusMessagesRespectUsernameStyle` in `twitch-chat`, for the lines, not through a whole channel) |
| `tests/src/OnceFlag.cpp` | 4 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/Plugins.cpp` | 36 | — | WP-701 | TODO |
| `tests/src/QMagicEnum.cpp` | 10 | chat-util | WP-101 | DROPPED (no Rust type: std, serde or bitflags replace it) |
| `tests/src/RatelimitBucket.cpp` | 1 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/Scrollbar.cpp` | 2 | app-ui | WP-203 | PORTED |
| `tests/src/Selection.cpp` | 10 | chat-model | WP-103 | DONE |
| `tests/src/Settings.cpp` | 5 | app-core | WP-308 | PORTED (passes) |
| `tests/src/SeventvEventAPI.cpp` | 2 | emote-providers | WP-407 | PORTED (`tests/providers.rs`; the test server is written in Rust) |
| `tests/src/SignalVector.cpp` | 3 | chat-model | WP-103 | DONE |
| `tests/src/SplitInput.cpp` | 26 | app-ui | WP-302 | PARTIAL (unit tests cover whisper targets, selection and undo, completion undo, popup key routing, multiline and Unicode cycling, and duplicate choices; the popup, send and undo cases also pass through GPUI key delivery. The reply cases pass too, with WP-410) |
| `tests/src/SpriteSheet.cpp` | 14 | chat-images | WP-105 | PORTED (written 2026-12-24, not run) |
| `tests/src/TabHistory.cpp` | 15 | chat-util | WP-301 | PORTED (all 15 pass in `tests/tab_history_parity.rs`) |
| `tests/src/TwitchChannel.cpp` | 3 | twitch-chat | WP-404 | DONE |
| `tests/src/TwitchIrc.cpp` | 3 | twitch-irc | WP-401 | DONE |
| `tests/src/TwitchPubSubClient.cpp` | 4 | twitch-chat | WP-406 | PORTED (`tests/pubsub.rs`; the test server is written in Rust) |
| `tests/src/TwitchUserColor.cpp` | 5 | twitch-chat | WP-404 | DONE |
| `tests/src/Updates.cpp` | 3 | platform | WP-505 | DONE (in `app-core`, Windows unit tests, 2026-12-28) |
| `tests/src/UtilSerializeList.cpp` | 3 | chat-util | WP-101 | DROPPED (no Rust type: std, serde or bitflags replace it) |
| `tests/src/UtilTwitch.cpp` | 6 | twitch-chat | WP-404 | DONE |
| `tests/src/WebSocketPool.cpp` | 2 | chat-net | WP-102 | PORTED (with `src/websocket.rs` echo tests; written 2026-12-24, not run) |
| `tests/src/XDGDesktopFile.cpp` | 1 | platform | WP-506 | DONE (Windows unit tests, 2026-12-28) |
| `tests/src/XDGDirectory.cpp` | 12 | platform | WP-506 | DONE (Windows unit tests, 2026-12-28) |
| `tests/src/XDGHelper.cpp` | 1 | platform | WP-506 | DONE (Windows unit tests, 2026-12-28) |
| `tests/src/controllers/plugins/LuaUtilitiesTest.cpp` | 6 | — | WP-701 | TODO |
<!-- tests:end -->

In-scope cases: **549**, of which 42 are the plugins' (WP-701).

---

## Appendix G — Coverage checker

Save as `tools/check_port_coverage.py`. It reads the rule and inventory tables from this file and verifies them against the C++ tree. Run it with `python3 tools/check_port_coverage.py docs/RUST_PORT_PLAN.md <path-to-cpp-tree>` (WP-001 wires it into CI). Python 3.9+, standard library only.

```python
#!/usr/bin/env python3
"""Coverage checker for RUST_PORT_PLAN.md.

usage: python3 check_port_coverage.py RUST_PORT_PLAN.md /path/to/cpp/tree

Fails (exit 1) when:
  * a file in the tree matches no Appendix A rule, or a rule matches nothing
  * a rule names a WP that is not in the plan's WP tables, or an unknown crate
  * the C++ declares a setting / command / hotkey action / test that the
    Appendix B-F tables do not list (or the tables list something that is gone)
"""
import re, sys, os, glob, collections

def expand(g):
    m = re.search(r'\{([^{}]*)\}', g)
    if not m: return [g]
    return [x for alt in m.group(1).split(',') for x in expand(g[:m.start()] + alt + g[m.end():])]

def rx(g):
    parts = []
    for e in expand(g):
        parts.append(re.escape(e).replace(r'\*\*', '\0').replace(r'\*', '[^/]*').replace('\0', '.*'))
    return re.compile('^(?:' + '|'.join(parts) + ')$')

def between(md, name):
    m = re.search(r'<!-- %s:start -->(.*?)<!-- %s:end -->' % (name, name), md, re.S)
    if not m: sys.exit('missing marker block: ' + name)
    return [[c.strip() for c in l.strip().strip('|').split('|')] for l in m.group(1).splitlines()
            if l.startswith('|') and not l.startswith('|---') and not l.startswith('| #') and not l.startswith('| Glob') and not l.startswith('| Event') and not l.startswith('| C++ test')]

def tree(root):
    out = []
    for d, _, fs in os.walk(root):
        for f in fs:
            out.append(os.path.relpath(os.path.join(d, f), root).replace(os.sep, '/'))
    return sorted(out)

def extract(root):
    r = lambda p: open(os.path.join(root, p), errors='ignore').read()
    t = r('src/singletons/Settings.hpp')
    pat = re.compile(r'^[ \t]*((?:[A-Za-z_][\w:]*)(?:<[^;{}]*?>)?)\s+(\w+)\s*(?:=\s*)?\{\s*"(/[^"]*)"', re.M)
    settings = {m.group(3) for m in pat.finditer(t) if 'Setting' in m.group(1)}
    commands = set(re.findall(r'registerCommand\(\s*"(/[^"]+)"', r('src/controllers/commands/CommandController.cpp')))
    h = r('src/controllers/hotkeys/ActionNames.hpp')
    hot, cat = set(), None
    for m in re.finditer(r'\{HotkeyCategory::(\w+),|^\s*\{"([\w-]+)",\s*\n?\s*ActionDefinition', h, re.M):
        if m.group(1): cat = m.group(1)
        else: hot.add((cat, m.group(2)))
    tests = collections.Counter()
    for f in glob.glob(os.path.join(root, 'tests/src/**/*.cpp'), recursive=True):
        n = len(re.findall(r'^\s*(?:TEST|TEST_F|TEST_P)\(\s*\w+\s*,\s*\w+', open(f, errors='ignore').read(), re.M))
        if n: tests[os.path.relpath(f, root).replace(os.sep, '/')] = n
    events = set(re.findall(r'\{"([A-Z_]+)"_L1,\s*(?:&\w+::\w+|nullptr)', r('src/providers/dgg/DggChatServer.cpp')))
    return settings, commands, hot, tests, events

def main(md_path, root):
    md = open(md_path, encoding='utf-8').read()
    errs = []
    wps = set(re.findall(r'\|\s*(WP-\d{3})\s*\|', md.split('## 13.')[0]))
    layout = re.search(r'crates/[^\n]*\n(.*?)\n  fixtures/', md, re.S)
    crates = set(re.findall(r'^\s{4}([\w-]+)/', layout.group(1), re.M)) if layout else set()
    crates |= {'twitch-irc', 'twitch-helix', 'twitch-eventsub', 'twitch-pubsub', 'twitch-chat', 'fixtures', 'app', '-'}
    # ---- A: file ownership
    rules = []
    for g, crate, wp, disp, n, note in between(md, 'coverage-rules'):
        g = g.strip('`')
        if wp != '-' and wp not in wps: errs.append('rule %s: unknown %s' % (g, wp))
        if crate not in crates: errs.append('rule %s: unknown crate %s' % (g, crate))
        rules.append((rx(g), g))
    files = tree(root)
    hit = collections.Counter(); unmapped = []
    for f in files:
        for i, (r, g) in enumerate(rules):
            if r.match(f): hit[i] += 1; break
        else: unmapped.append(f)
    errs += ['UNMAPPED FILE: ' + f for f in unmapped]
    errs += ['STALE RULE (matches nothing): ' + g for i, (r, g) in enumerate(rules) if not hit[i]]
    # ---- B-F: feature inventories
    settings, commands, hot, tests, events = extract(root)
    def cmp(kind, have, want):
        errs.extend('%s in C++ but missing from table: %s' % (kind, x) for x in sorted(map(str, have - want)))
        errs.extend('%s in table but gone from C++: %s' % (kind, x) for x in sorted(map(str, want - have)))
    cmp('setting', settings, {row[2].strip('`') for row in between(md, 'settings')})
    cmp('command', commands, {row[1].strip('`') for row in between(md, 'commands')})
    cmp('hotkey', hot, {(row[1], row[2].strip('`')) for row in between(md, 'hotkeys')})
    cmp('dgg event', events, {row[0].strip('`') for row in between(md, 'dgg-events')})
    want_tests = {row[0].strip('`'): int(row[1]) for row in between(md, 'tests')}
    for f in sorted(set(tests) | set(want_tests)):
        if tests.get(f, 0) != want_tests.get(f, 0):
            errs.append('test count differs for %s: C++ %d, table %d' % (f, tests.get(f, 0), want_tests.get(f, 0)))
    print('files: %d  unmapped: %d  rules: %d  settings: %d  commands: %d  hotkeys: %d  test cases: %d' %
          (len(files), len(unmapped), len(rules), len(settings), len(commands), len(hot), sum(tests.values())))
    for e in errs: print('ERROR:', e)
    sys.exit(1 if errs else 0)

if __name__ == '__main__':
    if len(sys.argv) != 3: sys.exit(__doc__)
    main(sys.argv[1], sys.argv[2])
```
