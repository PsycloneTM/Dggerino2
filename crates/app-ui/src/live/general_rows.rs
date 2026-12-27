// SPDX-License-Identifier: MIT
//! Every control of the C++ General page, in its order (`GeneralPage::initLayout`), with the C++
//! defaults. `settings.rs` maps the ones that work here; the others only show.

#[derive(Debug, Clone, Copy)]
pub(super) enum Row {
    /// The heading of a section, listed at the right of the window.
    Title(&'static str),
    Sub(&'static str),
    /// Grey text that explains the controls near it.
    Note(&'static str),
    /// A note with links in it: the text, then each link's words and address.
    Rich(&'static str, &'static [(&'static str, &'static str)]),
    /// A note under one checkbox, indented.
    Detail(&'static str, &'static [(&'static str, &'static str)]),
    /// Where the cache is.
    CachePath,
    /// The line between two groups of controls.
    Line,
    /// Label, whether it is ticked, whether it has an info icon.
    Check(&'static str, bool, bool),
    /// A dropdown: label, value, info icon.
    Pick(&'static str, &'static str, bool),
    /// A dropdown that C++ also lets you type in, drawn with its own arrow button.
    Combo(&'static str, &'static str, bool),
    /// A text box filling the row: label, what it shows while empty, info icon.
    Input(&'static str, &'static str, bool),
    /// A colour button: label, colour.
    Color(&'static str, u32),
    /// A value that isn't picked from a list: label, value, info icon.
    Field(&'static str, &'static str, bool),
    Button(&'static str),
    /// Buttons side by side.
    Buttons(&'static [&'static str]),
}

impl Row {
    /// Whether a search for `query`, in lower case, finds this control.
    pub(super) fn matches(self, query: &str) -> bool {
        let found = |text: &str| text.to_lowercase().contains(query);
        match self {
            Self::Check(label, ..)
            | Self::Pick(label, ..)
            | Self::Combo(label, ..)
            | Self::Input(label, ..)
            | Self::Field(label, ..)
            | Self::Color(label, _)
            | Self::Button(label) => found(label),
            Self::Buttons(labels) => labels.iter().any(|label| found(label)),
            // these come and go with their section
            _ => false,
        }
    }
}

/// Whether a search shows all of the section that `rows` starts with: C++ does when its title or
/// one of its notes has the words.
pub(super) fn whole_section(rows: &[Row], query: &str) -> bool {
    let found = |text: &str| text.to_lowercase().contains(query);
    let title = matches!(rows.first(), Some(&Row::Title(text)) if found(text));
    title
        || rows
            .iter()
            .skip(1)
            .take_while(|row| !matches!(row, Row::Title(_)))
            .any(|&row| matches!(row, Row::Note(text) | Row::Rich(text, _) if found(text)))
}

use Row::{
    Button, Buttons, CachePath, Check, Color, Combo, Detail, Field, Input, Line, Note, Pick, Rich,
    Sub, Title,
};

#[rustfmt::skip]
pub(super) const GENERAL: &[Row] = &[
    Title("Interface"),
    Pick("Theme", "Dark", false),
    Pick("Dark system theme", "Dark", true),
    Pick("Light system theme", "Light", true),
    Combo("Zoom", "Default", false),
    Pick("Tab layout", "Top", false),
    Pick("Tab visibility", "All tabs", false),
    Pick("Tab style", "Normal", false),
    Check("Extend wrapped tabs", false, true),
    Field("Font", "Segoe UI, 10pt", false),
    Check("Show message reply context", true, true),
    Check("Show message reply button", false, true),
    Check("Show tab close button", true, true),
    Check("Always on top", false, true),
    #[cfg(windows)]
    Check("Start with Windows", false, true),
    // C++ offers these where it cannot draw its own window frame
    #[cfg(not(windows))]
    Check("Show preferences button", true, false),
    #[cfg(not(windows))]
    Check("Show user button", true, false),
    Check("Mark tabs with live channels", true, true),
    Title("Chat"),
    Combo("Pause on mouse hover", "Disabled", false),
    Pick("Pause while holding a key", "None", false),
    Combo("Mousewheel scroll speed", "Default", false),
    Check("Smooth scrolling", true, false),
    Check("Smooth scrolling on new messages", false, false),
    Check("Show input when it's empty", true, true),
    Check("Show message length while typing", false, true),
    Check("Show countdown on slow mode or when timed out", false, true),
    Check("Allow sending duplicate messages", true, true),
    Pick("Message overflow", "Highlight", false),
    Pick("Username right-click behavior", "Mention", false),
    Pick("Username right-click with modifier behavior", "Reply", false),
    Pick("Modifier for alternate right-click action", "Shift", false),
    Check("Hide scrollbar thumb", false, true),
    Check("Hide scrollbar highlights", false, false),
    Check("Pulse text input when one of your messages is successfully sent", false, true),
    Pick("Destiny.gg poll size", "Large", true),
    Title("Messages"),
    Check("Separate with lines", false, true),
    Check("Alternate background color", false, true),
    Check("Reduce opacity of message history", true, true),
    Check("Hide deleted messages", false, true),
    Check("Hide message timestamps when channel is live", false, false),
    Check("Correct ASCII art wrapping", false, true),
    Combo("Message timestamp format", "h:mm", false),
    Check("Show header timestamps", false, false),
    Check("Show announcement header", true, false),
    Check("Show subscription header", true, false),
    Check("Show watch streak header", true, false),
    Check("Show Twitch GIFs", true, true),
    Combo("Twitch GIF size", "Default", false),
    Combo("Limit message height", "Never", false),
    Combo("Limit length of deleted messages", "50 characters", false),
    Line,
    Check("Draw a line below the most recent message before switching applications.", false, true),
    Pick("Line style", "Solid", false),
    Color("Line color", 0x7f_2026),
    Title("Emotes"),
    Check("Enable", true, false),
    Check("Animate", true, false),
    Check("Animate only when Chatterino is focused", false, false),
    Check("Enable zero-width emotes", true, true),
    Check("Enable emote completion by typing :", true, true),
    Check("Use experimental smarter emote completion.", false, false),
    Combo("Size", "Default", false),
    Combo("Gigantified emote size", "4x", false),
    Check("Remove spaces between emotes", false, true),
    Check("Show unlisted 7TV emotes", false, false),
    Pick("Show emote & badge thumbnail on hover", "Always show", false),
    Pick("Emote & badge thumbnail size on hover", "Medium (default)", false),
    Pick("Emoji style (requires restart)", "Twitter", false),
    Check("Show BetterTTV global emotes", true, false),
    Check("Show BetterTTV channel emotes", true, false),
    Check("Enable BetterTTV live emote updates (requires restart)", true, false),
    Check("Send activity to BetterTTV", true, true),
    Check("Show FrankerFaceZ global emotes", true, false),
    Check("Show FrankerFaceZ channel emotes", true, false),
    Check("Show 7TV global emotes", true, false),
    Check("Show 7TV channel emotes", true, false),
    // C++ gives the personal emotes the same label
    Check("Show 7TV channel emotes", true, true),
    Check("Enable 7TV live emote updates (requires restart)", true, true),
    Check("Send activity to 7TV", true, true),
    Title("Streamer Mode"),
    Note("Chatterino can automatically change behavior if it detects that any streaming software \
          is running.\nSelect which things you want to change while streaming"),
    Pick("Enable Streamer Mode", "Automatic (Detect streaming software)", false),
    Check("Hide usercard avatars", true, true),
    Check("Hide link thumbnails", true, true),
    Check("Hide viewer count and stream length while hovering over split header", false, false),
    Check("Hide moderation actions", true, true),
    Check("Hide messages from restricted users", true, true),
    Check("Hide blocked terms", true, true),
    Check("Hide user notes", true, true),
    Check("Mute mention sounds", true, true),
    Check("Suppress Live Notifications", false, true),
    Check("Suppress Inline Whispers", true, true),
    Title("Link Previews"),
    Rich(
        "Extra information like \"youtube video stats\" or title of webpages can be loaded for \
         all links if enabled. Optionally you can also show thumbnails for emotes, videos and \
         more. The information is pulled from our servers. The Link Previews are loaded through \
         an API hosted by the Chatterino developers. These are the API Terms of Services and \
         Privacy Policy.",
        &[
            ("an API", "https://github.com/Chatterino/api"),
            ("Terms of Services", "https://braize.pajlada.com/chatterino/legal/terms-of-service"),
            ("Privacy Policy", "https://braize.pajlada.com/chatterino/legal/privacy-policy"),
        ],
    ),
    Check("Enable", false, false),
    Combo("Also show thumbnails if available", "Off", false),
    Combo("Show thumbnails of streams", "Medium", false),
    Title("Beta"),
    Rich(
        "You can receive updates earlier by ticking the box below. Report issues here.",
        &[("here", "https://chatterino.com/link/issues")],
    ),
    Check("Receive beta updates", false, false),
    Title("Browser Integration"),
    #[cfg(windows)]
    Note("The browser extension replaces the default Twitch.tv chat with Chatterino, and updates \
          the /watching split on Chatterino when Twitch.tv is open."),
    #[cfg(not(windows))]
    Note("The browser extension updates the /watching split on Chatterino when Twitch.tv is open."),
    Rich(
        "Download for Google Chrome and similar browsers.",
        &[(
            "Download for Google Chrome and similar browsers.",
            "https://chrome.google.com/webstore/detail/chatterino-native-host/glknmaideaikkmemifbfkhnomoknepka",
        )],
    ),
    Rich(
        "Download for Firefox",
        &[(
            "Download for Firefox",
            "https://addons.mozilla.org/en-US/firefox/addon/chatterino-native-host/",
        )],
    ),
    #[cfg(windows)]
    Note("Portable Chatterino does not register browser integration automatically. Registration \
          writes to your Windows user registry to point your browser extension to this copy of \
          Chatterino. You may manually register it below."),
    #[cfg(windows)]
    Button("Register browser integration"),
    #[cfg(windows)]
    Note("Chatterino only attaches to known browsers to avoid attaching to other windows by \
          accident."),
    #[cfg(windows)]
    Check("Attach to any browser (may cause issues)", false, true),
    Note("A semicolon-separated list of Chrome or Firefox extension IDs allowed to interact with \
          Chatterino's browser integration (requires restart).\nUsing multiple extension IDs from \
          different browsers may cause issues."),
    Input("Extra extension IDs", "Extension;IDs;separated;by;semicolons", false),
    #[cfg(not(windows))]
    Note("A path to write the native messaging manifest to. The manifest is already automatically \
          created for Firefox and Google Chrome if they are installed."),
    #[cfg(not(windows))]
    Input("Custom manifest path", "/full/path/to/native/messaging/manifest.json", false),
    #[cfg(not(windows))]
    Pick("Custom manifest format", "Chrome", false),
    Title("AppData & Cache"),
    Sub("Application Data"),
    Note("All local files like settings and cache files are stored in this directory."),
    Button("Open AppData directory"),
    Sub("Temporary files (Cache)"),
    Note("Files that are used often (such as emotes) are saved to disk to reduce bandwidth usage \
          and to speed up loading."),
    CachePath,
    Buttons(&["Choose cache path", "Reset", "Clear Cache"]),
    Title("Sound"),
    Pick("Sound backend (requires restart)", "Miniaudio", true),
    Check("Keep sound backend alive (requires restart)", false, true),
    Title("Advanced"),
    Sub("Chat title"),
    Note("In live channels show:"),
    Check("Uptime", false, true),
    Check("Viewer count", false, true),
    Check("Category", false, true),
    Check("Title", false, true),
    Sub("Unique chat (R9K)"),
    Note("Hide similar messages to those previously seen. Toggle hidden messages by pressing \
          Ctrl+H."),
    Check("Enable similarity checks", false, false),
    Check("Only if by the same user", true, true),
    Check("Hide my own messages", false, false),
    Check("Receive notification sounds from hidden messages", false, false),
    Combo("Similarity threshold", "0.9", false),
    Combo("Maximum delay between messages", "5s", false),
    Combo("Amount of previous messages to check", "3", false),
    Sub("Visible badges"),
    Check("Authority", true, true),
    Check("Predictions", true, false),
    Check("Channel", true, true),
    Check("Subscriber ", true, false),
    Check("Vanity", true, true),
    Check("Chatterino", true, true),
    Check("FrankerFaceZ", true, true),
    Check("7TV", true, true),
    Check("BetterTTV", true, false),
    Line,
    Check("Use custom FrankerFaceZ moderator badges", true, false),
    Check("Use custom FrankerFaceZ VIP badges", true, false),
    Check("Animate 7TV badges", true, false),
    Sub("Overlay"),
    Combo("Zoom factor", "Default", false),
    Field("Background opacity (0-255)", "50", true),
    Check("Enable Shadow", true, true),
    Field("Shadow opacity (0-255)", "255", true),
    Color("Shadow color", 0x00_0000),
    Field("Shadow radius", "8dp", true),
    Field("Shadow offset x", "2dp", true),
    Field("Shadow offset y", "2dp", true),
    Sub("Search"),
    Note("Search engine which appears when you select text and right-click a message. Select a \
          search engine preset from the dropdown below, or fill in your custom search engine URL \
          and name."),
    Check("Enable search in right-click context menu", false, true),
    Pick("Search engine preset", "Select...", false),
    Input("Search engine URL", "", false),
    Input("Search engine name", "", false),
    Check("Search in incognito/private mode", false, false),
    Sub("Miscellaneous"),
    Check("Open links in incognito/private mode", false, false),
    Check("Open streams and players in incognito/private mode", true, false),
    Check("Restart on crash (requires restart)", false, true),
    Check("Show 7TV Animated Profile Picture", true, false),
    Check("Load AVIF images", true, true),
    Check("Show moderation messages", true, true),
    Check("Show deletions of single messages", true, true),
    Check("Colorize users without color set (gray names)", true, true),
    Check("Mention users with a comma", true, true),
    Check("Show joined users (< 1000 chatters)", false, true),
    Check("Show parted users (< 1000 chatters)", false, true),
    Check("Automatically close user popup when it loses focus", true, false),
    Check("Automatically close reply thread popup when it loses focus", false, false),
    Check("Always show pinned channel message", false, true),
    Check("Display 7TV Paints", true, false),
    Check("Display 7TV Paint Shadows", true, false),
    Check("Use larger 7TV Paint Shadows", true, false),
    Detail("This aims to match the appearance of paints in the browser.", &[]),
    Check("Lowercase domains (anti-phishing)", true, true),
    Check("Show user's pronouns in user card", false, false),
    Detail(
        "Pronouns are retrieved from pr.alejo.io when a user card is opened.",
        &[("pr.alejo.io", "https://pr.alejo.io")],
    ),
    Check("Show stream title in live message", false, true),
    Check("Bold @usernames", true, true),
    Check("Color @usernames", true, true),
    Check("Try to find usernames without @ prefix", false, true),
    Check("Show username autocompletion popup menu", true, false),
    Check("Always include broadcaster in user completions", true, true),
    Pick("Username style", "Username and localized name", false),
    Combo("Username font weight", "Default", false),
    Check("Double click to open links and other elements in chat", false, true),
    Check("Unshorten links", false, true),
    Check("Only search for emote autocompletion at the start of emote names", true, true),
    Check("Only search for username autocompletion with an @", false, true),
    Check("Show Twitch whispers inline", true, true),
    Check("Automatically subscribe to participated reply threads", true, true),
    Check("Load message history on connect", true, false),
    Input(
        "Message history URL",
        "https://recent-messages.robotty.de/api/v2/recent-messages/%1",
        true,
    ),
    Field("Max number of history messages to load on connect", "800", false),
    Field("Split message scrollback limit (requires restart)", "1000", false),
    Field("Usercard scrollback limit (requires restart)", "1000", false),
    Pick("Show blocked term automod messages", "Always", true),
    Pick("Stack timeouts", "Stack", false),
    Check("Combine multiple bit tips into one", false, true),
    Check("Messages in /mentions highlights tab", true, true),
    Check("Strip leading mention in replies", true, true),
    Pick("Chat send protocol", "Default", true),
    Check("Show send message button", false, true),
    Check("Disable renaming of tabs on double-click", false, true),
    Field("Shared chat session status refresh interval", "60s", true),
    Check("Show shared chat badge for all messages", true, true),
    Pick("Twitch read connection mode (requires restart)", "Authenticated (default)", true),
    Pick("Kick connection preference (requires restart)", "Default", true),
];
