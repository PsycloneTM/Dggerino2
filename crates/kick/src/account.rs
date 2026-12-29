// SPDX-License-Identifier: MIT
//! Kick accounts: signing in (`KickLoginPage`), keeping the token fresh (`KickAccount`) and the
//! entries below `/kickAccounts`, which are those of the C++.
//!
//! Kick only gives tokens to a program that has a client secret. So either a public proxy adds
//! its own, and sees the sign-in, or the user brings the secret of their own developer
//! application.

use chat_net::digest::{random_base64url, sha256_base64url};
use chat_net::http_server::{HttpResponse, HttpServer};
use chat_net::{NetworkClient, NetworkRequestType, NetworkResult};
use jiff::Timestamp;
use serde_json::{Map, Value, json};
use tokio::sync::mpsc::unbounded_channel;
use url::Url;
use url::form_urlencoded::Serializer;

/// Where Kick sends the browser back. A developer application must list it.
pub const REDIRECT_URI: &str = "http://localhost:38275";
/// The port of [`REDIRECT_URI`].
pub const REDIRECT_PORT: u16 = 38275;
/// The public proxy that the C++ offers.
pub const PROXY: &str = "https://c7-auth.nerixyz.de";
/// The application that the proxy holds the secret of.
pub const PROXY_CLIENT_ID: &str = "01KEBZBHCX3DKEJ0KRQBDNT05B";

const SCOPES: &str = "user:read channel:read channel:write chat:write moderation:ban \
                      moderation:chat_message:manage";
/// A token this close to its end is renewed before it is used, in seconds.
const RENEW_BEFORE: i64 = 180;
const DONE: &str = "You can close this tab now.";
/// Takes the code out of the address bar, as the C++ does.
const RELOAD: &str = "<!DOCTYPE html><html><head></head><body><script>location.search='?done=1'\
                      </script></body></html>";

/// Which of the two ways to get a token.
#[derive(Clone, PartialEq, Eq)]
pub enum Method {
    /// Through [`PROXY`].
    Proxy,
    /// With the user's own developer application.
    Own {
        /// Its id.
        client_id: String,
        /// Its secret.
        client_secret: String,
    },
}

impl std::fmt::Debug for Method {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Proxy => "Proxy",
            Self::Own { .. } => "Own",
        })
    }
}

/// The addresses that are asked.
#[derive(Debug, Clone)]
pub struct Endpoints {
    /// The page the user signs in on.
    pub authorize: String,
    /// Gives tokens to the user's own application.
    pub token: String,
    /// The proxy, whose tokens come from `/oauth/token`.
    pub proxy: String,
    /// The public API.
    pub api: String,
    /// The site's channel descriptions, which name an account's number.
    pub channels: String,
    /// Where the browser's answer is waited for; 0 takes any free port.
    pub port: u16,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            authorize: "https://id.kick.com/oauth/authorize".to_owned(),
            token: "https://id.kick.com/oauth/token".to_owned(),
            proxy: PROXY.to_owned(),
            api: "https://api.kick.com/public/v1".to_owned(),
            channels: crate::api::CHANNELS.to_owned(),
            port: REDIRECT_PORT,
        }
    }
}

/// An account that can send. Its tokens are not shown by `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct Account {
    /// In lower case, as the C++ keeps it.
    pub username: String,
    /// Its number.
    pub user_id: u64,
    /// The application it signed in to.
    pub client_id: String,
    /// The secret of the user's own application, or empty.
    pub client_secret: String,
    /// The proxy it signed in through, or empty.
    pub public_proxy: String,
    /// Sent with every request.
    pub auth_token: String,
    /// Gets the next `auth_token`.
    pub refresh_token: String,
    /// When `auth_token` ends, in Unix seconds.
    pub expires_at: i64,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("username", &self.username)
            .field("user_id", &self.user_id)
            .finish_non_exhaustive()
    }
}

impl Account {
    /// Its name below `/kickAccounts`.
    #[must_use]
    pub fn key(&self) -> String {
        format!("uid{}", self.user_id)
    }

    /// Reads an entry of `/kickAccounts`; `None` if something needed is missing.
    #[must_use]
    pub fn from_settings(entry: &Value) -> Option<Self> {
        let text = |name: &str| entry[name].as_str().unwrap_or_default().trim().to_owned();
        let account = Self {
            username: text("username").to_lowercase(),
            user_id: entry["userID"].as_u64().unwrap_or_default(),
            client_id: text("clientID"),
            client_secret: text("clientSecret"),
            public_proxy: text("publicProxy"),
            auth_token: text("authToken"),
            refresh_token: text("refreshToken"),
            // one that can't be read is renewed at once
            expires_at: text("expiresAt")
                .parse::<Timestamp>()
                .map_or(0, Timestamp::as_second),
        };
        let complete = !account.username.is_empty()
            && account.user_id != 0
            && !account.client_id.is_empty()
            && !account.auth_token.is_empty()
            && !account.refresh_token.is_empty()
            && !(account.public_proxy.is_empty() && account.client_secret.is_empty());
        complete.then_some(account)
    }

    /// The fields of its entry.
    #[must_use]
    pub fn to_settings(&self) -> Map<String, Value> {
        let expires = Timestamp::from_second(self.expires_at).unwrap_or(Timestamp::UNIX_EPOCH);
        let fields = [
            ("username", json!(self.username)),
            ("userID", json!(self.user_id)),
            ("clientID", json!(self.client_id)),
            ("clientSecret", json!(self.client_secret)),
            ("publicProxy", json!(self.public_proxy)),
            ("authToken", json!(self.auth_token)),
            ("refreshToken", json!(self.refresh_token)),
            ("expiresAt", json!(expires.to_string())),
        ];
        fields
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect()
    }

    /// Whether the token has to be renewed before it is used at `now`, in Unix seconds.
    #[must_use]
    pub fn is_stale(&self, now: i64) -> bool {
        now + RENEW_BEFORE >= self.expires_at
    }
}

/// What the browser asked of the waiting server.
#[derive(Debug, PartialEq, Eq)]
enum Callback {
    Code(String),
    Done,
    Refused(u16, &'static str),
}

fn callback(target: &str, state: &str) -> Callback {
    let Some((_, query)) = target.split_once('?') else {
        return Callback::Refused(404, "No query");
    };
    let value = |name: &str| {
        url::form_urlencoded::parse(query.as_bytes())
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    if value("done").is_some() {
        return Callback::Done;
    }
    let Some(code) = value("code") else {
        return Callback::Refused(400, "No code");
    };
    if value("state").as_deref() != Some(state) {
        return Callback::Refused(400, "State mismatch!");
    }
    Callback::Code(code)
}

fn failure(result: &NetworkResult) -> String {
    let body = result.parse_json().unwrap_or_default();
    let said = body["error_description"]
        .as_str()
        .or_else(|| body["message"].as_str());
    match said {
        Some(said) => format!("{said} ({})", result.format_error()),
        None => result.format_error(),
    }
}

/// The answer to `request`, if it is not a refusal.
pub(crate) async fn succeed(request: chat_net::RequestBuilder) -> Result<NetworkResult, String> {
    let result = request
        .timeout(20_000)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !result.is_success() {
        return Err(failure(&result));
    }
    Ok(result)
}

async fn answer(request: chat_net::RequestBuilder) -> Result<Value, String> {
    succeed(request)
        .await?
        .parse_json()
        .ok_or_else(|| "Kick's answer could not be read.".to_owned())
}

fn form(network: &NetworkClient, url: &str, fields: &[(&str, &str)]) -> chat_net::RequestBuilder {
    let body = Serializer::new(String::new()).extend_pairs(fields).finish();
    network
        .request(NetworkRequestType::Post, url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body.into_bytes())
}

/// The tokens of an answer, and when the first of them ends.
fn tokens(body: &Value, now: i64) -> Result<(String, String, i64), String> {
    let text = |name: &str| {
        body[name]
            .as_str()
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| "Kick did not give a token.".to_owned())
    };
    let lifetime = &body["expires_in"];
    // sent as a number or as text
    let lifetime = lifetime
        .as_i64()
        .or_else(|| lifetime.as_str().and_then(|text| text.parse().ok()))
        .unwrap_or_default()
        .clamp(0, i64::from(i32::MAX));
    Ok((
        text("access_token")?,
        text("refresh_token")?,
        now + lifetime,
    ))
}

/// Signs in: `open` is given the page to show the user, and the answer of their browser is
/// waited for, for as long as this is not dropped.
///
/// # Errors
/// With what to tell the user.
pub async fn sign_in(
    network: &NetworkClient,
    endpoints: &Endpoints,
    method: Method,
    open: impl FnOnce(Url),
) -> Result<Account, String> {
    let random =
        |length| random_base64url(length).ok_or_else(|| "No random numbers to be had.".to_owned());
    let verifier = random(96)?;
    let state = random(48)?;
    let challenge = sha256_base64url(verifier.as_bytes())
        .ok_or_else(|| "Could not prepare the sign-in.".to_owned())?;
    let (client_id, client_secret, proxy) = match method {
        Method::Proxy => (PROXY_CLIENT_ID.to_owned(), String::new(), &*endpoints.proxy),
        Method::Own {
            client_id,
            client_secret,
        } => (client_id, client_secret, ""),
    };

    let server = HttpServer::bind(endpoints.port).await.map_err(|error| {
        format!(
            "Could not wait for the browser on port {}: {error}",
            endpoints.port
        )
    })?;
    let redirect = match endpoints.port {
        0 => format!("http://localhost:{}", server.local_addr().port()),
        _ => REDIRECT_URI.to_owned(),
    };
    let (heard, mut codes) = unbounded_channel();
    let expected = state.clone();
    server.set_handler(move |target| match callback(target, &expected) {
        Callback::Code(code) => {
            let _ = heard.send(code);
            HttpResponse::new(200, "text/html; charset=utf-8", RELOAD)
        }
        Callback::Done => HttpResponse::text(200, DONE),
        Callback::Refused(status, why) => HttpResponse::text(status, why),
    });

    let page = Url::parse_with_params(
        &endpoints.authorize,
        [
            ("response_type", "code"),
            ("client_id", &client_id),
            ("redirect_uri", &redirect),
            ("scope", SCOPES),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("state", &state),
        ],
    )
    .map_err(|error| error.to_string())?;
    open(page);
    let code = codes
        .recv()
        .await
        .ok_or_else(|| "The sign-in was interrupted.".to_owned())?;

    let mut fields = vec![
        ("grant_type", "authorization_code"),
        ("client_id", &client_id),
        ("redirect_uri", &redirect),
        ("code_verifier", &verifier),
        ("code", &code),
    ];
    let token_url = if proxy.is_empty() {
        fields.push(("client_secret", &client_secret));
        endpoints.token.clone()
    } else {
        format!("{proxy}/oauth/token")
    };
    let given = answer(form(network, &token_url, &fields)).await?;
    let (auth_token, refresh_token, expires_at) = tokens(&given, Timestamp::now().as_second())?;

    let users = network
        .request(NetworkRequestType::Get, &format!("{}/users", endpoints.api))
        .header("Authorization", &format!("Bearer {auth_token}"));
    let users = answer(users).await?;
    let user = &users["data"][0];
    let username = user["name"].as_str().unwrap_or_default().to_lowercase();
    let user_id = user["user_id"].as_u64().unwrap_or_default();
    if username.is_empty() || user_id == 0 {
        return Err("Kick did not say who signed in.".to_owned());
    }
    // the page that reloads is still being served
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    Ok(Account {
        username,
        user_id,
        client_id,
        client_secret,
        public_proxy: proxy.to_owned(),
        auth_token,
        refresh_token,
        expires_at,
    })
}

/// The account with new tokens (`KickAccount::doRefresh`).
///
/// # Errors
/// With what to tell the user.
pub async fn refresh(
    network: &NetworkClient,
    endpoints: &Endpoints,
    account: &Account,
) -> Result<Account, String> {
    let mut fields = vec![
        ("grant_type", "refresh_token"),
        ("client_id", &*account.client_id),
        ("refresh_token", &*account.refresh_token),
    ];
    if !account.client_secret.is_empty() {
        fields.push(("client_secret", &account.client_secret));
    }
    let url = match account.public_proxy.as_str() {
        "" => endpoints.token.clone(),
        proxy => format!("{proxy}/oauth/token"),
    };
    let given = answer(form(network, &url, &fields)).await?;
    let (auth_token, refresh_token, expires_at) = tokens(&given, Timestamp::now().as_second())?;
    Ok(Account {
        auth_token,
        refresh_token,
        expires_at,
        ..account.clone()
    })
}

/// Says `content` in the chat of the channel of `broadcaster` (`KickApi::sendMessage`).
///
/// # Errors
/// With what to tell the user.
pub async fn send_message(
    network: &NetworkClient,
    endpoints: &Endpoints,
    account: &Account,
    broadcaster: u64,
    content: &str,
) -> Result<(), String> {
    let request = network
        .request(NetworkRequestType::Post, &format!("{}/chat", endpoints.api))
        .header("Authorization", &format!("Bearer {}", account.auth_token))
        .json(&json!({
            "broadcaster_user_id": broadcaster,
            "content": content,
            "type": "user",
        }));
    let said = answer(request).await?;
    if said["data"]["is_sent"].as_bool() == Some(true) {
        Ok(())
    } else {
        Err("Message was not sent".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_browser_with_the_state_gets_in() {
        assert_eq!(
            callback("/?code=a%2Bb&state=s", "s"),
            Callback::Code("a+b".to_owned())
        );
        assert_eq!(
            callback("/?code=x&state=other", "s"),
            Callback::Refused(400, "State mismatch!")
        );
        assert_eq!(
            callback("/?state=s", "s"),
            Callback::Refused(400, "No code")
        );
        assert_eq!(
            callback("/favicon.ico", "s"),
            Callback::Refused(404, "No query")
        );
        assert_eq!(callback("/?done=1", "s"), Callback::Done);
    }
}
