<!--
SPDX-FileCopyrightText: 2026 Contributors to Chatterino <https://chatterino.com>
SPDX-License-Identifier: MIT
-->
# WP-004: egui + cosmic-text validation record

**Status: PROTOTYPE READY, gates open.** Run it with `cargo run --release -p app`. Uses egui/eframe 0.33.3 and cosmic-text 0.17 (newest releases that keep the 1.88 MSRV). It opens on Linux under Xvfb, which is not gate evidence.

Prototype limits: messages are single-line, emotes are animated placeholders, placeholder emotes copy by sample name but the other C++ copy rules (modes, replies) are not covered, drag selection does not auto-scroll, and attached/embedded windows and screen-reader access to chat rows are not implemented.

## Test matrix

| Gate | Acceptance test | Platforms | Status | Evidence to attach |
|---|---|---|---|---|
| 1. Rendering throughput | 500-message backlog + at least 200 animated emotes; sustain 60 fps on a documented mid-range laptop; repaint only on state/animation events | Linux, Windows, macOS | NOT RUN | profiler capture, frame-time log, hardware/OS details |
| 2. Selection/copy | Mouse selection crosses message and styled-element boundaries; copied text matches C++ selection rules | Linux, Windows, macOS | NOT RUN | test script + expected/actual clipboard text |
| 3. IME | Composition, candidate window and commit/cancel behavior in chat input | Windows; macOS; Linux X11 and Wayland | NOT RUN | screen recording + IME/desktop environment details |
| 4. Accessibility | Screen-reader navigation and names/roles/states for all non-chat widgets; written plan for custom chat content | Windows, macOS, Linux | NOT RUN | NVDA/VoiceOver/Orca results and remaining limitations |
| 5. Window behavior | Multiple windows, always-on-top, frameless and attached/embedded behavior feasible through eframe/winit | Windows, macOS, Linux | NOT RUN | prototype and per-platform result matrix |
| 6. Settings widgets | Editable tables, sorting/editing and color picker supported with `egui_extras` plus small custom widgets | Linux, Windows, macOS | NOT RUN | interactive prototype and test notes |
| 7. Dependency licensing | `cargo deny check` passes for the prototype dependency graph | CI | FAIL: BSL-1.0 (clipboard crates), OFL-1.1 and Ubuntu-font-1.0 (egui default fonts) are not allowed | cargo-deny log |

## Prototype scope

The spike must contain a real `ChannelView` slice, not only an empty window: message rows with
rich text runs, an image/emote placeholder, at least one animated emote, scrolling, selection and
clipboard copy, and a chat input with IME. Keep it inside `app-ui`; do not add UI dependencies to
core crates. Capture the exact source revision and dependency lockfile used for each run.

## Decision rule

All seven gates must pass. If a gate fails, document the failure and prepare a new owner-approved
ADR proposing the alternative UI toolkit; do not silently accept a partial pass or introduce a
Qt hybrid. WP-202+ UI implementation remains gated until this record is completed.
