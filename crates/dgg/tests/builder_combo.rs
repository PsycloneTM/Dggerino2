// SPDX-License-Identifier: MIT
//! `makeComboMessage`. The C++ has no tests of its own for it.

use chat_model::element::{ElementKind, TimeOfDay};
use chat_model::element_flags::MessageElementFlags;
use chat_model::message::Message;
use dgg::builder::combo::{DggComboLine, ImageFactory, LineImage, make_combo_message};
use dgg::site_images::SiteImages;

struct Images;

impl ImageFactory<LineImage> for Images {
    fn image(&self, image: &LineImage) -> LineImage {
        image.clone()
    }
}

#[allow(clippy::unwrap_used)]
fn build(count: i32, complete: bool, splat_grey: i32) -> Message<LineImage, ()> {
    let mut site = SiteImages::default();
    let page = url::Url::parse("https://www.destiny.gg/embed/chat").unwrap();
    site.learn(b"url(/assets/emote-splat.0123abcd.png)", &page);
    make_combo_message(
        &DggComboLine {
            emote_name: "PEPE".to_owned(),
            emote: None,
            count,
            complete,
            timestamp_ms: 0,
            id: "id".to_owned(),
            backlog: false,
            splat_grey,
        },
        TimeOfDay::default(),
        &site,
        &Images,
    )
}

fn splats(message: &Message<LineImage, ()>) -> Vec<f64> {
    message
        .elements
        .iter()
        .filter(|e| e.flags.contains(MessageElementFlags::DGG_COMBO_SPLAT))
        .filter_map(|e| match e.kind {
            ElementKind::Image { opacity, .. } => Some(opacity),
            _ => None,
        })
        .collect()
}

#[test]
fn a_running_combo_counts_hits() {
    let message = build(12, false, 0);
    assert_eq!(message.message_text, "PEPE x12");
    assert!(splats(&message).is_empty());
    let last = message.elements.last().unwrap();
    assert!(matches!(&last.kind, ElementKind::Text(t) if t.words == ["HITS"]));
}

#[test]
fn a_completed_big_combo_has_a_fading_splatter() {
    assert!(splats(&build(5, true, 0)).is_empty());
    assert_eq!(splats(&build(10, true, 0)), [1.0, 1.0]);
    assert_eq!(splats(&build(10, true, 75)), [1.0, 0.25]);
    assert_eq!(splats(&build(10, true, 100)), [1.0]);
}
