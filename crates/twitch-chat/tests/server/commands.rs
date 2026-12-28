// SPDX-License-Identifier: MIT
//! The built-in commands. `end_to_end` is the test `E2E` of `tests/src/Commands.cpp`.

use std::collections::VecDeque;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use twitch_chat::server::commands::Place;

use super::*;

/// A request that changes something: its method, its target and its body.
type Request = (String, String, Value);

/// A server in place of Twitch's API, which remembers the requests.
#[derive(Default)]
struct Api {
    /// The next answers, for targets that begin with the first text.
    answers: Mutex<VecDeque<(&'static str, u16, Value)>>,
    requests: Mutex<VecDeque<Request>>,
}

impl Api {
    fn will_answer(&self, target: &'static str, status: u16, body: Value) {
        self.answers
            .lock()
            .unwrap()
            .push_back((target, status, body));
    }

    async fn request(&self) -> Request {
        until("request", || !self.requests.lock().unwrap().is_empty()).await;
        self.requests.lock().unwrap().pop_front().unwrap()
    }

    fn answer(&self, method: &str, target: &str, body: &str) -> (u16, Value) {
        if method != "GET" && !target.starts_with("/eventsub") {
            let body = serde_json::from_str(body).unwrap_or_default();
            let request = (method.to_owned(), target.to_owned(), body);
            self.requests.lock().unwrap().push_back(request);
        }
        let mut answers = self.answers.lock().unwrap();
        let next = answers
            .iter()
            .position(|(start, ..)| target.starts_with(start));
        if let Some((_, status, body)) = next.and_then(|index| answers.remove(index)) {
            return (status, body);
        }
        if target.starts_with("/users?") {
            let users = [
                ("1", "me", "Me"),
                ("11", "chan", "Chan"),
                ("22", "forsen", "Forsen"),
            ];
            let target = target.to_lowercase();
            let users = users.iter().filter(|(id, login, _)| {
                let mut query = target.split(['?', '&']);
                query.any(|part| part == format!("id={id}") || part == format!("login={login}"))
            });
            let users = users
                .map(|(id, login, name)| json!({ "id": id, "login": login, "display_name": name }));
            return (200, json!({ "data": users.collect::<Vec<_>>() }));
        }
        if target.starts_with("/validate") {
            return (200, json!({ "login": "me", "scopes": [] }));
        }
        (200, json!({ "data": [] }))
    }

    async fn serve(self: Arc<Self>, mut stream: TcpStream) -> std::io::Result<()> {
        let mut received = Vec::new();
        loop {
            if stream.read_buf(&mut received).await? == 0 {
                return Ok(());
            }
            let text = String::from_utf8_lossy(&received).into_owned();
            let Some((head, body)) = text.split_once("\r\n\r\n") else {
                continue;
            };
            let head_lower = head.to_lowercase();
            let mut lengths = head_lower.lines().filter_map(|line| {
                let length = line.strip_prefix("content-length:")?;
                length.trim().parse::<usize>().ok()
            });
            if body.len() < lengths.next().unwrap_or_default() {
                continue;
            }
            let mut words = head.split(' ');
            let (method, target) = (words.next().unwrap(), words.next().unwrap());
            let (status, answer) = self.answer(method, target, body);
            let answer = answer.to_string();
            let answer = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nConnection: close\r\n\
                 Content-Length: {}\r\n\r\n{answer}",
                answer.len()
            );
            return stream.write_all(answer.as_bytes()).await;
        }
    }
}

struct Commands {
    setup: Setup,
    api: Arc<Api>,
    channel: Arc<TwitchChannel<(), ()>>,
    read: Client,
    write: Client,
}

impl Commands {
    async fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let api = Arc::new(Api::default());
        let server = api.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(server.clone().serve(stream));
            }
        });
        let setup = setup_with_helix(Some(&url)).await;
        let channel = setup.chat.open_channel("chan");
        let (mut read, write) = log_in(&setup.irc).await;
        read.send("@room-id=11;slow=30 :tmi.twitch.tv ROOMSTATE #chan")
            .await;
        until("room", || channel.room_modes().slow_mode == 30).await;
        Self {
            setup,
            api,
            channel,
            read,
            write,
        }
    }

    fn run(&self, text: &str) {
        let place = Place::Twitch(self.channel.clone());
        let words: Vec<_> = text.split(' ').collect();
        assert!(self.setup.chat.run_command(&place, &words), "{text}");
    }

    /// Runs a command and waits for the line that it shows.
    async fn shows(&self, text: &str, line: &str) {
        self.run(text);
        until_shown(&self.channel, line).await;
    }

    /// Checks the next requests, in any order.
    async fn asks(&self, expected: &[(&str, &str, Value)]) {
        let mut requests = Vec::new();
        for _ in expected {
            requests.push(self.api.request().await);
        }
        for (method, target, body) in expected {
            let is_expected = |request: &Request| {
                request.0 == *method && request.1 == *target && request.2 == *body
            };
            assert!(
                requests.iter().any(is_expected),
                "no {method} {target} {body} in {requests:?}"
            );
        }
    }
}

fn ban(user_id: &str, duration: Option<u32>) -> Value {
    let mut data = json!({ "user_id": user_id, "reason": "" });
    if let Some(duration) = duration {
        data["duration"] = json!(duration);
    }
    json!({ "data": data })
}

const IN_CHAN: &str = "/moderation/bans?broadcaster_id=11&moderator_id=1";
const IN_OWN: &str = "/moderation/bans?broadcaster_id=1&moderator_id=1";

#[tokio::test]
async fn end_to_end() {
    let commands = Commands::new().await;
    let both = "--channel id:11 --channel me forsen";

    commands.run("/ban forsen");
    let banned = ban("22", None);
    commands.asks(&[("POST", IN_CHAN, banned.clone())]).await;
    commands.run(&format!("/ban {both}"));
    let expected = [
        ("POST", IN_CHAN, banned.clone()),
        ("POST", IN_OWN, banned.clone()),
    ];
    commands.asks(&expected).await;
    commands.run("/ban id:22");
    commands.asks(&expected[..1]).await;
    commands.run("/ban --channel id:1 id:22");
    commands.asks(&expected[1..]).await;
    commands.run("/ban --channel me id:22");
    commands.asks(&expected[1..]).await;

    commands.run(&format!("/timeout {both}"));
    let timeout = ban("22", Some(600));
    let expected = [
        ("POST", IN_CHAN, timeout.clone()),
        ("POST", IN_OWN, timeout),
    ];
    commands.asks(&expected).await;
    commands.run(&format!("/unban {both}"));
    let targets = [IN_CHAN, IN_OWN].map(|target| format!("{target}&user_id=22"));
    let expected = targets
        .each_ref()
        .map(|target| ("DELETE", &**target, Value::Null));
    commands.asks(&expected).await;

    // Pins keep quotes.
    let message = json!({
        "broadcaster_id": "11", "sender_id": "1", "message": "LULW \"WE\"", "pin": true,
    });
    let sent = json!({ "data": [{ "message_id": "test-pin", "is_sent": true }] });
    let pin = |id: &str, duration: u32| {
        json!({
            "broadcaster_id": "11", "moderator_id": "1", "message_id": id,
            "duration_seconds": duration,
        })
    };
    for (command, duration) in [
        ("/pin LULW \"WE\"", None),
        ("/pin --duration 60 LULW \"WE\"", Some(60)),
        ("/pin LULW \"WE\" --duration 120", Some(120)),
        ("/pin -d 180 LULW \"WE\"", Some(180)),
    ] {
        commands
            .api
            .will_answer("/chat/messages", 200, sent.clone());
        commands.run(command);
        let (method, target, body) = commands.api.request().await;
        assert_eq!((&*method, &*target), ("POST", "/chat/messages"));
        assert_eq!(body, message);
        if let Some(duration) = duration {
            let body = pin("test-pin", duration);
            commands.asks(&[("PATCH", "/chat/pins", body)]).await;
        }
    }
    for (command, id, duration) in [
        ("/pin --duration 60 --id before", "before", 60),
        ("/pin --id after --duration 120", "after", 120),
    ] {
        commands.run(command);
        let body = pin(id, duration);
        commands.asks(&[("PUT", "/chat/pins", body)]).await;
    }
}

#[tokio::test]
async fn tells_what_went_wrong() {
    let commands = Commands::new().await;
    let forbidden = json!({ "status": 400, "message": "The user specified in the user_id field is already banned." });
    commands.api.will_answer("/moderation/bans", 400, forbidden);
    commands
        .shows(
            "/ban forsen",
            "Failed to ban user - Forsen is already banned in this channel.",
        )
        .await;
    commands
        .shows("/ban nobody", "Failed to ban, bad target name: nobody")
        .await;
    commands
        .shows("/warn forsen", "Failed to warn, you must specify a reason")
        .await;
    commands
        .shows("/mod nobody", "Invalid username: nobody")
        .await;
    commands
        .shows("/slow 30", "This room is already in 30-second slow mode.")
        .await;
    commands
        .shows("/followersoff", "This room is not in followers-only mode.")
        .await;
    let range = "The value must be in the range 0 through 129600.";
    commands
        .api
        .will_answer("/chat/settings", 400, json!({ "message": range }));
    commands
        .shows(
            "/followers 200d",
            "Failed to update - The duration is out of the valid range: 0s through 90d.",
        )
        .await;
    commands.shows("/delete 1", "Invalid msg-id: \"1\"").await;

    let whispers = &commands.setup.chat.special_channels().whispers;
    let place = Place::Other(whispers.clone());
    let chat = &commands.setup.chat;
    assert!(chat.run_command(&place, &["/ban", "forsen"]));
    assert!(chat.run_command(&place, &["/slow"]));
    let line = whispers.last_message().unwrap();
    let expected = "The /slow command only works in Twitch channels.";
    assert_eq!(line.message_text, expected);
    assert!(!chat.run_command(&place, &["/me", "waves"]));
    assert!(!chat.run_command(&place, &["/BAN", "forsen"]));
}

#[tokio::test]
async fn changes_the_channel_and_its_roles() {
    let mut commands = Commands::new().await;
    commands
        .shows(
            "/vip @forsen,",
            "You have added Forsen as a VIP of this channel.",
        )
        .await;
    let lines = commands.channel.message_snapshot();
    assert!(lines.iter().any(|line| line.timeout_user == "forsen"));
    let target = "/channels/vips?broadcaster_id=11&user_id=22";
    commands.asks(&[("POST", target, Value::Null)]).await;

    let moderators = json!({ "data": [
        { "user_id": "2", "user_login": "a", "user_name": "A" },
        { "user_id": "3", "user_login": "b", "user_name": "B" },
    ]});
    commands
        .api
        .will_answer("/moderation/moderators", 200, moderators);
    commands
        .shows("/mods", "The moderators of this channel areA, B")
        .await;
    commands
        .shows("/settitle a  title", "Updated title to a  title")
        .await;
    let games = json!({ "data": [
        { "id": "1", "name": "Chess 2" }, { "id": "2", "name": "Chess" },
    ]});
    commands.api.will_answer("/search/categories", 200, games);
    commands
        .shows("/setgame chess", "Updated game to Chess")
        .await;
    let expected = [
        (
            "PATCH",
            "/channels?broadcaster_id=11",
            json!({ "title": "a  title" }),
        ),
        (
            "PATCH",
            "/channels?broadcaster_id=11",
            json!({ "game_id": "2" }),
        ),
    ];
    commands.asks(&expected).await;

    let poll = json!({ "data": [{ "id": "p", "title": "q", "status": "ACTIVE", "choices": [
        { "id": "a", "title": "yes", "votes": 3 }, { "id": "b", "title": "no", "votes": 1 },
    ]}]});
    commands.api.will_answer("/polls?", 200, poll.clone());
    commands.api.will_answer("/polls", 200, poll);
    commands
        .shows(
            "/endpoll",
            "Ended poll: 'q' - 'yes' won with 3 votes (75.0%)",
        )
        .await;

    commands.run("/raw HELLO there");
    assert_eq!(commands.write.line().await, "HELLO there");
    commands.run("/fakemsg :a!a@a PRIVMSG #chan :not real");
    until_shown(&commands.channel, "not real").await;
    commands.read.send("PING :x").await;
}

#[tokio::test]
async fn whispers() {
    let commands = Commands::new().await;
    commands.run("/w Forsen hello there");
    let whisper = || {
        let messages = commands.channel.message_snapshot();
        let mut messages = messages.iter();
        messages
            .find(|line| line.flags.contains(MessageFlags::WHISPER))
            .cloned()
    };
    until("whisper", || whisper().is_some()).await;
    let target = "/whispers?from_user_id=1&to_user_id=22";
    let body = json!({ "message": "hello there" });
    commands.asks(&[("POST", target, body)]).await;
    let message = whisper().unwrap();
    let words = message.elements.iter().filter_map(|element| {
        let ElementKind::Text(text) = &element.kind else {
            return None;
        };
        Some(text.words.concat())
    });
    let expected = ["me", "->", "Forsen:", "hello", "there"];
    assert_eq!(words.collect::<Vec<_>>(), expected);
    let chat = &commands.setup.chat;
    assert!(chat.whisper_users().contains("forsen"));

    commands.api.will_answer(
        "/whispers",
        400,
        json!({ "message": "A user cannot whisper themself" }),
    );
    commands
        .shows(
            "/w me hi",
            "Failed to send whisper - You cannot whisper yourself.",
        )
        .await;
}
