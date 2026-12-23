// SPDX-License-Identifier: MIT
//! Ports `tests/src/HighlightSounds.cpp` and `NotificationController.DeduplicatesLiveStreams`.

use chat_rules::notifications::{
    Effect, LivePayload, NotificationController, NotificationSettings,
};
use chat_rules::sounds::resolve_default_sound;

#[test]
fn resolves_the_default_sound() {
    let sound = resolve_default_sound("001-ping2").unwrap();
    assert_eq!(sound.display_name, "Chatterino default");
    assert_eq!(sound.resource_path, "qrc:/sounds/ping2.wav");
}

#[test]
fn deduplicates_live_streams() {
    let mut controller = NotificationController::default();
    let mut live = |channel: &str, stream: &str| {
        controller.notify_live(
            &LivePayload {
                channel_id: channel.to_owned(),
                stream_id: stream.to_owned(),
                channel_name: channel.to_owned(),
                display_name: channel.to_owned(),
                title: stream.to_owned(),
                is_initial_update: false,
            },
            NotificationSettings::default(),
        )
    };
    assert_eq!(live("forsen", "stream-1").len(), 1);
    assert!(live("forsen", "stream-1").is_empty());
    let next = live("forsen", "stream-2");
    assert!(matches!(
        next.as_slice(),
        [Effect::MarkOffline { .. }, Effect::LiveMessage { .. }]
    ));
    assert_eq!(live("pajlada", "stream-1").len(), 1);
    assert!(live("forsen", "stream-2").is_empty());
    assert_eq!(live("forsen", "stream-3").len(), 2);
}
