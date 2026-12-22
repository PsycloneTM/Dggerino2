<!--
SPDX-FileCopyrightText: 2026 Contributors to Chatterino <https://chatterino.com>
SPDX-License-Identifier: MIT
-->
# WP-004: screen-reader plan for chat content

> The spike and its `--spike` flag have since been removed from the code. What follows is a record; to run it, check out a commit that still has `crates/app-ui/src/platform.rs`.

Chat is painted on a canvas, so GPUI creates no accessibility nodes for it by itself.

## In the spike

- The chat area is a focusable list. While a screen reader is active, each visible message is a list
  item over its painted row, named with the message text and emote names, with its position in the backlog.
- Up, Down, Page Up, Page Down, Home and End move the current message, which is reported as the active
  descendant. Ctrl+C (Cmd+C) copies it.
- Nothing is built when no screen reader is listening, so rendering cost is unchanged.

## For the real `ChannelView` (WP-202 onward)

- Build each item's name from the message model, not from painted glyphs: time, badges that carry
  meaning, author, text, emote names, then state such as deleted or highlighted.
- Expose links, mentions and moderation buttons as child nodes with their own actions.
- Keep the current message stable by message ID when the backlog trims or messages are inserted above.
- Announce new messages through a polite live region, off by default and rate-limited. GPUI 0.3.0's
  element builder has no live-region setting that I found, so this needs an upstream change or a custom element.

## Also outstanding

Text inputs report name, placeholder, value, caret and selection. A screen reader cannot yet move the
caret or change the selection, and word boundaries are not reported.
