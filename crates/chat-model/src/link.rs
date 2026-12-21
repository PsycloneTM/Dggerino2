// SPDX-License-Identifier: MIT
//! Clickable link targets (port of `messages/Link`).

/// What a [`Link`] does when activated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LinkType {
    /// No action.
    #[default]
    None,
    /// Open a URL.
    Url,
    /// Show user info.
    UserInfo,
    /// Open a whisper to the user.
    UserWhisper,
    /// Insert text into the input box.
    InsertText,
    /// Run a user action.
    UserAction,
    /// Allow an AutoMod-held message.
    AutoModAllow,
    /// Deny an AutoMod-held message.
    AutoModDeny,
    /// Open the accounts page.
    OpenAccountsPage,
    /// Jump to a channel.
    JumpToChannel,
    /// Reconnect.
    Reconnect,
    /// Copy the value to the clipboard.
    CopyToClipboard,
    /// Reply to a message.
    ReplyToMessage,
    /// View a reply thread.
    ViewThread,
    /// Jump to a message.
    JumpToMessage,
}

/// A link target: an action plus its value.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Link {
    /// The action.
    pub kind: LinkType,
    /// The action's argument (URL, user name, text, ...).
    pub value: String,
}

impl Link {
    /// Creates a link.
    pub fn new(kind: LinkType, value: impl Into<String>) -> Self {
        Self {
            kind,
            value: value.into(),
        }
    }

    /// True unless the type is [`LinkType::None`].
    pub fn is_valid(&self) -> bool {
        self.kind != LinkType::None
    }

    /// True for [`LinkType::Url`].
    pub fn is_url(&self) -> bool {
        self.kind == LinkType::Url
    }
}
