// SPDX-License-Identifier: MIT
//! The state of the poll banner above the chat (`widgets/splits/DggPollBanner.cpp`).

use std::time::{Duration, Instant};

use dgg::DggPoll;

/// "Destiny.gg poll size" (`/x-dggerino/poll-size`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum PollSize {
    Small,
    Medium,
    #[default]
    Large,
}

/// What depends on the size, before the UI scale.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PollMetrics {
    /// Scale of the text of the question and the options.
    pub text_factor: f32,
    /// Gap between two rows.
    pub gap: f32,
    /// Padding above and below the text of a row.
    pub row_padding: f32,
    /// Padding left and right of it.
    pub text_padding: f32,
    /// Font size of the header in points.
    pub header_points: f32,
    /// Font size of the options in points.
    pub option_points: f32,
    /// Side of the button that folds the options away.
    pub close_size: f32,
}

impl PollSize {
    /// The saved name, in any case. Large for anything else.
    pub fn from_name(name: &str) -> Self {
        if name.eq_ignore_ascii_case("Small") {
            Self::Small
        } else if name.eq_ignore_ascii_case("Medium") {
            Self::Medium
        } else {
            Self::Large
        }
    }

    /// `metricsFor`.
    pub fn metrics(self) -> PollMetrics {
        let (text_factor, gap, row_padding, text_padding) = match self {
            Self::Small => (0.8, 1.0, 4.0, 4.0),
            Self::Medium => (0.9, 2.0, 6.0, 5.0),
            Self::Large => (1.0, 2.0, 8.0, 6.0),
        };
        let (header_points, option_points, close_size) = match self {
            Self::Small => (8.0, 8.5, 22.0),
            Self::Medium => (8.75, 9.25, 25.0),
            Self::Large => (9.5, 10.0, 28.0),
        };
        PollMetrics {
            text_factor,
            gap,
            row_padding,
            text_padding,
            header_points,
            option_points,
            close_size,
        }
    }
}

/// How long an ended poll stays on screen.
const END_VISIBLE: Duration = Duration::from_secs(7);

/// Which poll is shown, and for how long.
#[derive(Debug, Default)]
pub(crate) struct PollState {
    poll: Option<DggPoll>,
    /// Only a poll that was seen running shows its result.
    saw_running: bool,
    ended_at: Option<Instant>,
    /// The options are folded away.
    pub collapsed: bool,
    /// Seconds left as last shown.
    seconds: i64,
}

impl PollState {
    /// The poll of the channel changed.
    pub fn set(&mut self, poll: Option<DggPoll>, now: Instant) {
        if self.poll.as_ref().map(|old| &old.id) != poll.as_ref().map(|new| &new.id) {
            self.saw_running = false;
            self.ended_at = None;
            self.collapsed = false;
        }
        match &poll {
            Some(poll) if !poll.ended => {
                self.saw_running = true;
                self.ended_at = None;
                self.seconds = seconds_left(poll);
            }
            Some(_) if self.saw_running => {
                self.ended_at.get_or_insert(now);
            }
            _ => {}
        }
        self.poll = poll;
    }

    /// The poll to draw, if any.
    pub fn shown(&self) -> Option<&DggPoll> {
        self.poll
            .as_ref()
            .filter(|poll| self.saw_running && (!poll.ended || self.ended_at.is_some()))
    }

    /// Seconds left of a running poll.
    pub fn seconds(&self) -> i64 {
        self.seconds
    }

    /// How much of the running poll's time is left, from 1 down to 0.
    pub fn remaining(&self) -> f32 {
        let Some(poll) = self.shown().filter(|poll| !poll.ended) else {
            return 0.0;
        };
        let left = poll
            .ends_at_ms
            .saturating_sub(jiff::Timestamp::now().as_millisecond());
        (left as f32 / poll.duration_ms.max(1) as f32).clamp(0.0, 1.0)
    }

    /// True if the banner has to be drawn again.
    pub fn tick(&mut self, now: Instant) -> bool {
        if let Some(ended) = self.ended_at {
            if now.duration_since(ended) < END_VISIBLE {
                return false;
            }
            self.ended_at = None;
            self.saw_running = false;
            return true;
        }
        let Some(poll) = self.shown() else {
            return false;
        };
        if poll.ended {
            return false;
        }
        // Every time, for the countdown bar.
        self.seconds = seconds_left(poll);
        true
    }
}

fn seconds_left(poll: &DggPoll) -> i64 {
    let now = jiff::Timestamp::now().as_millisecond();
    (poll
        .ends_at_ms
        .saturating_sub(now)
        .max(0)
        .saturating_add(999))
        / 1000
}

/// All the votes: what the shares are a share of.
pub(crate) fn all_votes(poll: &DggPoll) -> i64 {
    let sum = poll
        .totals
        .iter()
        .fold(0_i64, |sum, &t| sum.saturating_add(t));
    poll.votes_cast.max(sum)
}

/// The first words of the banner, before the name of who started the poll.
pub(crate) fn title(poll: &DggPoll) -> &'static str {
    match (poll.hidden, poll.weighted) {
        (false, false) => "Poll started by",
        (false, true) => "Sub-weighted poll started by",
        (true, false) => "Hidden poll started by",
        (true, true) => "Hidden sub-weighted poll started by",
    }
}

/// "1 vote", "2 votes".
pub(crate) fn votes_text(votes: i64) -> String {
    if votes == 1 {
        "1 vote".to_owned()
    } else {
        format!("{votes} votes")
    }
}
