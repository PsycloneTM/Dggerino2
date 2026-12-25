// SPDX-License-Identifier: MIT
//! The made-up load of the performance check: `DGG_STRESS` messages a second saying
//! `DGG_STRESS_TEXT`. They go through the same parsing and building as messages from the server,
//! and are only shown here.

use std::time::Duration;

/// How often messages are made.
pub(super) const TICK: Duration = Duration::from_millis(20);

/// The made-up users. Messages of one user in a row would look alike.
const NICKS: u64 = 50;

pub(super) struct Load {
    text: String,
    /// Messages a second.
    rate: f64,
    /// Messages still to make, fractions included.
    due: f64,
    made: u64,
}

impl Load {
    /// `None` unless both variables are set.
    pub(super) fn from_env() -> Option<Self> {
        let rate = std::env::var("DGG_STRESS").ok()?.parse().ok()?;
        Self::new(std::env::var("DGG_STRESS_TEXT").ok()?, rate)
    }

    fn new(text: String, rate: f64) -> Option<Self> {
        (rate > 0.0 && !text.trim().is_empty()).then(|| Self {
            text,
            rate: f64::min(rate, 5000.0),
            due: 0.0,
            made: 0,
        })
    }

    /// The `MSG` frames of one tick, at `now_ms`.
    pub(super) fn frames(&mut self, now_ms: i64) -> Vec<String> {
        self.due += self.rate * TICK.as_secs_f64();
        let mut frames = Vec::new();
        while self.due >= 1.0 {
            self.due -= 1.0;
            self.made += 1;
            let payload = serde_json::json!({
                "nick": format!("stress{}", self.made % NICKS),
                "features": ["subscriber"],
                // apart, so that no two messages count as the same one
                "timestamp": now_ms + i64::try_from(self.made % 1000).unwrap_or(0),
                "data": self.text,
            });
            frames.push(format!("MSG {payload}"));
        }
        frames
    }
}

#[cfg(test)]
mod tests {
    use super::Load;

    #[test]
    fn makes_frames_at_the_rate() {
        let mut load = Load::new("PEPE \"x\"".to_owned(), 100.0).unwrap();
        let made: Vec<String> = (0..50).flat_map(|_| load.frames(1_000)).collect();
        assert!((99..=100).contains(&made.len()), "{}", made.len());
        let frame = dgg::parse_frame(made[0].as_bytes()).unwrap();
        assert_eq!(frame.payload["data"], "PEPE \"x\"");
        assert_ne!(made[0], made[1]);
    }

    #[test]
    fn needs_a_rate_and_a_text() {
        assert!(Load::new("PEPE".to_owned(), 0.0).is_none());
        assert!(Load::new("  ".to_owned(), 10.0).is_none());
    }
}
