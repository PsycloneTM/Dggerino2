# DGG server repair — 2026-12-21

This change set addresses the nine repair areas identified in the review of `dggerino-rust-layout.zip`, using `Dggerino-dgg(19).zip` as the behavior reference.

1. **Channel sending and reconnect:** `DggChannelBackend` now delegates chat sends to the websocket control handle. Reconnect is an explicit supervisor command, works during retry backoff, and remains available after permanent `ERR` responses.
2. **Assets and rendering:** startup fetches the emote/flair manifests plus the embedded chat page and its linked stylesheets, then learns hashed site images. A real `DggRenderFactory` is injected; the panic-based dummy renderer has been removed.
3. **DEATH:** events are deduplicated, prior messages from the affected user are disabled, active combos are completed, and the death message is added.
4. **Polls:** `POLLSTART`, `POLLSTOP`, `VOTECAST`, and `VOTECOUNTED` update channel poll state; they no longer create timeline messages. Disconnect ends the current poll.
5. **Pins:** `PIN` updates or clears the pinned banner only; it does not create a timeline message.
6. **Combos:** repeated permitted emotes replace the previous line with a count line; the combo is completed when a different event/message arrives.
7. **Spotlight:** the matching author's original message is found by message key and replaced while preserving its original timestamp; unmatched Spotlights are appended.
8. **Other server integration:** moderation disables previous messages from muted/banned users; `SUBONLY` is marked as moderation; broadcast authors are parsed from the nested `user`; `USERSDELTA` reads `users` and `removed`; socket open/close resets pin, poll, auth and combo state; stylesheet refresh and clickable permanent-error reconnect messages are handled; `/embed`, `/postembed`, and `/quit` are host callbacks. The channel backend now uses a `Weak` server reference to avoid an ownership cycle.
9. **Regression tests:** added server tests for ordered startup buffering, pin/poll state, moderation, death, Spotlight replacement, user deltas, reconnect links and explicit-restart session cleanup; added a socket control test for supervisor restart requests.

## Verification status

The source changes were reviewed against the C++ handlers and workspace APIs. They have **not** been compiled or run in the current container because `cargo`, `rustc`, and `rustfmt` are unavailable. Earlier build/test results in the project documentation predate these changes. The next acceptance step is to run `cargo fmt --all --check`, `cargo build --workspace --all-targets --locked`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked` on the pinned Rust 1.100.1 toolchain, then verify a real DGG connection and the host-provided rendering/URL/quit callbacks.
