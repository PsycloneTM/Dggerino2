// SPDX-License-Identifier: MIT
//! Commands about the stream, polls and predictions.

use std::time::Duration;

use chat_util::command_line::{Options, split_command};
use chat_util::format_time::format_time_secs;
use chat_util::helpers::{localize_number, parse_duration_to_seconds};
use twitch_helix::{ErrorKind, Game, HelixError, Poll, Prediction, PredictionOutcome};

use super::{Place, TwitchServer, only_in_twitch, reason};
use crate::names::strip_channel_name;

/// Longer descriptions of markers are cut, as Twitch does.
const MARKER_LENGTH: usize = 140;

const POLL_USAGE: &str = "Usage: \"/poll --title \"<title>\" --duration <duration>[time unit] \
    --choice \"<choice1>\" --choice \"<choice2>\" [options...]\" - Creates a poll for users to \
    vote among the defined options. Title may not exceed 60 characters. There must be between \
    two and five poll choices. Duration must be a positive integer; time unit (optional, \
    default=s) must be one of s, m; maximum duration is 30 minutes. Options: --points <points> \
    to allow spending the specified channel points for each additional vote.";
const PREDICTION_USAGE: &str = "Usage: \"/prediction --title \"<title>\" --choice \
    \"<choice1>\" --choice \"<choice2>\" --duration <duration>[time unit]\" - Creates a \
    prediction for users to guess among the defined options. Title may not exceed 45 characters. \
    There must be between two and ten choices. Duration must be a positive integer; time unit \
    (optional, default=s) must be one of s, m; maximum duration is 30 minutes.";
const COMPLETE_USAGE: &str = "Usage: /completeprediction --choice \"<choice>\" or \
    /completeprediction --index <index> - Selects a winner for an outstanding prediction. The \
    choice title must exactly match the wording in the prediction. Alternatively, you may \
    specify the one-based index of the winning outcome.";

/// A poll or prediction to start (`StartUserParticipationAction`).
#[derive(Debug, PartialEq, Eq)]
struct Vote {
    title: String,
    choices: Vec<String>,
    duration: Duration,
    points: u32,
}

impl Vote {
    /// Reads the options. `seconds` is the shortest duration.
    fn parse(args: &[&str], usage: &str, seconds: u64) -> Result<Self, String> {
        const KNOWN: [&[&str]; 4] = [
            &["t", "title"],
            &["d", "duration"],
            &["p", "points"],
            &["c", "choice"],
        ];
        const MAX: u64 = 30 * 60;
        let words = split_command(&args.join(" "));
        let words: Vec<_> = words.iter().map(String::as_str).collect();
        let options = Options::parse(&words, &KNOWN, false);
        let problem = |text: &str| Err(format!("{text} - {usage}"));
        if !options.is_set(0) {
            return problem("Missing title");
        }
        if !options.is_set(1) {
            return problem("Missing duration");
        }
        let duration = parse_duration_to_seconds(options.value(1), 1);
        let duration = u64::try_from(duration).unwrap_or_default();
        if duration == 0 {
            return problem("Invalid duration");
        }
        if !options.is_set(3) {
            return problem("Missing choices");
        }
        let points = match options.value(2).parse::<i32>() {
            _ if !options.is_set(2) => 0,
            Ok(points) => u32::try_from(points).unwrap_or_default(),
            Err(_) => return problem("Invalid points"),
        };
        let choices = options.values(3).into_iter().map(str::to_owned);
        Ok(Self {
            title: options.value(0).to_owned(),
            choices: choices.collect(),
            duration: Duration::from_secs(duration.clamp(seconds, MAX)),
            points,
        })
    }
}

/// The line for a poll that ended.
fn poll_result(poll: &Poll) -> String {
    let title = &poll.title;
    let votes: i64 = poll.choices.iter().map(|choice| choice.votes).sum();
    let most = poll.choices.iter().map(|choice| choice.votes).max();
    let mut winners = poll
        .choices
        .iter()
        .filter(|choice| Some(choice.votes) == most);
    let (Some(winner), 1..) = (winners.next(), votes) else {
        return format!("Poll ended with zero votes: '{title}'");
    };
    if winners.next().is_some() {
        return format!("Poll ended in a draw: '{title}'");
    }
    #[allow(clippy::cast_precision_loss)]
    let percent = 100.0 * winner.votes as f64 / votes as f64;
    let (choice, count) = (&winner.title, winner.votes);
    format!("Ended poll: '{title}' - '{choice}' won with {count} votes ({percent:.1}%)")
}

/// How much was bet, and by how many.
fn bets(prediction: &Prediction) -> (String, String) {
    let points = prediction.outcomes.iter().map(|one| one.channel_points);
    let users = prediction.outcomes.iter().map(|one| one.users);
    (localize_number(points.sum()), localize_number(users.sum()))
}

/// The outcome that a user chose by its name or number.
fn chosen<'a>(
    outcomes: &'a [PredictionOutcome],
    choice: Result<&str, usize>,
) -> Result<&'a PredictionOutcome, String> {
    let count = outcomes.len();
    match choice {
        Err(index) => outcomes.get(index - 1).ok_or_else(|| {
            format!("Specified index ({index}) exceeds the number of outcomes ({count})")
        }),
        Ok(title) => {
            let found = outcomes.iter().find(|outcome| outcome.title == title);
            found.ok_or_else(|| {
                let titles = outcomes
                    .iter()
                    .map(|outcome| format!("'{}'", outcome.title));
                let titles: Vec<_> = titles.collect();
                let titles = titles.join(", ");
                format!("Could not find the desired winner. Options include: {titles}")
            })
        }
    }
}

fn completed_line(prediction: &Prediction) -> Option<String> {
    let outcomes = &prediction.outcomes;
    let mut found = outcomes.iter();
    let winner = found
        .find(|outcome| outcome.id == prediction.winning_outcome_id)
        .or(outcomes.first())?;
    let total: i64 = outcomes.iter().map(|outcome| outcome.channel_points).sum();
    Some(format!(
        "Completed prediction: {} - '{}' won {} points ({} profit) to be distributed among {} \
         users",
        prediction.title,
        winner.title,
        localize_number(total),
        localize_number(total - winner.channel_points),
        localize_number(winner.users)
    ))
}

fn update_error(what: &str, error: &HelixError) -> String {
    let reason = match error.kind {
        ErrorKind::UserNotAuthorized => format!("You must be the broadcaster to set the {what}."),
        ErrorKind::UserMissingScope | ErrorKind::Ratelimited | ErrorKind::Forwarded => {
            reason(error).to_owned()
        }
        _ => format!("An unknown error has occurred ({error})."),
    };
    format!("Failed to set {what} - {reason}")
}

/// The game with the wanted name, else the first.
fn best_game<'a>(games: &'a [Game], name: &str) -> Option<&'a Game> {
    let name = name.to_lowercase();
    let mut exact = games.iter();
    exact
        .find(|game| game.name.to_lowercase() == name)
        .or(games.first())
}

impl<Img: Send + Sync + Clone, Set: Send + Sync + Clone + PartialEq> TwitchServer<Img, Set> {
    // ---- the stream ----

    pub(super) fn set_title(&self, place: &Place<Img, Set>, args: &[&str]) {
        if args.is_empty() {
            return place.say("Usage: /settitle <stream title>");
        }
        let refusal = "Unable to set title of non-Twitch channel.";
        let Some(channel) = self.twitch(place, refusal) else {
            return;
        };
        let (room_id, title) = (channel.room_id(), args.join(" "));
        self.answer(place.clone(), |server| async move {
            let updated = server.helix.update_channel(&room_id, "", "", &title).await;
            let line = match updated {
                Ok(()) => format!("Updated title to {title}"),
                Err(error) => update_error("title", &error),
            };
            Some(line.into())
        });
    }

    pub(super) fn set_game(&self, place: &Place<Img, Set>, args: &[&str]) {
        if args.is_empty() {
            return place.say("Usage: /setgame <stream game>");
        }
        let refusal = "Unable to set game of non-Twitch channel.";
        let Some(channel) = self.twitch(place, refusal) else {
            return;
        };
        let (room_id, name) = (channel.room_id(), args.join(" "));
        self.answer(place.clone(), |server| async move {
            let Ok(games) = server.helix.search_games(&name).await else {
                return Some("Failed to look up game.".to_owned().into());
            };
            let Some(game) = best_game(&games, &name) else {
                return Some("Game not found.".to_owned().into());
            };
            let updated = server
                .helix
                .update_channel(&room_id, &game.id, "", "")
                .await;
            let line = match updated {
                Ok(()) => format!("Updated game to {}", game.name),
                Err(error) => update_error("game", &error),
            };
            Some(line.into())
        });
    }

    pub(super) fn show_uptime(&self, place: &Place<Img, Set>) {
        let refusal = "The /uptime command only works in Twitch Channels.";
        if let Some(channel) = self.twitch(place, refusal) {
            let stream = channel.stream_status();
            place.say(if stream.live {
                &stream.uptime
            } else {
                "Channel is not live."
            });
        }
    }

    pub(super) fn clip(&self, place: &Place<Img, Set>, args: &[&str]) {
        let refusal = "The /clip command only works in Twitch Channels.";
        let Some(channel) = self.twitch(place, refusal) else {
            return;
        };
        let options = Options::parse(args, &[&["d", "duration"]], true);
        let duration = options.is_set(0).then(|| options.value(0).parse::<i32>());
        let Ok(duration) = duration.transpose() else {
            return place.say("Could not parse clip duration to an integer.");
        };
        // Twitch refuses 0 as it does negative numbers.
        let duration = duration.map(|duration| u32::try_from(duration).unwrap_or_default());
        self.create_clip(channel, &options.positional.join(" "), duration);
    }

    pub(super) fn create_marker(&self, place: &Place<Img, Set>, args: &[&str]) {
        let Some(channel) = self.twitch(place, &only_in_twitch("/marker")) else {
            return;
        };
        let refusal = "You need to be logged in to create stream markers!";
        let Some(call) = self.call(channel, refusal) else {
            return;
        };
        if !channel.is_live() {
            return place.say(
                "You can only add stream markers during live streams. Try again when the channel \
                 is live streaming.",
            );
        }
        let description: String = args.join(" ").chars().take(MARKER_LENGTH).collect();
        self.answer(place.clone(), move |server| async move {
            let marker = server
                .helix
                .create_stream_marker(&call.room_id, &description);
            let line = match marker.await {
                Ok(marker) => {
                    let time = format_time_secs(marker.position_seconds, 4);
                    let description = match marker.description.as_str() {
                        "" => String::new(),
                        text => format!(": \"{text}\""),
                    };
                    format!("Successfully added a stream marker at {time}{description}")
                }
                Err(error) => {
                    let reason = match error.kind {
                        ErrorKind::UserNotAuthorized => {
                            "you don't have permission to perform that action."
                        }
                        ErrorKind::UserNotAuthenticated => "you need to re-authenticate.",
                        _ => "an unknown error occurred.",
                    };
                    format!("Failed to create stream marker - {reason}")
                }
            };
            Some(line.into())
        });
    }

    pub(super) fn start_commercial(&self, place: &Place<Img, Set>, args: &[&str]) {
        let Some(channel) = self.twitch(place, &only_in_twitch("/commercial")) else {
            return;
        };
        let Some(length) = args.first() else {
            return place.say(
                "Usage: \"/commercial <length>\" - Starts a commercial with the specified \
                 duration for the current channel. Valid length options are 30, 60, 90, 120, 150, \
                 and 180 seconds.",
            );
        };
        let length = length.parse().unwrap_or_default();
        let refusal = "You must be logged in to use the /commercial command.";
        let Some(call) = self.call(channel, refusal) else {
            return;
        };
        self.answer(place.clone(), move |server| async move {
            let error = match server.helix.start_commercial(&call.room_id, length).await {
                Ok(started) => {
                    let line = format!(
                        "Starting {} second long commercial break. Keep in mind you are still \
                         live and not all viewers will receive a commercial. You may run another \
                         commercial in {} seconds.",
                        started.length, started.retry_after
                    );
                    return Some(line.into());
                }
                Err(error) => error,
            };
            let reason = match error.kind {
                ErrorKind::TokenMustMatchBroadcaster => {
                    "Only the broadcaster of the channel can run commercials."
                }
                ErrorKind::BroadcasterNotStreaming => {
                    "You must be streaming live to run commercials."
                }
                ErrorKind::MissingLengthParameter => {
                    "Command must include a desired commercial break length that is greater than \
                     zero."
                }
                ErrorKind::Ratelimited => {
                    "You must wait until your cooldown period expires before you can run another \
                     commercial."
                }
                ErrorKind::UserMissingScope | ErrorKind::Forwarded => reason(&error),
                _ => &format!("An unknown error has occurred ({error})."),
            };
            Some(format!("Failed to start commercial - {reason}").into())
        });
    }

    pub(super) fn start_raid(&self, place: &Place<Img, Set>, args: &[&str]) {
        let Some(channel) = self.twitch(place, &only_in_twitch("/raid")) else {
            return;
        };
        let Some(target) = args.first() else {
            return place.say(
                "Usage: \"/raid <username>\" - Raid a user. Only the broadcaster can start a \
                 raid.",
            );
        };
        let Some(call) = self.call(channel, "You must be logged in to start a raid!") else {
            return;
        };
        let target = strip_channel_name(target);
        let unknown = format!("Invalid username: {target}");
        self.answer_about(
            place.clone(),
            target,
            unknown,
            move |server, user| async move {
                let started = server.helix.start_raid(&call.room_id, &user.id).await;
                let error = started.err()?;
                let reason = match error.kind {
                    ErrorKind::UserNotAuthorized => "You must be the broadcaster to start a raid.",
                    ErrorKind::CantRaidYourself => "A channel cannot raid itself.",
                    _ => reason(&error),
                };
                Some(format!("Failed to start a raid - {reason}").into())
            },
        );
    }

    pub(super) fn cancel_raid(&self, place: &Place<Img, Set>, args: &[&str]) {
        let Some(channel) = self.twitch(place, &only_in_twitch("/unraid")) else {
            return;
        };
        if !args.is_empty() {
            return place.say(
                "Usage: \"/unraid\" - Cancel the current raid. Only the broadcaster can cancel \
                 the raid.",
            );
        }
        let refusal = "You must be logged in to cancel the raid!";
        let Some(call) = self.call(channel, refusal) else {
            return;
        };
        self.answer(place.clone(), move |server| async move {
            let error = server.helix.cancel_raid(&call.room_id).await.err()?;
            let reason = match error.kind {
                ErrorKind::UserNotAuthorized => "You must be the broadcaster to cancel the raid.",
                ErrorKind::NoRaidPending => "You don't have an active raid.",
                _ => reason(&error),
            };
            Some(format!("Failed to cancel the raid - {reason}").into())
        });
    }

    pub(super) fn send_shoutout(&self, place: &Place<Img, Set>, args: &[&str]) {
        let Some(channel) = self.twitch(place, &only_in_twitch("/shoutout")) else {
            return;
        };
        let refusal = "You must be logged in to send shoutout.";
        let Some(call) = self.call(channel, refusal) else {
            return;
        };
        let Some(target) = args.first() else {
            return place.say(
                "Usage: \"/shoutout <username>\" - Sends a shoutout to the specified twitch user",
            );
        };
        let target = strip_channel_name(target);
        let unknown = format!("Invalid username: {target}");
        self.answer_about(place.clone(), target, unknown, move |server, user| async move {
            let (room_id, user_id) = (&call.room_id, &call.user.user_id);
            let sent = server.helix.send_shoutout(room_id, &user.id, user_id);
            let Err(error) = sent.await else {
                return Some(format!("Sent shoutout to {}", user.login).into());
            };
            let reason = match error.kind {
                ErrorKind::UserIsBroadcaster => {
                    "The broadcaster may not give themselves a Shoutout."
                }
                ErrorKind::BroadcasterNotStreaming => {
                    "The broadcaster is not streaming live or does not have one or more viewers."
                }
                ErrorKind::Unknown => &error.message,
                _ => reason(&error),
            };
            Some(format!("Failed to send shoutout - {reason}").into())
        });
    }

    // ---- polls and predictions ----

    /// `/poll` and `/prediction`.
    pub(super) fn start_vote(&self, place: &Place<Img, Set>, name: &str, args: &[&str]) {
        let refusal = format!("The {name} command only works in Twitch channels");
        let Some(channel) = self.twitch(place, &refusal) else {
            return;
        };
        let is_poll = name == "/poll";
        let vote = if is_poll {
            Vote::parse(args, POLL_USAGE, 10)
        } else {
            Vote::parse(args, PREDICTION_USAGE, 30)
        };
        let vote = match vote {
            Ok(vote) => vote,
            Err(problem) => return place.say(&problem),
        };
        let what = if is_poll { "poll" } else { "prediction" };
        let refusal = format!("You must be logged in to create a {what}!");
        let Some(call) = self.call(channel, &refusal) else {
            return;
        };
        self.answer(place.clone(), move |server| async move {
            let (helix, room_id) = (&server.helix, &call.room_id);
            let choices: Vec<_> = vote.choices.iter().map(String::as_str).collect();
            let (title, duration) = (&vote.title, vote.duration);
            let created = if is_poll {
                let poll = helix.create_poll(room_id, title, &choices, duration, vote.points);
                poll.await
            } else {
                let prediction = helix.create_prediction(room_id, title, &choices, duration);
                prediction.await
            };
            let line = match created {
                Ok(()) => format!("Created {what}: '{title}'"),
                Err(error) => format!("Failed to create {what} - {error}"),
            };
            Some(line.into())
        });
    }

    /// `/endpoll` and `/cancelpoll`.
    pub(super) fn end_poll(&self, place: &Place<Img, Set>, name: &str) {
        let refusal = format!("The {name} command only works in Twitch channels");
        let Some(channel) = self.twitch(place, &refusal) else {
            return;
        };
        let is_cancel = name == "/cancelpoll";
        let verb = if is_cancel { "cancel" } else { "end" };
        let refusal = format!("You must be logged in to {verb} a poll!");
        let Some(call) = self.call(channel, &refusal) else {
            return;
        };
        self.answer(place.clone(), move |server| async move {
            let (helix, room_id) = (&server.helix, &call.room_id);
            let polls = match helix.get_polls(room_id, &[], 1, "").await {
                Ok(polls) => polls,
                Err(error) => return Some(format!("Failed to query polls - {error}").into()),
            };
            let Some(poll) = polls.first() else {
                return Some("Failed to find any polls".to_owned().into());
            };
            if poll.status != "ACTIVE" {
                return Some("Could not find an active poll".to_owned().into());
            }
            let line = match helix.end_poll(room_id, &poll.id, is_cancel).await {
                Ok(poll) if is_cancel => format!("Canceled poll: '{}'", poll.title),
                Ok(poll) => poll_result(&poll),
                Err(error) => format!("Failed to {verb} the poll - {error}"),
            };
            Some(line.into())
        });
    }

    /// `/lockprediction` and `/cancelprediction`.
    pub(super) fn end_prediction(&self, place: &Place<Img, Set>, name: &str) {
        let refusal = format!("The {name} command only works in Twitch channels");
        let Some(channel) = self.twitch(place, &refusal) else {
            return;
        };
        let is_cancel = name == "/cancelprediction";
        let verb = if is_cancel { "cancel" } else { "lock" };
        let refusal = format!("You must be logged in to {verb} a prediction!");
        let Some(call) = self.call(channel, &refusal) else {
            return;
        };
        self.answer(place.clone(), move |server| async move {
            let (helix, room_id) = (&server.helix, &call.room_id);
            let predictions = match helix.get_predictions(room_id, &[], 1, "").await {
                Ok(predictions) => predictions,
                Err(error) => {
                    return Some(format!("Failed to query predictions - {error}").into());
                }
            };
            let Some(prediction) = predictions.first() else {
                return Some("Failed to find any predictions".to_owned().into());
            };
            match (prediction.status.as_str(), is_cancel) {
                ("ACTIVE", _) | ("LOCKED", true) => {}
                ("LOCKED", false) => {
                    let title = &prediction.title;
                    let line = format!("The current prediction is already locked: {title}");
                    return Some(line.into());
                }
                (_, false) => {
                    return Some("Could not find an active prediction".to_owned().into());
                }
                (_, true) => return Some("Could not find an open prediction".to_owned().into()),
            }
            let ended = helix.end_prediction(room_id, &prediction.id, is_cancel, "");
            let line = match ended.await {
                Ok(prediction) => {
                    let ((points, users), title) = (bets(&prediction), &prediction.title);
                    if is_cancel {
                        format!(
                            "Refunded {points} points to {users} users for prediction: '{title}'"
                        )
                    } else {
                        format!(
                            "Locked prediction with {points} points wagered by {users} users: \
                             '{title}'"
                        )
                    }
                }
                Err(error) => format!("Failed to {verb} prediction - {error}"),
            };
            Some(line.into())
        });
    }

    pub(super) fn complete_prediction(&self, place: &Place<Img, Set>, args: &[&str]) {
        const CHOICE: usize = 0;
        const INDEX: usize = 1;
        let refusal = "The /completeprediction command only works in Twitch channels";
        let Some(channel) = self.twitch(place, refusal) else {
            return;
        };
        let words = split_command(&args.join(" "));
        let words: Vec<_> = words.iter().map(String::as_str).collect();
        let options = Options::parse(&words, &[&["c", "choice"], &["i", "index"]], false);
        let problem = |text: &str| place.say(&format!("{text} - {COMPLETE_USAGE}"));
        let choice = match (options.is_set(CHOICE), options.is_set(INDEX)) {
            (true, true) => {
                return problem("You may not specify choice and index simultaneously");
            }
            (false, false) => return problem("You must specify either choice or index"),
            (true, false) => Ok(options.value(CHOICE).to_owned()),
            (false, true) => match options.value(INDEX).parse::<usize>() {
                Ok(index) if index > 0 => Err(index),
                _ => return problem("Invalid index"),
            },
        };
        let room_id = channel.room_id();
        self.answer(place.clone(), |server| async move {
            let helix = &server.helix;
            let predictions = match helix.get_predictions(&room_id, &[], 1, "").await {
                Ok(predictions) => predictions,
                Err(error) => {
                    let line = format!("Failed to query predictions to complete - {error}");
                    return Some(line.into());
                }
            };
            let Some(prediction) = predictions.first() else {
                let line = "You must start a prediction before you can complete one";
                return Some(line.to_owned().into());
            };
            if !matches!(prediction.status.as_str(), "ACTIVE" | "LOCKED") {
                let line = "Could not find an open prediction to complete";
                return Some(line.to_owned().into());
            }
            let choice = choice.as_deref().map_err(|index| *index);
            let winner = match chosen(&prediction.outcomes, choice) {
                Ok(winner) => winner,
                Err(problem) => return Some(problem.into()),
            };
            let ended = helix.end_prediction(&room_id, &prediction.id, false, &winner.id);
            match ended.await {
                Ok(prediction) => completed_line(&prediction).map(Into::into),
                Err(error) => Some(format!("Failed to complete prediction - {error}").into()),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use twitch_helix::PollChoice;

    use super::*;

    #[test]
    fn options_of_polls() {
        let words = "--title \"a b\" -d 5m --choice yes -c=no --points 20";
        let words: Vec<_> = words.split(' ').collect();
        let vote = Vote::parse(&words, "usage", 10).unwrap_or_else(|error| unreachable!("{error}"));
        assert_eq!(
            vote,
            Vote {
                title: "a b".to_owned(),
                choices: vec!["yes".to_owned(), "no".to_owned()],
                duration: Duration::from_secs(300),
                points: 20,
            }
        );
        for (words, problem) in [
            ("", "Missing title"),
            ("-t x", "Missing duration"),
            ("-t x -d no", "Invalid duration"),
            ("-t x -d 1", "Missing choices"),
            ("-t x -d 1 -c a -p many", "Invalid points"),
        ] {
            let words: Vec<_> = words.split(' ').collect();
            let expected = Err(format!("{problem} - usage"));
            assert_eq!(Vote::parse(&words, "usage", 10), expected);
        }
    }

    #[test]
    fn results_of_polls() {
        let poll = |votes: &[i64]| Poll {
            title: "q".to_owned(),
            choices: votes
                .iter()
                .map(|votes| PollChoice {
                    title: format!("c{votes}"),
                    votes: *votes,
                    ..PollChoice::default()
                })
                .collect(),
            ..Poll::default()
        };
        assert_eq!(
            poll_result(&poll(&[1, 2])),
            "Ended poll: 'q' - 'c2' won with 2 votes (66.7%)"
        );
        assert_eq!(poll_result(&poll(&[2, 2, 1])), "Poll ended in a draw: 'q'");
        assert_eq!(
            poll_result(&poll(&[0, 0])),
            "Poll ended with zero votes: 'q'"
        );
    }

    #[test]
    fn outcomes_by_name_or_number() {
        let outcome = |id: &str, points, users| PredictionOutcome {
            id: id.to_owned(),
            title: format!("t{id}"),
            channel_points: points,
            users,
        };
        let outcomes = vec![outcome("a", 1000, 3), outcome("b", 200, 1)];
        assert_eq!(chosen(&outcomes, Err(2)), Ok(&outcomes[1]));
        assert_eq!(chosen(&outcomes, Ok("ta")), Ok(&outcomes[0]));
        assert_eq!(
            chosen(&outcomes, Err(3)),
            Err("Specified index (3) exceeds the number of outcomes (2)".to_owned())
        );
        let options = "Could not find the desired winner. Options include: 'ta', 'tb'";
        assert_eq!(chosen(&outcomes, Ok("x")), Err(options.to_owned()));
        let prediction = Prediction {
            title: "q".to_owned(),
            winning_outcome_id: "b".to_owned(),
            outcomes,
            ..Prediction::default()
        };
        assert_eq!(
            completed_line(&prediction).as_deref(),
            Some(
                "Completed prediction: q - 'tb' won 1,200 points (1,000 profit) to be \
                 distributed among 1 users"
            )
        );
    }
}
