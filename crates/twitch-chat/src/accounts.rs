// SPDX-License-Identifier: MIT
//! Twitch accounts and logging in. Ported from `src/providers/twitch/TwitchAccount.*`,
//! `TwitchAccountManager.*` and the Twitch parts of `src/widgets/dialogs/LoginDialog.cpp`.
//!
//! The application saves the accounts. This module reads and writes the C++ app's `/accounts`
//! settings.

use std::collections::HashSet;
use std::fmt;

use serde_json::{Map, Value, json};
use twitch_helix::{ErrorKind, HelixError};
use twitch_irc::connection::ANONYMOUS_USERNAME;

/// Where the user logs in. The page gives login info to copy.
pub const LOGIN_URL: &str = "https://chatterino.com/client_login";

/// The permissions that the application needs.
pub const AUTH_SCOPES: &[&str] = &[
    "channel:moderate",
    "channel:read:redemptions",
    "chat:edit",
    "chat:read",
    "whispers:read",
    "channel:edit:commercial",
    "clips:edit",
    "channel:manage:broadcast",
    "user:read:blocked_users",
    "user:manage:blocked_users",
    "moderator:manage:automod",
    "channel:manage:raids",
    "channel:manage:polls",
    "channel:read:polls",
    "channel:manage:predictions",
    "channel:read:predictions",
    "moderator:manage:announcements",
    "user:manage:whispers",
    "moderator:manage:banned_users",
    "moderator:manage:chat_messages",
    "user:manage:chat_color",
    "moderator:manage:chat_settings",
    "channel:manage:moderators",
    "channel:manage:vips",
    "moderator:read:chatters",
    "moderator:manage:shield_mode",
    "moderator:manage:shoutouts",
    "user:read:moderated_channels",
    "user:read:chat",
    "user:write:chat",
    "user:read:emotes",
    "moderator:manage:warnings",
    "user:read:follows",
    "moderator:manage:blocked_terms",
    "moderator:manage:unban_requests",
    "moderator:read:moderators",
    "moderator:read:vips",
    "moderator:read:suspicious_users",
    "moderator:read:followers",
    "moderator:manage:suspicious_users",
];

/// An account.
#[derive(Clone, PartialEq, Eq)]
pub struct TwitchAccount {
    /// The name.
    pub username: String,
    /// The user's ID. Empty for the anonymous account.
    pub user_id: String,
    /// The ID of the application that the token is for.
    pub client_id: String,
    /// The token. It is saved as plain text, as in C++. Never log it.
    pub oauth_token: String,
}

/// The anonymous account, which can only read.
impl Default for TwitchAccount {
    fn default() -> Self {
        Self {
            username: ANONYMOUS_USERNAME.to_owned(),
            user_id: String::new(),
            client_id: String::new(),
            oauth_token: String::new(),
        }
    }
}

impl fmt::Debug for TwitchAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TwitchAccount")
            .field("username", &self.username)
            .field("user_id", &self.user_id)
            .finish_non_exhaustive()
    }
}

impl TwitchAccount {
    /// Whether nobody is logged in.
    pub fn is_anonymous(&self) -> bool {
        self.username == ANONYMOUS_USERNAME
    }

    /// Whether `name` is this user's, in any case.
    pub fn is_named(&self, name: &str) -> bool {
        self.username.to_lowercase() == name.to_lowercase()
    }

    /// Reads the login info that the website gives (`BasicLoginWidget`).
    pub fn from_login_info(text: &str) -> Self {
        let mut account = Self {
            username: String::new(),
            ..Self::default()
        };
        for parameter in text.split(';') {
            let mut parts = parameter.split('=');
            let (Some(key), Some(value), None) = (parts.next(), parts.next(), parts.next()) else {
                continue;
            };
            match key {
                "oauth_token" => value.clone_into(&mut account.oauth_token),
                "client_id" => value.clone_into(&mut account.client_id),
                "username" => value.clone_into(&mut account.username),
                "user_id" => value.clone_into(&mut account.user_id),
                _ => {}
            }
        }
        account
    }

    /// What is missing for a login, to tell the user (`logInWithCredentials`).
    pub fn missing(&self) -> Vec<&'static str> {
        [
            (&self.user_id, "Missing user ID"),
            (&self.username, "Missing username"),
            (&self.client_id, "Missing Client ID"),
            (&self.oauth_token, "Missing OAuth Token"),
        ]
        .into_iter()
        .filter_map(|(value, error)| value.is_empty().then_some(error))
        .collect()
    }

    /// `None` if something is missing.
    fn from_settings(entry: &Value) -> Option<Self> {
        let text = |key: &str| entry[key].as_str().unwrap_or_default().trim().to_owned();
        let account = Self {
            username: text("username"),
            user_id: text("userID"),
            client_id: text("clientID"),
            oauth_token: text("oauthToken"),
        };
        account.missing().is_empty().then_some(account)
    }

    fn to_settings(&self) -> Value {
        json!({
            "username": self.username,
            "userID": self.user_id,
            "clientID": self.client_id,
            "oauthToken": self.oauth_token,
        })
    }
}

/// What [`AccountManager::add`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddResponse {
    /// It was there already.
    AlreadyExists,
    /// It was there with another token. If it is the current one, connect again.
    Updated,
    /// It is new.
    Added,
}

/// What Twitch said about a login, see [`AccountManager::validated`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Validation {
    /// The user has another name now, so the settings have to be saved.
    pub renamed: bool,
    /// The permissions that the login lacks, as a list to show. Empty if there are none.
    pub missing_scopes: String,
}

/// The accounts, and which one is used.
#[derive(Debug, Clone, Default)]
pub struct AccountManager {
    accounts: Vec<TwitchAccount>,
    /// The name in the settings. It can be that of an account that is gone.
    current: String,
    anonymous: TwitchAccount,
}

impl AccountManager {
    /// Reads `/accounts`. Incomplete accounts are skipped.
    pub fn load(settings: &Value) -> Self {
        let mut manager = Self::default();
        for (key, entry) in settings.as_object().into_iter().flatten() {
            if key == "current" {
                entry
                    .as_str()
                    .unwrap_or_default()
                    .clone_into(&mut manager.current);
            } else if let Some(account) = TwitchAccount::from_settings(entry) {
                manager.add(account);
            }
        }
        manager
    }

    /// What to save as `/accounts`.
    pub fn to_settings(&self) -> Value {
        let mut settings = Map::new();
        settings.insert("current".to_owned(), self.current.as_str().into());
        for account in &self.accounts {
            settings.insert(format!("uid{}", account.user_id), account.to_settings());
        }
        settings.into()
    }

    /// The accounts, sorted by name.
    pub fn accounts(&self) -> &[TwitchAccount] {
        &self.accounts
    }

    /// The account that is used.
    pub fn current(&self) -> &TwitchAccount {
        self.find(&self.current).unwrap_or(&self.anonymous)
    }

    /// Uses the account with this name, or none if there is no such account.
    pub fn set_current(&mut self, username: &str) {
        username.clone_into(&mut self.current);
    }

    /// The account with this name.
    pub fn find(&self, username: &str) -> Option<&TwitchAccount> {
        self.accounts.iter().find(|one| one.is_named(username))
    }

    /// Adds an account, or takes its token if it is there.
    pub fn add(&mut self, account: TwitchAccount) -> AddResponse {
        let mut known = self.accounts.iter_mut();
        let Some(known) = known.find(|one| one.is_named(&account.username)) else {
            self.accounts.push(account);
            self.accounts.sort_by(|a, b| a.username.cmp(&b.username));
            return AddResponse::Added;
        };
        if (&known.client_id, &known.oauth_token) == (&account.client_id, &account.oauth_token) {
            return AddResponse::AlreadyExists;
        }
        known.client_id = account.client_id;
        known.oauth_token = account.oauth_token;
        AddResponse::Updated
    }

    /// Removes an account. Nobody is logged in if it was the current one.
    pub fn remove(&mut self, username: &str) {
        let Some(index) = self.accounts.iter().position(|one| one.is_named(username)) else {
            return;
        };
        let removed = self.accounts.remove(index);
        if removed.username == self.current {
            self.current.clear();
        }
    }

    /// Takes the answer to [`twitch_helix::Helix::validate_token`] for the account with this ID
    /// (`checkMissingScopes`).
    pub fn validated(&mut self, user_id: &str, answer: &Value) -> Validation {
        let login = answer["login"].as_str().unwrap_or_default();
        let is_current = self.current().user_id == user_id;
        let mut accounts = self.accounts.iter_mut();
        let account = accounts.find(|one| one.user_id == user_id);
        let account = account.filter(|one| !login.is_empty() && !one.is_named(login));
        let renamed = account.is_some();
        if let Some(account) = account {
            login.clone_into(&mut account.username);
            if is_current {
                login.clone_into(&mut self.current);
            }
        }
        Validation {
            renamed,
            missing_scopes: missing_scopes(&answer["scopes"]),
        }
    }
}

fn missing_scopes(granted: &Value) -> String {
    let granted = granted.as_array().into_iter().flatten();
    let granted: HashSet<&str> = granted.filter_map(Value::as_str).collect();
    let missing = AUTH_SCOPES.iter().filter(|scope| !granted.contains(*scope));
    missing.copied().collect::<Vec<_>>().join(", ")
}

/// Why a message that AutoMod held could not be allowed or denied (`autoModAllow`,
/// `autoModDeny`).
pub fn automod_error(allow: bool, error: &HelixError) -> String {
    let action = if allow { "allow" } else { "deny" };
    let reason = match error.kind {
        ErrorKind::MessageAlreadyProcessed => "message has already been processed.",
        ErrorKind::UserNotAuthenticated => "you need to re-authenticate.",
        ErrorKind::UserNotAuthorized => "you don't have permission to perform that action",
        ErrorKind::MessageNotFound => "target message not found.",
        _ => "an unknown error occurred.",
    };
    format!("Failed to {action} AutoMod message - {reason}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(username: &str, user_id: &str, token: &str) -> TwitchAccount {
        TwitchAccount {
            username: username.into(),
            user_id: user_id.into(),
            client_id: "client".into(),
            oauth_token: token.into(),
        }
    }

    #[test]
    fn settings_round_trip() {
        let settings = json!({
            "current": "Forsen",
            "uid1": {"username": "nymn", "userID": "1", "clientID": "client", "oauthToken": "a"},
            "uid2": {"username": "forsen", "userID": "2", "clientID": "client", "oauthToken": "b"},
        });
        let manager = AccountManager::load(&settings);
        assert_eq!(manager.current().user_id, "2");
        let names: Vec<_> = manager.accounts().iter().map(|one| &one.username).collect();
        assert_eq!(names, ["forsen", "nymn"]);
        assert_eq!(manager.to_settings(), settings);
    }

    #[test]
    fn incomplete_accounts_are_skipped() {
        let settings = json!({
            "current": "nymn",
            "uid1": {"username": "nymn", "userID": "1", "clientID": " ", "oauthToken": "a"},
        });
        let manager = AccountManager::load(&settings);
        assert!(manager.accounts().is_empty());
        assert!(manager.current().is_anonymous());
    }

    #[test]
    fn adding_and_removing() {
        let mut manager = AccountManager::default();
        assert_eq!(manager.add(account("nymn", "1", "a")), AddResponse::Added);
        let same = manager.add(account("NymN", "1", "a"));
        assert_eq!(same, AddResponse::AlreadyExists);
        assert_eq!(manager.add(account("nymn", "1", "b")), AddResponse::Updated);
        manager.set_current("nymn");
        assert_eq!(manager.current().oauth_token, "b");
        manager.remove("NYMN");
        assert!(manager.current().is_anonymous());
        assert_eq!(manager.to_settings(), json!({"current": ""}));
    }

    #[test]
    fn login_info() {
        let text = "username=nymn;user_id=1;client_id=client;oauth_token=a;new=1;broken";
        let read = TwitchAccount::from_login_info(text);
        assert_eq!(read, account("nymn", "1", "a"));
        assert!(read.missing().is_empty());
        let missing = TwitchAccount::from_login_info("something else").missing();
        assert_eq!(
            missing,
            [
                "Missing user ID",
                "Missing username",
                "Missing Client ID",
                "Missing OAuth Token"
            ]
        );
    }

    #[test]
    fn validation() {
        let mut manager = AccountManager::default();
        manager.add(account("old", "1", "a"));
        manager.set_current("old");
        let scopes: Vec<_> = AUTH_SCOPES[2..].to_vec();
        let answer = json!({"login": "new", "scopes": scopes});
        let validation = manager.validated("1", &answer);
        assert!(validation.renamed);
        let missing = "channel:moderate, channel:read:redemptions";
        assert_eq!(validation.missing_scopes, missing);
        assert_eq!(manager.current().username, "new");
        let answer = json!({"login": "NEW", "scopes": AUTH_SCOPES});
        assert_eq!(manager.validated("1", &answer), Validation::default());
    }

    #[test]
    fn the_token_is_not_shown() {
        assert!(!format!("{:?}", account("nymn", "1", "secret")).contains("secret"));
    }
}
