// SPDX-License-Identifier: MIT
//! Ports of `tests/src/{MessageLayout,MessageLayoutContainer}.cpp` with a fixed-width font.

use chat_layout::build::{BuildContext, add_to_container};
use chat_layout::message_layout::HideSettings;
use chat_layout::{
    ElementSettings, ImageSource, LayoutConfig, LayoutContext, LayoutParams, MessageLayout,
    MessageLayoutContainer, Paint, Point, TextDirection, TextMeasurer,
};
use chat_model::color::MessageColor;
use chat_model::common::CopyMode;
use chat_model::element::MessageElement;
use chat_model::element_flags::MessageElementFlags as Flags;
use chat_model::emote::Emote;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::message::{Message, MessagePlatform};
use std::sync::Arc;

type Element = MessageElement<(), ()>;
type Container = MessageLayoutContainer<Paint<()>>;

struct Fixed;

impl TextMeasurer for Fixed {
    fn height(&self, _style: FontStyle, _scale: f32) -> f64 {
        20.0
    }

    fn advance(&self, _style: FontStyle, _scale: f32, text: &str) -> f64 {
        text.chars().map(|_| 10.0).sum()
    }
}

struct Images;

impl ImageSource<(), ()> for Images {
    fn pick(&self, _set: &(), _scale: f32) -> Option<()> {
        Some(())
    }

    fn size(&self, _image: &()) -> (f64, f64) {
        (16.0, 16.0)
    }
}

const CONFIG: LayoutConfig = LayoutConfig {
    max_collapsed_lines: 0,
    remove_spaces_between_emotes: false,
};

fn container(width: f64, flags: MessageFlags) -> Container {
    MessageLayoutContainer::new(
        LayoutParams {
            width,
            scale: 1.0,
            image_scale: 1.0,
            flags,
            config: CONFIG,
        },
        &Fixed,
    )
}

fn add(container: &mut Container, element: &Element, flags: Flags) {
    let settings = ElementSettings::default();
    let ctx = BuildContext {
        flags,
        fixed_emote_height: None,
        message_platform: MessagePlatform::AnyOrTwitch,
        selected_platform: None,
        settings: &settings,
        measurer: &Fixed,
        images: &Images,
    };
    add_to_container(element, 0, container, &ctx);
}

fn text(word: &str, flags: Flags) -> Element {
    MessageElement::text(word, flags, MessageColor::Text, FontStyle::ChatMedium)
}

#[test]
fn text_element_basic_case() {
    let mut message = Message::<(), ()>::new();
    message.elements.push(text("abc", Flags::TEXT));
    let mut layout = MessageLayout::new(Arc::new(message));
    let settings = ElementSettings::default();
    layout.layout(&LayoutContext {
        flags: Flags::TEXT,
        width: 300,
        scale: 1.0,
        image_scale: 1.0,
        generation: 0,
        selected_platform: None,
        fixed_emote_height: None,
        config: CONFIG,
        settings: &settings,
        hide: HideSettings::default(),
        measurer: &Fixed,
        images: &Images,
    });

    let point = Point {
        x: 15.0,
        y: f64::from(layout.height() / 2),
    };
    let hovered = layout.container().and_then(|c| c.element_index_at(point));
    assert_eq!(hovered, Some(0));
    assert_eq!(layout.word_bounds(0, point, &Fixed), (0, 3));
}

#[test]
fn ascii_art_layout_limits_the_message_width() {
    assert!(container(1000.0, MessageFlags::empty()).remaining_width() > 300.0);

    let mut c = container(1000.0, MessageFlags::ASCII_ART);
    assert_eq!(c.remaining_width(), 300.0);
    add(
        &mut c,
        &text(&"\u{28FF}".repeat(100), Flags::TEXT),
        Flags::TEXT,
    );
    c.end_layout(|| Paint::Ellipsis);
    assert!(c.elements().iter().all(|e| e.rect.width <= 300.0));
}

#[test]
fn inline_gif_copy_text() {
    let mut c = container(1000.0, MessageFlags::empty());
    let gif = Element::scaling_image((), Flags::TWITCH_GIF, "[Peppah Dog By Forsen]".to_owned());
    add(&mut c, &gif.clone(), Flags::TWITCH_GIF);
    c.end_layout(|| Paint::Ellipsis);

    let mut copy = String::new();
    c.add_selection_text(&mut copy, 0, 100, CopyMode::OnlyTextAndEmotes);
    assert_eq!(copy.trim(), "[Peppah Dog By Forsen]");
}

fn elements(input: &str) -> Vec<Element> {
    let mut seen_username = false;
    input
        .split(' ')
        .map(|word| {
            if word.starts_with('@') {
                if seen_username {
                    return MessageElement::mention(
                        word,
                        word,
                        MessageColor::Text,
                        MessageColor::Text,
                        Flags::TEXT | Flags::MENTION,
                        FontStyle::ChatMedium,
                    );
                }
                seen_username = true;
                return MessageElement::text(
                    word,
                    Flags::USERNAME,
                    MessageColor::Text,
                    FontStyle::ChatMediumBold,
                );
            }
            if word.starts_with('!') {
                return MessageElement::emote(
                    Arc::new(Emote::new(word, ())),
                    Flags::EMOTE,
                    MessageColor::Text,
                );
            }
            text(word, Flags::TEXT)
        })
        .collect()
}

#[test]
fn message_layout_container_rtl_reordering() {
    use TextDirection::{Ltr, Neutral, Rtl};

    let cases = [
        (
            "@aliens foo bar baz @foo qox !emote1 !emote2",
            "@aliens foo bar baz @foo qox !emote1 !emote2",
            Ltr,
        ),
        (
            "@aliens ! foo bar baz @foo qox !emote1 !emote2",
            "@aliens ! foo bar baz @foo qox !emote1 !emote2",
            Ltr,
        ),
        ("@aliens .", "@aliens .", Neutral),
        (
            "@aliens و غير دارت إعادة, بل كما وقام قُدُماً. قام تم الجوي بوابة, خلاف أراض هو بلا. عن وحتّى ميناء غير",
            "@aliens غير ميناء وحتّى عن بلا. هو أراض خلاف بوابة, الجوي تم قام قُدُماً. وقام كما بل إعادة, دارت غير و",
            Rtl,
        ),
        (
            "@aliens و غير دارت إعادة, بل ض هو my LTR 123 بلا. عن 123 456 وحتّى ميناء غير",
            "@aliens غير ميناء وحتّى 456 123 عن بلا. my LTR 123 هو ض بل إعادة, دارت غير و",
            Rtl,
        ),
        (
            "@aliens ور دارت إ @user baz bar عاد هو my LTR 123 بلا. عن 123 456 وحتّ غير",
            "@aliens غير وحتّ 456 123 عن بلا. my LTR 123 هو عاد baz bar @user إ دارت ور",
            Rtl,
        ),
        (
            "@aliens ور !emote1 !emote2 !emote3 دارت إ @user baz bar عاد هو my LTR 123 بلا. عن 123 456 وحتّ غير",
            "@aliens غير وحتّ 456 123 عن بلا. my LTR 123 هو عاد baz bar @user إ دارت !emote3 !emote2 !emote1 ور",
            Rtl,
        ),
        (
            "@aliens ور !emote1 !emote2 LTR text !emote3 !emote4 غير",
            "@aliens غير LTR text !emote3 !emote4 !emote2 !emote1 ور",
            Rtl,
        ),
        (
            "@aliens !!! ور !emote1 !emote2 LTR text !emote3 !emote4 غير",
            "@aliens غير LTR text !emote3 !emote4 !emote2 !emote1 ور !!!",
            Rtl,
        ),
        (
            "@aliens LTR و غير دا ميناء غير",
            "@aliens LTR غير ميناء دا غير و",
            Ltr,
        ),
        (
            "@aliens LTR و غير د ض هو my LTR 123 بلا. عن 123 456 وحتّى مير",
            "@aliens LTR هو ض د غير و my LTR 123 مير وحتّى 456 123 عن بلا.",
            Ltr,
        ),
        (
            "@aliens LTR ور دارت إ @user baz bar عاد هو my LTR 123 بلا. عن 123 456 وحتّ غير",
            "@aliens LTR @user إ دارت ور baz bar هو عاد my LTR 123 غير وحتّ 456 123 عن بلا.",
            Ltr,
        ),
        (
            "@aliens LTR ور !emote1 !emote2 !emote3 دارت إ @user baz bar عاد هو my LTR 123 بلا. عن 123 456 وحتّ غير",
            "@aliens LTR @user إ دارت !emote3 !emote2 !emote1 ور baz bar هو عاد my LTR 123 غير وحتّ 456 123 عن بلا.",
            Ltr,
        ),
        (
            "@aliens LTR غير وحتّ !emote1 !emote2 LTR text !emote3 !emote4 عاد هو",
            "@aliens LTR !emote2 !emote1 وحتّ غير LTR text !emote3 !emote4 هو عاد",
            Ltr,
        ),
    ];

    for (input, expected, direction) in cases {
        let mut c = container(10_000.0, MessageFlags::COLLAPSED);
        let flags = Flags::TEXT | Flags::USERNAME | Flags::EMOTE;
        for element in elements(input) {
            add(&mut c, &element, flags);
        }
        c.end_layout(|| Paint::Ellipsis);

        assert!(c.elements().iter().all(|e| e.line == 0), "linebreak");
        assert!(c.elements().windows(2).all(|w| w[0].rect.x < w[1].rect.x));
        let words: Vec<String> = c
            .elements()
            .iter()
            .map(|e| {
                if !e.text.is_empty() {
                    return e.text.clone();
                }
                let mut copy = String::new();
                e.add_copy_text(&mut copy, 0, usize::MAX);
                copy.trim_end().to_owned()
            })
            .collect();
        assert_eq!(words.join(" "), expected, "{input}");
        assert_eq!(c.text_direction(), direction, "{input}");
    }
}

#[test]
fn message_layout_container_exhaustive_flags() {
    let mut c = container(1000.0, MessageFlags::empty());
    let mut image = Element::image((), Flags::TEXT);
    let mut header = Element::image((), Flags::TEXT | Flags::REPLIED_MESSAGE);

    add(&mut c, &image, Flags::empty());
    assert_eq!(c.elements().len(), 0);
    add(&mut c, &image, Flags::TEXT);
    assert_eq!(c.elements().len(), 1);
    add(&mut c, &header, Flags::TEXT);
    assert_eq!(c.elements().len(), 2);

    image.exhaustive_flags = true;
    header.exhaustive_flags = true;
    add(&mut c, &image, Flags::TEXT);
    assert_eq!(c.elements().len(), 3);
    add(&mut c, &header, Flags::TEXT);
    assert_eq!(c.elements().len(), 3);
}
