// SPDX-License-Identifier: MIT
//! The pure text helpers of `DggMessageBuilder.cpp` (its anonymous namespace): no images and no
//! message elements, only decisions about words.

use chat_model::color::Rgba;

use crate::channel::DggChannel;
use crate::user::DggUser;

/// chat-gui's `$color-green-text`.
pub const GREENTEXT_COLOR: Rgba = Rgba::new(0x6c, 0xa5, 0x28, 0xff);

/// What the helpers need to know of the users seen in chat (the C++ passes a `DggChannel *`, which
/// may be null: use `None`, or an implementation that knows nobody).
pub trait ChatUsers {
    /// The nick as the user spells it, if `nick` is a user seen in chat (matched without case).
    fn canonical_nick(&self, nick: &str) -> Option<String>;

    /// The last data seen of the user (matched without case).
    fn find_user(&self, nick: &str) -> Option<DggUser>;
}

impl<Img, Set> ChatUsers for DggChannel<Img, Set> {
    fn canonical_nick(&self, nick: &str) -> Option<String> {
        DggChannel::canonical_nick(self, nick)
    }

    fn find_user(&self, nick: &str) -> Option<DggUser> {
        DggChannel::find_user(self, nick)
    }
}

/// A nick found in a word: see [`as_nick_word`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NickWord {
    /// The length in bytes of the name part of the word (with the `@`).
    pub length: usize,
    /// The nick as it is spelled in chat.
    pub nick: String,
}

/// Punctuation that may follow a name (`nick,` `nick:` `nick?`).
const NAME_TRAILING: &[char] = &['.', '?', '!', ',', ':', ';', '\'', '"', ')'];

/// Qt's `QChar::isLetterOrNumber` for one UTF-16 unit. A character outside the BMP is two
/// surrogate units in the C++, and those are neither.
fn is_letter_or_number(c: char) -> bool {
    c.len_utf16() == 1 && c.is_alphanumeric()
}

/// `@nick`, or a plain word that is the nick of someone seen in chat (DGG users mention each
/// other without the `@`): the length of the name part of `word` (with the `@`) and the nick as it
/// is spelled in chat.
///
/// Punctuation after the name stays out of it (`nick,` `nick:` `nick?`).
#[must_use]
pub fn as_nick_word(word: &str, users: Option<&dyn ChatUsers>) -> Option<NickWord> {
    let at = word.starts_with('@');
    let mut name = if at { &word[1..] } else { word };
    while let Some(last) = name.chars().next_back() {
        if !NAME_TRAILING.contains(&last) {
            break;
        }
        name = &name[..name.len() - last.len_utf8()];
    }
    let units = name.chars().map(char::len_utf16).sum::<usize>();
    if !(3..=20).contains(&units) || !name.chars().all(|c| is_letter_or_number(c) || c == '_') {
        return None;
    }
    let length = name.len() + usize::from(at);
    if let Some(nick) = users.and_then(|users| users.canonical_nick(name)) {
        // The viewer list holds ~1500 nicks, many of them ordinary words ("bro", "chat"). Without
        // the `@`, only the exact spelling of the nick counts, so a lower-case "bro" in a
        // sentence stays text.
        if at || name == nick {
            return Some(NickWord { length, nick });
        }
    }
    if at {
        // somebody who didn't speak yet (or left before the backlog)
        return Some(NickWord {
            length,
            nick: name.to_owned(),
        });
    }
    None
}

/// `\w` of chat-gui's regular expressions (they have no `u` flag): ASCII only.
fn is_site_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// How many `<span class="chat-user">` chat-gui makes out of one word of the text (almost always
/// 0 or 1). Emote rules look at these (`.chat-user + .emote.NoTears`), so this follows the site
/// and not Chatterino's own idea of a clickable name:
///
/// - `@nick` (3 to 20 word characters) is one whether or not `nick` is in chat
///   (`MentionedUserFormatter`'s first expression);
/// - a bare word is one if it is the nick of somebody in chat, in any spelling
///   (`chat.users.has(nick.toLowerCase())`);
/// - both only at the start of the word or right behind a `>`, and only if the name ends the word
///   or a `.`, `?`, `!`, `,` or `'` follows it. Anything else (`nick:`, `nick)`, `nick-nick`) is
///   plain text.
#[must_use]
pub fn count_chat_user_spans(word: &str, users: Option<&dyn ChatUsers>) -> usize {
    let chars: Vec<char> = word.chars().collect();
    let size = chars.len();
    let mut spans = 0;
    let mut i = 0;
    while i < size {
        if i != 0 && chars[i - 1] != '>' {
            i += 1;
            continue;
        }

        let at = chars[i] == '@';
        let start = if at { i + 1 } else { i };
        let mut end = start;
        while end < size && is_site_word_char(chars[end]) {
            end += 1;
        }
        let length = end - start;
        let ends_name = end == size || ['.', '?', '!', ',', '\''].contains(&chars[end]);

        if (3..=20).contains(&length)
            && ends_name
            && (at
                || users.is_some_and(|users| {
                    let name: String = chars[start..end].iter().collect();
                    users.canonical_nick(&name).is_some()
                }))
        {
            spans += 1;
            i = end;
            continue;
        }
        i += 1;
    }
    spans
}

/// A name that may be in the viewer list: its flair is used if it is.
#[must_use]
pub fn user_named(users: Option<&dyn ChatUsers>, nick: &str) -> DggUser {
    users
        .and_then(|users| users.find_user(nick))
        .unwrap_or_else(|| DggUser {
            nick: nick.to_owned(),
            ..DggUser::default()
        })
}

/// A handle on X: 1 to 15 letters, digits or underscores.
#[must_use]
pub fn is_x_handle(handle: &str) -> bool {
    // The C++ matches `^\w{1,15}$`; `$` also matches before one final newline.
    let handle = handle.strip_suffix('\n').unwrap_or(handle);
    (1..=15).contains(&handle.len()) && handle.chars().all(is_site_word_char)
}

/// A link a click may open: web pages only. The address comes from the server, and a link that is
/// opened by the desktop would also start `file:` or any registered protocol.
#[must_use]
pub fn is_http_url(url: &str) -> bool {
    // `url` follows the WHATWG rules and is lenient where QUrl's strict mode is not (it trims
    // spaces and drops tabs and newlines), so reject what an address may not contain.
    const FORBIDDEN: &[char] = &['"', '<', '>', '\\', '^', '`', '{', '|', '}'];
    if url
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || FORBIDDEN.contains(&c))
    {
        return false;
    }
    url::Url::parse(url).is_ok_and(|parsed| {
        matches!(parsed.scheme(), "http" | "https")
            && parsed.host_str().is_some_and(|host| !host.is_empty())
    })
}

/// `cents` as US dollars: `$1,234.56`, `-$0.05`.
#[must_use]
pub fn dollars(cents: i64) -> String {
    let magnitude = cents.unsigned_abs();
    let whole = (magnitude / 100).to_string();
    let mut grouped = String::with_capacity(whole.len() + whole.len() / 3);
    for (i, digit) in whole.chars().enumerate() {
        if i != 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let sign = if cents < 0 { "-" } else { "" };
    format!("{sign}${grouped}.{:02}", magnitude % 100)
}
