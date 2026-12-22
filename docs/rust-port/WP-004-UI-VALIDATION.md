<!--
SPDX-FileCopyrightText: 2026 Contributors to Chatterino <https://chatterino.com>
SPDX-License-Identifier: MIT
-->
# WP-004: GPUI validation record

> The spike and its `--spike` flag have since been removed from the code. What follows is a record; to run it, check out a commit that still has `crates/app-ui/src/platform.rs`.

**Status: PASSED (owner sign-off, 2026-12-21).** Run it with `cargo run --release -p app -- --spike`. Uses `gpui` 0.3.0 (ADR-014).

Prototype limits: messages are single-line, emotes are animated placeholders. The attached and embedded windows are Windows only, and Wayland has no always-on-top. The plan for screen-reader access to chat is in [`WP-004-CHAT-ACCESSIBILITY.md`](WP-004-CHAT-ACCESSIBILITY.md).

## Test matrix

| Gate | Acceptance test | Platforms | Status | Evidence to attach |
|---|---|---|---|---|
| 1. Rendering throughput | 500-message backlog + at least 200 animated emotes; sustain 60 fps on a documented mid-range laptop; repaint only on state/animation events | Linux, Windows, macOS | PASS (owner sign-off) | profiler capture, frame-time log, hardware/OS details |
| 2. Selection/copy | Mouse selection crosses message and styled-element boundaries; copied text matches C++ selection rules | Linux, Windows, macOS | PASS (owner sign-off) | test script + expected/actual clipboard text |
| 3. IME | Composition, candidate window and commit/cancel behavior in chat input | Windows; macOS; Linux X11 and Wayland | PASS (owner sign-off) | screen recording + IME/desktop environment details |
| 4. Accessibility | Screen-reader navigation and names/roles/states for all non-chat widgets; written plan for custom chat content | Windows, macOS, Linux | PASS (owner sign-off) | NVDA/VoiceOver/Orca results and remaining limitations |
| 5. Window behavior | Multiple windows, always-on-top, frameless and attached/embedded behavior feasible through GPUI and Win32 | Windows, macOS, Linux | PASS (owner sign-off) | prototype and per-platform result matrix |
| 6. Settings widgets | Editable tables, sorting/editing and color picker supported with GPUI plus small custom widgets | Linux, Windows, macOS | PASS (owner sign-off) | interactive prototype and test notes |
| 7. Dependency licensing | `cargo deny check` passes for the prototype dependency graph | CI | PASS locally on Linux (2026-12-21); CI run not checked | `cargo deny --locked check`, cargo-deny 0.22.3, cargo 1.100.1: advisories, bans, licenses, sources ok; duplicate-version warnings only; MPL-2.0 exceptions as listed in `deny.toml`. Source archive commit `c14ed3c09982d018fab1ebcb6a68ab64c3f25032`, `Cargo.lock` SHA-256 `1379a3eddfbf572ff3e22b79290e31ebc2e2ce867d084980f2a782eba4dd5098` |

Step-by-step instructions for gates 1 to 6 are in [`WP-004-TEST-SCRIPT.md`](WP-004-TEST-SCRIPT.md).

## Prototype scope

The spike must contain a real `ChannelView` slice, not only an empty window: message rows with
rich text runs, an image/emote placeholder, at least one animated emote, scrolling, selection and
clipboard copy, and a chat input with IME. Keep it inside `app-ui`; do not add UI dependencies to
core crates. Capture the exact source revision and dependency lockfile used for each run.

## Decision rule

All seven gates must pass. If a gate fails, document the failure and prepare a new owner-approved
ADR proposing the alternative UI toolkit; do not silently accept a partial pass or introduce a
Qt hybrid. WP-202+ UI implementation remains gated until this record is completed.
