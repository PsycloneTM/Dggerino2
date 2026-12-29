// SPDX-License-Identifier: MIT
//! How fast messages may be sent to a channel (`KickChannel::checkMessageRatelimit`).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Messages are counted over this long.
const WINDOW: Duration = Duration::from_secs(5);
/// How long the same warning is not repeated.
const WARN_AGAIN: Duration = Duration::from_secs(30);

/// Which limits apply to the user in the channel now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Limits {
    /// The streamer, a moderator or a VIP.
    pub elevated: bool,
    /// The channel is in slow mode.
    pub slow: bool,
}

impl Limits {
    fn burst(self) -> usize {
        if self.elevated { 20 } else { 5 }
    }

    fn interval(self) -> Duration {
        Duration::from_millis(match self {
            Self { elevated: true, .. } => 50,
            Self { slow: true, .. } => 500,
            Self { .. } => 100,
        })
    }
}

/// The messages sent to one channel lately.
#[derive(Debug, Default)]
pub struct SendLimit {
    sent: VecDeque<Instant>,
    warned_speed: Option<Instant>,
    warned_amount: Option<Instant>,
}

impl SendLimit {
    /// Counts a message sent at `now`.
    ///
    /// # Errors
    /// If it must not be sent, with what to tell the user, or `None` if that was said lately.
    pub fn check(&mut self, now: Instant, limits: Limits) -> Result<(), Option<&'static str>> {
        if (self.sent.back()).is_some_and(|&last| last + limits.interval() > now) {
            let text = "You are sending messages too quickly.";
            return Err(warn(&mut self.warned_speed, now).then_some(text));
        }
        while (self.sent.front()).is_some_and(|&first| first + WINDOW < now) {
            self.sent.pop_front();
        }
        if self.sent.len() >= limits.burst() {
            let text = "You are sending too many messages.";
            return Err(warn(&mut self.warned_amount, now).then_some(text));
        }
        self.sent.push_back(now);
        Ok(())
    }
}

/// Whether to warn at `now`, which is then remembered.
fn warn(last: &mut Option<Instant>, now: Instant) -> bool {
    let due = last.is_none_or(|last| last + WARN_AGAIN < now);
    if due {
        *last = Some(now);
    }
    due
}

#[cfg(test)]
mod tests {
    use super::*;

    const NORMAL: Limits = Limits {
        elevated: false,
        slow: false,
    };
    const ELEVATED: Limits = Limits {
        elevated: true,
        slow: true,
    };
    const SLOW: Limits = Limits {
        elevated: false,
        slow: true,
    };

    #[test]
    fn messages_keep_their_distance() {
        for (limits, millis) in [(NORMAL, 100), (ELEVATED, 50), (SLOW, 500)] {
            let start = Instant::now();
            let mut limit = SendLimit::default();
            assert_eq!(limit.check(start, limits), Ok(()));
            let early = start + Duration::from_millis(millis - 1);
            let text = "You are sending messages too quickly.";
            assert_eq!(limit.check(early, limits), Err(Some(text)));
            let on_time = start + Duration::from_millis(millis);
            assert_eq!(limit.check(on_time, limits), Ok(()));
        }
    }

    #[test]
    fn a_burst_has_an_end() {
        for (limits, burst) in [(NORMAL, 5), (ELEVATED, 20)] {
            let start = Instant::now();
            let mut limit = SendLimit::default();
            let at = |index: u32| start + Duration::from_millis(100) * index;
            for index in 0..burst {
                assert_eq!(limit.check(at(index), limits), Ok(()));
            }
            let text = "You are sending too many messages.";
            assert_eq!(limit.check(at(burst), limits), Err(Some(text)));
            // the first one counts for five seconds
            assert_eq!(limit.check(start + WINDOW, limits), Err(None));
            let later = start + WINDOW + Duration::from_millis(1);
            assert_eq!(limit.check(later, limits), Ok(()));
        }
    }

    #[test]
    fn a_warning_is_not_repeated_for_half_a_minute() {
        let start = Instant::now();
        let mut limit = SendLimit::default();
        let mut warned = |after: Duration| {
            let _ = limit.check(start + after, NORMAL);
            limit.check(start + after, NORMAL).expect_err("too quick")
        };
        assert!(warned(Duration::ZERO).is_some());
        assert!(warned(Duration::from_secs(30)).is_none());
        assert!(warned(Duration::from_secs(31)).is_some());
    }
}
