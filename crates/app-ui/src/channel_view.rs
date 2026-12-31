// SPDX-License-Identifier: MIT
//! The message list: lays out only what is visible and paints it.
//!
//! Ported from `src/widgets/helper/ChannelView.cpp`. So far text, images (animated too), scrolling,
//! selection with copying, double click to select a word, links, tooltips on emotes and badges, a
//! context menu, the scrollbar with its highlights, a button back to the newest message, and pausing
//! on hover or while a key is held.

use std::{
    collections::VecDeque,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use chat_images::Bitmap;
use chat_layout::{
    ElementSettings, ElementShape, ImageSource, LayoutConfig, LayoutContext, MessageLayout, Paint,
    Point as LayoutPoint,
    message_layout::{HideSettings, MessageLayoutFlags},
};
use chat_model::{
    color::{MessageColor, Rgba},
    common::CopyMode,
    element::ElementKind,
    element_flags::MessageElementFlags as Flags,
    flags::MessageFlags,
    font_style::FontStyle,
    link::{Link, LinkType},
    message::{Message, MessagePlatform, ReplyStatus},
    selection::{Selection, SelectionItem},
};
use chat_rules::commands::Command;
use emote_providers::seventv::paints::PaintKind;
use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, Bounds, ClipboardItem, Context, DispatchPhase, EventEmitter, FocusHandle,
    Hsla, KeyDownEvent, Modifiers, MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent,
    MouseUpEvent, PathBuilder, Pixels, ScrollEvent, SharedString, TextAlign, TextRun, Window,
    canvas, div, fill, point, px, size, with_draw_reason,
};

use crate::appearance::OverlaySettings;
use crate::{
    fonts::{FontSettings, GpuiMeasurer},
    images::{ImageLinks, Moving, PaintImage, RenderCache},
    online::Online,
    painted_name::{self, Look, Name},
    rainbow,
    scrollbar::Scrollbar,
    theme::Theme,
    tooltip::{self, Entry, Tip},
};

const SCROLLBAR_WIDTH: f32 = 16.0;
/// What messages leave free for it (`SCROLLBAR_PADDING`): it lies over their right margin.
const SCROLLBAR_PADDING: f32 = 8.0;
const THUMB_WIDTH: f32 = 4.0;
/// Pixels per wheel line.
const WHEEL_LINE: f32 = 20.0;
/// Height of the button back to the newest message.
const JUMP_HEIGHT: f32 = 26.0;
/// The room left below the newest message of a chat, as in C++.
const BOTTOM_GAP: f64 = 8.0;
const MENU_PADDING: f32 = 8.0;
/// How long a double click holds the chat still.
const DOUBLE_CLICK_PAUSE: Duration = Duration::from_millis(200);

/// Why the chat is held still.
#[derive(Debug, Clone, Copy)]
enum PauseReason {
    Mouse,
    KeyboardModifier,
    DoubleClick,
}

/// For every [`PauseReason`]: not paused, paused until released, or paused until a time.
#[derive(Debug, Default)]
struct Pauses([Option<Option<Instant>>; 3]);

impl Pauses {
    fn any(&self) -> bool {
        self.0.iter().any(Option::is_some)
    }

    /// A later end replaces an earlier one; a pause without an end stays so.
    fn pause(&mut self, reason: PauseReason, until: Option<Instant>) {
        let slot = &mut self.0[reason as usize];
        *slot = Some(match (*slot, until) {
            (Some(Some(old)), Some(new)) => Some(old.max(new)),
            (Some(None), _) | (_, None) => None,
            (None, until) => until,
        });
    }

    fn unpause(&mut self, reason: PauseReason) {
        self.0[reason as usize] = None;
    }

    /// Ends the pauses whose time is up.
    fn expire(&mut self, now: Instant) {
        for slot in &mut self.0 {
            if matches!(slot, Some(Some(until)) if *until <= now) {
                *slot = None;
            }
        }
    }
}

/// The scroll and scrollbar settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scrolling {
    /// `/appearance/smoothScrolling`.
    pub smooth: bool,
    /// `/appearance/smoothScrollingNewMessages`.
    pub smooth_new_messages: bool,
    /// `/behaviour/mouseScrollMultiplier`.
    pub multiplier: f64,
    /// `/appearance/scrollbar/hideThumb`.
    pub hide_thumb: bool,
    /// `/appearance/scrollbar/hideHighlights`.
    pub hide_highlights: bool,
}

impl Default for Scrolling {
    fn default() -> Self {
        Self {
            smooth: true,
            smooth_new_messages: false,
            multiplier: 1.0,
            hide_thumb: false,
            hide_highlights: false,
        }
    }
}

/// How messages are told apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessageLook {
    /// `/appearance/messages/alternateMessageBackground`.
    pub alternate: bool,
    /// `/appearance/messages/separateMessages`.
    pub separators: bool,
    /// `/appearance/messages/fadeMessageHistory`.
    pub fade_history: bool,
    /// `/appearance/messages/showLastMessageIndicator`.
    pub last_line: bool,
    /// `/appearance/messages/lastMessagePattern` is "Dotted".
    pub dotted_line: bool,
    /// `/appearance/messages/lastMessageColor`; none if it can't be read.
    pub line_color: Option<Rgba>,
}

impl Default for MessageLook {
    fn default() -> Self {
        Self {
            alternate: false,
            separators: false,
            fade_history: true,
            last_line: false,
            dotted_line: false,
            line_color: Some(Rgba::new(0x7f, 0x20, 0x26, 0xff)),
        }
    }
}

/// What a click or the right-click menu does, where settings change it.
#[derive(Debug, Clone)]
pub struct Clicks {
    /// What right-clicking the name of a message's author does.
    pub name_click: NameClick,
    /// The same while `modifier` is all that is held.
    pub modified_name_click: NameClick,
    /// `/behaviour/usernameRightClickModifier`.
    pub modifier: Modifiers,
    /// When the tooltip of an emote or badge has a picture.
    pub preview: Preview,
    /// The size of that picture, 1 being medium.
    pub preview_scale: f32,
    /// `/links/doubleClickToOpen`.
    pub double_click_links: bool,
    /// The menu's entry for searching the selected text, if searching is on.
    pub search: Option<Search>,
}

/// `TOOLTIP_EMOTE_ENTRIES_LIMIT`.
const TIP_LAYERS: usize = 7;

/// Shift and nothing else.
const SHIFT_ONLY: Modifiers = Modifiers {
    shift: true,
    control: false,
    alt: false,
    platform: false,
    function: false,
};

impl Default for Clicks {
    fn default() -> Self {
        Self {
            name_click: NameClick::Mention,
            modified_name_click: NameClick::Reply,
            modifier: SHIFT_ONLY,
            preview: Preview::Always,
            preview_scale: 1.0,
            double_click_links: false,
            search: None,
        }
    }
}

/// `UsernameRightClickBehavior`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameClick {
    /// destiny.gg has no replies, so this does nothing, as in the C++.
    Reply,
    /// Put the name in the message box.
    Mention,
    /// Do nothing.
    Ignore,
}

/// `ThumbnailPreviewMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preview {
    /// Words only.
    Never,
    /// Words and picture.
    Always,
    /// The picture while Shift is held.
    WithShift,
}

/// A search engine.
#[derive(Debug, Clone)]
pub struct Search {
    /// What the menu calls the entry.
    pub label: SharedString,
    /// The text searched for goes on the end.
    pub url: String,
}

/// `QUrl::toPercentEncoding`: all but the unreserved characters are written as `%XX`.
fn percent_encoded(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            // writing to a String cannot fail
            let _ = std::fmt::Write::write_fmt(&mut encoded, format_args!("%{byte:02X}"));
        }
    }
    encoded
}

/// Where a user is, with the channel that their message was sent in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserOf {
    /// destiny.gg.
    Dgg,
    /// Twitch.
    Twitch(String),
    /// Kick.
    Kick(String),
}

/// What the view asks of its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewEvent {
    /// The chat was clicked: C++ gives the split's input box the keys.
    Pressed,
    /// Put this text into the input box.
    Insert(String),
    /// Mention this user in the input box.
    Mention(String),
    /// Reply to this message, named by [`message_key`], or to the first one of its thread.
    Reply {
        /// The message.
        message: usize,
        /// Whether the reply goes to the first message of the thread.
        to_root: bool,
    },
    /// Show the thread of this message, named by [`message_key`].
    ViewThread(usize),
    /// A link that only Twitch's messages have was clicked, in the message with this key.
    Follow(Link, usize),
    /// Connect again.
    Reconnect,
    /// Show the user card of this name.
    UserCard {
        /// Their name, or `id:` and their ID on Twitch.
        name: String,
        /// Where they are.
        of: UserOf,
    },
    /// Run a command of the user's, chosen in the menu of a message.
    MessageCommand(Box<MessageCommand>),
    /// Make the emote with this link a favourite, or not one any more; `None` for a click with
    /// Ctrl, which depends on the page.
    Favourite(String, Option<bool>),
    /// Show this message where it stands in its chat. It is named by [`message_key`].
    GoToMessage(usize),
    /// Ctrl and the wheel on an overlay: zoom in by 1 or out by -1.
    Zoom(i8),
}

/// Names a message among those held now: views of one chat share their messages.
pub fn message_key<Img, Set>(message: &Arc<Message<Img, Set>>) -> usize {
    Arc::as_ptr(message) as usize
}

/// Paints a moderation button without an image (`TextIconLayoutElement::paint`): one line at the
/// top, in the middle, or two lines from the left.
fn paint_text_icon(
    [line1, line2]: [&str; 2],
    area: Bounds<Pixels>,
    font: gpui::Font,
    font_size: Pixels,
    ink: gpui::Rgba,
    window: &mut Window,
    cx: &mut App,
) {
    let mut paint = |text: &str, baseline: Option<Pixels>| {
        let run = TextRun {
            len: text.len(),
            font: font.clone(),
            color: ink.into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let text = SharedString::from(text.replace('\n', " "));
        let line = window
            .text_system()
            .shape_line(text, font_size, &[run], None);
        let at = match baseline {
            Some(baseline) => point(area.left(), baseline - line.ascent),
            None => point(
                area.left() + (area.size.width - line.width) / 2.0,
                area.top(),
            ),
        };
        let height = line.ascent + line.descent;
        if let Err(error) = line.paint(at, height, TextAlign::Left, None, window, cx) {
            tracing::warn!(%error, "could not paint a moderation button");
        }
    };
    if line2.is_empty() {
        paint(line1, None);
    } else {
        paint(line1, Some(area.center().y));
        paint(line2, Some(area.bottom()));
    }
}

/// How long a message that was gone to stays lit (`highlightAnimation_`).
const FLASH: Duration = Duration::from_millis(1500);

/// `highlightEasingFunction`: how far the colour is from the lit one to the faded one.
fn flash_easing(progress: f32) -> f32 {
    if progress <= 0.1 {
        1.0 - (10.0 * progress).powi(3)
    } else {
        1.0 + (20.0 / 9.0 * (0.5 * progress - 0.5)).powi(3)
    }
}

/// `Message::toJson`, without what only Twitch messages carry.
fn message_json<Img, Set>(message: &Message<Img, Set>) -> String {
    let argb = |c: Rgba| format!("#{:02x}{:02x}{:02x}{:02x}", c.a, c.r, c.g, c.b);
    let elements: Vec<_> = message
        .elements
        .iter()
        .map(|element| {
            let (kind, words) = match &element.kind {
                ElementKind::Text(text) => ("TextElement", Some(&text.words)),
                ElementKind::SingleLineText(text) => ("SingleLineTextElement", Some(&text.words)),
                ElementKind::Link { text, .. } => ("LinkElement", Some(&text.words)),
                ElementKind::Mention { text, .. } => ("MentionElement", Some(&text.words)),
                ElementKind::Image { .. } => ("ImageElement", None),
                ElementKind::CircularImage { .. } => ("CircularImageElement", None),
                _ => ("Element", None),
            };
            let flags: Vec<_> = element.flags.iter_names().map(|(name, _)| name).collect();
            let mut json = serde_json::json!({ "type": kind, "flags": flags });
            if let Some(words) = words {
                json["words"] = serde_json::json!(words);
            }
            json
        })
        .collect();
    let flags = message.flags.get();
    let flags: Vec<_> = flags.iter_names().map(|(name, _)| name).collect();
    let time = jiff::Timestamp::from_millisecond(message.timestamp_ms)
        .map(|time| time.to_string())
        .unwrap_or_default();
    let mut json = serde_json::json!({
        "flags": flags,
        "id": message.id,
        "searchText": message.search_text,
        "messageText": message.message_text,
        "loginName": message.login_name,
        "displayName": message.display_name,
        "localizedName": message.localized_name,
        "userID": message.user_id,
        "timeoutUser": message.timeout_user,
        "channelName": message.channel_name,
        "usernameColor": message.username_color.map(argb),
        "count": message.count,
        "timestamp": time,
        "elements": elements,
    });
    if let Some(color) = message.highlight_color {
        json["highlightColor"] = serde_json::json!(argb(color));
    }
    format!("{json:#}")
}

/// A command and the message it was chosen on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageCommand {
    /// The command.
    pub command: Command,
    /// The selected text, or the whole message without a selection.
    pub text: String,
    /// `{user.name}`.
    pub user_name: String,
    /// `{msg.id}`.
    pub message_id: String,
    /// `{msg.text}`.
    pub message_text: String,
    /// Trimmed copy text under the pointer when the menu opened.
    pub element_copy_text: String,
}

/// Gives the commands offered in the menu of a message, as they are when it opens.
pub type MenuCommands = Box<dyn Fn() -> Vec<Command>>;

/// What a context menu entry does. It holds its own text, so new messages don't matter.
#[derive(Debug, Clone)]
enum Action {
    Open(String),
    /// Opens in a private window of the browser.
    OpenPrivate(String),
    Copy(String),
    /// Replaces the menu with these entries.
    Submenu(Vec<(SharedString, Action)>),
    Run(Box<MessageCommand>),
    /// Makes the emote a favourite, or not one any more.
    Favourite(String, bool),
    GoTo(usize),
    Reply {
        message: usize,
        to_root: bool,
    },
    ViewThread(usize),
    /// Runs the line, which can have the variables of a moderation button.
    Moderate {
        message: usize,
        line: String,
    },
    /// Shown but can't be chosen.
    Disabled,
}

/// Open and copy the image, then open and copy the page.
const EMOTE_LABELS: [&str; 4] = [
    "Open emote image",
    "Copy emote image link",
    "Open emote page",
    "Copy emote page link",
];
const BADGE_LABELS: [&str; 4] = [
    "Open badge image",
    "Copy badge image link",
    "Open badge page",
    "Copy badge page link",
];

/// What the user may do to other people's messages in a chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rights {
    /// Nothing.
    #[default]
    None,
    /// Delete them.
    Delete,
    /// Delete and pin them, as on Twitch.
    DeleteAndPin,
}

/// The entries for moderating the message with this key (the "Moderate" menu of
/// `ChannelView::addMessageContextMenuItems`).
fn moderate_items(rights: Rights, message: usize) -> Vec<(SharedString, Action)> {
    let run = |label: &'static str, line: &str| {
        let line = line.to_owned();
        (label.into(), Action::Moderate { message, line })
    };
    if rights == Rights::None {
        return Vec::new();
    }
    let mut items = vec![run("Delete message", "/delete {msg.id}")];
    if rights == Rights::DeleteAndPin {
        let pins = [
            ("Until stream ends", "until-end"),
            ("1 minute", "60"),
            ("10 minutes", "600"),
            ("30 minutes", "1800"),
        ];
        let pins = pins.map(|(label, duration)| {
            run(
                label,
                &format!("/pin --id {{msg.id}} --duration {duration}"),
            )
        });
        items.push(("Pin".into(), Action::Submenu(pins.into())));
        items.push(run("Unpin", "/unpin {msg.id}"));
    }
    items
}

struct Menu {
    /// Where it was asked for, in the window.
    at: gpui::Point<Pixels>,
    items: Vec<(SharedString, Action)>,
    /// Where it was last painted, and the height of one entry.
    area: Bounds<Pixels>,
    row: Pixels,
}

impl Menu {
    fn item_at(&self, position: gpui::Point<Pixels>) -> Option<usize> {
        if !self.area.contains(&position) || self.row <= px(0.0) {
            return None;
        }
        let item = (f32::from(position.y - self.area.origin.y) / f32::from(self.row)) as usize;
        (item < self.items.len()).then_some(item)
    }
}

/// Whether a left click on `link` does anything.
fn is_clickable(link: &Link) -> bool {
    match link.kind {
        LinkType::Url => is_web_url(&link.value),
        LinkType::None => false,
        _ => true,
    }
}

/// One frame at 60 per second.
const SLOW_PAINT: Duration = Duration::from_micros(16_667);
/// How long a view only gets new pictures before it is painted again, which also keeps its still
/// images from being freed as unused.
const REPAINTED: Duration = Duration::from_secs(2);

/// How long painting took since the last [`ChannelView::take_paint_stats`].
#[derive(Debug, Clone, Copy, Default)]
pub struct PaintStats {
    /// Frames painted.
    pub frames: u32,
    /// The time spent on all of them.
    pub total: Duration,
    /// The slowest one.
    pub slowest: Duration,
    /// Frames that took longer than [`SLOW_PAINT`].
    pub slow: u32,
    /// The most animated images painted in one frame.
    pub animated: u32,
    /// Frames that only got new pictures and colours, without a paint.
    pub touch_ups: u32,
}

/// The text of a tooltip given as the small HTML subset of the emote manifests.
fn tooltip_lines(tooltip: &str) -> Vec<String> {
    tooltip
        .replace("<br>", "\n")
        // as the emoji write it
        .replace("<br/>", "\n")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        // Last, so that an escaped entity stays text.
        .replace("&amp;", "&")
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// How many layers of an emote its tooltip lists, and whether "..." stands for the others.
/// Anyone can stack any number of them.
fn tip_layers(layers: usize) -> (usize, bool) {
    if layers > TIP_LAYERS {
        (TIP_LAYERS - 1, true)
    } else {
        (layers, false)
    }
}

/// Paints `image` into `rect` if it is loaded, over `under`, which waits for it.
fn paint_frame<Img: PaintImage + Clone>(
    image: &Img,
    rect: Bounds<Pixels>,
    under: Option<gpui::PaintQuad>,
    moving: &mut Moving<Img>,
    rendered: &mut RenderCache,
    window: &mut Window,
) {
    let Some(frame) = image.current_bitmap() else {
        return;
    };
    // As in C++, only a still image gets its background.
    if let Some(under) = under.filter(|_| !image.animated()) {
        window.paint_quad(under);
    }
    let area = picture_area(image, rect);
    moving.painted(image, &frame, Some(area));
    paint_picture(frame, area, rendered, window);
}

/// Paints the line that leads from a reply up and right to the message it answers.
fn paint_reply_curve(
    area: Bounds<Pixels>,
    thickness: Pixels,
    radius: Pixels,
    margin: Pixels,
    window: &mut Window,
) {
    let (left, right) = (area.left() + margin, area.right());
    let bottom = area.bottom() - margin;
    // The curve always has room for its radius.
    let top = (area.top() + margin).min(bottom - radius);
    let mut path = PathBuilder::stroke(thickness);
    path.move_to(point(left, bottom));
    path.line_to(point(left, top + radius));
    path.curve_to(point(left + radius, top), point(left, top));
    path.line_to(point(right, top));
    match path.build() {
        Ok(path) => window.paint_path(path, color(Rgba::new(0x88, 0x88, 0x88, 0xFF))),
        Err(error) => tracing::warn!(%error, "could not paint a reply curve"),
    }
}

/// Where the picture of `image` goes if `rect` is the room it takes in the layout. Its margins reach
/// beyond that.
fn picture_area<Img: PaintImage>(image: &Img, rect: Bounds<Pixels>) -> Bounds<Pixels> {
    // The margins are scaled as the image is.
    let margins = image.margins();
    let (width, height) = image.layout_size();
    let rect_width = f64::from(f32::from(rect.size.width));
    let rect_height = f64::from(f32::from(rect.size.height));
    let kx = if width > 0.0 { rect_width / width } else { 1.0 };
    let ky = if height > 0.0 {
        rect_height / height
    } else {
        1.0
    };
    let corner = point(
        px((margins.left * kx) as f32),
        px((margins.top * ky) as f32),
    );
    Bounds::new(
        rect.origin - corner,
        size(
            px((rect_width + (margins.left + margins.right) * kx) as f32),
            px((rect_height + (margins.top + margins.bottom) * ky) as f32),
        ),
    )
}

/// Paints `frame` into `area`, margins included.
fn paint_picture(
    frame: Arc<Bitmap>,
    area: Bounds<Pixels>,
    rendered: &mut RenderCache,
    window: &mut Window,
) {
    let Some(data) = rendered.get(frame) else {
        return;
    };
    if let Err(error) = window.paint_image(area, area, Default::default(), data, 0, false) {
        tracing::warn!(%error, "could not paint an image");
    }
}

/// An image source for a view that draws no images yet.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoImages;

impl<Img, Set> ImageSource<Img, Set> for NoImages {
    fn pick(&self, _set: &Set, _scale: f32) -> Option<Img> {
        None
    }

    fn size(&self, _image: &Img) -> (f64, f64) {
        (0.0, 0.0)
    }
}

/// A scrolling list of messages.
pub struct ChannelView<Img, Set> {
    layouts: VecDeque<MessageLayout<Img, Set>>,
    limit: usize,
    /// Also holds one highlight colour, or none, for every message.
    scrollbar: Scrollbar<Option<Rgba>>,
    /// The scrollbar is held.
    dragging_bar: bool,
    /// When the last frame of a scroll animation was painted.
    scroll_frame: Option<Instant>,
    menu: Option<Menu>,
    images: Box<dyn ImageSource<Img, Set>>,
    theme: Theme,
    fonts: FontSettings,
    /// The UI scale.
    scale: f32,
    /// Set for the chat of an overlay window.
    overlay: Option<OverlaySettings>,
    scrolling: Scrolling,
    settings: ElementSettings,
    bounds: Bounds<Pixels>,
    rendered: RenderCache,
    /// The kinds of element shown.
    flags: Flags,
    /// Whether its messages can be replied to (`canReplyToMessages`).
    replies: bool,
    /// Shows one reply thread, so what a message replies to is left out.
    thread: bool,
    /// Shows the moderation buttons.
    moderation: bool,
    /// What the user may do to the messages.
    rights: Rights,
    /// Shows which channel each message is from.
    channel_names: bool,
    /// How a combined chat marks where messages are from, and the service typed into.
    origins: Option<(Flags, MessagePlatform)>,
    /// The message chosen with the hotkeys to reply to.
    reply_target: Option<ReplyTarget<Img, Set>>,
    /// The painted messages: index and top edge, relative to the view.
    rows: Vec<(usize, f64)>,
    selection: Selection,
    /// The left button went down in the view and is still held.
    selecting: bool,
    /// The link under the pointer when the button went down: message and element.
    pressed_link: Option<(usize, usize)>,
    over_link: bool,
    /// Raised to lay every message out again.
    generation: u64,
    /// What moved at the last paint.
    moving: Moving<Img>,
    /// The window of the last paint, and when that was.
    painted_in: Option<(AnyWindowHandle, Instant)>,
    /// The pointer, while it is over the view.
    pointer: Option<gpui::Point<Pixels>>,
    /// The pointer is on the scrollbar, or drags it, so the thumb is drawn wide.
    over_bar: bool,
    /// Whether the messages need more room than there is; without that there is no scrollbar.
    scrolls: bool,
    /// The pointer is on the button back to the newest message, which lights up.
    on_jump: bool,
    /// The element the tooltip was last shown for: message and element.
    hovered: Option<(usize, usize)>,
    stats: PaintStats,
    focus: Option<FocusHandle>,
    pauses: Pauses,
    /// Messages that arrived while paused, the newest last.
    held: VecDeque<Arc<Message<Img, Set>>>,
    /// Seconds a mouse move pauses; negative for as long as the pointer stays; 0 never.
    pause_on_hover: f32,
    /// The keys that pause while held, if any.
    pause_modifiers: Option<Modifiers>,
    /// Shows one message with no scrollbar, as tall as it is.
    banner: bool,
    /// The height all emotes are drawn at, if not their own; emoji keep theirs.
    emote_height: Option<f32>,
    /// Messages left out.
    hide: HideSettings,
    /// The lines kept of a long message, 0 for all.
    collapse: i32,
    look: MessageLook,
    clicks: Clicks,
    /// `None` where nothing is asked of the internet.
    online: Option<Rc<Online>>,
    /// `/misc/displaySevenTVPaints`, which is also for the rainbow of destiny.gg.
    paints: bool,
    /// `None` where messages have no command entry.
    menu_commands: Option<MenuCommands>,
    /// The links of the favourite emotes, in the emote menu only.
    favourites: Option<Vec<String>>,
    /// Messages here are out of their place, so their menu offers to go to it.
    offers_go_to: bool,
    /// The message gone to last and when, while it is lit.
    flash: Option<(usize, Instant)>,
    /// Whether the next message added takes the other background.
    next_alternate: bool,
    /// The newest message when the chat was last looked away from.
    last_read: Option<Arc<Message<Img, Set>>>,
    /// A list: there is no newest message to go back to.
    list: bool,
    /// Takes no mouse or key input, so that a click reaches what is around it.
    passive: bool,
    /// Show the first message at the next paint, not the newest.
    open_at_top: bool,
    /// The height of the messages painted last, for a banner.
    content_height: f64,
    resized: bool,
}

/// Chat is untrusted, so a click opens only web addresses.
fn is_web_url(url: &str) -> bool {
    let url = url.to_ascii_lowercase();
    url.starts_with("https://") || url.starts_with("http://")
}

pub(crate) fn color(c: Rgba) -> gpui::Rgba {
    gpui::rgba(u32::from_be_bytes([c.r, c.g, c.b, c.a]))
}

/// The position `pixels` below `position` (above, if negative), in messages.
fn scrolled(
    mut position: f64,
    mut pixels: f64,
    len: usize,
    mut height: impl FnMut(usize) -> f64,
) -> f64 {
    let end = len as f64;
    while pixels > 0.0 && position < end {
        let index = position.floor();
        let h = height(index as usize).max(0.0);
        let room = (index + 1.0 - position) * h;
        if pixels < room {
            return position + pixels / h;
        }
        pixels -= room;
        position = index + 1.0;
    }
    while pixels < 0.0 && position > 0.0 {
        let index = position.ceil() - 1.0;
        let h = height(index as usize).max(0.0);
        let room = (position - index) * h;
        if -pixels < room {
            return position + pixels / h;
        }
        pixels += room;
        position = index;
    }
    position.clamp(0.0, end)
}

/// The colour of interface text over the chat.
const LABEL_COLOR: Rgba = Rgba::new(0xEE, 0xEE, 0xEE, 0xFF);

/// The message chosen with the hotkeys to reply to (`replyNavigationTarget_`).
struct ReplyTarget<Img, Set> {
    message: Arc<Message<Img, Set>>,
    /// It is to be scrolled into view at the next paint.
    reveal: bool,
    /// The newest message is shown again once there is no target anymore.
    follow: bool,
}

/// Whether `message` can be answered. One of Kick, which `/mentions` has too, can't be yet.
fn reply_status<Img, Set>(message: &Message<Img, Set>, now_ms: i64) -> ReplyStatus {
    if message.platform == MessagePlatform::Kick {
        return ReplyStatus::NotReplyable;
    }
    message.is_replyable(now_ms)
}

/// `findReplyTargetInDirection`.
fn reply_target<'a, Img, Set>(
    messages: &[&'a Arc<Message<Img, Set>>],
    current: Option<&Arc<Message<Img, Set>>>,
    older: bool,
    now_ms: i64,
) -> Option<&'a Arc<Message<Img, Set>>> {
    let at = current.and_then(|current| {
        messages
            .iter()
            .rposition(|message| Arc::ptr_eq(message, current))
    });
    let replyable = |message: &&&Arc<Message<Img, Set>>| {
        matches!(
            reply_status(message, now_ms),
            ReplyStatus::Replyable | ReplyStatus::ReplyableWithThread
        )
    };
    if older {
        let above = &messages[..at.unwrap_or(messages.len())];
        return above.iter().rev().find(replyable).copied();
    }
    messages[at? + 1..].iter().find(replyable).copied()
}

/// Where the chat has to stand, in messages, for the message `target` to be seen, or `None` if
/// it is. The chat stands at `position` now. `visible` is the height that nothing covers.
fn revealed_position(
    position: f64,
    target: usize,
    visible: f64,
    height: f64,
    mut row_height: impl FnMut(usize) -> f64,
) -> Option<f64> {
    let first = position.floor() as usize;
    let mut y = -(row_height(first) * position.fract());
    for index in first..target {
        y += row_height(index);
        if y > height {
            break;
        }
    }
    let own = row_height(target);
    // above or out of sight below, or too tall to fit
    if target < first || y > height || y < 0.0 || (own > visible && y != 0.0) {
        return Some(target as f64);
    }
    if own > visible || y + own <= visible {
        return None;
    }
    // `scrollPositionForReplyTarget`: its end at the end of what is visible
    let mut left = visible;
    let mut index = target;
    while index > 0 {
        let row = row_height(index).max(1.0);
        if left < row {
            break;
        }
        left -= row;
        index -= 1;
    }
    let row = row_height(index).max(1.0);
    Some(index as f64 + (1.0 - left / row).clamp(0.0, 1.0))
}

/// The entries for replying to `message` in its menu.
fn reply_items<Img, Set>(message: &Arc<Message<Img, Set>>) -> Vec<(SharedString, Action)> {
    let key = message_key(message);
    let entry = |on: bool, to_root: bool| match on {
        true => Action::Reply {
            message: key,
            to_root,
        },
        false => Action::Disabled,
    };
    let (own, root) = match reply_status(message, now_ms()) {
        ReplyStatus::Replyable => (true, None),
        ReplyStatus::NotReplyable => (false, None),
        ReplyStatus::ReplyableWithThread => (true, Some(true)),
        ReplyStatus::NotReplyableWithThread => (false, Some(true)),
        ReplyStatus::NotReplyableDueToThread => (false, Some(false)),
    };
    let mut items = vec![("Reply to message".into(), entry(own, false))];
    items.extend(root.map(|on| ("Reply to original thread".into(), entry(on, true))));
    if message.reply_thread.is_some() {
        items.push(("View thread".into(), Action::ViewThread(key)));
    }
    items
}

/// The time now, as messages have theirs.
pub(crate) fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

impl<Img: Clone + PaintImage + 'static, Set: ImageLinks + 'static> ChannelView<Img, Set> {
    /// An empty view keeping at most `limit` messages.
    pub fn new(limit: usize, theme: Theme, images: Box<dyn ImageSource<Img, Set>>) -> Self {
        Self {
            layouts: VecDeque::new(),
            limit: limit.max(1),
            scrollbar: Scrollbar::new(limit.max(1)),
            dragging_bar: false,
            scroll_frame: None,
            menu: None,
            images,
            theme,
            fonts: FontSettings::default(),
            scale: 1.0,
            overlay: None,
            scrolling: Scrolling::default(),
            settings: ElementSettings::default(),
            bounds: Bounds::default(),
            rendered: RenderCache::default(),
            // Emoji stay text and badges are off until their image sources exist.
            flags: Flags::TIMESTAMP
                | Flags::USERNAME
                | Flags::TEXT
                | Flags::EMOTE_IMAGE
                | Flags::EMOJI_TEXT
                | Flags::ALWAYS_SHOW,
            replies: false,
            thread: false,
            moderation: false,
            rights: Rights::None,
            channel_names: false,
            origins: None,
            reply_target: None,
            rows: Vec::new(),
            selection: Selection::default(),
            selecting: false,
            pressed_link: None,
            over_link: false,
            generation: 0,
            moving: Moving::default(),
            painted_in: None,
            pointer: None,
            over_bar: false,
            scrolls: false,
            on_jump: false,
            hovered: None,
            stats: PaintStats::default(),
            focus: None,
            pauses: Pauses::default(),
            held: VecDeque::new(),
            pause_on_hover: 0.0,
            pause_modifiers: None,
            banner: false,
            emote_height: None,
            hide: HideSettings::default(),
            collapse: 0,
            look: MessageLook::default(),
            clicks: Clicks::default(),
            online: None,
            paints: true,
            menu_commands: None,
            favourites: None,
            offers_go_to: false,
            flash: None,
            next_alternate: false,
            last_read: None,
            list: false,
            passive: false,
            open_at_top: false,
            content_height: 0.0,
            resized: false,
        }
    }

    /// Takes how messages are built.
    pub fn set_elements(&mut self, settings: ElementSettings) {
        self.settings = settings;
        self.generation += 1;
    }

    /// Sets the chat font and the UI scale. Call it before adding messages.
    pub fn set_fonts(&mut self, fonts: FontSettings, scale: f32) {
        self.fonts = fonts;
        self.scale = scale * self.overlay.map_or(1.0, |overlay| overlay.scale);
    }

    /// Sets how the view scrolls and what its scrollbar shows.
    pub fn set_scrolling(&mut self, scrolling: Scrolling) {
        self.scrollbar.smooth_scrolling = scrolling.smooth;
        self.scrolling = scrolling;
    }

    /// Changes how many messages are kept. This empties the view.
    pub fn set_limit(&mut self, limit: usize, cx: &mut Context<Self>) {
        self.limit = limit;
        self.clear_messages(cx);
    }

    /// Sets how messages are told apart.
    pub fn set_look(&mut self, look: MessageLook, cx: &mut Context<Self>) {
        self.look = look;
        cx.notify();
    }

    /// Sets what clicks and the right-click menu do.
    pub fn set_clicks(&mut self, clicks: Clicks) {
        self.clicks = clicks;
    }

    /// Sets what is shown about links and names.
    pub(crate) fn set_online(&mut self, online: Option<Rc<Online>>, paints: bool) {
        self.online = online;
        self.paints = paints;
    }

    /// Where a link leads now.
    fn target(&self, url: &str) -> String {
        let online = self.online.as_ref();
        online.map_or_else(|| url.to_owned(), |online| online.target(url))
    }

    /// Paints a name as 7TV has it. Returns whether that was done.
    fn paint_name(
        online: Option<&Online>,
        moving: &mut Moving<Img>,
        rendered: &mut RenderCache,
        (login, kick, name): (&str, bool, &Name<'_>),
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let Some((online, paint)) =
            online.and_then(|online| online.paint(login, kick).map(|paint| (online, paint)))
        else {
            return false;
        };
        let picture = match &paint.kind {
            PaintKind::Image(url) => {
                let picture = online.picture(url);
                if picture.moves || picture.frame.is_none() {
                    moving.painted_unfinished();
                }
                picture.frame
            }
            _ => None,
        };
        let look = Look {
            paint: &paint,
            picture,
            shadows: online.settings.shadows,
        };
        let painted = painted_name::paint(name, &look, rendered, window, cx);
        if !painted {
            // the fonts are still loading
            moving.painted_unfinished();
        }
        painted
    }

    /// Offers these commands in the menu of a message.
    pub fn set_menu_commands(&mut self, commands: MenuCommands) {
        self.menu_commands = Some(commands);
    }

    /// `updateLastReadMessage`: the line goes below what is newest now.
    pub fn mark_last_read(&mut self, cx: &mut Context<Self>) {
        if let Some(newest) = self.layouts.back() {
            self.last_read = Some(newest.message().clone());
            cx.notify();
        }
    }

    /// Chooses which messages are left out.
    pub fn set_hide(&mut self, hide: HideSettings, cx: &mut Context<Self>) {
        self.hide = hide;
        self.relayout(cx);
    }

    /// Chooses how many lines are kept of a long message, 0 for all.
    pub fn set_collapse(&mut self, lines: i32) {
        self.collapse = lines;
    }

    /// Draws all emotes this high.
    pub fn set_emote_height(&mut self, height: f32) {
        self.emote_height = Some(height);
    }

    /// Changes the colours.
    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = if self.overlay.is_some() {
            theme.overlay()
        } else {
            theme
        };
        cx.notify();
    }

    /// Makes this an overlay's chat: the theme's overlay colours, its own zoom, a shadow
    /// under the text, and no scrollbar. Call [`Self::set_fonts`] after it.
    pub(crate) fn set_overlay(&mut self, overlay: OverlaySettings) {
        if self.overlay.is_none() {
            self.theme = self.theme.overlay();
        }
        self.overlay = Some(overlay);
    }

    /// Chooses the kinds of element shown.
    pub fn set_flags(&mut self, flags: Flags) {
        self.flags = flags;
    }

    /// Whether the messages can be replied to.
    pub fn set_replies(&mut self, replies: bool) {
        self.replies = replies;
    }

    /// Whether the moderation buttons are shown.
    pub fn set_moderation(&mut self, on: bool, cx: &mut Context<Self>) {
        self.moderation = on;
        self.relayout(cx);
    }

    /// What the menu of a message offers to moderators.
    pub fn set_rights(&mut self, rights: Rights) {
        self.rights = rights;
    }

    /// Whether each message names its channel, as in a list of messages from several.
    pub fn set_channel_names(&mut self, on: bool, cx: &mut Context<Self>) {
        self.channel_names = on;
        self.relayout(cx);
    }

    /// Marks each message with its channel's name or its service's badge. The badge is left
    /// out for `selected` when `flags` ask for that.
    pub(crate) fn set_origins(
        &mut self,
        origins: Option<(Flags, MessagePlatform)>,
        cx: &mut Context<Self>,
    ) {
        if self.origins != origins {
            self.origins = origins;
            self.relayout(cx);
        }
    }

    /// Makes this the view of a reply thread.
    pub fn set_thread(&mut self) {
        self.thread = true;
    }

    /// Makes this the text of a banner.
    pub fn set_banner(&mut self) {
        self.banner = true;
    }

    /// Shows no button back to the newest message.
    pub fn set_list(&mut self) {
        self.list = true;
    }

    /// Lets a click with Ctrl, and the menu, choose favourites. These are the ones now.
    pub(crate) fn set_favourites(&mut self, links: Vec<String>) {
        self.favourites = Some(links);
    }

    /// Where the view was last painted, in its window.
    pub(crate) fn painted_bounds(&self) -> Bounds<Pixels> {
        self.bounds
    }

    /// Drops every message, and shows the first of the next ones.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.layouts.clear();
        self.held.clear();
        self.rows.clear();
        self.selection = Selection::default();
        self.selecting = false;
        self.pressed_link = None;
        self.hovered = None;
        self.scrollbar = Scrollbar::new(self.limit);
        self.dragging_bar = false;
        self.open_at_top = true;
        cx.notify();
    }

    /// How tall the messages were at the last paint.
    pub fn content_height(&self) -> f64 {
        self.content_height
    }

    /// Opens at the first message, as a list does.
    pub fn open_at_top(&mut self) {
        self.open_at_top = true;
    }

    /// Leaves all input to the owner.
    pub fn set_passive(&mut self) {
        self.passive = true;
    }

    /// Puts "Go to message" in the menu of the messages (search results and user cards).
    pub fn offer_go_to(&mut self) {
        self.offers_go_to = true;
    }

    /// Scrolls to the message named `key` and lights it up (`scrollToMessage`). Returns
    /// whether it is here.
    pub fn scroll_to_message(&mut self, key: usize, cx: &mut Context<Self>) -> bool {
        let found = self
            .layouts
            .iter()
            .rposition(|layout| message_key(layout.message()) == key);
        let Some(index) = found else {
            return false;
        };
        self.flash = Some((key, Instant::now()));
        let value = self.scrollbar.minimum() + index as f64;
        self.scrollbar
            .set_desired_value(value, self.scrolling.smooth_new_messages);
        cx.notify();
        true
    }

    fn message_with_id(&self, id: &str) -> Option<usize> {
        let mut layouts = self.layouts.iter().rev();
        let found = layouts.find(|layout| layout.message().id == id);
        found.map(|layout| message_key(layout.message()))
    }

    /// `navigateReplyTarget`: chooses the next message above or below `current` that can be
    /// replied to, and outlines it. `None` leaves things as they are, unless `current` was the
    /// newest one: then `Some(None)` ends the reply.
    pub fn next_reply_target(
        &mut self,
        current: Option<&Arc<Message<Img, Set>>>,
        older: bool,
        now_ms: i64,
        cx: &mut Context<Self>,
    ) -> Option<Option<Arc<Message<Img, Set>>>> {
        if !self.replies {
            return None;
        }
        let messages: Vec<_> = self.layouts.iter().map(MessageLayout::message).collect();
        let Some(target) = reply_target(&messages, current, older, now_ms).cloned() else {
            return (!older && current.is_some()).then_some(None);
        };
        let follow = match &self.reply_target {
            Some(target) => target.follow,
            None => self.scrollbar.is_at_bottom() || !self.scrolls,
        };
        self.reply_target = Some(ReplyTarget {
            message: target.clone(),
            reveal: true,
            follow,
        });
        cx.notify();
        Some(Some(target))
    }

    /// Ends the outline of the message chosen with the hotkeys. With `go_back` the chat returns
    /// to the newest message, if it was there before.
    pub fn clear_reply_target(&mut self, go_back: bool, cx: &mut Context<Self>) {
        if let Some(target) = self.reply_target.take() {
            if go_back && target.follow {
                let animate = self.scrolling.smooth_new_messages;
                self.scrollbar.scroll_to_bottom(animate);
            }
            cx.notify();
        }
    }

    /// The user scrolled, so the chosen message may leave the view
    /// (`updateReplyNavigationScrollState`).
    fn scrolled_by_hand(&mut self) {
        let follow = self.scrollbar.is_at_bottom();
        if let Some(target) = &mut self.reply_target {
            target.reveal = false;
            target.follow = follow;
        }
    }

    /// Scrolls as far as it takes to show the message just chosen to reply to.
    fn reveal_reply_target(&mut self, window: &Window) {
        let Some(target) = &mut self.reply_target else {
            return;
        };
        if !std::mem::take(&mut target.reveal) {
            return;
        }
        let message = target.message.clone();
        let found = self
            .layouts
            .iter()
            .position(|layout| Arc::ptr_eq(layout.message(), &message));
        let Some(index) = found else {
            return;
        };
        let height = f64::from(f32::from(self.bounds.size.height));
        let covered = if self.scrollbar.is_at_bottom() || !self.scrolls {
            0.0
        } else {
            f64::from(f32::from(self.jump_height()))
        };
        let position = self.scrollbar.relative_current_value();
        let place = revealed_position(position, index, height - covered, height, |row| {
            self.layout(row, window)
        });
        if let Some(place) = place {
            let value = self.scrollbar.minimum() + place;
            self.scrollbar.set_desired_value(value, false);
        }
    }

    /// Scrolls up or down by as many messages as fit, like the `scrollPage` hotkey.
    pub fn scroll_page(&mut self, up: bool, cx: &mut Context<Self>) {
        let page = self.scrollbar.page_size();
        self.scrollbar.offset(if up { -page } else { page });
        self.scrolled_by_hand();
        cx.notify();
    }

    /// The `scrollToTop` and `scrollToBottom` hotkeys.
    pub fn scroll_to_end(&mut self, top: bool, cx: &mut Context<Self>) {
        let animate = self.scrolling.smooth_new_messages;
        if top {
            self.scrollbar.scroll_to_top(animate);
        } else {
            self.scrollbar.scroll_to_bottom(animate);
        }
        self.scrolled_by_hand();
        cx.notify();
    }

    /// Empties a view that goes on following new messages, unlike a list after [`Self::clear`].
    pub fn clear_messages(&mut self, cx: &mut Context<Self>) {
        self.clear(cx);
        self.open_at_top = false;
    }

    /// Whether the height changed since the last call.
    pub fn take_resized(&mut self) -> bool {
        std::mem::take(&mut self.resized)
    }

    /// `pauseOnHoverDuration` and `pauseChatModifier` of the settings.
    pub fn set_pause(&mut self, on_hover: f32, modifiers: Option<Modifiers>) {
        self.pause_on_hover = on_hover;
        self.pause_modifiers = modifiers;
    }

    /// Pauses while exactly the chosen keys are held.
    pub fn modifiers_changed(&mut self, modifiers: Modifiers, cx: &mut Context<Self>) {
        if self.pause_modifiers == Some(modifiers) {
            self.pause(PauseReason::KeyboardModifier, None, cx);
        } else {
            self.unpause(PauseReason::KeyboardModifier, cx);
        }
        if self.hovered.is_some() && self.clicks.preview == Preview::WithShift {
            cx.notify();
        }
    }

    /// Ends timed pauses. The owner calls this regularly.
    pub fn expire_pauses(&mut self, now: Instant, cx: &mut Context<Self>) {
        if self.pauses.any() {
            self.pauses.expire(now);
            self.resume_if_free(cx);
        }
    }

    fn pause(&mut self, reason: PauseReason, time: Option<Duration>, cx: &mut Context<Self>) {
        // a list gets nothing new while it is read
        if self.list {
            return;
        }
        let was_paused = self.pauses.any();
        self.pauses.pause(
            reason,
            time.and_then(|time| Instant::now().checked_add(time)),
        );
        if !was_paused {
            cx.notify();
        }
    }

    fn unpause(&mut self, reason: PauseReason, cx: &mut Context<Self>) {
        if self.pauses.any() {
            self.pauses.unpause(reason);
            self.resume_if_free(cx);
        }
    }

    /// Shows what was held back, once nothing pauses anymore.
    fn resume_if_free(&mut self, cx: &mut Context<Self>) {
        if self.pauses.any() {
            return;
        }
        for message in std::mem::take(&mut self.held) {
            self.push(message, cx);
        }
        cx.notify();
    }

    fn pause_for_hover(&mut self, cx: &mut Context<Self>) {
        if self.pause_on_hover < 0.0 {
            self.pause(PauseReason::Mouse, None, cx);
        } else if self.pause_on_hover > 0.0
            && let Ok(time) = Duration::try_from_secs_f32(self.pause_on_hover)
        {
            self.pause(PauseReason::Mouse, Some(time), cx);
        }
    }

    /// Lays the messages out again, after an image arrived with its real size.
    pub fn relayout(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        with_draw_reason("emote loaded", || cx.notify());
    }

    /// Whether the view has to be painted again: it is scrolling or, if `animate`, an emote has
    /// come to its next frame. Painting draws the whole window, so not at every tick.
    pub fn needs_paint(&self, animate: bool) -> bool {
        self.scrollbar.is_animating() || (animate && self.moving.outdated())
    }

    /// Shows what has moved since the last call, if anything. Where only emotes and rainbow
    /// nicks did, the frame on screen gets their new pictures and colours, and nothing is painted.
    pub fn step(&mut self, animate: bool, cx: &mut Context<Self>) {
        if self.needs_paint(animate) && !(self.touch_up(cx)) {
            let why = if self.scrollbar.is_animating() {
                "scrolling"
            } else if self
                .painted_in
                .is_some_and(|(_, at)| at.elapsed() >= REPAINTED)
            {
                "safety repaint"
            } else {
                "emote moved"
            };
            with_draw_reason(why, || cx.notify());
        }
    }

    fn touch_up(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((window, at)) = self.painted_in else {
            return false;
        };
        if self.scrollbar.is_animating() || self.moving.needs_repaint() || at.elapsed() >= REPAINTED
        {
            return false;
        }
        let mut swaps = Vec::new();
        for (area, shown, next) in self.moving.take_changed() {
            let (Some(shown), Some(next)) =
                (self.rendered.painted(&shown), self.rendered.get(next))
            else {
                return false;
            };
            swaps.push((area, shown, next));
        }
        let recolor = self.moving.rainbow().then(rainbow::recolor);
        let recolor = recolor
            .as_ref()
            .map(|recolor| recolor as &dyn Fn(u32) -> Hsla);
        let shown = window.update(cx, |_, window, _| window.touch_up(&swaps, recolor));
        let shown = matches!(shown, Ok(Ok(true)));
        self.stats.touch_ups += u32::from(shown);
        shown
    }

    /// The paint times since the last call.
    pub fn take_paint_stats(&mut self) -> PaintStats {
        std::mem::take(&mut self.stats)
    }

    /// Puts `replacement` where `previous` is, if the view still holds it.
    pub fn replace(
        &mut self,
        previous: &Arc<Message<Img, Set>>,
        replacement: Arc<Message<Img, Set>>,
        cx: &mut Context<Self>,
    ) {
        if let Some(held) = self
            .held
            .iter_mut()
            .find(|held| Arc::ptr_eq(held, previous))
        {
            *held = replacement;
            return;
        }
        let found = self
            .layouts
            .iter()
            .position(|layout| Arc::ptr_eq(layout.message(), previous));
        let Some(index) = found else {
            return;
        };
        self.scrollbar
            .replace_highlight(index, replacement.scroll_bar_highlight());
        if let Some(layout) = self.layouts.get_mut(index) {
            let alternate = layout.flags & MessageLayoutFlags::ALTERNATE_BACKGROUND;
            if self
                .last_read
                .as_ref()
                .is_some_and(|read| Arc::ptr_eq(read, previous))
            {
                self.last_read = Some(replacement.clone());
            }
            *layout = MessageLayout::new(replacement);
            layout.flags |= alternate;
        }
        // Character positions in the old text mean nothing in the new one.
        let selected =
            self.selection.selection_min.message_index..=self.selection.selection_max.message_index;
        if selected.contains(&index) {
            self.selection = Selection::default();
            self.selecting = false;
        }
        with_draw_reason("message changed", || cx.notify());
    }

    /// The messages held, oldest first, with those waiting for a pause to end.
    pub fn messages(&self) -> impl Iterator<Item = &Arc<Message<Img, Set>>> {
        self.layouts
            .iter()
            .map(MessageLayout::message)
            .chain(&self.held)
    }

    /// Appends a message. A view scrolled up stays on the same messages.
    pub fn push(&mut self, message: Arc<Message<Img, Set>>, cx: &mut Context<Self>) {
        if self.pauses.any() {
            // Older ones would scroll out of the limit anyway.
            if self.held.len() == self.limit {
                self.held.pop_front();
            }
            self.held.push_back(message);
            return;
        }
        let full = self.layouts.len() == self.limit;
        if full {
            self.layouts.pop_front();
            // Everything that refers to a message by index moves up with it.
            self.selection.shift_message_index(1);
            self.rows.retain_mut(|(index, _)| {
                let kept = *index > 0;
                *index = index.saturating_sub(1);
                kept
            });
            self.pressed_link = self
                .pressed_link
                .and_then(|(index, element)| Some((index.checked_sub(1)?, element)));
        }
        self.scrollbar.add_highlight(message.scroll_bar_highlight());
        let mut layout = MessageLayout::new(message);
        // Every other message is marked whether or not the setting shows it.
        layout.flags.set(
            MessageLayoutFlags::ALTERNATE_BACKGROUND,
            self.next_alternate,
        );
        self.next_alternate = !self.next_alternate;
        self.layouts.push_back(layout);
        if full {
            self.scrollbar.offset_maximum(1.0);
            self.scrollbar.offset_minimum(1.0);
            self.scrollbar.reset_bounds();
        } else {
            self.scrollbar.set_maximum(self.layouts.len() as f64);
        }
        with_draw_reason("new message", || cx.notify());
    }

    /// Lays out message `index` if needed and returns its height.
    fn layout(&mut self, index: usize, window: &Window) -> f64 {
        let scale = self.scale;
        let measurer = GpuiMeasurer::new(window.text_system().clone(), self.fonts.clone());
        let mut flags = self.flags;
        flags.set(
            Flags::REPLY_BUTTON,
            self.replies && flags.contains(Flags::REPLY_BUTTON),
        );
        flags.set(
            Flags::REPLIED_MESSAGE,
            !self.thread && flags.contains(Flags::REPLIED_MESSAGE),
        );
        flags.set(Flags::MODERATOR_TOOLS, self.moderation);
        if self.channel_names {
            flags |= Flags::CHANNEL_NAME;
            flags -= Flags::CHANNEL_POINT_REWARD;
        }
        if let Some((marks, _)) = self.origins {
            flags |= marks;
        }
        let context = LayoutContext {
            flags,
            width: (f32::from(self.bounds.size.width) - self.bar_room()).max(0.0) as i32,
            scale,
            image_scale: scale,
            generation: self.generation,
            selected_platform: self.origins.map(|(_, platform)| platform),
            fixed_emote_height: self.emote_height,
            config: LayoutConfig {
                max_collapsed_lines: self.collapse,
                remove_spaces_between_emotes: self.settings.remove_emote_spaces,
            },
            settings: &self.settings,
            hide: self.hide,
            measurer: &measurer,
            images: self.images.as_ref(),
        };
        let Some(layout) = self.layouts.get_mut(index) else {
            return 0.0;
        };
        layout.layout(&context);
        f64::from(layout.height())
    }

    /// How many messages, counted from the newest, fill the view.
    fn page_size(&mut self, window: &Window) -> f64 {
        let gap = if self.banner || self.list {
            0.0
        } else {
            BOTTOM_GAP
        };
        let mut left = (f64::from(f32::from(self.bounds.size.height)) - gap).max(0.0);
        let mut page = 0.0;
        for index in (0..self.layouts.len()).rev() {
            let height = self.layout(index, window);
            if height > left {
                return page + left / height;
            }
            left -= height;
            page += 1.0;
        }
        page
    }

    fn wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        if self.overlay.is_some() && event.modifiers.control {
            let y = f32::from(event.delta.pixel_delta(px(WHEEL_LINE)).y);
            if y != 0.0 {
                cx.emit(ViewEvent::Zoom(if y > 0.0 { 1 } else { -1 }));
            }
            return;
        }
        let delta = f64::from(f32::from(event.delta.pixel_delta(px(WHEEL_LINE)).y))
            * self.scrolling.multiplier;
        let len = self.layouts.len();
        let target = scrolled(self.scrollbar.desired_value(), -delta, len, |i| {
            self.layout(i, window)
        });
        self.scrollbar.set_desired_value(target, true);
        self.scrolled_by_hand();
        cx.notify();
    }

    fn measurer(&self, window: &Window) -> GpuiMeasurer {
        GpuiMeasurer::new(window.text_system().clone(), self.fonts.clone())
    }

    /// `position` relative to the view.
    fn local(&self, position: gpui::Point<Pixels>) -> LayoutPoint {
        LayoutPoint {
            x: f64::from(f32::from(position.x - self.bounds.origin.x)),
            y: f64::from(f32::from(position.y - self.bounds.origin.y)),
        }
    }

    /// The selection position nearest to `position`, which may be outside the view.
    fn selection_item(
        &self,
        position: gpui::Point<Pixels>,
        window: &Window,
    ) -> Option<SelectionItem> {
        let p = self.local(position);
        let &(first, top) = self.rows.first()?;
        if p.y < top {
            return Some(SelectionItem::new(first, 0));
        }
        let &(index, top) = self.rows.iter().rev().find(|(_, top)| p.y >= *top)?;
        let layout = self.layouts.get(index)?;
        let container = layout.container()?;
        let y = p.y - top;
        let char_index = if y >= f64::from(layout.height()) {
            container.last_character_index()
        } else {
            container.selection_index(LayoutPoint { x: p.x, y }, &self.measurer(window))
        };
        Some(SelectionItem::new(index, char_index))
    }

    /// The collapsed message under `position`.
    fn collapsed_at(&self, position: gpui::Point<Pixels>) -> Option<usize> {
        if self.collapse == 0 || !self.bounds.contains(&position) || self.over_jump(position) {
            return None;
        }
        let y = self.local(position).y;
        let &(index, _) = self.rows.iter().rev().find(|(_, top)| y >= *top)?;
        let layout = self.layouts.get(index)?;
        let collapsed = layout.flags.contains(MessageLayoutFlags::COLLAPSED);
        collapsed.then_some(index)
    }

    /// The link of any kind under `position`: message and element.
    fn link_hit(&self, position: gpui::Point<Pixels>) -> Option<(usize, usize)> {
        let (index, element) = self.element_at(position)?;
        let container = self.layouts.get(index)?.container()?;
        let link = &container.elements().get(element)?.link;
        link.is_valid().then_some((index, element))
    }

    /// The element under `position`: message and element.
    fn element_at(&self, position: gpui::Point<Pixels>) -> Option<(usize, usize)> {
        if !self.bounds.contains(&position) || self.over_jump(position) {
            return None;
        }
        let p = self.local(position);
        let &(index, top) = self.rows.iter().rev().find(|(_, top)| p.y >= *top)?;
        let container = self.layouts.get(index)?.container()?;
        let element = container.element_index_at(LayoutPoint {
            x: p.x,
            y: p.y - top,
        })?;
        Some((index, element))
    }

    fn link(&self, (index, element): (usize, usize)) -> Option<&Link> {
        let container = self.layouts.get(index)?.container()?;
        Some(&container.elements().get(element)?.link)
    }

    /// The link a left click at `position` would follow.
    fn link_at(&self, position: gpui::Point<Pixels>) -> Option<(usize, usize)> {
        self.link_hit(position)
            .filter(|&hit| self.link(hit).is_some_and(is_clickable))
            .filter(|_| self.collapsed_at(position).is_none())
    }

    fn over_scrollbar(&self, position: gpui::Point<Pixels>) -> bool {
        self.bounds.contains(&position)
            && self.scrolls
            && !self.banner
            && position.x >= self.bounds.right() - px(self.scrollbar_width())
    }

    #[cfg(test)]
    pub(crate) fn has_tooltip(&self) -> bool {
        self.hovered.is_some()
    }

    /// Where the entry with this label of the open menu is, in the window.
    #[cfg(test)]
    pub(crate) fn menu_entry(&self, label: &str) -> Option<gpui::Point<Pixels>> {
        let menu = self.menu.as_ref()?;
        let index = menu.items.iter().position(|(text, _)| text == label)?;
        let below = menu.row * (index as f32 + 0.5);
        Some(menu.area.origin + point(px(5.0), below))
    }

    /// Where the messages are, in the window.
    #[cfg(test)]
    pub(crate) fn area(&self) -> Bounds<Pixels> {
        self.bounds
    }

    /// Where the chat goes to, and where its first and its newest message are shown.
    #[cfg(test)]
    pub(crate) fn scroll_state(&self) -> (f64, f64, f64) {
        let bar = &self.scrollbar;
        (bar.desired_value(), bar.minimum(), bar.bottom())
    }

    #[cfg(test)]
    pub(crate) fn shows_scrollbar(&self) -> bool {
        self.scrolls
    }

    /// The width that messages leave free (`ChannelView::getLayoutWidth`).
    fn bar_room(&self) -> f32 {
        // MessageView wraps a banner to its full width and has no scrollbar.
        if self.scrolls && !self.banner {
            SCROLLBAR_PADDING * self.scale
        } else {
            0.0
        }
    }

    fn scrollbar_width(&self) -> f32 {
        SCROLLBAR_WIDTH * self.scale
    }

    fn jump_height(&self) -> Pixels {
        px(JUMP_HEIGHT * self.scale)
    }

    /// Whether `position` is on the button back to the newest message.
    fn over_jump(&self, position: gpui::Point<Pixels>) -> bool {
        !self.list
            && !self.scrollbar.is_at_bottom()
            && self.bounds.contains(&position)
            && position.y >= self.bounds.bottom() - self.jump_height()
            && !self.over_scrollbar(position)
    }

    /// `position` in the scrollbar's terms, and the height of its track.
    fn bar_position(&self, position: gpui::Point<Pixels>) -> (i32, i32) {
        (
            self.local(position).y as i32,
            f32::from(self.bounds.size.height) as i32,
        )
    }

    /// The element with a tooltip under `position`: message and element. Those of links are
    /// about the page behind them, unless an emote is the link.
    fn tip_at(&self, position: gpui::Point<Pixels>) -> Option<(usize, usize)> {
        let (index, element) = self.element_at(position)?;
        let layout = self.layouts.get(index)?;
        let container = layout.container()?;
        let hit = container.elements().get(element)?;
        let source = layout.message().elements.get(hit.source?)?;
        let emote = matches!(
            source.kind,
            ElementKind::Emote { .. }
                | ElementKind::LayeredEmote { .. }
                | ElementKind::TwitchGif { .. }
        );
        let about_link = matches!(source.kind, ElementKind::Link { .. })
            && self
                .online
                .as_ref()
                .is_some_and(|online| online.settings.links);
        let has_tip = about_link || !source.tooltip.is_empty() && (emote || !hit.link.is_valid());
        (!container.is_collapsed() && has_tip).then_some((index, element))
    }

    /// The context menu entries for the emote or badge under `position`.
    fn emote_items(&self, position: gpui::Point<Pixels>) -> Vec<(&'static str, Action)> {
        let mut items = Vec::new();
        let Some((index, element)) = self.element_at(position) else {
            return items;
        };
        let Some(layout) = self.layouts.get(index) else {
            return items;
        };
        let source = layout
            .container()
            .and_then(|container| container.elements().get(element))
            .filter(|hit| {
                matches!(
                    hit.paint,
                    Paint::Image(_)
                        | Paint::BackedImage { .. }
                        | Paint::CircularImage { .. }
                        | Paint::Layered(_)
                )
            })
            .and_then(|hit| layout.message().elements.get(hit.source?));
        let (emote, labels) = match source.map(|source| &source.kind) {
            Some(ElementKind::Emote { emote, .. }) => (emote, EMOTE_LABELS),
            Some(ElementKind::Badge { emote, .. }) => (emote, BADGE_LABELS),
            // The bottom layer.
            Some(ElementKind::LayeredEmote { emotes, .. }) => match emotes.first() {
                Some(layer) => (&layer.ptr, EMOTE_LABELS),
                None => return items,
            },
            _ => return items,
        };
        let [open_image, copy_image, open_page, copy_page] = labels;
        if let Some(url) = emote.images.largest_url() {
            items.push((open_image, Action::Open(url.clone())));
            items.push((copy_image, Action::Copy(url)));
        }
        let page = emote.home_page.as_str();
        if is_web_url(page) {
            items.push((open_page, Action::Open(page.to_owned())));
            items.push((copy_page, Action::Copy(page.to_owned())));
        }
        items
    }

    /// The tooltip of what is under the pointer.
    fn paint_tooltip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hovered = self
            .pointer
            .filter(|_| !self.dragging_bar && self.menu.is_none())
            .and_then(|position| self.tip_at(position));
        let tip = self.hovered.and_then(|at| self.tip(at, window));
        let view = cx.entity_id();
        let (Some(tip), Some(pointer)) = (tip, self.pointer) else {
            tooltip::hide(view, cx);
            return;
        };
        if tooltip::own_window(cx) {
            tooltip::show(view, tip, window, cx);
        } else {
            let at = tooltip::corner_in(&tip, pointer, self.bounds, window);
            tip.paint(at, &mut self.rendered, window, cx);
        }
    }

    /// What `ChannelView::mouseMoveEvent` puts into the tooltip of an element.
    fn tip(&mut self, (index, element): (usize, usize), window: &Window) -> Option<Tip> {
        let shown = match self.clicks.preview {
            Preview::Never => false,
            Preview::Always => true,
            Preview::WithShift => window.modifiers() == SHIFT_ONLY,
        };
        let layout = self.layouts.get(index)?;
        let container = layout.container()?;
        let hit = container.elements().get(element)?;
        let source = layout.message().elements.get(hit.source?)?;
        let mut moving = Vec::new();
        // a thumbnail moves or still loads
        let mut waits = false;
        let mut picture = |set: &Set, scale: f32| {
            let image = shown.then(|| self.images.exact(set, scale)).flatten()?;
            // starts the load; until then there is only the text
            let bitmap = image.current_bitmap()?;
            moving.push((image.clone(), bitmap.clone()));
            let (width, height) = image.pixel_size();
            let factor = f64::from(self.clicks.preview_scale);
            let room = size(
                (width * factor).floor() as f32,
                (height * factor).floor() as f32,
            );
            Some((bitmap, room))
        };
        let lines = tooltip_lines(&source.tooltip);
        let entries = match &source.kind {
            ElementKind::Emote { emote, .. } | ElementKind::Badge { emote, .. } => {
                vec![Entry::new(picture(&emote.images, 3.0), lines)]
            }
            ElementKind::LayeredEmote { emotes, .. } => {
                let (kept, cut) = tip_layers(emotes.len());
                let mut entries: Vec<_> = emotes
                    .iter()
                    .take(kept)
                    .enumerate()
                    .map(|(layer, emote)| {
                        // The first is large with its full description, the others are small
                        // with their names.
                        let emote = &emote.ptr;
                        if layer == 0 {
                            let lines = tooltip_lines(emote.tooltip.as_str());
                            Entry::new(picture(&emote.images, 3.0), lines)
                        } else {
                            let lines = vec![emote.name.as_str().to_owned()];
                            Entry::new(picture(&emote.images, 1.0), lines)
                        }
                    })
                    .collect();
                if cut {
                    entries.push(Entry::new(None, vec!["...".to_owned()]));
                }
                entries
            }
            ElementKind::Link { .. } => {
                let online = self.online.as_ref()?;
                let found = online.link(&hit.link.value)?;
                let picture = found.picture.and_then(|picture| {
                    waits = picture.moves || picture.frame.is_none();
                    let frame = picture.frame?;
                    let side = online.settings.thumbnail_size as f32;
                    let (width, height) = (frame.width() as f32, frame.height() as f32);
                    let room = tooltip::fitted(width, height, size(side, side));
                    Some((frame, room))
                });
                vec![Entry {
                    picture,
                    lines: found.lines,
                    left: found.left,
                    wraps: true,
                }]
            }
            _ => vec![Entry::new(None, lines)],
        };
        if waits {
            self.moving.painted_unfinished();
        }
        for (image, frame) in &moving {
            // it is placed later
            self.moving.painted(image, frame, None);
        }
        let (font, font_size) = self.fonts.resolve(FontStyle::ChatMediumSmall, self.scale);
        Some(Tip {
            entries,
            font,
            font_size,
        })
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(focus) = &self.focus {
            window.focus(focus, cx);
        }
        // A click with the menu open chooses an entry or closes it, nothing else.
        if let Some(menu) = self.menu.take() {
            let at = menu.at;
            let item = menu.item_at(event.position);
            if item.is_some_and(|item| matches!(menu.items[item].1, Action::Disabled)) {
                self.menu = Some(menu);
                return;
            }
            if let Some(item) = item
                && let Some((_, action)) = menu.items.into_iter().nth(item)
            {
                match action {
                    Action::Open(url) => cx.open_url(&url),
                    Action::OpenPrivate(url) => crate::links::open_as(&url, true, cx),
                    Action::Copy(text) => {
                        crate::clipboard::write(cx, ClipboardItem::new_string(text))
                    }
                    Action::Submenu(items) => {
                        self.menu = Some(Menu {
                            at,
                            items,
                            area: Bounds::default(),
                            row: px(0.0),
                        });
                    }
                    Action::Run(run) => cx.emit(ViewEvent::MessageCommand(run)),
                    Action::Favourite(link, add) => {
                        cx.emit(ViewEvent::Favourite(link, Some(add)));
                    }
                    Action::GoTo(key) => cx.emit(ViewEvent::GoToMessage(key)),
                    Action::Reply { message, to_root } => {
                        cx.emit(ViewEvent::Reply { message, to_root });
                    }
                    Action::ViewThread(key) => cx.emit(ViewEvent::ViewThread(key)),
                    Action::Moderate { message, line } => {
                        let link = Link::new(LinkType::UserAction, line);
                        cx.emit(ViewEvent::Follow(link, message));
                    }
                    Action::Disabled => {}
                }
            }
            cx.notify();
            return;
        }
        cx.emit(ViewEvent::Pressed);
        if self.over_jump(event.position) {
            self.scrollbar.jump_to_bottom();
            self.scrolled_by_hand();
            cx.notify();
            return;
        }
        if self.over_scrollbar(event.position) {
            let (y, height) = self.bar_position(event.position);
            self.scrollbar.press(y, height);
            self.scrolled_by_hand();
            self.dragging_bar = true;
            return;
        }
        let Some(item) = self.selection_item(event.position, window) else {
            return;
        };
        // With "Double click to open links", the second click is for the link, if it is on one.
        let opens = self.clicks.double_click_links && self.link_at(event.position).is_some();
        if event.click_count == 2
            && !opens
            && let Some((start, end)) = self.word_at(event.position, window)
        {
            self.selection = Selection::new(start, end);
            self.selecting = false;
            self.pressed_link = None;
            self.pause(PauseReason::DoubleClick, Some(DOUBLE_CLICK_PAUSE), cx);
            self.select_for_middle_click(window, cx);
        } else {
            self.selection = Selection::new(item, item);
            self.selecting = true;
            self.pressed_link = self.link_at(event.position);
        }
        cx.notify();
    }

    fn word_at(
        &self,
        position: gpui::Point<Pixels>,
        window: &Window,
    ) -> Option<(SelectionItem, SelectionItem)> {
        let (index, element) = self.element_at(position)?;
        let &(_, top) = self.rows.iter().find(|(row, _)| *row == index)?;
        let p = self.local(position);
        let (from, to) = self.layouts.get(index)?.word_bounds(
            element,
            LayoutPoint {
                x: p.x,
                y: p.y - top,
            },
            &self.measurer(window),
        );
        Some((
            SelectionItem::new(index, from),
            SelectionItem::new(index, to),
        ))
    }

    /// Copies the selected chat, for a Ctrl+C that the input box had no selection for.
    pub(crate) fn copy_selection(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.selection.is_empty() {
            let text = self.selected_text(window);
            crate::clipboard::write(cx, ClipboardItem::new_string(text));
        }
    }

    /// Closes the context menu.
    pub(crate) fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    /// A right click mentions the user under it, or else opens the context menu.
    fn right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        cx.notify();
        if self.over_scrollbar(event.position) || self.over_jump(event.position) {
            return;
        }
        let link = self
            .link_hit(event.position)
            .and_then(|hit| self.link(hit))
            .cloned();
        if let Some(link) = &link
            && link.kind == LinkType::UserInfo
        {
            let message = self
                .link_hit(event.position)
                .and_then(|(row, _)| self.layouts.get(row))
                .map(|layout| layout.message().clone());
            let author = message
                .as_ref()
                .is_some_and(|message| link.value.eq_ignore_ascii_case(&message.login_name));
            // The settings are for the author's name; a name in the text is always mentioned.
            let action = if !author {
                NameClick::Mention
            } else if event.modifiers == self.clicks.modifier {
                self.clicks.modified_name_click
            } else {
                self.clicks.name_click
            };
            if action == NameClick::Mention && !link.value.starts_with("id:") {
                cx.emit(ViewEvent::Mention(link.value.clone()));
            }
            if action == NameClick::Reply
                && self.replies
                && let Some(message) = message
            {
                cx.emit(ViewEvent::Reply {
                    message: message_key(&message),
                    to_root: false,
                });
            }
            return;
        }

        let mut items: Vec<(SharedString, Action)> = self
            .emote_items(event.position)
            .into_iter()
            .map(|(label, action)| (label.into(), action))
            .collect();
        if let (Some(favourites), Some(link)) = (&self.favourites, &link)
            && !items.is_empty()
        {
            let is_one = favourites.contains(&link.value);
            let label = if is_one { "✓ Favourite" } else { "Favourite" };
            let action = Action::Favourite(link.value.clone(), !is_one);
            items.insert(0, (label.into(), action));
        }
        if let Some(link) = link
            && link.is_url()
        {
            let target = self.target(&link.value);
            if is_web_url(&target) {
                items.push(("Open link".into(), Action::Open(target.clone())));
                if platform::incognito::is_supported() {
                    let private = Action::OpenPrivate(target.clone());
                    items.push(("Open link incognito".into(), private));
                }
            }
            items.push(("Copy link".into(), Action::Copy(target)));
        }
        if !self.selection.is_empty() {
            let text = self.selected_text(window);
            if let Some(search) = &self.clicks.search {
                let url = format!("{}{}", search.url, percent_encoded(text.trim()));
                items.push(if crate::links::searches_privately() {
                    let label = format!("{} in private mode", search.label);
                    (label.into(), Action::OpenPrivate(url))
                } else {
                    (search.label.clone(), Action::Open(url))
                });
            }
            items.push(("Copy selection".into(), Action::Copy(text)));
        }
        let p = self.local(event.position);
        let row = self.rows.iter().rev().find(|(_, top)| p.y >= *top).copied();
        if let Some((index, _)) = row
            && let Some(container) = self.layouts.get(index).and_then(MessageLayout::container)
        {
            for (label, mode) in [
                ("Copy message", CopyMode::OnlyTextAndEmotes),
                ("Copy full message", CopyMode::EverythingButReplies),
            ] {
                let mut text = String::new();
                container.add_selection_text(&mut text, 0, container.last_character_index(), mode);
                items.push((label.into(), Action::Copy(text)));
            }
        }
        if self.replies
            && let Some(layout) = row.and_then(|(index, _)| self.layouts.get(index))
        {
            items.extend(reply_items(layout.message()));
        }
        // as in C++, only a right click with Shift offers these
        let shift = gpui::Modifiers {
            shift: true,
            ..gpui::Modifiers::default()
        };
        if event.modifiers == shift
            && let Some((index, _)) = row
            && let Some(layout) = self.layouts.get(index)
        {
            let message = layout.message();
            if !message.id.is_empty() {
                let id = Action::Copy(message.id.clone());
                items.push(("Copy message ID".into(), id));
            }
            let json = Action::Copy(message_json(message));
            items.push(("Copy message JSON".into(), json));
        }
        let commands =
            row.and_then(|(index, _)| self.command_entries(index, event.position, window));
        if let Some(commands) = commands {
            items.push(("Execute command".into(), Action::Submenu(commands)));
        }
        if let Some(layout) = row.and_then(|(index, _)| self.layouts.get(index))
            && !layout.message().id.is_empty()
        {
            let entries = moderate_items(self.rights, message_key(layout.message()));
            if !entries.is_empty() {
                items.push(("Moderate".into(), Action::Submenu(entries)));
            }
        }
        if self.offers_go_to
            && let Some((index, _)) = row
            && let Some(layout) = self.layouts.get(index)
        {
            let action = Action::GoTo(message_key(layout.message()));
            items.push(("Go to message".into(), action));
        }
        if !items.is_empty() {
            self.menu = Some(Menu {
                at: event.position,
                items,
                area: Bounds::default(),
                row: px(0.0),
            });
        }
    }

    /// `addCommandExecutionContextMenuItems`: one entry for each command marked "In message
    /// menu", or `None` if there is none.
    fn command_entries(
        &mut self,
        index: usize,
        position: gpui::Point<Pixels>,
        window: &Window,
    ) -> Option<Vec<(SharedString, Action)>> {
        let commands = self.menu_commands.as_ref()?();
        if commands.is_empty() {
            return None;
        }
        let selected = (!self.selection.is_empty()).then(|| self.selected_text(window));
        // src/widgets/helper/ChannelView.cpp captures the clicked element before
        // the pointer moves into the submenu.
        let mut copy = String::new();
        if let Some((row, at)) = self.element_at(position)
            && row == index
            && let Some(container) = self.layouts.get(index)?.container()
            && let Some(element) = container.elements().get(at)
        {
            element.add_copy_text(&mut copy, 0, element.selection_index_count());
        }
        let message = self.layouts.get(index)?.message();
        let text = selected.unwrap_or_else(|| message.message_text.clone());
        Some(
            commands
                .into_iter()
                .map(|command| {
                    // a painted line cannot hold a line break
                    let label = SharedString::from(command.name.replace('\n', " "));
                    let run = MessageCommand {
                        command,
                        text: text.clone(),
                        user_name: message.login_name.clone(),
                        message_id: message.id.clone(),
                        message_text: message.message_text.clone(),
                        element_copy_text: copy.trim().to_owned(),
                    };
                    (label, Action::Run(Box::new(run)))
                })
                .collect(),
        )
    }

    fn mouse_moved(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        self.pointer = Some(event.position).filter(|p| self.bounds.contains(p));
        // Also catches a key released while the window had no focus.
        self.modifiers_changed(event.modifiers, cx);
        if self.pointer.is_some() {
            self.pause_for_hover(cx);
        } else {
            self.unpause(PauseReason::Mouse, cx);
        }
        // A drag that began in the chat isn't the scrollbar's.
        let over_bar = (self.dragging_bar && event.dragging())
            || (!self.selecting
                && self
                    .pointer
                    .is_some_and(|p| self.over_scrollbar(p) && !self.over_jump(p)));
        if over_bar != self.over_bar {
            self.over_bar = over_bar;
            cx.notify();
        }
        if self.dragging_bar {
            if event.dragging() {
                let (y, height) = self.bar_position(event.position);
                self.scrollbar.drag(y, height);
                self.scrolled_by_hand();
                cx.notify();
                return;
            }
            // The release never reached the window.
            self.dragging_bar = false;
        }
        if self.menu.is_some() {
            // For the entry under the pointer.
            cx.notify();
        }
        let hovered = self.pointer.and_then(|position| self.tip_at(position));
        if hovered != self.hovered {
            cx.notify();
        } else if hovered.is_some() {
            if tooltip::own_window(cx) {
                tooltip::follow(cx.entity_id(), cx);
            } else {
                cx.notify();
            }
        }
        if self.selecting && event.dragging() {
            if let Some(item) = self.selection_item(event.position, window) {
                self.selection = Selection::new(self.selection.start, item);
                cx.notify();
            }
            return;
        }
        // Also covers a release that never reached the window.
        self.selecting = false;
        let on_jump = self.over_jump(event.position);
        if on_jump != self.on_jump {
            self.on_jump = on_jump;
            cx.notify();
        }
        let over_link = on_jump
            || self.link_at(event.position).is_some()
            || self.collapsed_at(event.position).is_some();
        if over_link != self.over_link {
            self.over_link = over_link;
            cx.notify();
        }
    }

    /// A press and release on one link, without selecting anything, follows it.
    /// What is selected can be pasted with a middle click, where there is such a selection.
    fn select_for_middle_click(&mut self, window: &Window, cx: &App) {
        if cfg!(any(target_os = "linux", target_os = "freebsd")) && !self.selection.is_empty() {
            let text = self.selected_text(window);
            crate::clipboard::select(cx, || ClipboardItem::new_string(text));
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, window: &Window, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left {
            return;
        }
        if self.dragging_bar {
            self.dragging_bar = false;
            let (y, height) = self.bar_position(event.position);
            self.scrollbar.release(y, height);
            self.over_bar = self.over_scrollbar(event.position);
            cx.notify();
            return;
        }
        if !self.selecting {
            return;
        }
        self.selecting = false;
        if let Some(index) = self
            .collapsed_at(event.position)
            .filter(|_| self.selection.is_empty())
        {
            if let Some(layout) = self.layouts.get_mut(index) {
                layout.expand();
            }
            cx.notify();
            return;
        }
        self.select_for_middle_click(window, cx);
        let Some(pressed) = self.pressed_link.take() else {
            return;
        };
        if self.clicks.double_click_links && event.click_count < 2 {
            return;
        }
        if !self.selection.is_empty() || self.link_at(event.position) != Some(pressed) {
            return;
        }
        let Some(link) = self.link(pressed).cloned() else {
            return;
        };
        match link.kind {
            LinkType::Url => crate::links::open(&self.target(&link.value), cx),
            LinkType::Reconnect => cx.emit(ViewEvent::Reconnect),
            LinkType::CopyToClipboard => {
                crate::clipboard::write(cx, ClipboardItem::new_string(link.value));
            }
            LinkType::InsertText => {
                // `EmotePopup`: Ctrl makes it a favourite, and with Shift it is also inserted
                if self.favourites.is_some() && event.modifiers.control {
                    cx.emit(ViewEvent::Favourite(link.value.clone(), None));
                    if !event.modifiers.shift {
                        return;
                    }
                }
                cx.emit(ViewEvent::Insert(link.value));
            }
            LinkType::UserInfo | LinkType::UserWhisper => {
                let message = self.layouts.get(pressed.0).map(MessageLayout::message);
                let of = message.map_or(UserOf::Dgg, |message| {
                    let channel = message.channel_name.clone();
                    match message.platform {
                        MessagePlatform::Dgg => UserOf::Dgg,
                        MessagePlatform::AnyOrTwitch => UserOf::Twitch(channel),
                        MessagePlatform::Kick => UserOf::Kick(channel),
                    }
                });
                let name = link.value;
                cx.emit(ViewEvent::UserCard { name, of });
            }
            LinkType::JumpToMessage => match self.message_with_id(&link.value) {
                // the search has the chat go there
                Some(key) if self.offers_go_to => cx.emit(ViewEvent::GoToMessage(key)),
                Some(key) => {
                    self.scroll_to_message(key, cx);
                }
                None => {}
            },
            LinkType::ReplyToMessage | LinkType::ViewThread => {
                let Some(layout) = self.layouts.get(pressed.0) else {
                    return;
                };
                let message = message_key(layout.message());
                if link.kind == LinkType::ViewThread {
                    cx.emit(ViewEvent::ViewThread(message));
                } else if self.replies
                    && reply_status(layout.message(), now_ms()) != ReplyStatus::NotReplyable
                {
                    cx.emit(ViewEvent::Reply {
                        message,
                        to_root: false,
                    });
                }
            }
            LinkType::UserAction
            | LinkType::AutoModAllow
            | LinkType::AutoModDeny
            | LinkType::OpenAccountsPage
            | LinkType::JumpToChannel => {
                if let Some(layout) = self.layouts.get(pressed.0) {
                    let message = message_key(layout.message());
                    cx.emit(ViewEvent::Follow(link, message));
                }
            }
            LinkType::None => {}
        }
    }

    fn selected_text(&mut self, window: &Window) -> String {
        let (min, max) = (self.selection.selection_min, self.selection.selection_max);
        let mut out = String::new();
        for index in min.message_index..=max.message_index {
            // The selection may reach messages that are not on screen.
            self.layout(index, window);
            let Some(container) = self.layouts.get(index).and_then(MessageLayout::container) else {
                break;
            };
            let from = if index == min.message_index {
                min.char_index
            } else {
                0
            };
            let to = if index == max.message_index {
                max.char_index
            } else {
                container.last_character_index()
            };
            container.add_selection_text(&mut out, from, to, CopyMode::Everything);
            if index != max.message_index {
                out.push('\n');
            }
        }
        out
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.key == "escape" && self.menu.take().is_some() {
            cx.notify();
            return;
        }
        if keystroke.key == "c" && keystroke.modifiers.secondary(cx) && !self.selection.is_empty() {
            let text = self.selected_text(window);
            crate::clipboard::write(cx, ClipboardItem::new_string(text));
        }
    }

    /// The pointer left the view, maybe out of the window.
    fn hover_changed(&mut self, inside: &bool, _: &mut Window, cx: &mut Context<Self>) {
        if !*inside {
            self.pointer_left(cx);
        }
    }

    fn pointer_left(&mut self, cx: &mut Context<Self>) {
        self.pointer = None;
        self.over_bar = self.dragging_bar;
        tooltip::hide(cx.entity_id(), cx);
        self.unpause(PauseReason::Mouse, cx);
        cx.notify();
    }

    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let started = Instant::now();
        self.bounds = bounds;
        if self.scrollbar.is_animating() {
            let last = self.scroll_frame.replace(started);
            self.scrollbar
                .advance(last.map_or(Duration::ZERO, |last| started - last));
        } else {
            self.scroll_frame = None;
        }
        // the chat stands still while a message to reply to is chosen
        let follow = self.scrollbar.is_at_bottom() && self.reply_target.is_none();
        let mut page = self.page_size(window);
        let scrolls = page < self.layouts.len() as f64;
        if scrolls != self.scrolls {
            // the messages get the bar's room, or give it up
            self.scrolls = scrolls;
            page = self.page_size(window);
        }
        self.scrollbar.set_page_size(page);
        // Kept until there are rows: a list is filled after it opens.
        if !self.layouts.is_empty() && std::mem::take(&mut self.open_at_top) {
            self.scrollbar.hold_top();
        } else if follow {
            // Animated once for new content, not again at every paint on the way there.
            let moved = self.scrollbar.desired_value() != self.scrollbar.bottom();
            self.scrollbar
                .scroll_to_bottom(moved && self.scrolling.smooth_new_messages);
        }
        self.reveal_reply_target(window);

        let regular = self.theme.color("messages.backgrounds.regular");
        // A banner shows what its owner draws behind it.
        if !self.banner {
            window.paint_quad(fill(bounds, color(regular)));
        }

        let position = self.scrollbar.relative_current_value();
        let mut index = position.floor() as usize;
        let mut y = -(self.layout(index, window) * position.fract());
        let height = f64::from(f32::from(bounds.size.height));
        self.rows.clear();
        self.moving.clear();
        while index < self.layouts.len() && y < height {
            self.rows.push((index, y));
            let row = self.layout(index, window);
            let origin = bounds.origin + point(px(0.0), px(y as f32));
            self.paint_message(index, origin, window, cx);
            y += row;
            index += 1;
        }
        let animated = self.moving.images();

        if self.banner {
            // The whole message, also while only part of it fits.
            let total: f64 = self
                .layouts
                .iter()
                .map(|layout| f64::from(layout.height()))
                .sum();
            if (total - self.content_height).abs() > 0.5 {
                self.content_height = total;
                // The owner sizes the banner from this, at its next tick.
                self.resized = true;
            }
        } else {
            if self.overlay.is_none() {
                self.paint_jump_button(window, cx);
            }
            // over the button, so that the thumb stays in sight and can be dragged there
            if self.scrolls && self.overlay.is_none() {
                self.paint_scrollbar(window);
            }
        }
        self.paint_paused(window, cx);
        self.paint_tooltip(window, cx);
        self.paint_menu(window, cx);
        self.rendered.sweep(window);
        self.painted_in = Some((window.window_handle(), started));

        let took = started.elapsed();
        self.stats.frames += 1;
        self.stats.total += took;
        self.stats.slowest = self.stats.slowest.max(took);
        self.stats.slow += u32::from(took > SLOW_PAINT);
        self.stats.animated = self.stats.animated.max(animated);
    }

    /// The highlights of all messages, and the thumb over them.
    fn paint_scrollbar(&self, window: &mut Window) {
        let bounds = self.bounds;
        let width = px(self.scrollbar_width());
        window.paint_quad(fill(
            Bounds::new(
                bounds.origin + point(bounds.size.width - width, px(0.0)),
                size(width, bounds.size.height),
            ),
            color(self.theme.color("scrollbars.background")),
        ));
        let highlights = self.scrollbar.highlights();
        let step = f32::from(bounds.size.height) / highlights.len().max(1) as f32;
        let mark = step.max(2.0).ceil();
        let shown = if self.scrolling.hide_highlights {
            0
        } else {
            highlights.len()
        };
        for (i, highlight) in highlights.iter().take(shown).enumerate() {
            let Some(mut highlight) = *highlight else {
                continue;
            };
            highlight.a = 0xFF;
            let at = bounds.origin
                + point(
                    bounds.size.width - px(self.scrollbar_width() * 0.625),
                    px((step * i as f32).floor()),
                );
            window.paint_quad(fill(
                Bounds::new(at, size(px(self.scrollbar_width() * 0.25), px(mark))),
                color(highlight),
            ));
        }

        if self.scrolling.hide_thumb {
            return;
        }
        let track = f32::from(bounds.size.height) as i32;
        let (top, thumb) = self.scrollbar.thumb(track);
        // the whole bar under the pointer, else a strip at the right edge
        let thumb_width = if self.over_bar {
            self.scrollbar_width()
        } else {
            (THUMB_WIDTH * self.scale).floor()
        };
        let thumb_color = if self.scrollbar.is_thumb_pressed() {
            "scrollbars.thumbSelected"
        } else {
            "scrollbars.thumb"
        };
        let at = bounds.origin + point(bounds.size.width - px(thumb_width), px(top as f32));
        window.paint_quad(fill(
            Bounds::new(at, size(px(thumb_width), px(thumb as f32))),
            color(self.theme.color(thumb_color)),
        ));
    }

    /// One line of interface text, not part of a message.
    fn label(&self, text: impl Into<SharedString>, window: &Window) -> gpui::ShapedLine {
        self.colored_label(text, LABEL_COLOR, window)
    }

    fn colored_label(
        &self,
        text: impl Into<SharedString>,
        text_color: Rgba,
        window: &Window,
    ) -> gpui::ShapedLine {
        let text: SharedString = text.into();
        let (font, font_size) = self.fonts.resolve(FontStyle::ChatMedium, self.scale);
        let run = TextRun {
            len: text.len(),
            font,
            color: color(text_color).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window
            .text_system()
            .shape_line(text, px(font_size), &[run], None)
    }

    fn paint_jump_button(&self, window: &mut Window, cx: &mut App) {
        if self.list || self.scrollbar.is_at_bottom() {
            return;
        }
        let height = self.jump_height();
        let origin = point(self.bounds.left(), self.bounds.bottom() - height);
        // As in C++ it spans the whole view, over the end of the scrollbar.
        let width = self.bounds.size.width;
        let area = Bounds::new(origin, size(width, height));
        // `LabelButton` lights up beneath its black label, so hovering stays dark.
        if self.pointer.is_some_and(|p| self.over_jump(p)) {
            window.paint_quad(fill(area, color(Rgba::new(0xFF, 0xFF, 0xFF, 0x2D))));
        }
        window.paint_quad(fill(area, color(Rgba::new(0, 0, 0, 0xA8))));
        let line = self.label("More messages below", window);
        let at = origin + point((width - line.width()) * 0.5, px(0.0));
        if let Err(error) = line.paint(at, height, TextAlign::Left, None, window, cx) {
            tracing::warn!(%error, "could not paint text");
        }
    }

    fn paint_paused(&self, window: &mut Window, cx: &mut App) {
        if !self.pauses.any() {
            return;
        }
        let line = self.label("Paused", window);
        let size = size(line.width() + px(MENU_PADDING * 2.0), self.jump_height());
        let origin = self.bounds.origin;
        window.paint_quad(fill(
            Bounds::new(origin, size),
            color(Rgba::new(0x10, 0x10, 0x10, 0xD0)),
        ));
        let at = origin + point(px(MENU_PADDING), px(0.0));
        if let Err(error) = line.paint(at, size.height, TextAlign::Left, None, window, cx) {
            tracing::warn!(%error, "could not paint text");
        }
    }

    fn paint_menu(&mut self, window: &mut Window, cx: &mut App) {
        let Some(menu) = &self.menu else {
            return;
        };
        let at = menu.at;
        let lines: Vec<_> = menu
            .items
            .iter()
            .map(|(label, action)| {
                let color = match action {
                    Action::Disabled => Rgba::new(0x80, 0x80, 0x80, 0xFF),
                    _ => LABEL_COLOR,
                };
                self.colored_label(label.clone(), color, window)
            })
            .collect();
        let (_, font_size) = self.fonts.resolve(FontStyle::ChatMedium, self.scale);
        let row = px(font_size * 1.8);
        let widest = lines
            .iter()
            .fold(px(0.0), |widest, line| widest.max(line.width()));
        let box_size = size(widest + px(MENU_PADDING * 2.0), row * lines.len() as f32);
        // Inside the view, as far as it fits.
        let origin = point(
            at.x.min(self.bounds.right() - box_size.width)
                .max(self.bounds.left()),
            at.y.min(self.bounds.bottom() - box_size.height)
                .max(self.bounds.top()),
        );
        let area = Bounds::new(origin, box_size);
        window.paint_quad(fill(area, color(Rgba::new(0x10, 0x10, 0x10, 0xF8))));
        let mut top = origin.y;
        for line in lines {
            let entry = Bounds::new(point(origin.x, top), size(box_size.width, row));
            if self.pointer.is_some_and(|p| entry.contains(&p)) {
                window.paint_quad(fill(entry, color(Rgba::new(0xFF, 0xFF, 0xFF, 0x30))));
            }
            let at = point(origin.x + px(MENU_PADDING), top);
            if let Err(error) = line.paint(at, row, TextAlign::Left, None, window, cx) {
                tracing::warn!(%error, "could not paint text");
            }
            top += row;
        }
        if let Some(menu) = &mut self.menu {
            menu.area = area;
            menu.row = row;
        }
    }

    fn paint_message(
        &mut self,
        index: usize,
        origin: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let measurer = self.measurer(window);
        let Some(layout) = self.layouts.get(index) else {
            return;
        };
        let Some(container) = layout.container() else {
            return;
        };
        let kick = layout.message().platform == MessagePlatform::Kick;
        let regular = self.theme.color("messages.backgrounds.regular");
        let alternate = self
            .look
            .alternate
            .then(|| self.theme.color("messages.backgrounds.alternate"));
        let background = layout.background_color(regular, alternate);
        if background != regular {
            let area = size(self.bounds.size.width, px(layout.height() as f32));
            window.paint_quad(fill(Bounds::new(origin, area), color(background)));
        }
        // The splatter behind a finished combo. Every layer is asked for its picture, also one under
        // the next, so that it is loaded once that is gone.
        let splat = container.background_rect();
        let area = Bounds::new(
            origin + point(px(splat.x as f32), px(splat.y as f32)),
            size(px(splat.width as f32), px(splat.height as f32)),
        );
        let mut layers = container.background_layers().iter().peekable();
        while let Some((layer, _)) = layers.next() {
            if let Paint::Image(image) = layer
                && let Some(frame) = image.current_bitmap()
                && layers.peek().is_none_or(|(_, opacity)| *opacity < 1.0)
            {
                let area = picture_area(image, area);
                paint_picture(frame, area, &mut self.rendered, window);
            }
        }

        if let Some((key, since)) = self.flash
            && message_key(layout.message()) == key
        {
            let progress = since.elapsed().as_secs_f32() / FLASH.as_secs_f32();
            if progress < 1.0 {
                let lit = self.theme.color("messages.highlightAnimationStart");
                let faded = self.theme.color("messages.highlightAnimationEnd");
                let t = flash_easing(progress);
                let mix = |a: u8, b: u8| {
                    (f32::from(a) + (f32::from(b) - f32::from(a)) * t).clamp(0.0, 255.0) as u8
                };
                let now = Rgba::new(
                    mix(lit.r, faded.r),
                    mix(lit.g, faded.g),
                    mix(lit.b, faded.b),
                    mix(lit.a, faded.a),
                );
                let area = size(self.bounds.size.width, px(layout.height() as f32));
                window.paint_quad(fill(Bounds::new(origin, area), color(now)));
                window.request_animation_frame();
            } else {
                self.flash = None;
            }
        }

        if !self.selection.is_empty() {
            let selected = color(self.theme.color("messages.selection"));
            for rect in container.selection_rects(index, &self.selection, &measurer) {
                let at = origin + point(px(rect.x as f32), px(rect.y as f32));
                let area = size(px(rect.width as f32), px(rect.height as f32));
                window.paint_quad(fill(Bounds::new(at, area), selected));
            }
        }

        let colors = self.theme.message_colors();
        for element in container.elements() {
            let at = origin + point(px(element.rect.x as f32), px(element.rect.y as f32));
            // A page of the emote menu is one message, most of it out of sight.
            if at.y > self.bounds.bottom()
                || at.y + px(element.rect.height as f32) < self.bounds.top()
            {
                continue;
            }
            let area = Bounds::new(
                at,
                size(
                    px(element.rect.width as f32),
                    px(element.rect.height as f32),
                ),
            );
            let (moving, rendered) = (&mut self.moving, &mut self.rendered);
            match &element.paint {
                Paint::Image(image) => {
                    paint_frame(image, area, None, moving, rendered, window);
                    continue;
                }
                Paint::BackedImage { image, background } => {
                    let under = fill(area, color(*background));
                    paint_frame(image, area, Some(under), moving, rendered, window);
                    continue;
                }
                Paint::CircularImage {
                    image,
                    image_size,
                    padding,
                    background,
                } => {
                    let under = fill(area, color(*background)).corner_radii(area.size.width / 2.0);
                    let inside = Bounds::new(
                        area.origin + point(px(*padding as f32), px(*padding as f32)),
                        size(px(image_size.0 as f32), px(image_size.1 as f32)),
                    );
                    paint_frame(image, inside, Some(under), moving, rendered, window);
                    continue;
                }
                Paint::Layered(layers) => {
                    // As on the web, each layer stands in the middle, on the bottom edge.
                    for (image, (width, height)) in layers {
                        let layer = size(px(*width as f32), px(*height as f32));
                        let corner = point(
                            area.left() + (area.size.width - layer.width) / 2.0,
                            area.bottom() - layer.height,
                        );
                        let layer = Bounds::new(corner, layer);
                        paint_frame(image, layer, None, moving, rendered, window);
                    }
                    continue;
                }
                Paint::ReplyCurve {
                    thickness,
                    radius,
                    margin,
                } => {
                    let [thickness, radius, margin] =
                        [*thickness, *radius, *margin].map(|v| px(v as f32));
                    paint_reply_curve(area, thickness, radius, margin, window);
                    continue;
                }
                Paint::Text { .. } | Paint::Ellipsis | Paint::TextIcon { .. } => {}
            }
            if let Paint::TextIcon { line1, line2 } = &element.paint {
                let (font, font_size) = self.fonts.resolve(FontStyle::Tiny, container.scale());
                let ink = color(colors.system_text);
                paint_text_icon([line1, line2], area, font, px(font_size), ink, window, cx);
                continue;
            }
            let (text, style, text_color) = match (&element.paint, element.shape) {
                (Paint::Text { style, color }, _) => (
                    element.text.as_str(),
                    *style,
                    color.resolve(&colors).normalized(self.theme.is_light()),
                ),
                (Paint::Ellipsis, ElementShape::Text(style)) => {
                    ("...", style, Rgba::new(0x00, 0xD8, 0x0A, 0xFF))
                }
                _ => continue,
            };
            // `shape_line` takes a single line.
            let text = SharedString::from(text.replace('\n', " "));
            let (font, font_size) = self.fonts.resolve(style, container.scale());
            if self.paints && element.flags.contains(Flags::DGG_RAINBOW_USERNAME) {
                // It scrolls, so the view has to keep painting.
                self.moving.painted_text();
                let area = size(
                    px(element.rect.width as f32),
                    px(element.rect.height as f32),
                );
                let area = Bounds::new(at, area);
                rainbow::paint(&text, &font, px(font_size), area, window, cx);
                continue;
            }
            let line_height = px(element.rect.height as f32);
            // `enableOverlayShadow`: the same text below, in the shadow's colour
            if let Some(shadow) = self.overlay.and_then(|overlay| overlay.shadow) {
                let run = TextRun {
                    len: text.len(),
                    font: font.clone(),
                    color: color(shadow.color).into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line =
                    window
                        .text_system()
                        .shape_line(text.clone(), px(font_size), &[run], None);
                let at = at + point(px(shadow.x), px(shadow.y));
                if let Err(error) = line.paint(at, line_height, TextAlign::Left, None, window, cx) {
                    tracing::warn!(%error, "could not paint a shadow");
                }
            }
            let is_name = matches!(
                element.link.kind,
                LinkType::UserInfo | LinkType::UserWhisper
            ) && !matches!(
                element.paint,
                Paint::Text {
                    color: MessageColor::System,
                    ..
                }
            );
            if is_name {
                let area = size(
                    px(element.rect.width as f32),
                    px(element.rect.height as f32),
                );
                let name = Name {
                    text: &text,
                    font: &font,
                    font_size,
                    area: Bounds::new(at, area),
                    base: text_color,
                    colon: colors.regular_text,
                    scale: container.scale(),
                };
                if Self::paint_name(
                    self.online.as_deref(),
                    &mut self.moving,
                    &mut self.rendered,
                    (&element.link.value, kick, &name),
                    window,
                    cx,
                ) {
                    continue;
                }
            }
            let run = TextRun {
                len: text.len(),
                font,
                color: color(text_color).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window
                .text_system()
                .shape_line(text, px(font_size), &[run], None);
            if let Err(error) = line.paint(at, line_height, TextAlign::Left, None, window, cx) {
                tracing::warn!(%error, "could not paint text");
            }
        }

        // Deleted and timed-out messages are dimmed.
        if layout.message().flags.contains(MessageFlags::DISABLED) {
            let area = size(self.bounds.size.width, px(layout.height() as f32));
            let dim = color(self.theme.color("messages.disabled"));
            window.paint_quad(fill(Bounds::new(origin, area), dim));
        }
        // So are those from before the chat was opened.
        if self.look.fade_history
            && layout
                .message()
                .flags
                .contains(MessageFlags::RECENT_MESSAGE)
        {
            let area = size(self.bounds.size.width, px(layout.height() as f32));
            let dim = color(self.theme.color("messages.disabled"));
            window.paint_quad(fill(Bounds::new(origin, area), dim));
        }
        // A hidden message has no height and gets no line.
        if self.look.separators && layout.height() > 0 {
            let area = size(self.bounds.size.width, px(1.0));
            let line = color(self.theme.color("splits.messageSeperator"));
            window.paint_quad(fill(Bounds::new(origin, area), line));
        }
        if let Some(target) = &self.reply_target
            && Arc::ptr_eq(&target.message, layout.message())
        {
            let width = f32::from(self.bounds.size.width) - self.bar_room();
            let area = size(px(width), px(layout.height() as f32));
            let accent = color(self.theme.color("accent"));
            let border = px((2.0 * self.scale).max(1.0));
            let outline = gpui::outline(Bounds::new(origin, area), accent, Default::default());
            window.paint_quad(outline.border_widths(border));
        }
        let read = self
            .last_read
            .as_ref()
            .is_some_and(|read| Arc::ptr_eq(read, layout.message()));
        if self.look.last_line
            && read
            && layout.height() > 0
            && let Some(line) = self.look.line_color
        {
            let top = origin + point(px(0.0), px(layout.height() as f32 - 1.0));
            let width = f32::from(self.bounds.size.width);
            // Dotted: a pixel in every four. Solid: all of it at once.
            let (step, dot) = if self.look.dotted_line {
                (4.0, 1.0)
            } else {
                (width.max(1.0), width)
            };
            let mut x = 0.0;
            while x < width {
                let at = top + point(px(x), px(0.0));
                window.paint_quad(fill(Bounds::new(at, size(px(dot), px(1.0))), color(line)));
                x += step;
            }
        }
    }
}

impl<Img: 'static, Set: 'static> EventEmitter<ViewEvent> for ChannelView<Img, Set> {}

impl<Img: Clone + PaintImage + 'static, Set: ImageLinks + 'static> Render
    for ChannelView<Img, Set>
{
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self.focus.get_or_insert_with(|| cx.focus_handle()).clone();
        let view = cx.entity();
        let passive = self.passive;
        let chat = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                    view.update(cx, |this, cx| this.paint(bounds, window, cx));
                });
                if passive {
                    return;
                }
                // Window-wide, so that a drag keeps going outside the view.
                let moved = view.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        moved.update(cx, |this, cx| this.mouse_moved(event, window, cx));
                    }
                });
                // The view can have the pointer without being hovered for GPUI, as while a button is
                // down.
                let left = view.clone();
                window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        left.update(cx, |this, cx| this.pointer_left(cx));
                    }
                });
                // The view itself hears only of clicks in it.
                let pressed = view.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && !bounds.contains(&event.position) {
                        pressed.update(cx, |this, cx| this.close_menu(cx));
                    }
                });
                let released = view.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        released.update(cx, |this, cx| this.mouse_up(event, window, cx));
                    }
                });
            },
        )
        .size_full();
        div()
            .id("channel-view")
            .size_full()
            .when(self.over_link, |view| view.cursor_pointer())
            .when(!passive, |view| {
                view.track_focus(&focus)
                    .on_hover(cx.listener(Self::hover_changed))
                    .on_key_down(cx.listener(Self::key_down))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                    .on_mouse_down(MouseButton::Right, cx.listener(Self::right_mouse_down))
                    .on_scroll(cx.listener(Self::wheel))
            })
            .child(chat)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Action, Rights, is_web_url, moderate_items, revealed_position, scrolled, tip_layers,
        tooltip_lines,
    };

    #[test]
    fn a_banner_neither_reserves_nor_intercepts_a_scrollbar_strip() {
        let mut view = super::ChannelView::<chat_images::ImagePtr, chat_images::ImageSet>::new(
            1,
            crate::theme::Theme::default(),
            Box::new(crate::images::ImageSetSource),
        );
        view.bounds = gpui::Bounds::new(
            gpui::point(gpui::px(0.0), gpui::px(0.0)),
            gpui::size(gpui::px(200.0), gpui::px(100.0)),
        );
        // This can happen on the first frame, before the owner sizes the banner.
        view.scrolls = true;
        let edge = gpui::point(gpui::px(199.0), gpui::px(10.0));
        assert!(view.bar_room() > 0.0);
        assert!(view.over_scrollbar(edge));
        view.set_banner();
        assert_eq!(view.bar_room(), 0.0);
        assert!(!view.over_scrollbar(edge));
    }

    #[test]
    fn only_twitch_has_pins_in_the_menu_of_a_message() {
        let labels = |rights| {
            let items = moderate_items(rights, 1).into_iter();
            items
                .map(|(label, _)| label.to_string())
                .collect::<Vec<_>>()
        };
        assert!(labels(Rights::None).is_empty());
        assert_eq!(labels(Rights::Delete), ["Delete message"]);
        let all = ["Delete message", "Pin", "Unpin"];
        assert_eq!(labels(Rights::DeleteAndPin), all);

        let lines: Vec<_> = moderate_items(Rights::DeleteAndPin, 1)
            .into_iter()
            .flat_map(|(label, action)| match action {
                Action::Submenu(entries) => entries,
                action => vec![(label, action)],
            })
            .filter_map(|(label, action)| match action {
                Action::Moderate { line, .. } => Some(format!("{label}: {line}")),
                _ => None,
            })
            .collect();
        let expected = [
            "Delete message: /delete {msg.id}",
            "Until stream ends: /pin --id {msg.id} --duration until-end",
            "1 minute: /pin --id {msg.id} --duration 60",
            "10 minutes: /pin --id {msg.id} --duration 600",
            "30 minutes: /pin --id {msg.id} --duration 1800",
            "Unpin: /unpin {msg.id}",
        ];
        assert_eq!(lines, expected);
    }

    #[test]
    fn only_web_addresses_open() {
        assert!(is_web_url("https://www.destiny.gg"));
        assert!(is_web_url("HTTP://example.com"));
        assert!(!is_web_url("file:///etc/passwd"));
        assert!(!is_web_url("javascript:alert(1)"));
    }

    #[test]
    fn long_stacks_of_emotes_are_cut_in_the_tooltip() {
        assert_eq!(tip_layers(7), (7, false));
        assert_eq!(tip_layers(8), (6, true));
    }

    #[test]
    fn tooltip_markup_becomes_lines() {
        assert_eq!(tooltip_lines(":tada:<br/>Emoji"), [":tada:", "Emoji"]);
        assert_eq!(
            tooltip_lines("A&amp;lt;<br>By: &lt;x&gt;"),
            ["A&lt;", "By: <x>"]
        );
    }

    #[test]
    fn a_reply_target_scrolls_no_further_than_it_has_to() {
        let revealed = |position: f64, target: usize, visible: f64| {
            let rows = |row: usize| if row == 3 { 300.0 } else { 20.0 };
            revealed_position(position, target, visible, 100.0, rows)
        };
        // in sight, above, cut off above, cut off below, far below
        assert_eq!(revealed(10.0, 12, 100.0), None);
        assert_eq!(revealed(10.0, 8, 100.0), Some(8.0));
        assert_eq!(revealed(10.5, 10, 100.0), Some(10.0));
        assert_eq!(revealed(10.0, 14, 80.0), Some(11.0));
        assert_eq!(revealed(10.0, 20, 100.0), Some(20.0));
        // too tall for the view: from its top
        assert_eq!(revealed(2.0, 3, 100.0), Some(3.0));
        assert_eq!(revealed(3.0, 3, 100.0), None);
    }

    #[test]
    fn wheel_distance_crosses_messages_of_different_heights() {
        let height = |i: usize| [10.0, 40.0, 20.0][i];
        assert!((scrolled(0.5, 25.0, 3, height) - 1.5).abs() < 1e-9);
        assert!((scrolled(1.5, -25.0, 3, height) - 0.5).abs() < 1e-9);
        assert!(scrolled(0.5, -100.0, 3, height).abs() < 1e-9);
        assert!((scrolled(2.0, 100.0, 3, height) - 3.0).abs() < 1e-9);
    }
}
