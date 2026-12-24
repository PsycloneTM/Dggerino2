// SPDX-License-Identifier: MIT
//! `tests/src/ModerationAction.cpp`. The C++ also compares the button images, which this crate
//! doesn't load: a custom icon is checked by its address.

use chat_rules::moderation::{ModerationAction, ModerationActionType as Type};

#[test]
fn moderation_action_parse() {
    const ICON: &str = "file:///this-is-the-path-to-the-icon.png";
    let cases = [
        ("/ban forsen", None, "", "", Type::Ban),
        ("/delete {message.id}", None, "", "", Type::Delete),
        ("/timeout {user.name} 1d", None, "1", "d", Type::Timeout),
        (".timeout {user.name} 300", None, "5", "m", Type::Timeout),
        ("forsen", None, "fo", "rs", Type::Custom),
        ("forsen", Some(ICON), "fo", "rs", Type::Custom),
    ];
    for (pattern, icon, line1, line2, kind) in cases {
        let action = ModerationAction::new(pattern, icon.map(str::to_owned));
        assert_eq!(action.pattern(), pattern);
        assert_eq!(
            (action.line1(), action.line2()),
            (line1, line2),
            "{pattern}"
        );
        assert_eq!(action.action_type(), kind, "{pattern}");
        assert_eq!(action.icon_url().map(|url| url.as_str()), icon);
    }
}
