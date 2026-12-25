# M1 progress — headless DGG core

Updated 2026-12-21 from the Rust project and original C++ reference. The WP-107 repair edits in this update have not yet been compiled or run because this environment has no Rust toolchain; older validation results below refer to the previous snapshot.

## 2026-12-24: M1 closed

- WP-101, WP-102, WP-105 and WP-108 marked done in the plan. AVIF is complete and working
  (reported by the owner).
- Added: `chat-images/tests/cpp_image.rs`, `cpp_sprite_sheet.rs`, `cpp_emojis.rs`; `chat-net/tests/cpp_network_request.rs`,
  `cpp_websocket_pool.rs`. **Not compiled or run.**
- Fixed: animation frames now change once their duration is exceeded, not when it is reached (C++).
- Fixed: WebSocket handshakes now send a `User-Agent` when the caller sets none (C++).
- Carried forward: real C++ settings file (WP-308), real proxy check, multipart bodies (WP-504),
  `grid` AVIF.

The sections below are the history up to this point.

## 2026-12-21: `dgg-cli` moved to `DggChatServer`

- `dgg-cli` is now a text front end of `DggChatServer`. It checks `DGG_LOGIN_KEY` through `ME`, like
  `DggLoginPage`, and has a CLI-only `/reconnect`.
- Server parity fixes: sent whispers are chat lines, the site's error texts, replay keys for
  moderation and Vestaboards, poll state read from the channel, timeouts on site page requests.
- `apps/dgg-cli/tests/session.rs` runs a session against a local stand-in server.
- Checked on Rust 1.100.1, Linux: fmt, Clippy (`-D warnings`), 559 tests, REUSE, port coverage and
  snapshot fixtures. Not run this time: MSRV 1.88, Windows target, `cargo deny` (two new locked
  packages, `jiff-tzdb` and `jiff-tzdb-platform`).
- **Live check, 2026-12-21, Windows (reported by the maintainer):** built and connected to
  destiny.gg logged in; history, sending, whispers, `/reconnect`, `/quit` and guest mode worked.
  **M1 is complete.**
- Still to run: MSRV 1.88, Windows Clippy and `cargo deny`.

The table below is from before this update for WP-107 and WP-109.

| WP | Crate | Status | Current position / remaining work |
|---|---|---|---|
| WP-101 | `chat-util` | IN PROGRESS | First-pass helpers are present with focused parity/regression tests, including the C++ long-duration table. Full C++ test traceability and pinned-toolchain execution remain. |
| WP-102 | `chat-net` | IN PROGRESS | Balanced resolver is wired into direct WebSocket DNS/TCP/TLS/handshake dialing with IPv6/IPv4 ordering and per-address failover. `CHATTERINO2_PROXY_URL` supports HTTP/HTTPS/SOCKS5 for HTTP and HTTP/HTTPS CONNECT and SOCKS5 for WebSockets, with authentication and remote SOCKS5 DNS. Added end-to-end HTTP proxy WebSocket round-trip coverage and counters for DNS, direct endpoint and proxy failures. HTTPS-proxy WebSocket tunnelling builds and its round-trip test passes (Rust 1.100.1, Linux). Runtime validation against a real proxy remains. |
| WP-103 | `chat-model` | IMPLEMENTED | Core model crate is present. Re-run tests on the pinned toolchain before release sign-off. |
| WP-104 | `emote-css` | IMPLEMENTED | Tests pass on Linux. Visual parity against the C++ renderer remains. |
| WP-105 | `chat-images` | IN PROGRESS | Core decode/APNG/sprite/emoji code is present. New tests cover original APNG fixture pixels/durations, static images, RAM limits, sprite slicing and emoji boundaries. AVIF support remains feature-gated; animated/grid AVIF and app-provided overlay text integration remain. |
| WP-106 | `dgg` protocol/data | TESTS PORTED | All 46 C++ cases pass. Live-site check remains. |
| WP-107 | DGG messages/chat server | IN PROGRESS | Message parsers/builders and `DggChannel` are present. The server integration now wires channel send/reconnect to the websocket supervisor; loads manifests and hashed site images from the chat page and linked stylesheets; uses an injected renderer/host instead of a panic placeholder; buffers all pre-ready frames in arrival order; and implements the C++ paths for DEATH, moderation, combos, Spotlight replacement, PIN/POLL banner state, BROADCAST nested users, `USERSDELTA`, socket lifecycle, `/embed`, `/postembed`, `/quit`, and permanent-error reconnect actions. Server regression tests were added. Remaining: run fmt/build/Clippy/tests on Rust 1.100.1, integrate concrete app renderer/host adapters, and verify live DGG behavior. |
| WP-108 | `app-core` minimal | IN PROGRESS | Args, env, modes, version, paths, logging, settings and DGG account storage; tested on Linux only. Migrations stay with WP-304/308. Not tried on a real C++ settings file. |
| WP-109 | `dgg-cli` | IN PROGRESS | Plain-text client over the socket and parsers. Typed-line handling and repeat suppression follow `DggChatServer`, including `/embed` and `/postembed`, with unit tests (formatted, built, 8 tests pass). Remaining: move to `DggChatServer`. |

## Changes in this M1 update

- Integrated `BalancedResolverResults` into the WebSocket dial path: Tokio resolves DNS, the legacy IPv6/IPv4 order is applied, and each address is tried with TCP + TLS + WebSocket handshake while preserving the original hostname for SNI/certificate checks.
- Added HTTP/HTTPS/SOCKS5 proxy configuration through `CHATTERINO2_PROXY_URL`; HTTP clients use reqwest's SOCKS feature, and WebSocket clients tunnel through HTTP CONNECT or SOCKS5. Basic and SOCKS5 username/password auth, remote SOCKS5 DNS, and an end-to-end HTTP-proxy WebSocket round-trip are covered by tests. Proxy credentials are redacted from debug output. HTTPS-proxy WebSocket tunnelling builds and its test passes.
- Added a loopback-only async `HttpServer` for OAuth callbacks, plus bounded header/body handling and a callback that receives the original request target.
- Added legacy `parse_header_list` compatibility and regression tests.
- Added shared `NetworkDiagnostics` counters for HTTP starts/successes/failures/timeouts and WebSocket attempts/opens/failures/closes/bytes, plus direct DNS/endpoint and proxy outcomes, with snapshot tests.
- Added DGG account display formatting to match the C++ account's normalized `toString()` behavior.
- Added DGG account construction, display-name, and account-manager load/update/select/remove/persistence regression tests.
- Tightened DGG ISO timestamp parsing and WebSocket auth-cookie destination restrictions (see crate code and tests).
- Added image regression tests using the original C++ APNG expected pixel buffers and static PNG/sprite/emoji references.
- Added focused `chat-util` regression coverage and updated crate/plan status notes.

- Ported `DggChannel` and added the `chat-model` dependency to `dgg`.
- Repaired DGG chat-server integration against `DggChatServer.cpp`: socket send and manual reconnect controls; site page/CSS image discovery and full emote/badge renderer injection; serialized all-frame startup buffering; DEATH, moderation, combo, Spotlight, poll, pin and presence handling; broadcast nested-user parsing; permanent error reconnect links; and host callbacks for `/embed` and `/quit`. Added server-level regression tests. The changes are source-reviewed but not compiler-verified in this environment.

## DggMessageBuilder plan (WP-107)

The C++ file is 1,887 lines; the first 820 are private helpers. Steps, each built and checked on its own:

1. Pure text helpers: nick words, chat-user spans, X handles, http links, dollars. **Done.**
2. Words and elements, in two parts:
   - 2a. The shared `MessageBuilder` core in `chat-model` (`append`, `append_or_emplace_text`, `add_link`, `add_word_from_user_message`; no chatters). **Done.**
   - 2b. The DGG words, in two parts:
     - 2b-i. `append_plain_word` (`crates/dgg/src/builder/words.rs`): hash links, nick mentions with flair colour and rainbow, greentext, links, plain text. **Done.**
     - 2b-ii. `append_word` (emotes, emoji) and `collect_elements`, with the `EmoteFactory` trait (`words.rs`). **Done** (4 tests; checked with Rust 1.91.1, not the pinned 1.100.1).
3. `make_chat_message` (`chat.rs`), with badges; highlights (WP-304), nicknames, local time and link resolving sit behind the `ChatHost` trait. **Done** (3 tests; checked with Rust 1.91.1).
4. `make_combo_message` and the splat/spacer images (`combo.rs`). The images are described as `LineImage` and made by the `ImageFactory` trait, so `dgg` does not need `chat-images`. **Done** (2 tests; checked with Rust 1.91.1).
5. System, reconnect and moderation lines (`system.rs`). **Done** (4 tests; checked with Rust 1.91.1).
6. Death messages and the death icon (`death.rs`). **Done** (checked with Rust 1.91.1).
7. Site events and broadcasts (`event.rs`). The highlight call takes `HighlightArgs`. **Done** (step 6 and 7: 4 tests).
8. X posts (`xpost.rs`). **Done** (2 tests).
9. Vestaboard (`vestaboard.rs`). **Done** (2 tests).
10. Pin banner and poll text (`pin.rs`, `poll.rs`). **Done** (3 tests).

Design decision for step 2b: the message types are generic over the image set, so the DGG builder takes a small image-factory trait (turning an `EmoteAsset` or emoji into the model's emote type) and `dgg` stays independent of `chat-images`.

## Validation status

2026-12-20, Rust 1.100.1, x86_64 Linux.

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` and
  `cargo test --workspace --locked` pass (462 tests). The R2 archive failed this Clippy command on
  a `panic!` in `chat-util/tests/link_parser.rs`.
- The same Clippy command passes with `--target x86_64-pc-windows-gnu` (compile and lint only).
- `cargo check --workspace --all-targets --locked` passes on Rust 1.88.0, the declared MSRV.
- `cargo deny check` (0.22.3) passes with no ignored advisories.
- `reuse lint` (6.3.0) passes. Asset provenance is described in `rust-port/ASSET_LICENSING.md`.
- The CI coverage job is pinned to `PsycloneTM/dggerino` at
  `5efc6db2397d7492a0987fe43e80ec2dcd89f17d`. The workflow has not run on GitHub.
- Not run: macOS, Windows tests (Wine crashed in the build sandbox), release build, a real C++
  settings file, any live server.

Re-checked 2026-12-21 (Rust 1.100.1, Linux): `cargo build --workspace --all-targets --locked`,
`cargo fmt --all --check` and `cargo clippy --workspace --all-targets --locked -- -D warnings` pass after
formatting `dgg-cli` and replacing `chunks_exact` with `as_chunks` in `dgg/src/md5.rs`. `cargo test` was
re-run only for `chat-net`, `dgg` and `dgg-cli`, all passing; the full workspace test run was not repeated.

## Dependency changes (2026-12-20)

- `tokio-tungstenite` 0.21 → 0.30, `tokio-rustls` 0.25 → 0.26, `rcgen` 0.13 → 0.14 and `time`
  0.3.45 → 0.3.55, to clear the RustSec advisories.
- `chrono` (unmaintained, RUSTSEC-2026-0543) replaced by `jiff`. The C++
  `formatLongFriendlyDuration` table is now ported; old and new code also agreed on 3,000,000
  random date pairs (one-off comparison, not committed).
- MSRV 1.85 → 1.88, required by the patched `time`.
- `rustls` uses the `ring` provider, which `rustls` now deprecates for lacking post-quantum key
  exchange. Moving to `aws-lc-rs` is an open decision.

Fixed after the first run: APNG sequence-number check that rejected valid animations; proxy URLs without
a host being accepted; input with no certificate being accepted as a root certificate; several tests that
disagreed with the C++ behaviour or with rustls error text.

WP-106: the 46 cases of `DggAccount`, `DggFrame`, `DggLiveSocket`, `DggManifest`, `DggMentions` and
`DggStream` are ported in `crates/dgg/tests/cpp_*.rs`. The 55 `DggMessage` cases are ported in
`cpp_message.rs` and pass. M1 still needs them green, the rest of WP-107 and
`dgg-cli` (WP-109). `mentions_date_text` formats UTC, so WP-107 must apply the
local offset.
