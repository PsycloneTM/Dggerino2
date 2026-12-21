// SPDX-License-Identifier: MIT
//! Regression coverage ported from the original Dggerino DGG provider tests.

use dgg::{
    AccountManager, AddResponse, DggAccount, DggAccountData, DggUser, expand_history,
    live::parse_live_embeds,
    manifest::{can_use_emote, nick_color_flair, parse_emotes, parse_flair_css, parse_flairs},
    mentions::{
        MENTIONS_DEFAULT_LIMIT, MENTIONS_MAX_LIMIT, mentions_url, parse_mentions,
        parse_mentions_args,
    },
    parse_frame,
    stream::{format_uptime, parse_stream_info, parse_stream_info_frame, stream_info_url},
    time::{mentions_date_text, ordinal, parse_iso_seconds},
};
use serde_json::json;

#[test]
fn frame_parsing_matches_the_original_wire_format() {
    let frame = parse_frame(br#"msg {"nick":"frozenuser14","data":"OOOO","subscription":{"tier":2},"features":["flair1","subscriber"]}"#).unwrap();
    assert_eq!(frame.name, "MSG");
    assert!(!frame.backlog);
    assert_eq!(frame.payload["nick"], "frozenuser14");
    assert_eq!(frame.payload["subscription"]["tier"], 2);

    let join = parse_frame(br#"JOIN {"nick":"justisabell","subscription":null}"#).unwrap();
    assert_eq!(join.name, "JOIN");
    assert!(join.payload.get("data").is_none());
    assert!(join.payload["subscription"].is_null());
}

#[test]
fn frame_parser_keeps_raw_payloads_and_handles_empty_frames() {
    let error = parse_frame(b"ERR notconnected").unwrap();
    assert_eq!(error.name, "ERR");
    assert_eq!(error.payload, "notconnected");

    let reload = parse_frame(b"RELOAD").unwrap();
    assert_eq!(reload.payload, "");
    assert!(parse_frame(b"").is_none());
    assert!(parse_frame(b" {} ").is_none());
}

#[test]
fn history_expands_entries_as_backlog_and_keeps_malformed_payloads() {
    let history = parse_frame(br#"HISTORY ["MSG {\"nick\":\"bwaat\",\"data\":\"hi\"}","MSG {\"nick\":\"Kyati\",\"data\":\"there\"}","not a frame {"]"#).unwrap();
    let mut expanded = Vec::new();
    expand_history(&history.payload, &mut expanded);
    assert_eq!(expanded.len(), 3);
    assert!(expanded.iter().all(|f| f.backlog));
    assert_eq!(expanded[0].payload["nick"], "bwaat");
    assert_eq!(expanded[1].payload["data"], "there");
    assert_eq!(expanded[2].name, "NOT");
    assert_eq!(expanded[2].payload, "a frame {");
}

#[test]
fn account_data_round_trips_existing_settings_shape() {
    let value = json!({"username":"Cyclone", "userID":42, "loginKey":"k"});
    let data = DggAccountData::from_settings(&value).unwrap();
    assert_eq!(data.username, "Cyclone");
    assert_eq!(data.user_id, 42);
    assert_eq!(data.login_key, "k");
    assert_eq!(data.settings_key(), "uid42");
    assert_eq!(data.to_settings(), value);
}

#[test]
fn account_data_rejects_incomplete_credentials_and_debug_redacts_key() {
    assert!(DggAccountData::from_settings(&json!({"username":"x","userID":1})).is_none());
    assert!(
        DggAccountData::from_settings(&json!({"username":"x","userID":0,"loginKey":"k"})).is_none()
    );
    let data = DggAccountData {
        username: "Cyclone".into(),
        user_id: 42,
        login_key: "secret-token".into(),
    };
    assert!(!format!("{data:?}").contains("secret-token"));
}

#[test]
fn account_construction_normalizes_usernames_and_keeps_display_spelling() {
    let guest = DggAccount::anonymous();
    assert!(guest.is_anonymous());
    assert!(guest.login_key().is_empty());

    let data = DggAccountData {
        username: "Cyclone".into(),
        user_id: 42,
        login_key: "k".into(),
    };
    let account = DggAccount::new(&data);
    assert!(!account.is_anonymous());
    assert_eq!(account.username(), "cyclone");
    assert_eq!(account.display_name(), "Cyclone");
    assert_eq!(account.user_id(), 42);
    assert_eq!(account.to_string(), "cyclone");
    assert_eq!(account.login_key(), "k");
}

#[test]
fn account_display_name_only_changes_when_it_matches_the_normalized_user() {
    let data = DggAccountData {
        username: "cyclone".into(),
        user_id: 42,
        login_key: "k".into(),
    };
    let mut account = DggAccount::new(&data);
    assert!(account.set_display_name("  Cyclone  "));
    assert_eq!(account.display_name(), "Cyclone");
    assert!(!account.set_display_name("OtherUser"));
    assert!(!account.set_display_name("   "));

    let mut guest = DggAccount::anonymous();
    assert!(!guest.set_display_name("Destiny"));
}

#[test]
fn account_manager_loads_selects_updates_and_persists_accounts() {
    let settings = json!({
        "current": "CYCLONE",
        "uid42": {"username":"Cyclone","userID":42,"loginKey":"key-a"},
        "uid7": {"username":"Other","userID":7,"loginKey":"key-b"},
        "uid0": {"username":"invalid","userID":0,"loginKey":"bad"}
    });
    let mut manager = AccountManager::load(&settings);
    assert!(manager.is_logged_in());
    assert_eq!(manager.current().username(), "cyclone");
    assert_eq!(
        manager.usernames(),
        vec!["Cyclone".to_owned(), "Other".to_owned()]
    );
    assert!(manager.user_exists("cYcLoNe"));
    assert!(!manager.user_exists("missing"));

    let unchanged = DggAccountData {
        username: "cyclone".into(),
        user_id: 42,
        login_key: "key-a".into(),
    };
    assert_eq!(manager.add(&unchanged), AddResponse::AlreadyExists);

    let updated = DggAccountData {
        login_key: "key-c".into(),
        ..unchanged
    };
    assert_eq!(manager.add(&updated), AddResponse::Updated);
    assert_eq!(manager.current().login_key(), "key-c");

    manager.set_current("not-an-account");
    assert!(!manager.is_logged_in());
    assert!(manager.current().is_anonymous());
    assert!(!manager.set_current_display_name("Cyclone"));
    assert!(manager.remove("OTHER"));
    assert!(!manager.remove("missing"));

    manager.set_current("cyclone");
    assert!(!manager.set_current_display_name("Cyclone"));
    let saved = manager.to_settings();
    assert_eq!(saved["current"], "cyclone");
    assert_eq!(saved["uid42"]["username"], "Cyclone");
    assert_eq!(saved["uid42"]["loginKey"], "key-c");
}

#[test]
fn live_embeds_parse_metadata_and_ignore_incomplete_entries() {
    let embeds = parse_live_embeds(&json!({
        "type":"dggApi:embeds",
        "data":[
            {"platform":"kick","id":"dggjams","count":12,"mediaItem":{"metadata":{"displayName":"dggjams","title":"music","live":true,"viewers":340,"previewUrl":"https://example.com/a.webp"}}},
            {"platform":"angelthump","id":"kiloss","count":3,"mediaItem":{"metadata":{"live":false,"viewers":null}}},
            {"platform":"","id":"skip"}
        ]
    })).unwrap();
    assert_eq!(embeds.len(), 2);
    assert_eq!(embeds[0].platform, "kick");
    assert_eq!(embeds[0].id, "dggjams");
    assert_eq!(embeds[0].count, 12);
    assert_eq!(embeds[0].display_name, "dggjams");
    assert_eq!(embeds[0].title, "music");
    assert!(embeds[0].live);
    assert_eq!(embeds[0].viewers, Some(340));
    assert!(!embeds[1].live);
    assert_eq!(embeds[1].viewers, None);
}

#[test]
fn live_embeds_distinguish_empty_answer_from_unrelated_frames() {
    assert_eq!(
        parse_live_embeds(&json!({"type":"dggApi:embeds","data":[]})),
        Some(vec![])
    );
    assert!(parse_live_embeds(&json!({"type":"dggApi:streamInfo","data":[]})).is_none());
    assert!(parse_live_embeds(&json!({"type":"dggApi:embeds","data":{}})).is_none());
}

#[test]
fn mentions_arguments_default_clamp_and_validate() {
    let default = parse_mentions_args("", "cyclone");
    assert_eq!(default.nick, "cyclone");
    assert_eq!(default.limit, MENTIONS_DEFAULT_LIMIT);
    assert!(default.error.is_empty());

    let lone_number = parse_mentions_args("  7 ", "cyclone");
    assert_eq!(lone_number.nick, "cyclone");
    assert_eq!(lone_number.limit, 7);

    let named = parse_mentions_args("Destiny 10", "cyclone");
    assert_eq!(named.nick, "Destiny");
    assert_eq!(named.limit, 10);

    assert_eq!(parse_mentions_args("0", "cyclone").limit, 1);
    assert_eq!(
        parse_mentions_args("5000", "cyclone").limit,
        MENTIONS_MAX_LIMIT
    );
    assert_eq!(
        parse_mentions_args("999999999999999999999999", "cyclone").limit,
        MENTIONS_MAX_LIMIT
    );
    for args in [
        parse_mentions_args("", ""),
        parse_mentions_args("ab", "cyclone"),
        parse_mentions_args("abcdefghijklmnopqrstu", "cyclone"),
        parse_mentions_args("no-way", "cyclone"),
        parse_mentions_args("Destiny many", "cyclone"),
    ] {
        assert!(!args.error.is_empty());
    }
}

#[test]
fn mentions_endpoint_and_response_match_the_site_contract() {
    let url = mentions_url("cyclone", 3);
    assert_eq!(url.path(), "/api/chat/mentions");
    let query: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
    assert_eq!(query.get("username").map(String::as_str), Some("cyclone"));
    assert_eq!(query.get("limit").map(String::as_str), Some("3"));

    let parsed = parse_mentions(&json!({"success":true,"data":[
        {"date":1795187569,"nick":"RiN_LuX","text":"Cyclone it works"},
        {"date":1795189700,"nick":"BarnDogg","text":"SALUTE"},
        {"date":1795190000,"nick":"","text":"no nick"},
        {"date":1795190000,"nick":"empty_text","text":""}
    ]}))
    .unwrap();
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].nick, "RiN_LuX");
    assert_eq!(parsed[0].text, "Cyclone it works");
    assert_eq!(parsed[0].timestamp_ms, 1_795_187_569_000);
    assert_eq!(
        parse_mentions(&json!({"success":true,"data":null})),
        Some(vec![])
    );
    assert_eq!(
        parse_mentions(&json!({"success":true,"data":[]})),
        Some(vec![])
    );
    assert!(parse_mentions(&json!({"success":false})).is_none());
    assert!(parse_mentions(&json!({"success":true,"data":5})).is_none());
}

#[test]
fn stream_info_combines_platforms_and_prefers_jpg_thumbnail() {
    let info = parse_stream_info(&json!({"success":true,"data":{"streams":{
        "youtube":{"live":true,"id":"abc123","viewers":150,"status_text":"Live title","game":"Game","preview":"https://example.com/live.webp","started_at":"2026-11-22T18:30:00+0000"},
        "kick":{"live":true,"id":"destiny","viewers":40,"preview":"https://example.com/live.jpg","started_at":"2026-11-22T18:15:56+0000"},
        "twitch":null
    }}})).unwrap();
    assert!(info.is_live);
    assert_eq!(
        info.platforms,
        vec!["kick".to_owned(), "youtube".to_owned()]
    );
    assert_eq!(info.streams.len(), 2);
    assert_eq!(info.viewers, 190);
    assert_eq!(info.thumbnail_url, "https://example.com/live.jpg");
    assert_eq!(info.started_at, parse_iso_seconds("2026-11-22T18:15:56Z"));
    assert_eq!(info.title, "Live title");
    assert_eq!(info.game, "Game");
}

#[test]
fn stream_info_handles_offline_webp_and_malformed_answers() {
    let offline = parse_stream_info(
        &json!({"success":true,"data":{"streams":{"youtube":null,"kick":{"live":false}}}}),
    )
    .unwrap();
    assert!(!offline.is_live);
    assert!(offline.platforms.is_empty());

    let webp = parse_stream_info(&json!({"success":true,"data":{"streams":{"kick":{"live":true,"preview":"https://example.com/live.webp"}}}})).unwrap();
    assert_eq!(webp.thumbnail_url, "https://example.com/live.webp");

    let live_without_id = parse_stream_info(&json!({"success":true,"data":{"streams":{"youtube":{"live":true,"viewers":1},"kick":{"live":false,"id":"ignored"}}}})).unwrap();
    assert_eq!(live_without_id.platforms, vec!["youtube".to_owned()]);
    assert!(live_without_id.streams.is_empty());

    assert!(parse_stream_info(&json!({"success":false})).is_none());
    assert!(parse_stream_info(&json!({"success":true,"data":{"streams":[]}})).is_none());
}

#[test]
fn stream_live_frame_uses_the_same_data_parser() {
    let frame = json!({"type":"dggApi:streamInfo","data":{"streams":{"kick":{"live":true,"id":"destiny","viewers":42}}}});
    let info = parse_stream_info_frame(&frame).unwrap();
    assert!(info.is_live);
    assert_eq!(info.viewers, 42);
    assert!(parse_stream_info_frame(&json!({"type":"dggApi:embeds","data":[]})).is_none());
    assert!(parse_stream_info_frame(&json!({"type":"dggApi:streamInfo","data":[]})).is_none());
}

#[test]
fn stream_uptime_and_endpoint_are_stable() {
    assert_eq!(format_uptime(-5), "");
    assert_eq!(format_uptime(0), "<1m");
    assert_eq!(format_uptime(59), "<1m");
    assert_eq!(format_uptime(60), "1m");
    assert_eq!(format_uptime(2540), "42m");
    assert_eq!(format_uptime(3600), "1h 0m");
    assert_eq!(format_uptime(5 * 3600 + 7 * 60 + 9), "5h 7m");
    assert_eq!(stream_info_url().path(), "/api/info/stream");
}

#[test]
fn emote_and_flair_manifest_parsers_keep_valid_entries() {
    let emotes = parse_emotes(&[
        json!({"prefix":"OMEGALUL","creator":"someone","minimumSubTier":0,"image":[{"url":"https://cdn.destiny.gg/a.png","width":82,"height":30}]}),
        json!({"prefix":"ALO","minimumSubTier":2,"image":[{"url":"https://cdn.destiny.gg/b.gif","width":32,"height":32}]}),
        json!({"creator":"no prefix"}),
        json!("not an object"),
    ]);
    assert_eq!(emotes.len(), 2);
    assert_eq!(emotes[0].prefix, "OMEGALUL");
    assert_eq!(emotes[0].creator, "someone");
    assert_eq!(emotes[0].image.width, 82);
    assert_eq!(emotes[1].minimum_sub_tier, 2);
    assert!(emotes[1].image.is_valid());

    let flairs = parse_flairs(&[
        json!({"name":"flair17","label":"Micro","description":"small","hidden":true,"priority":1,"color":"#FCE205","image":[{"url":"https://cdn.destiny.gg/f.png","width":20,"height":18}]}),
        json!({"name":"admin","label":"Admin","description":null,"priority":1,"color":"#EE1F1F"}),
        json!({"label":"nameless"}),
    ]);
    assert_eq!(flairs.len(), 2);
    assert_eq!(flairs[0].name, "flair17");
    assert!(flairs[0].hidden);
    assert_eq!(flairs[1].description, "");
}

#[test]
fn emote_permissions_use_roles_and_patreon_status_not_features() {
    let everyone = parse_emotes(&[json!({"prefix":"x"})]).remove(0);
    let tier_two = parse_emotes(&[json!({"prefix":"y","minimumSubTier":2})]).remove(0);
    let patreon = parse_emotes(&[json!({"prefix":"z","patreonOnly":true})]).remove(0);

    assert!(can_use_emote(&everyone, &DggUser::default()));
    assert!(!can_use_emote(&tier_two, &DggUser::default()));
    assert!(can_use_emote(
        &tier_two,
        &DggUser {
            sub_tier: 2,
            ..DggUser::default()
        }
    ));
    assert!(!can_use_emote(
        &patreon,
        &DggUser {
            sub_tier: 5,
            ..DggUser::default()
        }
    ));
    assert!(can_use_emote(
        &patreon,
        &DggUser {
            patreon_member: true,
            ..DggUser::default()
        }
    ));
    assert!(can_use_emote(
        &tier_two,
        &DggUser {
            roles: vec!["MODERATOR".into()],
            ..DggUser::default()
        }
    ));
    assert!(!can_use_emote(
        &tier_two,
        &DggUser {
            features: vec!["MODERATOR".into()],
            ..DggUser::default()
        }
    ));
}

#[test]
fn nick_color_flair_uses_lowest_priority_and_manifest_order_for_ties() {
    let flairs = parse_flairs(&[
        json!({"name":"flair13","priority":100}),
        json!({"name":"flair1","priority":50,"color":"#111111"}),
        json!({"name":"flair3","priority":30,"color":"#333333"}),
        json!({"name":"tie-a","priority":10,"color":"#aaaaaa"}),
        json!({"name":"tie-b","priority":10,"color":"#bbbbbb"}),
    ]);
    let features = vec![
        "flair1".to_owned(),
        "flair3".to_owned(),
        "flair13".to_owned(),
    ];
    assert_eq!(nick_color_flair(&flairs, &features).unwrap().name, "flair3");
    let tie = vec!["tie-b".to_owned(), "tie-a".to_owned()];
    assert_eq!(nick_color_flair(&flairs, &tie).unwrap().name, "tie-a");
    assert!(nick_color_flair(&flairs, &[]).is_none());
}

#[test]
fn flair_css_parser_resolves_images_hides_badges_and_merges_rules() {
    let css = r#"
      /* .flair.commented { background-image: url(no.png); } */
      .flair.flair4 { background-image: url("69b8e8a871fe3.png"); height:16px; width:17px; order:127; }
      .flair.flair2 { display:none !important; }
      .flair.bot { background-image: url('bot.png'); height:16px; width:16px; }
      .user.bot { color:#0088CC; }
      .flair.flair4 { width:20px; }
    "#;
    let parsed = parse_flair_css(css, "https://cdn.destiny.gg/flairs/flairs.css");
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].name, "flair4");
    assert_eq!(
        parsed[0].image.url,
        "https://cdn.destiny.gg/flairs/69b8e8a871fe3.png"
    );
    assert_eq!(parsed[0].image.width, 20);
    assert_eq!(parsed[0].order, 127);
    assert_eq!(parsed[1].name, "bot");
    assert_eq!(parsed[1].image.url, "https://cdn.destiny.gg/flairs/bot.png");
}

#[test]
fn user_fields_parse_roles_features_subscription_and_created_date() {
    let user = DggUser::from_json(&json!({
        "id":42,"nick":"Cyclone","roles":["MODERATOR"],"features":["flair18","subscriber"],
        "subscription":{"tier":3},"patreonMember":true,"photo":"buddy",
        "createdDate":"2022-06-09T16:51:23+00:00","watching":{"platform":"kick","id":"destiny"}
    }));
    assert_eq!(user.id, 42);
    assert_eq!(user.nick, "Cyclone");
    assert!(user.is_privileged());
    assert!(user.is_subscriber());
    assert!(user.patreon_member);
    assert_eq!(user.sub_tier, 3);
    assert_eq!(user.watching_platform, "kick");
    assert_eq!(user.watching_id, "destiny");
    assert_eq!(user.created, parse_iso_seconds("2022-06-09T16:51:23Z"));
    assert!(!DggUser::default().is_system());
    assert!(
        DggUser {
            id: -1,
            ..DggUser::default()
        }
        .is_system()
    );
}

#[test]
fn time_helpers_format_ordinals_and_chat_gui_date_text() {
    for (n, expected) in [
        (1, "1st"),
        (2, "2nd"),
        (3, "3rd"),
        (4, "4th"),
        (11, "11th"),
        (12, "12th"),
        (13, "13th"),
        (21, "21st"),
        (22, "22nd"),
        (23, "23rd"),
        (30, "30th"),
    ] {
        assert_eq!(ordinal(n), expected);
    }
    let timestamp = parse_iso_seconds("2026-11-20T09:14:28Z").unwrap();
    assert_eq!(
        mentions_date_text(timestamp),
        "November 20th 2026, 9:14:28 am"
    );
    let evening = parse_iso_seconds("2026-03-01T21:05:09Z").unwrap();
    assert_eq!(mentions_date_text(evening), "March 1st 2026, 9:05:09 pm");
}

#[test]
fn iso_parser_rejects_invalid_dates_offsets_and_extra_input() {
    for bad in [
        "2026-02-29T00:00:00Z",
        "2024-02-30T00:00:00Z",
        "2026-04-31T00:00:00Z",
        "2026-13-01T00:00:00Z",
        "2026-01-01T24:00:00Z",
        "2026-01-01T00:60:00Z",
        "2026-01-01T00:00:00+24:00",
        "2026-01-01T00:00:00+00:60",
        "2026-01-01T00:00:00Zjunk",
    ] {
        assert!(
            parse_iso_seconds(bad).is_none(),
            "accepted invalid timestamp {bad}"
        );
    }
    assert_eq!(
        parse_iso_seconds("2024-02-29T00:00:00+0000"),
        parse_iso_seconds("2024-02-29T00:00:00Z")
    );
}
