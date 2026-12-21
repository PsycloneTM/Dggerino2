// SPDX-License-Identifier: MIT
//! Tests for `Channel` and `IndirectChannel`. The C++ has no direct tests for them; these pin the
//! behaviour of `common/Channel.cpp` (and `upsertPersonalSeventvEmotes`, which is not covered by
//! any C++ test either).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use chat_model::channel::{
    Channel, ChannelEvent, ChannelHooks, ChannelMessages, ChannelType, ChatLogger,
};
use chat_model::color::MessageColor;
use chat_model::element::{ElementKind, MessageElement};
use chat_model::element_flags::MessageElementFlags;
use chat_model::emote::{Emote, EmoteMap};
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::indirect_channel::IndirectChannel;
use chat_model::message::Message;
use chat_model::message_sink::{
    MessageContext, MessageSink, ModerationMessages, TimeoutStackStyle,
};

type Msg = Message<(), ()>;
type Ch = Channel<(), ()>;
type El = MessageElement<(), ()>;

struct Builder;

impl ModerationMessages<(), ()> for Builder {
    fn timeout_stack_style(&self) -> TimeoutStackStyle {
        TimeoutStackStyle::DontStackBeyondUserMessage
    }
    fn timeout_message(&self, original: &Msg, count: u32) -> Msg {
        let mut m = Msg::new();
        m.message_text = format!("{} timed out x{count}", original.timeout_user);
        m
    }
    fn clear_chat_message(&self, _original: &Msg, count: u32) -> Msg {
        let mut m = Msg::new();
        m.message_text = format!("cleared x{count}");
        m
    }
}

impl ChannelMessages<(), ()> for Builder {
    fn system_message(&self, contents: &str) -> Msg {
        let mut m = Msg::new();
        m.message_text = contents.to_owned();
        m.flags.insert(MessageFlags::SYSTEM);
        m
    }
}

fn channel(ty: ChannelType, limit: usize) -> Arc<Ch> {
    Arc::new(Channel::new("chan", ty, limit, Arc::new(Builder)))
}

fn msg(id: &str, ts: i64) -> Arc<Msg> {
    let mut m = Msg::new();
    m.id = id.to_owned();
    m.timestamp_ms = ts;
    Arc::new(m)
}

fn ids(c: &Ch) -> Vec<String> {
    c.message_snapshot().iter().map(|m| m.id.clone()).collect()
}

fn add(c: &Ch, m: &Arc<Msg>) {
    c.add_message(Arc::clone(m), MessageContext::Original, None);
}

#[test]
fn channel_type_classification() {
    assert!(ChannelType::Twitch.is_twitch());
    assert!(ChannelType::TwitchAutomod.is_twitch());
    assert!(!ChannelType::TwitchEnd.is_twitch());
    assert!(!ChannelType::Kick.is_twitch());
    assert!(!ChannelType::None.is_twitch());
    assert!(ChannelType::Kick.is_twitch_or_kick());
    assert!(!ChannelType::Dgg.is_twitch_or_kick());

    let c = channel(ChannelType::Twitch, 10);
    assert!(c.is_twitch_channel() && !c.is_dgg_channel() && !c.is_kick_channel());
    assert_eq!(c.platform(), "twitch");
    assert_eq!(channel(ChannelType::Dgg, 10).platform(), "");
}

#[test]
fn channel_type_serialized_names_round_trip() {
    for ty in [
        ChannelType::Twitch,
        ChannelType::TwitchAutomod,
        ChannelType::TwitchMentions,
        ChannelType::TwitchWatching,
        ChannelType::TwitchWhispers,
        ChannelType::TwitchLive,
        ChannelType::Misc,
        ChannelType::Kick,
        ChannelType::Dgg,
        ChannelType::Multi,
    ] {
        let name = ty.serialized_name().unwrap();
        assert_eq!(ChannelType::from_serialized_name(name), Some(ty));
    }
    assert_eq!(
        ChannelType::TwitchAutomod.serialized_name(),
        Some("automod")
    );
    assert_eq!(ChannelType::None.serialized_name(), None);
    assert_eq!(ChannelType::from_serialized_name("direct"), None);
}

#[test]
fn channel_defaults_match_base_class() {
    let c = channel(ChannelType::TwitchMentions, 10);
    assert!(!c.is_writable());
    assert!(c.should_ignore_highlights());
    assert!(!c.can_send_message() && !c.is_mod() && !c.has_mod_rights() && !c.is_live());
    assert_eq!(c.display_name(), "chan");
    assert_eq!(c.current_stream_id(), "");
    let t = channel(ChannelType::Twitch, 10);
    assert!(t.is_writable() && !t.should_ignore_highlights());
    assert!(!channel(ChannelType::TwitchLive, 10).is_writable());
    assert!(channel(ChannelType::TwitchWhispers, 10).should_ignore_highlights());
    assert!(Channel::<(), ()>::new("", ChannelType::None, 1, Arc::new(Builder)).is_empty());
}

#[test]
fn add_message_freezes_evicts_and_notifies() {
    struct Hooks(Mutex<Vec<String>>);
    impl ChannelHooks<(), ()> for Hooks {
        fn message_removed_from_start(&self, m: &Arc<Msg>) {
            self.0.lock().unwrap().push(m.id.clone());
        }
    }
    let hooks = Arc::new(Hooks(Mutex::new(Vec::new())));
    let c = Arc::new(
        Channel::new("c", ChannelType::Twitch, 2, Arc::new(Builder))
            .with_hooks(hooks.clone() as Arc<dyn ChannelHooks<(), ()>>),
    );
    let appended = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&appended);
    c.subscribe(move |e| {
        if let ChannelEvent::MessageAppended {
            message,
            overriding_flags,
        } = e
        {
            sink.lock()
                .unwrap()
                .push((message.id.clone(), *overriding_flags));
        }
    });

    let (a, b, d) = (msg("a", 1), msg("b", 2), msg("d", 3));
    assert!(!a.is_frozen());
    add(&c, &a);
    assert!(a.is_frozen());
    add(&c, &b);
    c.add_message(
        Arc::clone(&d),
        MessageContext::Original,
        Some(MessageFlags::DISABLED),
    );

    assert_eq!(ids(&c), ["b", "d"]);
    assert_eq!(*hooks.0.lock().unwrap(), ["a"]);
    assert_eq!(
        *appended.lock().unwrap(),
        [
            ("a".to_owned(), None),
            ("b".to_owned(), None),
            ("d".to_owned(), Some(MessageFlags::DISABLED))
        ]
    );
    assert_eq!(c.count_messages(), 2);
    assert_eq!(c.last_message().unwrap().id, "d");
    assert_eq!(c.message_snapshot_last(1).len(), 1);
}

#[test]
fn unsubscribe_stops_events() {
    let c = channel(ChannelType::Twitch, 10);
    let count = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&count);
    let id = c.subscribe(move |_| {
        counter.fetch_add(1, Ordering::Relaxed);
    });
    add(&c, &msg("a", 1));
    assert!(c.unsubscribe(id));
    assert!(!c.unsubscribe(id));
    add(&c, &msg("b", 2));
    assert_eq!(count.load(Ordering::Relaxed), 1);
}

#[test]
fn logging_follows_do_not_log_context_and_type() {
    #[derive(Default)]
    struct Log {
        logged: Mutex<Vec<(String, String, String)>>,
        closed: Mutex<Vec<String>>,
    }
    impl ChatLogger<(), ()> for Log {
        fn add_message(&self, ch: &str, m: &Arc<Msg>, platform: &str, stream: &str) {
            self.logged.lock().unwrap().push((
                ch.into(),
                m.id.clone(),
                format!("{platform}/{stream}"),
            ));
        }
        fn close_channel(&self, ch: &str, _platform: &str) {
            self.closed.lock().unwrap().push(ch.into());
        }
    }
    struct Live;
    impl ChannelHooks<(), ()> for Live {
        fn current_stream_id(&self) -> String {
            "s1".into()
        }
    }

    let log = Arc::new(Log::default());
    let make = |ty| {
        Channel::new("c", ty, 10, Arc::new(Builder))
            .with_logger(log.clone() as Arc<dyn ChatLogger<(), ()>>)
            .with_hooks(Arc::new(Live))
    };
    {
        let c = make(ChannelType::Twitch);
        add(&c, &msg("logged", 1));
        let mut quiet = Msg::new();
        quiet.id = "quiet".into();
        quiet.flags.insert(MessageFlags::DO_NOT_LOG);
        add(&c, &Arc::new(quiet));
        // overriding flags count too
        c.add_message(
            msg("quiet2", 2),
            MessageContext::Original,
            Some(MessageFlags::DO_NOT_LOG),
        );
        // only originals are logged
        c.add_message(msg("repost", 3), MessageContext::Repost, None);
    }
    {
        // type None is never logged and so never closed
        let c = make(ChannelType::None);
        add(&c, &msg("none", 4));
    }
    assert_eq!(
        *log.logged.lock().unwrap(),
        [("c".to_owned(), "logged".to_owned(), "twitch/s1".to_owned())]
    );
    assert_eq!(*log.closed.lock().unwrap(), ["c"]);
}

#[test]
fn add_messages_at_start_only_what_fits() {
    let c = channel(ChannelType::Twitch, 4);
    add(&c, &msg("x", 10));
    add(&c, &msg("y", 11));

    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&events);
    c.subscribe(move |e| {
        if let ChannelEvent::MessagesAddedAtStart(v) = e {
            sink.lock()
                .unwrap()
                .push(v.iter().map(|m| m.id.clone()).collect::<Vec<_>>());
        }
    });

    let hist = [msg("h1", 1), msg("h2", 2), msg("h3", 3)];
    c.add_messages_at_start(&hist);
    // two free slots: the newest two of the history win
    assert_eq!(ids(&c), ["h2", "h3", "x", "y"]);
    assert_eq!(*events.lock().unwrap(), [["h2", "h3"]]);
    assert!(hist[2].is_frozen());

    // full: nothing added, no event
    c.add_messages_at_start(&[msg("h0", 0)]);
    assert_eq!(events.lock().unwrap().len(), 1);
}

#[test]
fn replace_variants() {
    let c = channel(ChannelType::Twitch, 10);
    let (a, b, d) = (msg("a", 1), msg("b", 2), msg("d", 3));
    for m in [&a, &b, &d] {
        add(&c, m);
    }
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    c.subscribe(move |e| {
        if let ChannelEvent::MessageReplaced {
            index,
            previous,
            replacement,
        } = e
        {
            sink.lock()
                .unwrap()
                .push((*index, previous.id.clone(), replacement.id.clone()));
        }
    });

    let b2 = msg("b2", 2);
    c.replace_message(&b, &b2);
    assert!(b2.is_frozen());
    assert_eq!(ids(&c), ["a", "b2", "d"]);

    let a2 = msg("a2", 1);
    c.replace_message_at(0, &a2);
    c.replace_message_at(9, &msg("never", 0)); // out of range: ignored

    // a wrong hint still finds the message and reports where it really was
    let d2 = msg("d2", 3);
    c.replace_message_with_hint(0, &d, &d2);
    // a message that is not in the channel is ignored
    c.replace_message(&msg("ghost", 0), &msg("ghost2", 0));

    assert_eq!(ids(&c), ["a2", "b2", "d2"]);
    assert_eq!(
        *seen.lock().unwrap(),
        [
            (1, "b".to_owned(), "b2".to_owned()),
            (0, "a".to_owned(), "a2".to_owned()),
            (2, "d".to_owned(), "d2".to_owned()),
        ]
    );
}

#[test]
fn clear_and_find_and_disable() {
    let c = channel(ChannelType::Twitch, 10);
    let (a1, a2) = (msg("same", 1), msg("same", 2));
    add(&c, &a1);
    add(&c, &a2);
    // newest first
    assert!(Arc::ptr_eq(&c.find_message_by_id("same").unwrap(), &a2));
    assert!(c.find_message_by_id("nope").is_none());

    c.disable_message("same");
    assert!(a2.flags.contains(MessageFlags::DISABLED));
    assert!(!a1.flags.contains(MessageFlags::DISABLED));

    let cleared = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&cleared);
    c.subscribe(move |e| {
        if matches!(e, ChannelEvent::MessagesCleared) {
            counter.fetch_add(1, Ordering::Relaxed);
        }
    });
    c.clear_messages();
    assert!(!c.has_messages());
    assert_eq!(cleared.load(Ordering::Relaxed), 1);
}

#[test]
fn disable_all_messages_skips_system_timeout_whisper() {
    let c = channel(ChannelType::Twitch, 10);
    let make = |id: &str, flags: MessageFlags| {
        let m = msg(id, 0);
        m.flags.insert(flags);
        m
    };
    let normal = make("n", MessageFlags::empty());
    let system = make("s", MessageFlags::SYSTEM);
    let timeout = make("t", MessageFlags::TIMEOUT);
    let whisper = make("w", MessageFlags::WHISPER);
    for m in [&normal, &system, &timeout, &whisper] {
        add(&c, m);
    }
    MessageSink::disable_all_messages(c.as_ref());
    assert!(normal.flags.contains(MessageFlags::DISABLED));
    for m in [&system, &timeout, &whisper] {
        assert!(!m.flags.contains(MessageFlags::DISABLED));
    }
}

#[test]
fn fill_in_missing_messages_inserts_by_time() {
    let c = channel(ChannelType::Twitch, 20);
    let sys = Arc::new({
        let mut m = Msg::new();
        m.id = "sys".into();
        m.timestamp_ms = 1; // earlier than everything but must be skipped as an anchor
        m.flags.insert(MessageFlags::SYSTEM);
        m
    });
    add(&c, &sys);
    add(&c, &msg("m10", 10));
    add(&c, &msg("m20", 20));

    let events = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&events);
    c.subscribe(move |e| {
        if matches!(e, ChannelEvent::FilledInMessages(_)) {
            counter.fetch_add(1, Ordering::Relaxed);
        }
    });

    c.fill_in_missing_messages(&[
        msg("m5", 5),
        msg("m10", 10), // already present: skipped
        msg("m15", 15),
        msg("m25", 25),
        msg("m30", 30),
    ]);
    assert_eq!(ids(&c), ["sys", "m5", "m10", "m15", "m20", "m25", "m30"]);
    assert_eq!(events.load(Ordering::Relaxed), 1);

    // nothing new: no event
    c.fill_in_missing_messages(&[msg("m10", 10)]);
    assert_eq!(events.load(Ordering::Relaxed), 1);
    c.fill_in_missing_messages(&[]);
    assert_eq!(events.load(Ordering::Relaxed), 1);
}

#[test]
fn fill_in_missing_messages_into_empty_channel() {
    let c = channel(ChannelType::Twitch, 20);
    let events = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&events);
    c.subscribe(move |e| {
        if matches!(e, ChannelEvent::FilledInMessages(_)) {
            counter.fetch_add(1, Ordering::Relaxed);
        }
    });
    c.fill_in_missing_messages(&[msg("a", 1), msg("b", 2)]);
    assert_eq!(ids(&c), ["a", "b"]);
    assert_eq!(events.load(Ordering::Relaxed), 1);
}

#[test]
fn merge_from_interleaves_newest_first() {
    let src1 = [msg("a1", 1), msg("a4", 4), msg("a6", 6)];
    let src2 = [msg("b2", 2), msg("b3", 3), msg("b5", 5)];
    let empty: [Arc<Msg>; 0] = [];
    let c = channel(ChannelType::Multi, 100);
    c.merge_from(&mut [&src1[..], &empty[..], &src2[..]]);
    assert_eq!(ids(&c), ["a1", "b2", "b3", "a4", "b5", "a6"]);

    // a small limit keeps the newest
    let small = channel(ChannelType::Multi, 3);
    small.merge_from(&mut [&src1[..], &src2[..]]);
    assert_eq!(ids(&small), ["a4", "b5", "a6"]);
}

#[test]
fn system_messages_use_the_builder() {
    let c = channel(ChannelType::Twitch, 10);
    c.add_system_message("hello");
    c.add_system_message_for_timeout("bye", "troll");
    let snap = c.message_snapshot();
    assert_eq!(snap[0].message_text, "hello");
    assert!(snap[0].flags.contains(MessageFlags::SYSTEM));
    assert_eq!(snap[1].timeout_user, "troll");
}

#[test]
fn recursive_listener_is_cut_off() {
    let c = channel(ChannelType::Twitch, 1000);
    let weak = Arc::downgrade(&c);
    c.subscribe(move |e| {
        if let (ChannelEvent::MessageAppended { .. }, Some(c)) = (e, weak.upgrade()) {
            // adds a message for every message: infinite without the guard
            c.add_message(msg("loop", 0), MessageContext::Original, None);
        }
    });
    add(&c, &msg("start", 0));
    // 63 nested calls are allowed (the C++ increments, then checks `< 64`)
    assert_eq!(c.count_messages(), 63);
    // and the guard resets afterwards
    c.clear_messages();
    assert!(!c.has_messages() || c.count_messages() == 0);
}

#[test]
fn sink_trait_timeout_merges_and_disables_user_messages() {
    let c = channel(ChannelType::Twitch, 100);
    let now = 100_000;
    let user_msg = {
        let mut m = Msg::new();
        m.id = "u".into();
        m.login_name = "troll".into();
        m.timestamp_ms = now - 1000;
        Arc::new(m)
    };
    add(&c, &user_msg);

    let timeout = |ts| {
        let mut m = Msg::new();
        m.timeout_user = "troll".into();
        m.timestamp_ms = ts;
        m.flags.insert(MessageFlags::TIMEOUT);
        Arc::new(m)
    };
    MessageSink::add_or_replace_timeout(c.as_ref(), timeout(now), now);
    // the user's message gets disabled, the timeout is added
    assert!(user_msg.flags.contains(MessageFlags::DISABLED));
    assert!(user_msg.flags.contains(MessageFlags::INVALID_REPLY_TARGET));
    assert_eq!(c.count_messages(), 2);

    // a second timeout of the same user is merged into the first
    MessageSink::add_or_replace_timeout(c.as_ref(), timeout(now + 500), now + 500);
    assert_eq!(c.count_messages(), 2);
    let last = c.last_message().unwrap();
    assert_eq!(last.count, 2);
    assert_eq!(last.message_text, "troll timed out x2");
}

#[test]
fn sink_trait_clear_chat_merges() {
    let c = channel(ChannelType::Twitch, 100);
    let now = 100_000;
    let clear = |ts| {
        let mut m = Msg::new();
        m.timestamp_ms = ts;
        m.flags.insert(MessageFlags::CLEAR_CHAT);
        Arc::new(m)
    };
    MessageSink::add_or_replace_clear_chat(c.as_ref(), clear(now), now);
    MessageSink::add_or_replace_clear_chat(c.as_ref(), clear(now + 1), now + 1);
    assert_eq!(c.count_messages(), 1);
    assert_eq!(c.last_message().unwrap().message_text, "cleared x2");
}

#[test]
fn sink_traits_are_the_channels() {
    use chat_model::message_sink::MessageSinkTraits as T;
    let c = channel(ChannelType::Twitch, 1);
    assert_eq!(
        MessageSink::sink_traits(c.as_ref()),
        T::ADD_MENTIONS_TO_GLOBAL_CHANNEL
            | T::REQUIRES_KNOWN_CHANNEL_POINT_REWARD
            | T::UPDATE_CURRENT_USER_STATE
    );
}

// ---- upsertPersonalSeventvEmotes ----

fn emote(name: &str, zero_width: bool) -> Arc<Emote<()>> {
    let mut e = Emote::new(name, ());
    e.zero_width = zero_width;
    Arc::new(e)
}

fn emote_map(emotes: &[Arc<Emote<()>>]) -> EmoteMap<()> {
    EmoteMap(
        emotes
            .iter()
            .map(|e| (e.name.clone(), Arc::clone(e)))
            .collect(),
    )
}

fn text_message(login: &str, id: &str, text: &str) -> Arc<Msg> {
    let mut m = Msg::new();
    m.id = id.into();
    m.login_name = login.into();
    m.elements.push(El::text(
        text,
        MessageElementFlags::TEXT,
        MessageColor::Text,
        FontStyle::ChatMedium,
    ));
    Arc::new(m)
}

fn describe(m: &Msg) -> Vec<String> {
    m.elements
        .iter()
        .map(|e| match &e.kind {
            ElementKind::Text(t) => format!("text[{}]", t.words.join("|")),
            ElementKind::Emote { emote, .. } => format!("emote:{}", emote.name.as_str()),
            ElementKind::LayeredEmote { emotes, .. } => format!(
                "layered:{}",
                emotes
                    .iter()
                    .map(|l| l.ptr.name.as_str().to_owned())
                    .collect::<Vec<_>>()
                    .join("+")
            ),
            other => format!("{other:?}"),
        })
        .collect()
}

#[test]
fn upsert_replaces_words_with_emotes() {
    let c = channel(ChannelType::Twitch, 20);
    add(&c, &text_message("me", "1", "hi Kappa there"));
    let replaced = Arc::new(Mutex::new(None));
    let sink = Arc::clone(&replaced);
    c.subscribe(move |e| {
        if let ChannelEvent::MessageReplaced { index, .. } = e {
            *sink.lock().unwrap() = Some(*index);
        }
    });

    c.upsert_personal_seventv_emotes("me", &emote_map(&[emote("Kappa", false)]));

    let m = c.last_message().unwrap();
    assert_eq!(m.id, "1");
    assert_eq!(describe(&m), ["text[hi]", "emote:Kappa", "text[there]"]);
    assert!(m.is_frozen());
    assert_eq!(*replaced.lock().unwrap(), Some(0));
}

#[test]
fn upsert_layers_zero_width_emotes() {
    let c = channel(ChannelType::Twitch, 20);
    add(&c, &text_message("me", "1", "Kappa Wide Wide2 end"));
    let map = emote_map(&[
        emote("Kappa", false),
        emote("Wide", true),
        emote("Wide2", true),
    ]);
    c.upsert_personal_seventv_emotes("me", &map);
    let m = c.last_message().unwrap();
    // `text[]` is the empty element the C++ flushes before the first emote
    assert_eq!(
        describe(&m),
        ["text[]", "layered:Kappa+Wide+Wide2", "text[end]"]
    );
}

#[test]
fn upsert_zero_width_without_base_is_a_plain_emote() {
    let c = channel(ChannelType::Twitch, 20);
    add(&c, &text_message("me", "1", "hello Wide"));
    c.upsert_personal_seventv_emotes("me", &emote_map(&[emote("Wide", true)]));
    // words are pending, so layering fails and it becomes a normal emote
    assert_eq!(
        describe(&c.last_message().unwrap()),
        ["text[hello]", "emote:Wide", "text[]"]
    );
}

#[test]
fn upsert_without_match_leaves_message_untouched() {
    let c = channel(ChannelType::Twitch, 20);
    let original = text_message("me", "1", "nothing here");
    add(&c, &original);
    let count = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&count);
    c.subscribe(move |e| {
        if matches!(e, ChannelEvent::MessageReplaced { .. }) {
            counter.fetch_add(1, Ordering::Relaxed);
        }
    });

    c.upsert_personal_seventv_emotes("me", &emote_map(&[emote("Kappa", false)]));
    // the message is still re-created (like the C++), with identical content
    assert_eq!(describe(&c.last_message().unwrap()), ["text[nothing|here]"]);
    assert_eq!(count.load(Ordering::Relaxed), 1);
}

#[test]
fn upsert_only_looks_at_the_last_five_messages_of_that_user() {
    let c = channel(ChannelType::Twitch, 20);
    add(&c, &text_message("me", "mine", "Kappa"));
    for i in 0..5 {
        add(&c, &text_message("other", &format!("o{i}"), "Kappa"));
    }
    c.upsert_personal_seventv_emotes("me", &emote_map(&[emote("Kappa", false)]));
    // "mine" is the sixth newest: untouched
    let snap = c.message_snapshot();
    assert_eq!(describe(&snap[0]), ["text[Kappa]"]);

    // and with no messages at all nothing happens
    channel(ChannelType::Twitch, 5)
        .upsert_personal_seventv_emotes("me", &emote_map(&[emote("Kappa", false)]));
}

#[test]
fn upsert_only_touches_plain_text_elements() {
    let c = channel(ChannelType::Twitch, 20);
    let mut m = Msg::new();
    m.login_name = "me".into();
    m.elements.push(El::text(
        "Kappa",
        MessageElementFlags::TIMESTAMP, // not message text
        MessageColor::Text,
        FontStyle::ChatMedium,
    ));
    m.elements.push(El::link_text(
        "kappa",
        "Kappa",
        "https://example.com",
        MessageElementFlags::TEXT,
        MessageColor::Link,
        FontStyle::ChatMedium,
    ));
    add(&c, &Arc::new(m));
    c.upsert_personal_seventv_emotes("me", &emote_map(&[emote("Kappa", false)]));
    let described = describe(&c.last_message().unwrap());
    assert_eq!(described[0], "text[Kappa]");
    assert!(!described.iter().any(|d| d.starts_with("emote")));
}

// ---- IndirectChannel ----

#[test]
fn indirect_channel_reset_notifies_and_shares_state() {
    let first = channel(ChannelType::Twitch, 1);
    let second = Arc::new(Channel::new(
        "second",
        ChannelType::Twitch,
        1,
        Arc::new(Builder),
    ));
    let indirect = IndirectChannel::new(Arc::clone(&first), ChannelType::Twitch);
    let alias = indirect.clone();

    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let id = indirect.subscribe(move || {
        counter.fetch_add(1, Ordering::Relaxed);
    });
    assert_eq!(indirect.get().name(), "chan");
    alias.reset(Arc::clone(&second));
    assert_eq!(indirect.get().name(), "second");
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert!(indirect.unsubscribe(id));
    alias.reset(first);
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(indirect.channel_type(), ChannelType::Twitch);
}

#[test]
fn indirect_channel_direct_takes_the_channels_type() {
    let dgg = channel(ChannelType::Dgg, 1);
    let direct = IndirectChannel::new(dgg, ChannelType::Direct);
    assert_eq!(direct.channel_type(), ChannelType::Dgg);
}
