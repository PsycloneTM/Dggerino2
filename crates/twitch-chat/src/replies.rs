// SPDX-License-Identifier: MIT
//! The reply threads of a channel. Ported from `IrcMessageHandler::addMessage` and its helpers in
//! `src/providers/twitch/IrcMessageHandler.cpp`.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use chat_model::message::Message;
use chat_model::message_thread::MessageThread;
use twitch_irc::{IrcMessage, Tags};

/// What a message replies to.
#[derive(Debug)]
pub struct ReplyContext<Img, Set> {
    /// The thread. Without one, the message is built from what its tags say about the parent.
    pub thread: Option<Arc<MessageThread<Img, Set>>>,
    /// The message replied to, if it is known.
    pub parent: Option<Arc<Message<Img, Set>>>,
}

impl<Img, Set> Default for ReplyContext<Img, Set> {
    fn default() -> Self {
        Self {
            thread: None,
            parent: None,
        }
    }
}

/// The reply threads of a channel by the ID of their first message. A thread lives as long as one
/// of its replies.
#[derive(Debug)]
pub struct ReplyThreads<Img, Set> {
    threads: HashMap<String, Weak<MessageThread<Img, Set>>>,
}

impl<Img, Set> Default for ReplyThreads<Img, Set> {
    fn default() -> Self {
        Self {
            threads: HashMap::new(),
        }
    }
}

impl<Img, Set> ReplyThreads<Img, Set> {
    /// The thread that starts with the message `root_id`.
    pub fn get(&self, root_id: &str) -> Option<Arc<MessageThread<Img, Set>>> {
        self.threads.get(root_id)?.upgrade()
    }

    /// Adds a thread.
    pub fn add(&mut self, thread: &Arc<MessageThread<Img, Set>>) {
        self.threads
            .insert(thread.root_id().to_owned(), Arc::downgrade(thread));
    }

    /// Forgets a thread.
    pub fn remove(&mut self, root_id: &str) {
        self.threads.remove(root_id);
    }

    /// The thread that starts with `message`, which may be a new one.
    pub fn get_or_create(
        &mut self,
        message: &Arc<Message<Img, Set>>,
    ) -> Arc<MessageThread<Img, Set>> {
        self.get(&message.id).unwrap_or_else(|| {
            let thread = Arc::new(MessageThread::new(message.clone()));
            self.add(&thread);
            thread
        })
    }

    /// Forgets the threads whose replies are all gone.
    pub fn remove_expired(&mut self) {
        self.threads.retain(|_, thread| {
            thread
                .upgrade()
                .is_some_and(|thread| thread.live_count() > 0)
        });
    }

    /// What `irc` replies to. Starts a thread for the first reply to a message that
    /// `find_message` knows. With `auto_subscribe` (`autoSubToParticipatedThreads`), threads in
    /// which `user_name` replies or is replied to get subscribed.
    ///
    /// Once the message is built and shared, add it with [`MessageThread::add_to_thread`].
    pub fn context(
        &mut self,
        irc: &IrcMessage,
        user_name: &str,
        auto_subscribe: bool,
        find_message: impl Fn(&str) -> Option<Arc<Message<Img, Set>>>,
    ) -> ReplyContext<Img, Set> {
        let tags = &irc.tags;
        let Some(root_id) = tags.get("reply-thread-parent-msg-id") else {
            return ReplyContext::default();
        };
        let thread = self.get(root_id).or_else(|| {
            let thread = Arc::new(MessageThread::new(find_message(root_id)?));
            self.add(&thread);
            Some(thread)
        });
        if let Some(thread) = &thread
            && auto_subscribe
            && !thread.unsubscribed()
            && takes_part(tags, &irc.prefix.nick, user_name)
        {
            thread.mark_subscribed();
        }

        let parent = tags.get("reply-parent-msg-id").and_then(|parent_id| {
            if parent_id == root_id {
                thread.as_ref()?.root().cloned()
            } else if let Some(thread) = self.threads.get(parent_id) {
                thread.upgrade()?.root().cloned()
            } else {
                find_message(parent_id)
            }
        });
        ReplyContext { thread, parent }
    }
}

fn takes_part(tags: &Tags, sender: &str, user_name: &str) -> bool {
    sender == user_name || tags.get("reply-parent-user-login") == Some(user_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    type Threads = ReplyThreads<(), ()>;

    fn message(id: &str) -> Option<Arc<Message<(), ()>>> {
        let mut message = Message::new();
        id.clone_into(&mut message.id);
        (id != "gone").then(|| Arc::new(message))
    }

    fn reply(sender: &str, root: &str, parent: &str, parent_login: &str) -> IrcMessage {
        let tags = format!(
            "reply-thread-parent-msg-id={root};reply-parent-msg-id={parent};\
             reply-parent-user-login={parent_login}"
        );
        IrcMessage::parse(&format!("@{tags} :{sender}!a@b PRIVMSG #c :hi")).unwrap()
    }

    #[test]
    fn replies_share_a_thread_while_one_is_alive() {
        let mut threads = Threads::default();
        let first = threads.context(&reply("a", "1", "1", "b"), "me", true, message);
        let second = threads.context(&reply("a", "1", "2", "b"), "me", true, message);
        let (thread, same) = (first.thread.unwrap(), second.thread.unwrap());
        assert!(Arc::ptr_eq(&thread, &same));
        assert_eq!(first.parent.unwrap().id, "1");
        assert_eq!(second.parent.unwrap().id, "2");
        assert!(!thread.subscribed());

        drop((thread, same));
        assert!(threads.get("1").is_none());
        threads.remove_expired();
        assert!(threads.threads.is_empty());
    }

    #[test]
    fn a_reply_to_an_unknown_message_has_no_thread() {
        let context =
            Threads::default().context(&reply("a", "gone", "gone", "b"), "me", true, message);
        assert!(context.thread.is_none() && context.parent.is_none());
    }

    #[test]
    fn taking_part_subscribes_unless_the_user_left() {
        let subscribed = |sender, parent, auto| {
            let mut threads = Threads::default();
            let irc = reply(sender, "1", "1", parent);
            let thread = threads.context(&irc, "me", auto, message).thread.unwrap();
            let subscribed = thread.subscribed();
            thread.mark_unsubscribed();
            threads.context(&irc, "me", auto, message);
            assert!(thread.unsubscribed());
            subscribed
        };
        assert!(subscribed("me", "b", true));
        assert!(subscribed("a", "me", true));
        assert!(!subscribed("a", "b", true));
        assert!(!subscribed("me", "me", false));
    }
}
