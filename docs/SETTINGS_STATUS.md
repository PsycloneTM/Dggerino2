# Settings status

"Complete" means the control saves its value and the code was traced to something that uses it.
This was checked by reading the code, not by clicking through the running app.
Counts are for Windows.

## General page: complete (84 of 181)

### Interface

- Theme
- Font family, size and weight (written 2026-12-27, compiles)
- Dark system theme (new)
- Light system theme (new)
- Zoom
- Tab layout
- Tab visibility
- Tab style
- Show tab close button
- Extend wrapped tabs (written 2026-12-27, compiles)
- Always on top
- Start with Windows
- Mark tabs with live channels
- Show preferences button, Show user button (macOS and Linux only, so not counted here)

### Chat

- Pause on mouse hover
- Pause while holding a key
- Mousewheel scroll speed
- Smooth scrolling
- Smooth scrolling on new messages
- Show input when it's empty
- Show message length while typing
- Message overflow
- Username right-click behavior
- Username right-click with modifier behavior
- Modifier for alternate right-click action
- Hide scrollbar thumb
- Hide scrollbar highlights
- Destiny.gg poll size

### Messages

- Separate with lines
- Alternate background color
- Reduce opacity of message history
- Hide deleted messages
- Show header timestamps (written 2026-12-27, compiles)
- Show announcement header (written 2026-12-27, compiles)
- Show subscription header (written 2026-12-27, compiles)
- Hide message timestamps when channel is live
- Message timestamp format
- Draw a line below the most recent message before switching applications.
- Line style
- Line color (new)

### Emotes

- Enable emote images
- Animate
- Animate only when Dggerino is focused
- Enable emote completion by typing :
- Use experimental smarter emote completion.
- Size (emotes)
- Remove spaces between emotes (new)
- Emoji style, after a restart (written 2026-12-27, compiles)
- Show emote & badge thumbnail on hover
- Emote & badge thumbnail size on hover

### Streamer Mode

- Enable Streamer Mode
- Hide usercard avatars
- Hide moderation actions
- Hide user notes
- Hide viewer count and stream length while hovering over split header (written 2026-12-27, compiles)
- Mute mention sounds

### AppData & Cache

- Open AppData directory
- Choose cache path, Reset, Clear Cache (written 2026-12-27, compiles). Clear Cache removes
  only cached images, where C++ deletes the whole folder; the 14-day clean-up does the same.

### Sound

- Sound backend, after a restart (written 2026-12-27, compiles)
- Keep sound backend alive, after a restart (written 2026-12-27, compiles)

### Advanced

- Uptime
- Viewer count
- Category
- Title
- Vanity
- Show thumbnails of streams, for the split header's tooltip (written 2026-12-27, compiles)
- Enable search in right-click context menu
- Search in incognito/private mode (written 2026-12-27, compiles)
- Open links in incognito/private mode. Windows registry discovery, Unix XDG MIME lookup with
  `xdg-settings` fallback, and macOS metadata discovery are implemented. WP-506 private-switch
  and XDG unit tests pass on Windows (2026-12-28); native browser launches remain unverified.
- Search engine preset
- Search engine URL (written 2026-12-27, compiles)
- Search engine name (written 2026-12-27, compiles)
- Show moderation messages (written 2026-12-27, compiles)
- Automatically close user popup when it loses focus
- Lowercase domains (anti-phishing)
- Bold @usernames
- Color @usernames
- Show username autocompletion popup menu
- Username font weight
- Double click to open links and other elements in chat
- Only search for emote autocompletion at the start of emote names
- Split message scrollback limit (requires restart)
- Usercard scrollback limit (requires restart)
- Show send message button
- Disable renaming of tabs on double-click

## Other pages: complete

- Accounts: add, remove, switch.
- Nicknames.
- Commands: trigger and command text.
- Highlights: phrases, users, color, sound, flash, mentions, blacklisted users, play sound while
  focused, long taskbar flash.
- Ignores: blocking.
- Filters, including "Do not filter my own messages".
- Hotkeys.
- External tools: the Streamlink options.

## Other pages: incomplete

### M3 — required for the DGG beta

- [x] Commands: "In message menu" commands appear in the DGG message context menu under "Execute command" (written 2026-12-27, compiles; WP-305).

### Deferred beyond M3 — not part of the DGG beta (NOT DONE)

- [ ] Ignores: replacements are saved but not applied. The C++ DGG path does not apply ignored-message replacements; defer to the Twitch chat implementation (WP-404).
- [ ] Moderation: moderation buttons are not shown in chat. The relevant moderation UI is part of Twitch UI (WP-410); chat logging is not M3 because the C++ DGG channel does not write chat logs (WP-306 scope note).
- [ ] Live Notifications: values are saved, but no live alerts are sent. This depends on provider live events and belongs to WP-411.
- [ ] External tools: custom player URI and Streamlink settings are wired to their launchers
  (WP-506). Custom-player URI encoding is unit-tested; the Streamlink quality and error
  windows and the Flatpak launch are written too. Native player launches have not been verified.
- [x] External tools use the image uploader settings for paste, drop, confirmation, ShareX import/export and response links (WP-504).
- [ ] Plugins: the page only says that plugins aren't part of this version. Running Lua plugins and the real page come last (WP-701).

## General page: not complete (97)

The Windows General page has 97 controls whose effects are not wired. The triage below uses the
current M3 target (a usable DGG beta), the ownership in Appendix B of `RUST_PORT_PLAN.md`, and
whether the C++ behaviour has a DGG counterpart. Every checkbox below is still **NOT DONE**; this
is a scope decision, not a claim that the setting is implemented.

### M3 — required for the DGG beta

None left.

### Deferred beyond M3 — not part of the DGG beta (72 controls, NOT DONE)

These settings depend on providers or UI that are explicitly scheduled after M3. They remain in the
settings inventory, but must not block the DGG beta. The owning work package is shown in each
subsection so the item has a future home rather than disappearing from the plan.

#### Waiting on a feature that is not there yet (WP-411 / WP-410)

- [ ] Suppress Live Notifications (no live notification is sent until WP-411)
- [ ] Messages in /mentions highlights tab (only for a `/mentions` split, which the port does not
  have; destiny.gg's `/mentions` command is disabled)

#### Reply threads and reply context (WP-410)

- [ ] Show message reply context
- [ ] Show message reply button
- [ ] Automatically close reply thread popup when it loses focus
- [ ] Always show pinned channel message (WP-410)
- [ ] Strip leading mention in replies (WP-401 / WP-306; Twitch reply implementation)

#### Twitch chat/input/message behaviour (WP-401 / WP-404 / WP-405)

- [ ] Show countdown on slow mode or when timed out (WP-404)
- [ ] Allow sending duplicate messages (WP-404)
- [ ] Correct ASCII art wrapping (WP-404)
- [ ] Show Twitch GIFs (WP-404)
- [ ] Twitch GIF size (WP-404)
- [ ] Limit length of deleted messages (WP-401 / WP-404 / WP-405 / WP-501)
- [ ] Enable zero-width emotes (WP-404)
- [ ] Hide blocked terms (WP-405)
- [ ] Suppress Inline Whispers (WP-401 / WP-409)
- [ ] Show deletions of single messages (WP-401 / WP-405 / WP-501)
- [ ] Colorize users without color set (gray names) (WP-404)
- [ ] Show joined users (< 1000 chatters) (WP-401)
- [ ] Show parted users (< 1000 chatters) (WP-401)
- [ ] Show stream title in live message (WP-404)
- [ ] Try to find usernames without @ prefix (WP-404)
- [ ] Username style (WP-404 / WP-405 / WP-501 / WP-410)
- [ ] Show Twitch whispers inline (WP-401 / WP-409)
- [ ] Automatically subscribe to participated reply threads (WP-401 / WP-501)
- [ ] Load message history on connect (WP-404 / WP-501)
- [ ] Max number of history messages to load on connect (WP-404)
- [ ] Combine multiple bit tips into one (WP-404)
- [ ] Chat send protocol (provider transport; verify with WP-404)
- [ ] Shared chat session status refresh interval (WP-404)
- [ ] Show shared chat badge for all messages (WP-404)
- [ ] Twitch read connection mode (requires restart) (WP-401)
- [ ] Open streams and players in incognito/private mode (WP-410 / WP-506)

#### Third-party providers and provider-specific media (WP-407 / WP-408 / WP-410)

- [ ] Show unlisted 7TV emotes (WP-407)
- [ ] Show BetterTTV global emotes (WP-407 / WP-410)
- [ ] Show BetterTTV channel emotes (WP-401 / WP-407 / WP-410)
- [ ] Enable BetterTTV live emote updates (requires restart) (WP-407)
- [ ] Send activity to BetterTTV (WP-407)
- [ ] Show FrankerFaceZ global emotes (WP-407 / WP-410)
- [ ] Show FrankerFaceZ channel emotes (WP-401 / WP-407 / WP-410)
- [ ] Show 7TV global emotes (WP-407 / WP-410)
- [ ] Show 7TV channel emotes (WP-401 / WP-407 / WP-410)
- [ ] Show 7TV personal emotes (WP-407)
- [ ] Enable 7TV live emote updates (requires restart) (WP-407)
- [ ] Send activity to 7TV (WP-407)
- [ ] Use custom FrankerFaceZ moderator badges (WP-407)
- [ ] Use custom FrankerFaceZ VIP badges (WP-407)
- [ ] Animate 7TV badges (WP-407)
- [ ] Show 7TV Animated Profile Picture (WP-407 / WP-410)
- [ ] Load AVIF images (WP-407; provider-setting integration)
- [ ] Display 7TV Paints (WP-407; renderer already owns generic paint layout)
- [ ] Display 7TV Paint Shadows (WP-407)
- [ ] Use larger 7TV Paint Shadows (WP-407)
- [ ] Show user's pronouns in user card (WP-408 / WP-410)
- [ ] Unshorten links (WP-408)
- [ ] Enable link previews (WP-408)
- [ ] Also show thumbnails if available (WP-408)
- [ ] Hide link thumbnails (streamer mode; there are no link previews until WP-408)

#### Overlay, browser, updater and external tools (WP-503 / WP-504 / WP-505 / WP-506)

- [x] Zoom factor (overlay) (WP-503)
- [x] Background opacity (0-255) (overlay) (WP-503)
- [x] Enable Shadow (overlay) (WP-503)
- [ ] Shadow opacity (0-255) (overlay) (WP-503): saved value is used; no control in the page
- [ ] Shadow color (overlay) (WP-503): saved value is used; no control in the page
- [ ] Shadow radius (overlay) (WP-503)
- [ ] Shadow offset x (overlay) (WP-503): saved value is used; no control in the page
- [ ] Shadow offset y (overlay) (WP-503): saved value is used; no control in the page
- [x] Restart on crash (requires restart) (WP-505, Rust panics only)
- [x] Receive beta updates (WP-505)
- [ ] Register browser integration (WP-503)
- [ ] Attach to any browser (may cause issues) (WP-503)
- [ ] Extra extension IDs (WP-503)

#### Kick (WP-501)

- [ ] Kick connection preference (requires restart)

### No DGG effect — do not block M3

The seven similarity settings (Enable similarity checks, Only if by the same user, Hide my own
messages, Receive notification sounds from hidden messages, Similarity threshold, Maximum delay
between messages, Amount of previous messages to check): the C++ sets the `Similar` flag only from
`IrcMessageHandler` (Twitch), `VectorMessageSink` and `KickChatServer`; nothing in `providers/dgg`
does. Wiring them for destiny.gg would add behaviour (§8.6).

These controls exist in the source inventory, but the corresponding C++ behaviour does not affect
DGG messages in the current product. Keep their settings keys for compatibility; do not add inert
DGG UI or invent a DGG-specific effect.

- Show watch streak header — destiny.gg messages have no watch streak header.
- Visible badges: Authority, Predictions, Channel, Subscriber, Chatterino, FrankerFaceZ, 7TV and
  BetterTTV. `DggMessageBuilder` only adds vanity badges (`BadgeVanity`, already wired).
- Gigantified emote size — only Twitch's messages have gigantified emotes.
- Hide messages from restricted users, and Show blocked term automod messages — only Twitch
  EventSub sets these flags.
- Pulse text input on your own message — `Split.cpp` compares the sender with the Twitch account.
- Always include broadcaster in user completions — `UserSource.cpp` returns before it for DGG.
- Limit message height — DGG messages are not marked as collapsible.
- Mention users with a comma — disabled for DGG.
- Only search for username autocompletion with an @ — DGG usernames do not use an @ prefix.
- Stack timeouts — DGG mutes and bans do not use timeout stacking.
