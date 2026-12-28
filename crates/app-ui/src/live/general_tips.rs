// SPDX-License-Identifier: MIT
//! What the info icons of the General page say: the tooltips of the C++ (`GeneralPage.cpp`),
//! in its words.

use gpui::prelude::*;
use gpui::{Context, SharedString, Window, div, px, rgb};

/// The explanation of the control labelled `label`.
pub(super) fn of(label: &str) -> Option<&'static str> {
    Some(match label {
        "Extend wrapped tabs" => {
            "When horizontal tabs are wrapped, extend the line for the whole width of the window."
        }
        "Show message reply context" => {
            "This setting will only affect how messages are shown. You can reply to a message regardless of this setting."
        }
        "Show message reply button" => "Show a reply button next to every chat message",
        "Show tab close button" => {
            "When disabled, the x to close a tab will be hidden.\nTabs can still be closed by right-clicking or pressing Ctrl+Shift+W."
        }
        "Always on top" => "Always keep Chatterino as the top window.",
        "Start with Windows" => "Start Chatterino when your computer starts.",
        "Mark tabs with live channels" => {
            "Shows a red dot in the top right corner of a tab to indicate one of the channels in the tab is live."
        }
        "Show input when it's empty" => "Show the chat box even when there is nothing typed.",
        "Show message length while typing" => {
            "Show how many characters are currently in your input box.\nUseful for making sure you don't go past the 500 character Twitch limit, or a lower limit enforced by a moderation bot"
        }
        "Show countdown on slow mode or when timed out" => {
            "Show how long you may need to wait before being able to send in a Twitch channel again if the channel is in slow mode or if you have been timed out"
        }
        "Allow sending duplicate messages" => {
            "Allow a single message to be repeatedly sent without any changes."
        }
        "Hide scrollbar thumb" => {
            "Hiding the scrollbar thumb (the handle you can drag) will disable all mouse interaction in the scrollbar."
        }
        "Pulse text input when one of your messages is successfully sent" => {
            "Pulses the text input in a green color whenever a message of yours is successfully sent in the matching channel."
        }
        "Separate with lines" => "Adds a line between each message to help better tell them apart.",
        "Alternate background color" => {
            "Slightly change the background behind every other message to help better tell them apart."
        }
        "Reduce opacity of message history" => {
            "Reduce opacity of messages that were posted before Chatterino was started or while re-connecting."
        }
        "Hide deleted messages" => "When enabled, messages deleted by moderators will be hidden.",
        "Correct ASCII art wrapping" => {
            "Limit the width of messages containing ASCII art to match the width of Twitch web chat."
        }
        "Show Twitch GIFs" => {
            "Twitch GIFs will be shown inline. When disabled, they're shown as links."
        }
        "Draw a line below the most recent message before switching applications." => {
            "Adds an underline below the most recent message sent before you tabbed out of Chatterino."
        }
        "Enable zero-width emotes" => {
            "When disabled, emotes that overlap other emotes, such as BTTV's cvMask and 7TV's RainTime, will appear as normal emotes."
        }
        "Enable emote completion by typing :" => {
            "With this setting enabled, typing the colon character opens the colon-completion popup which gives you an updating list of emotes matching the text after the colon."
        }
        "Remove spaces between emotes" => {
            "When enabled, adjacent emotes will no longer have an added space separating them."
        }
        "Send activity to BetterTTV" => {
            "When enabled, Chatterino will signal an activity to BetterTTV when you send a chat message. This is used for badges,  and personal emotes. When disabled, no activity is sent and others won't see your cosmetics."
        }
        "Show 7TV channel emotes" => "This requires '7TV live updates' to work.",
        "Enable 7TV live emote updates (requires restart)" => {
            "When enabled, channel emotes will get updated automatically (no reload required) and cosmetics (badges/paints/personal emotes) will get updated."
        }
        "Send activity to 7TV" => {
            "When enabled, Chatterino will signal an activity to 7TV when you send a chat message. This is used for badges, paints, and personal emotes. When disabled, no activity is sent and others won't see your cosmetics."
        }
        "Hide usercard avatars" => "Prevent potentially explicit avatars from showing.",
        "Hide link thumbnails" => {
            "Prevent potentially explicit thumbnails from showing when hovering links."
        }
        "Hide moderation actions" => {
            "Hide bans, timeouts, and automod messages from appearing in chat."
        }
        "Hide messages from restricted users" => {
            "Restricted users can be marked by you, your moderators, or Twitch's AutoMod"
        }
        "Hide blocked terms" => {
            "Hide blocked terms from showing up in places like AutoMod messages. This can be useful in case you have some blocked terms that you don't want to show on stream."
        }
        "Hide user notes" => "Hide user notes from showing in usercards.",
        "Mute mention sounds" => "Mute your ping sound from playing.",
        "Suppress Live Notifications" => {
            "Hide Live notification popups from appearing. (Windows Only)"
        }
        "Suppress Inline Whispers" => "Hide whispers sent to you from appearing in chat.",
        "Attach to any browser (may cause issues)" => {
            "Attempt to force the Chatterino Browser Extension to work in certain browsers that do not work automatically.\ne.g. Librewolf"
        }
        "Keep sound backend alive (requires restart)" => {
            "This setting makes Chatterino output silence to your sound device, even if no ping is being played. Try this setting if you have issues with wireless devices not playing the first sound. Note that this can prevent your monitor or computer from sleeping."
        }
        "Uptime" => "Show how long the channel has been live",
        "Viewer count" => "Show how many users are watching",
        "Category" => "Show what Category the stream is listed under",
        "Title" => "Show the stream title",
        "Only if by the same user" => {
            "When checked, messages that are very similar to each other can still be shown as long as they're sent by different users."
        }
        "Authority" => "e.g. staff, admin",
        "Channel" => "e.g. broadcaster, moderator",
        "Vanity" => "e.g. prime, bits, sub gifter",
        "Chatterino" => "e.g. Chatterino Supporter/Contributor/Developer",
        "FrankerFaceZ" => "e.g. Bot, FrankerFaceZ supporter, FrankerFaceZ developer",
        "7TV" => "Badges for 7TV admins, developers, and supporters",
        "Enable Shadow" => {
            "Enables a drop shadow on the overlay. This will use more processing power."
        }
        "Enable search in right-click context menu" => {
            "Allow searching selected text using a search engine from the right-click context menu."
        }
        "Restart on crash (requires restart)" => {
            "When possible, restart Chatterino if the program crashes"
        }
        "Load AVIF images" => {
            "When enabled and an AVIF decoder is found, AVIF images will be preferred over WEBP on 7TV. This saves bandwidth."
        }
        "Show moderation messages" => {
            "Show messages for timeouts, bans, and other moderator actions."
        }
        "Show deletions of single messages" => {
            "Show when a single message is deleted.\ne.g. A message from TreuKS was deleted: abc"
        }
        "Colorize users without color set (gray names)" => {
            "Grant a random color to users who never set a color for themselves"
        }
        "Mention users with a comma" => {
            "When using tab-completion, if the username is at the start of the message, include a comma at the end of the name.\ne.g. pajl -> pajlada,"
        }
        "Show joined users (< 1000 chatters)" => {
            "Show a Twitch system message stating what users have joined the chat, only available when the chat has less than 1000 users"
        }
        "Show parted users (< 1000 chatters)" => {
            "Show a Twitch system message stating what users have left the chat, only available when chat has less than 1000 users"
        }
        "Always show pinned channel message" => {
            "When enabled, pinned messages will stay visible instead of automatically hiding after a few seconds."
        }
        "Lowercase domains (anti-phishing)" => {
            "Make all clickable links lowercase to deter phishing attempts."
        }
        "Show stream title in live message" => {
            "The title in the message will be the title the streamer set when they went live, and will not update as the streamer updates their title."
        }
        "Bold @usernames" => "Bold @mentions to make them more noticeable.",
        "Color @usernames" => {
            "If Chatterino has seen a user, highlight @mention's of them with their Twitch color."
        }
        "Try to find usernames without @ prefix" => {
            "Find mentions of users in chat without the @ prefix."
        }
        "Always include broadcaster in user completions" => {
            "This will ensure a broadcaster is always easy to ping, even if they don't have chat open or have typed recently."
        }
        "Double click to open links and other elements in chat" => {
            "When enabled, opening links/usercards requires double-clicking.\nUseful for making sure you don't accidentally click on suspicious links.\nClicking a link once will pause the chat briefly to allow for a less accident-prone double-clicking."
        }
        "Unshorten links" => {
            "When enabled, \"right-click + copy link\" will copy the unshortened version of the link.\ne.g. https://bit.ly/mrfors -> https://forsen.tv/"
        }
        "Only search for emote autocompletion at the start of emote names" => {
            "When disabled, emote tab-completion will complete based on any part of the name.\ne.g. sheffy -> DatSheffy"
        }
        "Only search for username autocompletion with an @" => {
            "When enabled, username tab-completion will only complete when using @\ne.g. pajl -> pajl | @pajl -> @pajlada"
        }
        "Show Twitch whispers inline" => {
            "Show whispers as messages in all splits instead of just /whispers.\nHighlighting of this is now controlled in the Highlights page."
        }
        "Automatically subscribe to participated reply threads" => {
            "When enabled, you will automatically subscribe to reply threads you participate in.\nThis means reply threads you participate in will use your \"Subscribed Reply Threads\" highlight settings."
        }
        "Combine multiple bit tips into one" => {
            "Combine consecutive cheermotes (sent in a single message) into one cheermote."
        }
        "Messages in /mentions highlights tab" => {
            "When disabled, the /mentions tab will not highlight in red when you are mentioned."
        }
        "Strip leading mention in replies" => {
            "When disabled, messages sent in reply threads will include the @mention for the related thread. If the reply context is hidden, these mentions will never be stripped."
        }
        "Show send message button" => {
            "Show a Send button next to each split input that can be clicked to send the message"
        }
        "Disable renaming of tabs on double-click" => {
            "Prevents the rename dialog from opening when a tab is double-clicked"
        }
        "Show shared chat badge for all messages" => {
            "If turned off, only messages from other participants have a shared chat badge"
        }
        "Dark system theme" => {
            "This theme is selected if your system is in a dark theme and you enabled the adaptive 'System' theme."
        }
        "Light system theme" => {
            "This theme is selected if your system is in a light theme and you enabled the adaptive 'System' theme."
        }
        "Destiny.gg poll size" => {
            "The size of the poll banner of destiny.gg chat (text and rows). Large is the default."
        }
        "Sound backend (requires restart)" => {
            "Change this only if you're noticing issues with sound playback on your system"
        }
        "Background opacity (0-255)" => {
            "Controls the opacity of the (possibly alternating) background behind messages. The color is set through the current theme. 255 corresponds to a fully opaque background."
        }
        "Shadow opacity (0-255)" => {
            "Controls the opacity of the added drop shadow. 255 corresponds to a fully opaque shadow."
        }
        "Shadow radius" => {
            "Controls how far the shadow is spread (the blur radius) in device-independent pixels."
        }
        "Shadow offset x" => {
            "Controls how far the shadow is offset on the x axis in device-independent pixels. A negative value offsets to the left and a positive to the right."
        }
        "Shadow offset y" => {
            "Controls how far the shadow is offset on the y axis in device-independent pixels. A negative value offsets to the top and a positive to the bottom."
        }
        "Show blocked term automod messages" => {
            "Show messages that are blocked by AutoMod for containing a public blocked term in the current channel."
        }
        "Chat send protocol" => {
            "'Helix' will use Twitch's Helix API to send messages. 'IRC' will use IRC to send messages."
        }
        "Shared chat session status refresh interval" => {
            "How often Chatterino polls the Twitch API for the shared chat session status."
        }
        "Twitch read connection mode (requires restart)" => {
            "The read connection is the one where Chatterino joins a channel and listens to the messages.\n- Authenticated: Join as your logged in user.\n- Anonymous: Join as an anonymous user. This causes to you not show up in the viewer list.\n- Anonymous (parallel): Join as an anonymous user on multiple connections at once. This speeds up the connection phase when joining many channels. The other modes will join in delayed batches."
        }
        "Kick connection preference (requires restart)" => {
            "The transport to use for receiving Kick messages.\n- Default: Use Pusher.\n- Pusher: Use Kick's Pusher app. This was historically the default, but the web app has moved on.\n- Centrifugo: Use Kick's centrifugo instance. This is usually used by default on the web.\n- Any: Advertise support for both Pusher and Centrifugo. This matches the behaviour on the web.\n"
        }
        _ => return None,
    })
}

/// The box that shows it, as `settings.qss` styles a `QToolTip` of the settings.
pub(super) struct Explanation(pub SharedString);

impl Render for Explanation {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(6.0))
            .py(px(5.0))
            .border_1()
            .border_color(rgb(0x54_54_54))
            .bg(rgb(0x33_33_33))
            .text_color(rgb(0xff_ff_ff))
            .text_size(px(14.0))
            .line_height(px(19.0))
            .shadow_sm()
            .child(SharedString::from(wrapped(&self.0)))
    }
}

/// Breaks each line at the first space after 50 characters, as `SettingWidget::setTooltip` does.
fn wrapped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut length = 0;
    let mut broken = false;
    for c in text.chars() {
        if c == '\n' {
            length = 0;
        } else if c.is_whitespace() && broken {
            continue;
        } else if c.is_whitespace() && length >= 50 {
            out.push('\n');
            length = 0;
            broken = true;
            continue;
        } else {
            length += 1;
        }
        broken = false;
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_like_cpp() {
        let text = of("Dark system theme").unwrap_or_default();
        assert_eq!(
            wrapped(text),
            "This theme is selected if your system is in a dark\ntheme and you enabled the \
             adaptive 'System' theme."
        );
    }
}
