// SPDX-License-Identifier: MIT
//! Finding out who a login key belongs to. Port of the check `DggLoginPage` does before it saves
//! an account: connect with the key and read `ME`.

use std::time::Duration;

use serde_json::Value;

use crate::account::DggAccountData;
use crate::message::error_text;
use crate::socket::{DggEvent, DggWebSocket, DggWebSocketConfig, is_plausible_login_key};

/// How long the server gets to say who the key belongs to.
pub const VERIFY_TIMEOUT: Duration = Duration::from_secs(15);

/// Connects to `chat` with `key` and returns the account it belongs to.
///
/// Must be called inside a Tokio runtime.
///
/// # Errors
/// A text for the user: the key can't be sent, the server didn't accept it or refused the
/// connection, or it didn't answer within `timeout`.
pub async fn verify_login_key(
    chat: DggWebSocketConfig,
    key: &str,
    timeout: Duration,
) -> Result<DggAccountData, String> {
    let key = key.trim();
    if !is_plausible_login_key(key) {
        return Err(
            "That doesn't look like a login key. Copy the whole key from the developer page, \
             without spaces."
                .to_owned(),
        );
    }
    let (socket, mut events) = DggWebSocket::start(chat.auth_token(key));
    let answer = tokio::time::timeout(timeout, async {
        while let Some(event) = events.recv().await {
            let DggEvent::Frame(frame) = event else {
                continue;
            };
            match frame.name.as_str() {
                "ME" => return account_from_me(&frame.payload, key),
                "ERR" => return Err(error_text(&frame.payload)),
                _ => {}
            }
        }
        Err("The connection to destiny.gg chat ended.".to_owned())
    })
    .await;
    socket.stop();
    answer.unwrap_or_else(|_| {
        Err("destiny.gg did not answer. Check your connection and try again.".to_owned())
    })
}

/// The account of a logged-in user's `ME`, which is their user object. A guest's has no user.
fn account_from_me(me: &Value, key: &str) -> Result<DggAccountData, String> {
    let nick = me.get("nick").and_then(Value::as_str).unwrap_or_default();
    if nick.is_empty() {
        return Err(
            "destiny.gg did not accept that key. Make sure it is a login key that is still listed \
             on the developer page."
                .to_owned(),
        );
    }
    let user_id = me
        .get("id")
        .and_then(|id| id.as_u64().or_else(|| id.as_str()?.parse().ok()))
        .filter(|id| *id > 0)
        .ok_or("destiny.gg did not say which user the key belongs to.")?;
    Ok(DggAccountData {
        username: nick.to_owned(),
        user_id,
        login_key: key.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn me_names_the_account() {
        let account = account_from_me(&json!({ "nick": "Tester", "id": 7 }), "k").expect("account");
        assert_eq!((account.username.as_str(), account.user_id), ("Tester", 7));
        for me in [json!(null), json!({}), json!({ "nick": "Tester" })] {
            assert!(account_from_me(&me, "k").is_err(), "{me}");
        }
    }
}
