// SPDX-License-Identifier: MIT
//! A sink that just collects messages in a vector (port of `util/VectorMessageSink`).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::channel_helpers::{add_or_replace_channel_clear, add_or_replace_channel_timeout};
use crate::flags::MessageFlags;
use crate::message::Message;
use crate::message_similarity::{SimilarityConfig, set_similarity_flags};
use crate::message_sink::{MessageContext, MessageSink, MessageSinkTraits, ModerationMessages};

/// Collects messages, applying `additional_flags` to each.
pub struct VectorMessageSink<Img, Set> {
    messages: Mutex<Vec<Arc<Message<Img, Set>>>>,
    additional_flags: MessageFlags,
    traits: MessageSinkTraits,
    moderation: Arc<dyn ModerationMessages<Img, Set>>,
}

impl<Img, Set> std::fmt::Debug for VectorMessageSink<Img, Set> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VectorMessageSink")
            .field("additional_flags", &self.additional_flags)
            .field("traits", &self.traits)
            .finish_non_exhaustive()
    }
}

impl<Img, Set> VectorMessageSink<Img, Set> {
    /// Creates a sink. `moderation` builds the merged timeout and clear messages.
    pub fn new(
        traits: MessageSinkTraits,
        additional_flags: MessageFlags,
        moderation: Arc<dyn ModerationMessages<Img, Set>>,
    ) -> Self {
        Self {
            messages: Mutex::new(Vec::new()),
            additional_flags,
            traits,
            moderation,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Arc<Message<Img, Set>>>> {
        self.messages.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A copy of the messages, oldest first.
    pub fn messages(&self) -> Vec<Arc<Message<Img, Set>>> {
        self.lock().clone()
    }

    /// Consumes the sink and returns its messages.
    pub fn take_messages(self) -> Vec<Arc<Message<Img, Set>>> {
        self.messages
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl<Img, Set> MessageSink<Img, Set> for VectorMessageSink<Img, Set> {
    fn add_message(
        &self,
        message: Arc<Message<Img, Set>>,
        ctx: MessageContext,
        overriding_flags: Option<MessageFlags>,
    ) {
        debug_assert!(overriding_flags.is_none());
        debug_assert!(ctx == MessageContext::Original);
        message.flags.insert(self.additional_flags);
        self.lock().push(message);
    }

    fn add_or_replace_timeout(&self, clearchat_message: Arc<Message<Img, Set>>, now_ms: i64) {
        // The helpers index into a snapshot while the callbacks modify the real vector, as the
        // C++ does with `this->messages_`.
        let snapshot = self.messages();
        add_or_replace_channel_timeout(
            &snapshot,
            clearchat_message,
            now_ms,
            self.moderation.as_ref(),
            |idx, _old, replacement| {
                replacement.flags.insert(self.additional_flags);
                if let Some(slot) = self.lock().get_mut(idx) {
                    *slot = replacement;
                }
            },
            |message| self.lock().push(message),
            false,
        );
    }

    fn add_or_replace_clear_chat(&self, clearchat_message: Arc<Message<Img, Set>>, now_ms: i64) {
        let snapshot = self.messages();
        add_or_replace_channel_clear(
            &snapshot,
            clearchat_message,
            now_ms,
            self.moderation.as_ref(),
            |idx, _old, replacement| {
                replacement.flags.insert(self.additional_flags);
                if let Some(slot) = self.lock().get_mut(idx) {
                    *slot = replacement;
                }
            },
            |message| self.lock().push(message),
        );
    }

    fn disable_all_messages(&self) {
        if self.additional_flags.contains(MessageFlags::RECENT_MESSAGE) {
            return; // don't disable recent messages
        }
        for message in self.lock().iter() {
            message.flags.insert(MessageFlags::DISABLED);
        }
    }

    fn apply_similarity_filters(
        &self,
        message: &Arc<Message<Img, Set>>,
        cfg: &SimilarityConfig,
        current_user: &str,
    ) {
        let history = self.messages();
        let mut flags = message.flags.get();
        set_similarity_flags(&mut flags, message, &history, cfg, current_user);
        message.flags.set(flags);
    }

    fn find_message_by_id(&self, id: &str) -> Option<Arc<Message<Img, Set>>> {
        self.lock()
            .iter()
            .rev()
            .find(|message| message.id == id)
            .cloned()
    }

    fn sink_traits(&self) -> MessageSinkTraits {
        self.traits
    }
}
