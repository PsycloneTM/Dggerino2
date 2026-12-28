// SPDX-License-Identifier: MIT
//! Channel point rewards. Ported from `src/providers/twitch/ChannelPointReward.cpp`; the type is
//! in `chat-model`, since messages store it.

use chat_model::message::{ChannelPointReward, RewardUser};
use serde_json::Value;
use twitch_irc::Tags;

use crate::images::{ImageUrl, image_urls};

const IMAGE_SIZE: u32 = 28;
/// `twitchChannelPointRewardUrl`
const DEFAULT_IMAGES: [&str; 3] = [
    "https://static-cdn.jtvnw.net/custom-reward-images/default-1.png",
    "https://static-cdn.jtvnw.net/custom-reward-images/default-2.png",
    "https://static-cdn.jtvnw.net/custom-reward-images/default-4.png",
];

/// The reward that a chat line redeems, if any. Power-ups bought with bits count as rewards.
pub fn reward_id(tags: &Tags) -> Option<&str> {
    let id = match tags.get("custom-reward-id") {
        Some(id) => id,
        None => tags
            .get("msg-id")
            .filter(|id| matches!(*id, "animated-message" | "gigantified-emote-message"))?,
    };
    Some(id).filter(|id| !id.is_empty())
}

/// Reads a redemption that Twitch reported. `make_images` makes an image set.
pub fn parse_redemption<Set>(
    redemption: &Value,
    make_images: &dyn Fn([ImageUrl; 3]) -> Set,
) -> ChannelPointReward<Set> {
    let reward = &redemption["reward"];
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let number = |key: &str| {
        let value = reward[key].as_i64().unwrap_or_default();
        i32::try_from(value).unwrap_or_default()
    };

    let mut id = text(&reward["id"]);
    let mut title = text(&reward["title"]);
    let mut is_user_input_required = reward["is_user_input_required"] == true;
    let (mut emote_id, mut emote_name) = (String::new(), String::new());
    match reward["reward_type"].as_str() {
        Some("SEND_ANIMATED_MESSAGE") => {
            "animated-message".clone_into(&mut id);
            "Message Effects".clone_into(&mut title);
            is_user_input_required = true;
        }
        Some("SEND_GIGANTIFIED_EMOTE") => {
            "gigantified-emote-message".clone_into(&mut id);
            "Gigantify an Emote".clone_into(&mut title);
            is_user_input_required = true;
        }
        Some(kind @ "CELEBRATION") => {
            kind.clone_into(&mut id);
            "On-Screen Celebration".clone_into(&mut title);
            let metadata = &redemption["redemption_metadata"]["celebration_emote_metadata"];
            emote_id = text(&metadata["emote"]["id"]);
            emote_name = text(&metadata["emote"]["token"]);
        }
        _ => {}
    }

    // Twitch always sends 0 for `bits_cost`, so the default is needed too.
    let cost = ["cost", "bits_cost", "default_bits_cost"]
        .into_iter()
        .map(number)
        .find(|cost| *cost != 0)
        .unwrap_or_default();
    // With user input, a chat line follows that tells who the user is.
    let user = if is_user_input_required {
        RewardUser::default()
    } else {
        let user = &redemption["user"];
        RewardUser {
            id: text(&user["id"]),
            login: text(&user["login"]),
            display_name: text(&user["display_name"]),
        }
    };

    let is_bits = reward["pricing_type"] == "BITS";
    let image = match &reward["image"] {
        Value::Null if is_bits => &reward["default_image"],
        image => image,
    };
    let urls = if image.is_object() {
        ["url_1x", "url_2x", "url_4x"].map(|key| image[key].as_str().unwrap_or_default())
    } else {
        DEFAULT_IMAGES
    };

    ChannelPointReward {
        id,
        channel_id: text(&reward["channel_id"]),
        title,
        cost,
        image: make_images(image_urls(urls, IMAGE_SIZE)),
        is_user_input_required,
        is_bits,
        emote_id,
        emote_name,
        user,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn parse(redemption: &Value) -> ChannelPointReward<Vec<String>> {
        parse_redemption(redemption, &|images| images.map(|image| image.url).into())
    }

    #[test]
    fn a_reward_without_input_keeps_its_user() {
        let reward = parse(&json!({
            "user": { "id": "1", "login": "a", "display_name": "A" },
            "reward": { "id": "x", "channel_id": "2", "title": "t", "cost": 5, "image": null },
        }));
        assert_eq!((reward.id.as_str(), reward.cost), ("x", 5));
        assert_eq!(reward.user.display_name, "A");
        assert_eq!(reward.image, DEFAULT_IMAGES);
    }

    #[test]
    fn a_power_up_costs_bits() {
        let image = json!({ "url_1x": "1", "url_2x": "2", "url_4x": "4" });
        let reward = parse(&json!({
            "user": { "login": "a" },
            "reward": {
                "reward_type": "SEND_GIGANTIFIED_EMOTE", "pricing_type": "BITS", "cost": 0,
                "bits_cost": 0, "default_bits_cost": 40, "default_image": image,
            },
        }));
        assert_eq!(reward.id, "gigantified-emote-message");
        assert_eq!(reward.title, "Gigantify an Emote");
        assert_eq!(reward.cost, 40);
        assert!(reward.is_bits && reward.is_user_input_required);
        assert_eq!(reward.user, RewardUser::default());
        assert_eq!(reward.image, ["1", "2", "4"]);
    }
}
