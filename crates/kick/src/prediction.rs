// SPDX-License-Identifier: MIT
//! Predictions: what viewers bet points on (`KickPrediction.cpp`).

use serde_json::Value;

use crate::time::parse_iso8601_ms;

/// How long one that ended stays, in milliseconds.
const FINISHED_LINGER: i64 = 30_000;
/// How long one waits for its result.
const LOCKED_LINGER: i64 = 15 * 60_000;

/// How far a prediction has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Votes are taken.
    Active,
    /// Votes are no longer taken.
    Locked,
    /// It has a winner.
    Resolved,
    /// Points were given back.
    Cancelled,
    /// Something Kick has added since.
    Unknown,
}

/// One thing to bet on.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// Its id.
    pub id: String,
    /// What it says.
    pub title: String,
    /// Points bet on it.
    pub points: u64,
    /// How many people bet on it.
    pub voters: u64,
    /// What a bet returns, or 0 while there are none.
    pub return_rate: f64,
}

/// A prediction as last heard of.
#[derive(Debug, Clone, PartialEq)]
pub struct Prediction {
    /// Its id.
    pub id: String,
    /// The question.
    pub title: String,
    /// How far it is.
    pub state: State,
    /// What can be bet on.
    pub outcomes: Vec<Outcome>,
    /// The outcome that won, or empty.
    pub winner: String,
    /// When votes end, in Unix milliseconds.
    pub voting_ends_ms: Option<i64>,
    updated_ms: Option<i64>,
    locked_ms: Option<i64>,
}

impl Prediction {
    /// Reads the data of `PredictionCreated` and `PredictionUpdated`.
    #[must_use]
    pub fn from_event(data: &Value) -> Option<Self> {
        let raw = &data["prediction"];
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let time = |name: &str| raw[name].as_str().and_then(parse_iso8601_ms);
        let outcomes: Vec<Outcome> = raw["outcomes"]
            .as_array()?
            .iter()
            .map(|outcome| Outcome {
                id: text(&outcome["id"]),
                title: text(&outcome["title"]),
                points: outcome["total_vote_amount"].as_u64().unwrap_or_default(),
                voters: outcome["vote_count"].as_u64().unwrap_or_default(),
                return_rate: outcome["return_rate"].as_f64().unwrap_or_default(),
            })
            .collect();
        let id = text(&raw["id"]);
        if id.is_empty() || outcomes.is_empty() {
            return None;
        }
        let seconds = raw["duration"].as_i64().filter(|&seconds| seconds > 0);
        Some(Self {
            id,
            title: text(&raw["title"]),
            state: match raw["state"].as_str() {
                Some("ACTIVE") => State::Active,
                Some("LOCKED") => State::Locked,
                Some("RESOLVED") => State::Resolved,
                Some("CANCELLED") => State::Cancelled,
                _ => State::Unknown,
            },
            outcomes,
            winner: text(&raw["winning_outcome_id"]),
            voting_ends_ms: time("created_at")
                .zip(seconds)
                .map(|(created, seconds)| created.saturating_add(seconds.saturating_mul(1000))),
            updated_ms: time("updated_at"),
            locked_ms: time("locked_at"),
        })
    }

    /// When it is no longer shown, in Unix milliseconds. `None` if it always is.
    #[must_use]
    pub fn expires_ms(&self) -> Option<i64> {
        let (from, linger) = match self.state {
            State::Active => (self.voting_ends_ms, LOCKED_LINGER),
            State::Locked => (self.locked_ms.or(self.updated_ms), LOCKED_LINGER),
            State::Resolved | State::Cancelled => (self.updated_ms, FINISHED_LINGER),
            State::Unknown => (None, 0),
        };
        from.map(|from| from.saturating_add(linger))
    }

    /// The points bet on all outcomes.
    #[must_use]
    pub fn points(&self) -> u64 {
        self.outcomes
            .iter()
            .fold(0, |sum, outcome| sum.saturating_add(outcome.points))
    }

    /// Whether `outcome` won.
    #[must_use]
    pub fn won(&self, outcome: &Outcome) -> bool {
        self.state == State::Resolved && outcome.id == self.winner
    }

    /// The line above the question.
    #[must_use]
    pub fn heading(&self) -> String {
        match self.state {
            State::Active | State::Unknown => "Prediction".to_owned(),
            State::Locked => "Prediction · voting closed".to_owned(),
            State::Cancelled => "Prediction · cancelled".to_owned(),
            State::Resolved => match self.outcomes.iter().find(|outcome| self.won(outcome)) {
                Some(winner) => format!("Prediction · {} won", winner.title),
                None => "Prediction · resolved".to_owned(),
            },
        }
    }
}

impl Outcome {
    /// Its share of `points`, from 0 to 1.
    #[must_use]
    pub fn share(&self, points: u64) -> f64 {
        if points == 0 {
            0.0
        } else {
            self.points as f64 / points as f64
        }
    }

    /// `63% · 1,204 voters · 1.59x`.
    #[must_use]
    pub fn summary(&self, points: u64) -> String {
        let mut parts = vec![format!("{:.0}%", (self.share(points) * 100.0).round())];
        if self.voters > 0 {
            let end = if self.voters == 1 { "" } else { "s" };
            let voters = chat_util::helpers::grouped(self.voters);
            parts.push(format!("{voters} voter{end}"));
        }
        if self.return_rate > 0.0 {
            let rate = format!("{:.2}", self.return_rate);
            parts.push(format!(
                "{}x",
                rate.trim_end_matches('0').trim_end_matches('.')
            ));
        }
        parts.join(" · ")
    }
}

/// `02:05` or `1:02:05`, rounded up to whole seconds (`formatCountdown`).
#[must_use]
pub fn countdown(remaining_ms: i64) -> String {
    let seconds = (remaining_ms.max(0) + 999) / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}
