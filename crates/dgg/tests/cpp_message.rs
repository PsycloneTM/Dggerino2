// SPDX-License-Identifier: MIT
//! Case-for-case port of `tests/src/DggMessage.cpp`.

// helpers outside #[test] functions are test code too
#![allow(clippy::unwrap_used, clippy::expect_used)]

use dgg::SiteImages;
use dgg::combo::combo_grey_percent;
use dgg::links::{
    convert_to_hash_link, hash_link_preview_url, hash_link_url, markdown_link, platform_name,
    platform_url, streamlink_url,
};
use dgg::message::{
    DggChatMessage, DggSiteEventKind, VESTABOARD_MAX_COLUMNS, VESTABOARD_MAX_ROWS, apply_chat_text,
    error_text, message_hash, moderation_text, parse_chat_message, parse_death, parse_pin,
    parse_poll_start, parse_poll_stop, parse_poll_vote, parse_site_event, parse_vestaboard,
    sub_only_text,
};
use dgg::site::{bigscreen_url, logs_url, profile_url, user_info_url};
use dgg::user::{DggUser, parse_user_info};
use serde_json::{Value, json};
use url::Url;

const NOW: i64 = 1000;

fn obj(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn url(text: &str) -> Url {
    Url::parse(text).unwrap()
}

fn chat(text: &str) -> DggChatMessage {
    parse_chat_message(&obj(text), NOW).unwrap()
}

#[test]
fn hash_matches_chat_gui_recipe() {
    assert_eq!(
        message_hash(1_794_165_468_400, 167_779, "OOOO"),
        "12b94495cda14e88bc2760a8caa82b45"
    );
    // an unknown user id counts as empty
    assert_eq!(
        message_hash(1_794_165_468_400, 0, "hello"),
        "8e390221629e2a9cec1f1c502244a3bd"
    );
}

#[test]
fn parses_captured_msg() {
    let msg = chat(
        r#"{"id":167779,"nick":"frozenuser14","roles":[],"features":["flair1","subscriber"],"createdDate":"2022-10-02T22:11:55Z","watching":{"platform":"angelthump","id":"kiloss"},"subscription":{"tier":2,"source":"destiny.gg"},"patreonMember":false,"photo":"alien","timestamp":1794165468400,"data":"OOOO"}"#,
    );
    assert_eq!(msg.user.id, 167_779);
    assert_eq!(msg.user.nick, "frozenuser14");
    assert_eq!(msg.user.sub_tier, 2);
    assert!(msg.user.is_subscriber());
    assert!(!msg.user.is_privileged());
    assert_eq!(msg.user.features, ["flair1", "subscriber"]);
    assert_eq!(msg.timestamp_ms, 1_794_165_468_400);
    assert_eq!(msg.text, "OOOO");
    assert_eq!(msg.hash, "12b94495cda14e88bc2760a8caa82b45");
    assert!(!msg.is_action);
    assert!(!msg.greentext);
}

#[test]
fn null_subscription_is_tier_zero() {
    let msg = chat(
        r#"{"id":5,"nick":"a","roles":[],"features":[],"subscription":null,"timestamp":1,"data":"x"}"#,
    );
    assert_eq!(msg.user.sub_tier, 0);
    assert!(!msg.user.is_subscriber());
}

#[test]
fn rejects_missing_nick_or_text() {
    for text in [
        r#"{"id":5,"data":"x"}"#,
        r#"{"id":5,"nick":"a"}"#,
        r#"{"id":5,"nick":"a","data":""}"#,
    ] {
        assert!(parse_chat_message(&obj(text), NOW).is_none(), "{text}");
    }
}

#[test]
fn missing_timestamp_uses_now() {
    let msg = parse_chat_message(&json!({"id": 5, "nick": "a", "data": "x"}), 4242).unwrap();
    assert_eq!(msg.timestamp_ms, 4242);
}

#[test]
fn slash_me_is_an_action_in_any_case() {
    let lower = chat(r#"{"id":5,"nick":"a","timestamp":1,"data":"/me waves"}"#);
    assert!(lower.is_action);
    assert_eq!(lower.text, "waves");
    assert_eq!(lower.raw_text, "/me waves");

    let upper = chat(r#"{"id":5,"nick":"a","timestamp":1,"data":"/ME waves"}"#);
    assert!(upper.is_action);
    assert_eq!(upper.text, "waves");

    // needs the space, like chat-gui
    let not_action = chat(r#"{"id":5,"nick":"a","timestamp":1,"data":"/mex"}"#);
    assert!(!not_action.is_action);
    assert_eq!(not_action.text, "/mex");
}

#[test]
fn greentext_needs_subscriber_or_privileged_role() {
    let line = |roles: &[&str], tier: i32, data: &str| {
        let msg = json!({
            "id": 5, "nick": "a", "roles": roles, "subscription": {"tier": tier},
            "timestamp": 1, "data": data,
        });
        parse_chat_message(&msg, NOW).unwrap()
    };

    assert!(!line(&[], 0, ">be me").greentext);
    assert!(line(&[], 1, ">be me").greentext);
    for role in ["MODERATOR", "PROTECTED", "ADMIN"] {
        let msg = line(&[role], 0, ">be me");
        assert!(msg.user.is_privileged(), "{role}");
        assert!(msg.greentext, "{role}");
    }
    // roles that aren't privileged don't count (BOT, HOST, POLLS)
    assert!(!line(&["BOT"], 0, ">be me").greentext);
    // `>` has to be the first character
    assert!(!line(&[], 1, "hi >be me").greentext);
}

#[test]
fn greentext_after_slash_me() {
    let msg = chat(r#"{"id":5,"nick":"a","roles":["ADMIN"],"timestamp":1,"data":"/me >be me"}"#);
    assert!(msg.is_action);
    assert!(msg.greentext);
}

#[test]
fn apply_chat_text_reads_me_and_greentext() {
    // the mentions API has no flags of its own: the same rules as for `MSG`
    let mut msg = DggChatMessage::default();
    msg.user.sub_tier = 1;
    msg.raw_text = "/ME >be me".to_owned();
    apply_chat_text(&mut msg);
    assert!(msg.is_action);
    assert_eq!(msg.text, ">be me");
    assert!(msg.greentext);

    let mut plain = DggChatMessage {
        raw_text: ">be me".to_owned(),
        ..DggChatMessage::default()
    };
    apply_chat_text(&mut plain);
    assert!(!plain.is_action);
    assert_eq!(plain.text, ">be me");
    assert!(!plain.greentext);
}

#[test]
fn moderation_texts() {
    let text = |event: &str, payload: &str| moderation_text(event, &obj(payload)).unwrap();

    assert_eq!(
        text(
            "MUTE",
            r#"{"id":9,"nick":"modguy","roles":["MODERATOR"],"features":[],"timestamp":1,"data":"spammer","duration":600}"#
        ),
        "spammer muted by modguy for 10m."
    );
    assert_eq!(
        text(
            "MUTE",
            r#"{"id":9,"nick":"modguy","timestamp":1,"data":"spammer"}"#
        ),
        "spammer muted by modguy."
    );

    let ban = r#"{"id":9,"nick":"modguy","timestamp":1,"data":"troll"}"#;
    assert_eq!(text("BAN", ban), "troll banned by modguy.");
    assert_eq!(text("UNBAN", ban), "troll unbanned by modguy.");
    assert_eq!(text("UNMUTE", ban), "troll unmuted by modguy.");

    // the website lifting a mute is sent as user -1 and has no moderator
    assert_eq!(
        text(
            "UNMUTE",
            r#"{"id":-1,"nick":"System","timestamp":1,"data":"subscriber"}"#
        ),
        "subscriber has been unmuted."
    );
}

#[test]
fn moderation_text_ignores_other_events_and_empty_targets() {
    assert!(moderation_text("MSG", &json!({"nick": "a", "data": "b"})).is_none());
    assert!(moderation_text("BAN", &json!({"nick": "a"})).is_none());
    assert!(moderation_text("BAN", &json!({"nick": "a", "data": ""})).is_none());
}

#[test]
fn parses_captured_death() {
    // the dead user is `nick`, `data` is the cause
    let death = parse_death(
        &obj(
            r#"{"id":134457,"nick":"Cyclone","roles":[],"features":["flair1","subscriber"],"subscription":{"tier":2,"source":"destiny.gg"},"timestamp":1794438748002,"duration":600,"data":"  believed his LIES  "}"#,
        ),
        NOW,
    )
    .unwrap();
    assert_eq!(death.user.nick, "Cyclone");
    assert_eq!(death.user.id, 134_457);
    assert_eq!(death.user.sub_tier, 2);
    assert_eq!(death.cause, "believed his LIES");
    assert_eq!(death.duration_seconds, 600);
    assert_eq!(death.timestamp_ms, 1_794_438_748_002);
}

#[test]
fn death_without_cause_duration_or_timestamp() {
    let death = parse_death(&json!({"nick": "Cyclone"}), NOW).unwrap();
    assert!(death.cause.is_empty());
    assert_eq!(death.duration_seconds, 0);
    assert_eq!(death.timestamp_ms, NOW);
}

#[test]
fn death_needs_a_nick() {
    assert!(parse_death(&json!({"data": "x", "duration": 60}), NOW).is_none());
    assert!(parse_death(&json!({"nick": "", "data": "x"}), NOW).is_none());
}

#[test]
fn sub_only_texts() {
    let text = |payload: &str| sub_only_text(&obj(payload));
    assert_eq!(
        text(r#"{"data":"on","tier":1,"nick":"modguy","timestamp":1}"#),
        "Subscriber only mode enabled by modguy."
    );
    assert_eq!(
        text(r#"{"data":"on","tier":3,"nick":"modguy","timestamp":1}"#),
        "Subscriber only mode (Tier 3+) enabled by modguy."
    );
    assert_eq!(
        text(r#"{"data":"off","timestamp":1}"#),
        "Subscriber only mode disabled."
    );
    // no tier means tier 1
    assert_eq!(
        text(r#"{"data":"on","nick":"m"}"#),
        "Subscriber only mode enabled by m."
    );
}

#[test]
fn error_texts() {
    let text = |payload: &str| error_text(&obj(payload));
    assert!(text(r#"{"description":"banned"}"#).starts_with("You have been banned!"));
    assert_eq!(
        text(r#"{"description":"toomanyconnections"}"#),
        "Only 5 concurrent connections allowed"
    );
    assert_eq!(
        text(r#"{"description":"submode","tier":2}"#),
        "The channel is currently in subscriber only mode (Tier 2+)"
    );
    assert_eq!(
        text(r#"{"description":"bannedphrase","filtered":"x"}"#),
        "Your message was blocked because it contained this banned phrase: \"x\"."
    );
    assert!(text(r#"{"description":"muted","muteTimeLeft":90}"#).contains("1m 30s"));
    // unknown codes are shown as they are
    assert_eq!(text(r#"{"description":"somethingnew"}"#), "somethingnew");
    assert_eq!(text("{}"), "Unknown error.");
}

#[test]
fn reads_photo_created_date_and_watching() {
    let user = DggUser::from_json(&obj(
        r#"{"id":210984,"nick":"Kaimee","roles":[],"features":[],"createdDate":"2024-11-20T00:59:06Z","watching":{"platform":"kick","id":"drt0"},"subscription":null,"patreonMember":false,"photo":"buddy","timestamp":1794684753397,"data":"drt0 NOPERS"}"#,
    ));
    assert_eq!(user.photo, "buddy");
    assert_eq!(user.created, Some(1_732_064_346));
    assert_eq!(user.watching_platform, "kick");
    assert_eq!(user.watching_id, "drt0");
    assert!(SiteImages::default().photo_url("").is_none());
}

#[test]
fn nothing_about_photos_is_built_in() {
    let images = SiteImages::default();
    assert!(images.photo_url("neverlearned").is_none());
    // a full URL is the picture itself
    assert_eq!(
        images.photo_url("https://example.org/a.png"),
        Some(url("https://example.org/a.png"))
    );
}

#[test]
fn learns_images_with_paths_from_a_page() {
    let page = br#"<link href="/static/css/app.css">
        <img src="https://cdn.example.org/img/profile-photo-aaa.0123456789abcdef.png">
        <img src="/img/icons.fedcba9876543210.png">"#;
    let mut images = SiteImages::default();
    assert_eq!(
        images.learn(page, &url("https://www.example.org/embed/chat")),
        2
    );
    assert_eq!(
        images.photo_url("aaa"),
        Some(url(
            "https://cdn.example.org/img/profile-photo-aaa.0123456789abcdef.png"
        ))
    );
    assert_eq!(
        images.get("icons"),
        Some(&url(
            "https://www.example.org/img/icons.fedcba9876543210.png"
        ))
    );
}

#[test]
fn relative_urls_in_stylesheets_keep_their_directory() {
    let css = br".msg-death .user::before {
        background-image: url(img/icons.b81b90059d7691309000.png);
        background-position: -32px 0px;
    }";
    let mut images = SiteImages::default();
    let sheet = url("https://cdn.destiny.gg/style.0123456789ab.css");
    assert_eq!(images.learn(css, &sheet), 1);
    assert_eq!(
        images.get("icons"),
        Some(&url(
            "https://cdn.destiny.gg/img/icons.b81b90059d7691309000.png"
        ))
    );
}

#[test]
fn bare_file_names_take_the_path_of_another_image() {
    let page = br#"{"bbb":"profile-photo-bbb.aaaabbbbccccdddd.png"}
        <img src="https://cdn.example.org/img/profile-photo-ccc.1111222233334444.png">"#;
    let mut images = SiteImages::default();
    assert_eq!(
        images.learn(page, &url("https://www.example.org/embed/chat")),
        2
    );
    assert_eq!(
        images.photo_url("bbb"),
        Some(url(
            "https://cdn.example.org/img/profile-photo-bbb.aaaabbbbccccdddd.png"
        ))
    );
}

#[test]
fn rehashed_images_replace_old_ones() {
    let page = url("https://www.example.org/embed/chat");
    let mut images = SiteImages::default();
    images.learn(br#"<img src="/i/profile-photo-ddd.00000000.png">"#, &page);
    images.learn(br#"<img src="/i/profile-photo-ddd.11111111.png">"#, &page);
    assert_eq!(
        images.photo_url("ddd"),
        Some(url(
            "https://www.example.org/i/profile-photo-ddd.11111111.png"
        ))
    );
    assert_eq!(images.learn(b"nothing here", &page), 0);
}

#[test]
fn site_urls_come_from_one_place() {
    // `Url` keeps the path percent-encoded
    assert_eq!(profile_url("A B").path(), "/u/A%20B");
    assert_eq!(
        user_info_url("Just4Universe_").query(),
        Some("username=Just4Universe_")
    );
    assert_eq!(
        bigscreen_url("kick", "yunidev").fragment(),
        Some("kick/yunidev")
    );
    assert_eq!(logs_url("MiXeD").query(), Some("username=mixed"));
}

#[test]
fn markdown_link_cannot_add_a_link_of_its_own() {
    // an id that tries to end the link text and open another link
    let hostile = "x](https://evil.example)[y";
    let link = markdown_link(
        &format!("{hostile} on kick"),
        &bigscreen_url("kick", hostile),
    );
    // every bracket and parenthesis of the text is escaped
    assert!(
        link.starts_with(r"[x\]\(https\:\/\/evil\.example\)\[y on kick]("),
        "{link}"
    );
    // the address holds nothing that could close the link
    let target = &link[link.find("](").unwrap() + 1..];
    assert_eq!(target.matches('(').count(), 1);
    assert_eq!(target.matches(')').count(), 1);
    assert!(target.ends_with(')'));

    // an ordinary stream gets an ordinary link
    assert_eq!(
        markdown_link("a", &url("https://x.y/z")),
        "[a](https://x.y/z)"
    );
}

#[test]
fn parses_user_info() {
    let profile = parse_user_info(&obj(
        r#"{"success":true,"message":null,"data":{"id":187353,"nick":"Just4Universe_","roles":[],"features":["flair127","subscriber"],"createdDate":"2023-06-16T17:37:46+00:00","photo":"buddy","bio":null,"gender":"male","age":"25-34","watching":{"platform":"kick","id":"yunidev"}}}"#,
    ))
    .unwrap();
    assert_eq!(profile.user.id, 187_353);
    assert_eq!(profile.user.nick, "Just4Universe_");
    assert_eq!(profile.user.photo, "buddy");
    assert_eq!(profile.user.watching_platform, "kick");
    assert_eq!(profile.user.watching_id, "yunidev");
    assert!(profile.user.features.iter().any(|f| f == "subscriber"));
    assert_eq!(profile.age, "25-34");
    assert_eq!(profile.gender, "male");
    assert!(profile.bio.is_empty());
}

#[test]
fn user_info_refusals_are_not_profiles() {
    for text in [
        r#"{"success":false,"message":"nope","data":null}"#,
        r#"{"success":true,"data":{}}"#,
        "{}",
    ] {
        assert!(parse_user_info(&obj(text)).is_none(), "{text}");
    }
}

#[test]
fn learns_images_from_escaped_json() {
    let json = br#"{"profilePhotos":{"buddy":"https:\/\/cdn.example.org\/img\/profile-photo-buddy.0123456789abcdef.png"}}"#;
    let mut images = SiteImages::default();
    assert_eq!(
        images.learn(json, &url("https://www.example.org/embed/chat")),
        1
    );
    assert_eq!(
        images.photo_url("buddy"),
        Some(url(
            "https://cdn.example.org/img/profile-photo-buddy.0123456789abcdef.png"
        ))
    );
}

#[test]
fn combo_splatter_stays_red_then_fades_to_grey() {
    // `emote-greyout`, 3500 ms: colour for 75 %, then linear to grey
    assert_eq!(combo_grey_percent(0), 0);
    assert_eq!(combo_grey_percent(2625), 0);
    assert_eq!(combo_grey_percent(3062), 49);
    assert_eq!(combo_grey_percent(3500), 100);
    assert_eq!(combo_grey_percent(60_000), 100);
}

#[test]
fn parses_a_subscription() {
    let event = parse_site_event(
        "SUBSCRIPTION",
        &obj(
            r#"{"user":{"id":7,"nick":"Subber","features":["flair3"]},"tier":3,"tierLabel":"Tier 3","amount":1000,"streak":4,"data":"hello PepoG","timestamp":5000,"uuid":"u1"}"#,
        ),
        NOW,
    )
    .unwrap();
    assert_eq!(event.kind, DggSiteEventKind::Subscription);
    assert_eq!(event.user.nick, "Subber");
    assert_eq!(event.tier, 3);
    assert_eq!(event.tier_label, "Tier 3");
    assert_eq!(event.streak, 4);
    assert_eq!(event.text, "hello PepoG");
    assert_eq!(event.timestamp_ms, 5000);
    assert_eq!(event.uuid, "u1");
}

#[test]
fn tier_label_falls_back_to_the_number() {
    let payload = json!({"user": {"nick": "Subber"}, "tier": 2});
    let event = parse_site_event("SUBSCRIPTION", &payload, NOW).unwrap();
    assert_eq!(event.tier_label, "Tier 2");
    assert_eq!(event.timestamp_ms, NOW);
}

#[test]
fn parses_a_gift_sub_with_its_recipient() {
    let payload = json!({
        "user": {"nick": "Giver"}, "recipient": {"nick": "Lucky"},
        "tier": 1, "fromMassGift": true,
    });
    let event = parse_site_event("GIFTSUB", &payload, NOW).unwrap();
    assert_eq!(event.kind, DggSiteEventKind::GiftSub);
    assert_eq!(event.recipient.nick, "Lucky");

    // without a recipient there's nothing to say
    let payload = json!({"user": {"nick": "Giver"}, "tier": 1});
    assert!(parse_site_event("GIFTSUB", &payload, NOW).is_none());
}

#[test]
fn parses_a_mass_gift_and_a_donation() {
    let payload = json!({"user": {"nick": "Giver"}, "tier": 1, "quantity": 5});
    let mass = parse_site_event("MASSGIFT", &payload, NOW).unwrap();
    assert_eq!(mass.kind, DggSiteEventKind::MassGift);
    assert_eq!(mass.quantity, 5);

    // an anonymous donation has no nick
    let payload = json!({"user": {}, "amount": 2500, "data": "gg"});
    let donation = parse_site_event("DONATION", &payload, NOW).unwrap();
    assert_eq!(donation.kind, DggSiteEventKind::Donation);
    assert_eq!(donation.amount_cents, 2500);
    assert!(donation.user.nick.is_empty());
}

#[test]
fn parses_a_spotlight() {
    let payload = json!({
        "user": {"id": 3, "nick": "Author"}, "nick": "Author",
        "data": "a quote", "spotlightedBy": "Mod", "key": "abc",
    });
    let event = parse_site_event("SPOTLIGHT", &payload, NOW).unwrap();
    assert_eq!(event.kind, DggSiteEventKind::Spotlight);
    assert_eq!(event.user.nick, "Author");
    assert_eq!(event.spotlighted_by, "Mod");
    assert_eq!(event.text, "a quote");
    // names the chat line that was spotlighted
    assert_eq!(event.message_key, "abc");

    assert!(parse_site_event("SPOTLIGHT", &json!({"nick": "Author"}), NOW).is_none());
}

#[test]
fn only_the_event_names_are_events() {
    assert!(DggSiteEventKind::from_name("DONATION").is_some());
    assert!(DggSiteEventKind::from_name("MSG").is_none());
    assert!(DggSiteEventKind::from_name("PAIDEVENTS").is_none());
    assert!(parse_site_event("MSG", &json!({"nick": "x"}), NOW).is_none());
}

#[test]
fn parses_a_pin() {
    let pin = parse_pin(
        &obj(
            r#"{"nick":"Mod","features":["flair12"],"data":"  Welcome home  ","uuid":"u-1","timestamp":123456}"#,
        ),
        NOW,
    );
    assert_eq!(pin.user.nick, "Mod");
    assert_eq!(pin.user.features, ["flair12"]);
    assert_eq!(pin.text, "Welcome home");
    assert_eq!(pin.uuid, "u-1");
    assert_eq!(pin.timestamp_ms, 123_456);
    assert!(!pin.is_removal());
}

#[test]
fn an_empty_pin_is_a_removal() {
    let empty = parse_pin(&json!({"nick": "Mod", "data": "", "uuid": "u-1"}), NOW);
    assert!(empty.is_removal());
    // no timestamp: now
    assert_eq!(empty.timestamp_ms, NOW);
    // the site sends no text at all for it as well
    assert!(parse_pin(&json!({"nick": "Mod"}), NOW).is_removal());
    assert!(parse_pin(&json!({"data": "   "}), NOW).is_removal());
}

#[test]
fn parses_a_poll_start() {
    // The server's clock is 995000 ms behind ours: the poll started 5 s ago by the server's
    // clock and has 25 s left
    let poll = parse_poll_start(
        &obj(
            r#"{"canvote":true,"myvote":-1,"weighted":false,"hidden":false,"start":1000000,"now":1005000,"time":30000,"question":"Is it Friday?","options":["Yes","No"],"totals":[3,1],"totalvotes":4,"nick":"Mod"}"#,
        ),
        2_000_000,
    )
    .unwrap();
    assert_eq!(poll.nick, "Mod");
    assert_eq!(poll.question, "Is it Friday?");
    assert_eq!(poll.options, ["Yes", "No"]);
    assert_eq!(poll.totals, [3, 1]);
    assert_eq!(poll.votes_cast, 4);
    assert!(poll.can_vote);
    // -1 means "not voted"
    assert_eq!(poll.my_vote, 0);
    assert!(!poll.weighted);
    assert!(!poll.hidden);
    assert!(!poll.ended);
    assert_eq!(poll.duration_ms, 30_000);
    assert_eq!(poll.started_at_ms, 1_995_000);
    assert_eq!(poll.ends_at_ms, 2_025_000);
}

#[test]
fn poll_start_falls_back_to_defaults() {
    // an empty hidden poll: no totals, no `time`, dates as ISO strings
    let poll = parse_poll_start(
        &obj(
            r#"{"hidden":true,"weighted":true,"start":"2026-11-15T20:00:00.000Z","now":"2026-11-15T20:00:00.000Z","question":"Pick one","options":["A","B","C"],"nick":"Mod"}"#,
        ),
        1_700_000_000_000,
    )
    .unwrap();
    assert!(poll.hidden);
    assert!(poll.weighted);
    assert_eq!(poll.duration_ms, 30_000);
    // one zero for each option, nothing voted
    assert_eq!(poll.totals, [0, 0, 0]);
    assert_eq!(poll.votes_cast, 0);
    assert_eq!(poll.ends_at_ms - poll.started_at_ms, 30_000);
}

#[test]
fn poll_totals_are_made_to_fit_the_options() {
    // too few totals are padded, too many cut, strings are numbers too
    let payload =
        json!({"question": "Q", "options": ["A", "B", "C"], "totals": [2, "5"], "nick": "Mod"});
    let fewer = parse_poll_start(&payload, NOW).unwrap();
    assert_eq!(fewer.totals, [2, 5, 0]);
    // without `totalvotes` the votes cast are the sum of the totals
    assert_eq!(fewer.votes_cast, 7);

    let payload = json!({"question": "Q", "options": ["A"], "totals": [2, 5, 9], "nick": "Mod"});
    assert_eq!(parse_poll_start(&payload, NOW).unwrap().totals, [2]);
}

#[test]
fn poll_start_is_limited_in_size() {
    let mut options: Vec<String> = (0..1000).map(|i| i.to_string()).collect();
    options[0] = "o".repeat(2000);
    let payload = json!({"question": "q".repeat(2000), "options": options, "nick": "Mod"});

    let poll = parse_poll_start(&payload, NOW).unwrap();
    assert_eq!(poll.options.len(), 256);
    assert_eq!(poll.options[0].len(), 512);
    assert_eq!(poll.options[255], "255");
    assert_eq!(poll.question.len(), 512);
    // a total for each option that is left, no more
    assert_eq!(poll.totals.len(), 256);
}

#[test]
fn poll_start_needs_a_question_and_options() {
    for text in [
        r#"{"question":"","options":["A","B"],"nick":"Mod"}"#,
        r#"{"question":"Q","options":[],"nick":"Mod"}"#,
        r#"{"nick":"Mod"}"#,
    ] {
        assert!(parse_poll_start(&obj(text), NOW).is_none(), "{text}");
    }
}

#[test]
fn a_poll_is_the_same_poll_after_a_reconnect() {
    let poll = |start: i64, server_now: i64, now: i64| {
        let payload = json!({
            "start": start, "now": server_now, "question": "Q",
            "options": ["A", "B"], "nick": "Mod",
        });
        parse_poll_start(&payload, now).unwrap()
    };
    // The same poll, sent again: the server's `now` and our own clock moved, `start` did not
    let first = poll(1_000_000, 1_005_000, 2_000_000);
    let again = poll(1_000_000, 1_012_000, 2_009_000);
    assert_eq!(first.id, again.id);
    // another poll by the same user has another key
    assert_ne!(first.id, poll(1_050_000, 1_055_000, 2_000_000).id);
}

#[test]
fn parses_a_poll_stop() {
    let end = parse_poll_stop(&json!({"totals": [10, 5], "totalvotes": 15})).unwrap();
    assert_eq!(end.totals, [10, 5]);
    assert_eq!(end.votes_cast, 15);
    // a hidden poll's stop has the numbers; one without them has no result
    assert!(parse_poll_stop(&json!({"totalvotes": 15})).is_none());
    assert!(parse_poll_stop(&json!({})).is_none());
}

#[test]
fn parses_a_vote() {
    let vote = parse_poll_vote(&json!({"vote": 2, "quantity": 3}));
    assert_eq!((vote.option, vote.quantity), (2, 3));
    // a hidden poll's votes come without the option, one vote each
    let hidden = parse_poll_vote(&json!({}));
    assert_eq!((hidden.option, hidden.quantity), (0, 1));
    // nonsense doesn't subtract votes
    let negative = parse_poll_vote(&json!({"vote": -4, "quantity": -2}));
    assert_eq!((negative.option, negative.quantity), (0, 0));
}

#[test]
fn a_vestaboard_is_kept_to_the_size_of_the_board() {
    // 100 rows of 1000 tiles would make a picture of hundreds of MB
    let rows = vec![vec![1; 1000]; 100];
    let payload =
        json!({"submitter": "Bob", "total": 500, "isNewDesign": true, "characters": rows});
    let board = parse_vestaboard("VESTABOARD_LEAD", &payload, NOW).unwrap();
    assert_eq!(board.characters.len(), VESTABOARD_MAX_ROWS);
    for row in &board.characters {
        assert_eq!(row.len(), VESTABOARD_MAX_COLUMNS);
    }
}

#[test]
fn a_vestaboard_tile_code_stays_small() {
    let payload =
        json!({"submitter": "Bob", "characters": [[1, 99_999_999_999_i64, -99_999_999_999_i64]]});
    let board = parse_vestaboard("VESTABOARD_LEAD", &payload, NOW).unwrap();
    assert_eq!(board.characters, [[1, 1000, -1000]]);
}

#[test]
fn platform_url_of_the_stream_on_its_own_site() {
    assert_eq!(
        platform_url("kick", "destiny"),
        Some(url("https://kick.com/destiny"))
    );
    assert_eq!(
        platform_url("youtube", "axV3C-IjQuo"),
        Some(url("https://www.youtube.com/watch?v=axV3C-IjQuo"))
    );
    assert!(platform_url("facebook", "x").is_none());
}

#[test]
fn platform_url_escapes_the_id_from_the_server() {
    assert_eq!(
        platform_url("youtube", "a&b=c d").unwrap().as_str(),
        "https://www.youtube.com/watch?v=a%26b%3Dc%20d"
    );
}

#[test]
fn platform_name_for_menus() {
    for (platform, name) in [
        ("youtube", "YouTube"),
        ("kick", "Kick"),
        ("angelthump", "AngelThump"),
        ("rumble", "Rumble"),
        ("", ""),
    ] {
        assert_eq!(platform_name(platform), name);
    }
}

#[test]
fn streamlink_url_is_the_stream_page_except_where_it_cant_play_it() {
    assert_eq!(
        streamlink_url("kick", "destiny"),
        Some(url("https://kick.com/destiny"))
    );
    assert_eq!(
        streamlink_url("youtube", "axV3C-IjQuo"),
        Some(url("https://www.youtube.com/watch?v=axV3C-IjQuo"))
    );
    // an embed address, not a stream
    assert!(streamlink_url("rumble", "v1abc").is_none());
    // opens in the browser only
    assert!(streamlink_url("linkers", "123").is_none());
    assert!(streamlink_url("facebook", "x").is_none());
}

#[test]
fn hash_words_open_the_bigscreen() {
    let youtube = hash_link_url("#youtube/dQw4w9WgXcQ?t=42").unwrap();
    assert_eq!(youtube.path(), "/bigscreen");
    assert_eq!(youtube.fragment(), Some("youtube/dQw4w9WgXcQ?t=42"));

    let kick = hash_link_url("#kick/destiny").unwrap();
    assert_eq!(kick.fragment(), Some("kick/destiny"));

    assert!(hash_link_url("#kick-vod/a/b").is_some());
    assert!(hash_link_url("#twitch-clip/abc").is_some());

    let linkers = hash_link_url("#linkers/12345").unwrap();
    assert_eq!(linkers.path(), "/bigscreen");
    assert_eq!(linkers.fragment(), Some("linkers/12345"));
}

#[test]
fn linkers_have_a_page_on_their_own_site() {
    let page = url("https://linkers.ooo/user/12345");
    assert_eq!(platform_url("linkers", "12345"), Some(page.clone()));
    assert_eq!(hash_link_preview_url("#linkers/12345"), Some(page));
    assert_eq!(platform_name("linkers"), "Linkers");
}

#[test]
fn links_become_hash_links() {
    // chat-gui's own cases for its HashLinkConverter
    let cases = [
        ("twitch.tv/xqc", "#twitch/xqc"),
        (
            "www.twitch.tv/videos/174256129?filter=archives&sort=views",
            "#twitch-vod/174256129",
        ),
        (
            "https://www.twitch.tv/trainwreckstv/clip/ObeseFrigidBibimbapTBTacoLeft?filter=clips&range=all&sort=time",
            "#twitch-clip/ObeseFrigidBibimbapTBTacoLeft",
        ),
        (
            "https://clips.twitch.tv/SingleHilariousRamenPunchTrees-NR0pJT1Lec5Q9E8p",
            "#twitch-clip/SingleHilariousRamenPunchTrees-NR0pJT1Lec5Q9E8p",
        ),
        (
            "https://www.youtube.com/watch?v=tZ_gn0E87Qo",
            "#youtube/tZ_gn0E87Qo",
        ),
        ("https://youtu.be/dPmLveKE_wY", "#youtube/dPmLveKE_wY"),
        (
            "https://www.youtube.com/watch?v=tZ_gn0E87Qo&t=5",
            "#youtube/tZ_gn0E87Qo?t=5",
        ),
        (
            "https://youtu.be/dPmLveKE_wY?t=5",
            "#youtube/dPmLveKE_wY?t=5",
        ),
        (
            "https://www.youtube.com/live/EHs-_2ddcUQ?feature=share",
            "#youtube/EHs-_2ddcUQ",
        ),
        (
            "https://www.youtube.com/live/XstSLjhzKX8?t=11447",
            "#youtube/XstSLjhzKX8?t=11447",
        ),
        (
            "https://youtube.com/shorts/Bg1JpTqc0iA?si=7pzY1RnY2fEe9A8_",
            "#youtube/Bg1JpTqc0iA",
        ),
        (
            "https://www.youtube.com/embed/Akala8bkIu8?t=5",
            "#youtube/Akala8bkIu8?t=5",
        ),
        ("https://rumble.com/embed/v26pcdc/?pub=4", "#rumble/v26pcdc"),
        (
            "https://angelthump.com/harkonnen1",
            "#angelthump/harkonnen1",
        ),
        ("https://linkers.ooo/user/destiny", "#linkers/destiny"),
        ("https://kick.com/destiny", "#kick/destiny"),
        (
            "https://kick.com/destiny/videos/e0829d59-8b57-4266-8f29-003543e339f3",
            "#kick-vod/destiny/e0829d59-8b57-4266-8f29-003543e339f3",
        ),
        // the scheme and the case of the host don't matter
        ("HTTPS://Twitch.TV/xqc", "#twitch/xqc"),
    ];
    for (link, expected) in cases {
        assert_eq!(
            convert_to_hash_link(link),
            Ok(expected.to_owned()),
            "{link}"
        );
        // chat makes a link of every word it gives
        assert!(hash_link_url(expected).is_some(), "{link}");
    }
}

#[test]
fn links_that_are_no_embeds_are_refused() {
    let cases = [
        ("witch.tv/xqc", "Invalid link"),
        (
            "https://rumble.com/v29b9py-mirror-2023-02-13.html",
            "Rumble links have to be embed links - https://rumble.com/embed/<id>",
        ),
        (
            "https://linkers.ooo/streaming/channels/destiny",
            "Linkers links have to be user links - https://linkers.ooo/user/<n>",
        ),
        (
            "https://www.youtube.com/tZ_gn0E87Qo",
            "Invalid Youtube link - Missing video id",
        ),
        (
            "https://kick.com/destiny?clip=clip_01H96SPCHRV0E2X8Y670CGXTS4",
            "Invalid link",
        ),
        ("", "Missing argument"),
        // chat-gui would make `#twitch/` of it, which is no link
        ("twitch.tv", "Invalid link"),
        ("file:///etc/passwd", "Invalid link"),
    ];
    for (link, error) in cases {
        assert_eq!(convert_to_hash_link(link), Err(error), "{link}");
    }
}

#[test]
fn other_words_are_not_hash_links() {
    for word in [
        // no platform, no id, an unknown platform, or no hash
        "#youtube",
        "#youtube/",
        "#facebook/x",
        "youtube/x",
        // a character that could end or change the address
        "#kick/a)b",
        "#kick/a#b",
        r"#kick/a\b",
    ] {
        assert!(hash_link_url(word).is_none(), "{word}");
    }
}
