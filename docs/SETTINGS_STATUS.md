# Settings status

"Complete" means the control saves its value and the code was traced to something that uses it.
This was checked by reading the code, not by clicking through the running app.
Counts are for Windows.

## General page: complete (67 of 181)

### Interface

- Theme
- Dark system theme (new)
- Light system theme (new)
- Zoom
- Tab layout
- Tab visibility
- Tab style
- Show tab close button
- Always on top
- Start with Windows
- Mark tabs with live channels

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
- Hide message timestamps when channel is live
- Message timestamp format
- Draw a line below the most recent message before switching applications.
- Line style
- Line color (new)

### Emotes

- Enable emote images
- Animate
- Animate only when Chatterino is focused
- Enable emote completion by typing :
- Use experimental smarter emote completion.
- Size (emotes)
- Remove spaces between emotes (new)
- Show emote & badge thumbnail on hover
- Emote & badge thumbnail size on hover

### Streamer Mode

- Enable Streamer Mode
- Hide usercard avatars
- Hide moderation actions
- Hide user notes
- Mute mention sounds

### AppData & Cache

- Open AppData directory

### Advanced

- Uptime
- Viewer count
- Category
- Title
- Vanity
- Enable search in right-click context menu
- Search engine preset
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
- Highlights: phrases, users, color, sound, flash, mentions, blacklisted users.
- Ignores: blocking.
- Filters, including "Do not filter my own messages".
- Hotkeys.
- External tools: the Streamlink options.

## Other pages: incomplete

- Commands: "In message menu" is saved but unused.
- Ignores: replacements are saved but not applied.
- Moderation: chat logs aren't written, and moderation buttons aren't shown in chat.
- Live Notifications: values are saved, but no live alerts are sent.
- External tools: the custom player URI scheme and the image uploader are saved but unused.
- Plugins: not part of this version.

## General page: not complete (114)

### Interface

- Extend wrapped tabs
- Font
- Show message reply context
- Show message reply button

### Chat

- Show countdown on slow mode or when timed out
- Allow sending duplicate messages
- Pulse text input when one of your messages is successfully sent

### Messages

- Correct ASCII art wrapping
- Show header timestamps
- Show announcement header
- Show subscription header
- Show watch streak header
- Show Twitch GIFs
- Twitch GIF size
- Limit message height
- Limit length of deleted messages

### Emotes

- Enable zero-width emotes
- Gigantified emote size
- Show unlisted 7TV emotes
- Emoji style
- Show BetterTTV global emotes
- Show BetterTTV channel emotes
- Enable BetterTTV live emote updates (requires restart)
- Send activity to BetterTTV
- Show FrankerFaceZ global emotes
- Show FrankerFaceZ channel emotes
- Show 7TV global emotes
- Show 7TV channel emotes
- Show 7TV personal emotes (labelled like the channel option)
- Enable 7TV live emote updates (requires restart)
- Send activity to 7TV

### Streamer Mode

- Hide link thumbnails
- Hide viewer count and stream length while hovering over split header
- Hide messages from restricted users
- Hide blocked terms
- Suppress Live Notifications
- Suppress Inline Whispers

### Link Previews

- Enable link previews
- Also show thumbnails if available
- Show thumbnails of streams

### Beta

- Receive beta updates

### Browser Integration

- Register browser integration
- Attach to any browser (may cause issues)
- Extra extension IDs

### AppData & Cache

- Choose cache path, Reset, Clear Cache

### Sound

- Sound backend (requires restart)
- Keep sound backend alive (requires restart)

### Advanced

- Enable similarity checks
- Only if by the same user
- Hide my own messages
- Receive notification sounds from hidden messages
- Similarity threshold
- Maximum delay between messages
- Amount of previous messages to check
- Authority
- Predictions
- Channel
- Subscriber
- Chatterino
- FrankerFaceZ
- 7TV
- BetterTTV
- Use custom FrankerFaceZ moderator badges
- Use custom FrankerFaceZ VIP badges
- Animate 7TV badges
- Zoom factor
- Background opacity (0-255)
- Enable Shadow
- Shadow opacity (0-255)
- Shadow color
- Shadow radius
- Shadow offset x
- Shadow offset y
- Search engine URL
- Search engine name
- Search in incognito/private mode
- Open links in incognito/private mode
- Open streams and players in incognito/private mode
- Restart on crash (requires restart)
- Show 7TV Animated Profile Picture
- Load AVIF images
- Show moderation messages
- Show deletions of single messages
- Colorize users without color set (gray names)
- Mention users with a comma
- Show joined users (< 1000 chatters)
- Show parted users (< 1000 chatters)
- Automatically close user popup when it loses focus (value is saved, nothing reads it)
- Automatically close reply thread popup when it loses focus
- Always show pinned channel message
- Display 7TV Paints
- Display 7TV Paint Shadows
- Use larger 7TV Paint Shadows
- Show user's pronouns in user card
- Show stream title in live message
- Try to find usernames without @ prefix
- Always include broadcaster in user completions
- Username style
- Unshorten links
- Only search for username autocompletion with an @
- Show Twitch whispers inline
- Automatically subscribe to participated reply threads
- Load message history on connect
- Max number of history messages to load on connect
- Show blocked term automod messages
- Stack timeouts
- Combine multiple bit tips into one
- Messages in /mentions highlights tab
- Strip leading mention in replies
- Chat send protocol
- Shared chat session status refresh interval
- Show shared chat badge for all messages
- Twitch read connection mode (requires restart)
- Kick connection preference (requires restart)

## Likely no visible effect in DGG chat

In the C++ these never apply to destiny.gg messages, so porting them would change nothing in DGG:

- Stack timeouts: DGG mutes and bans don't go through timeout stacking.
- Limit message height: DGG messages aren't marked as collapsible.
- Mention users with a comma: turned off for DGG.
- Only search for username autocompletion with an @: destiny.gg names have no @, so both the C++
  and the port skip this there.
