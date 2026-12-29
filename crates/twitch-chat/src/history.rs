// SPDX-License-Identifier: MIT
//! Messages from before the channel was joined, which a third-party service keeps. Ported from
//! `src/providers/recentmessages/`.

use serde_json::Value;
use twitch_irc::IrcMessage;
use url::Url;

/// The usual API. `%1` stands for the channel.
pub const DEFAULT_URL: &str = "https://recent-messages.robotty.de/api/v2/recent-messages/%1";

/// What to load. Times are Unix times in milliseconds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryRequest {
    /// The most messages to load.
    pub limit: u32,
    /// Only messages after this time.
    pub after_ms: Option<i64>,
    /// Only messages before this time.
    pub before_ms: Option<i64>,
}

impl HistoryRequest {
    /// The address to ask. `template` is the `messageHistoryUrl` setting, in which `%1` stands for
    /// the channel. Without one, the usual service is asked.
    pub fn url(&self, template: &str, channel: &str) -> Option<Url> {
        let template = if template.is_empty() {
            DEFAULT_URL
        } else {
            template
        };
        let mut url = Url::parse(&template.replace("%1", channel)).ok()?;
        let has_limit = url.query_pairs().any(|(name, _)| name == "limit");
        {
            let mut query = url.query_pairs_mut();
            if !has_limit {
                query.append_pair("limit", &self.limit.to_string());
            }
            for (name, time) in [("after", self.after_ms), ("before", self.before_ms)] {
                if let Some(time) = time {
                    query.append_pair(name, &time.to_string());
                }
            }
        }
        Some(url)
    }
}

/// The lines in the service's answer.
pub fn parse_history(answer: &Value) -> Vec<IrcMessage> {
    let messages = answer["messages"].as_array().into_iter().flatten();
    messages
        .filter_map(|message| IrcMessage::parse(message.as_str()?).ok())
        .collect()
}

/// Whether the service itself lost its connection for a while.
pub fn has_gaps(answer: &Value) -> bool {
    answer["error_code"] == "channel_not_joined"
}

/// When the service got a message.
pub fn received_ms(message: &IrcMessage) -> Option<i64> {
    let time = message.tags.get("rm-received-ts")?;
    Some(time.parse().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        let request = HistoryRequest {
            limit: 5,
            ..HistoryRequest::default()
        };
        let url = |request: &HistoryRequest, template: &str| {
            request.url(template, "pajlada").unwrap().to_string()
        };
        assert_eq!(
            url(&request, ""),
            "https://recent-messages.robotty.de/api/v2/recent-messages/pajlada?limit=5"
        );
        let request = HistoryRequest {
            after_ms: Some(1),
            before_ms: Some(2),
            ..request
        };
        assert_eq!(
            url(&request, "https://example.com/%1?limit=10&a=b"),
            "https://example.com/pajlada?limit=10&a=b&after=1&before=2"
        );
    }
}
