# chat-model

Message, Channel, message elements, flags, colours, links, emotes (data only, no painting).

- **Replaces (C++):** `messages/{Message,MessageElement,MessageFlag,MessageColor,MessageParseArgs,MessageSink,MessageThread,MessageSimilarity,Emote,Link,Selection,LimitedQueue,MessageBuilder}`, `common/{Channel,ChannelChatters,ChatterSet,SignalVector,ProviderId,Common,enums}`, `util/{VectorMessageSink,DisplayBadge,ChannelHelpers}`
- **Owning WP:** WP-103 (+ WP-404 generic `MessageBuilder`)
- **Tests to port:** `ChannelChatters`, `ChatterSet`, `ChannelHelpers`, `LimitedQueue`, `MessageSimilarity`, `Selection`, `SignalVector`
- **Planned dependencies (plan section 4.2):** chat-util
- **Status:** WP-103 code complete; pending review. All planned modules are written (`flags`, `link`, `color`, `selection`, `limited_queue`, `message_similarity`, `emote`, `display_badge`, `chatter_set`, `signal_vector`, `channel_chatters`, `element_flags`, `font_style`, `element`, `message`, `message_thread`, `message_sink`, `channel_helpers`, `vector_message_sink`, `channel`, `indirect_channel`, `enums`, `provider_id`, `common`). `cargo test`, `clippy -D warnings` and `fmt` pass. All 30 C++ tests are ported (`tests/{channel_chatters,chatter_set,channel_helpers,limited_queue,message_similarity,selection,signal_vector}.rs`), plus 26 tests for `Channel` (`tests/channel.rs`) and 107 new Rust unit and integration tests (`tests/{flags,color,link,element,message,message_thread,vector_message_sink,emote,small_types}.rs`, `src/lru.rs`, `src/common.rs`, `src/enums.rs`) — 163 tests total, written against the C++ behaviour and checked by mutation. Not covered: the `debug_count` side effects of `Message` and `MessageThread` (the counters are process-global, so parallel tests can't assert on them) and `JSON` export (not ported). Open: differential tests listed in DEVIATIONS.md need the C++ build.

Dependencies: `bitflags`, `chat-util`.
Core crates must not depend on any UI toolkit (plan section 3.5).
