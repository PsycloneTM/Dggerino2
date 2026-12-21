// SPDX-License-Identifier: MIT
//! The emote and flair manifests of the CDN, and `flairs.css`. Port of `DggManifest.*`.

use serde_json::Value;
use url::Url;

use crate::json::{bool_of, i32_of, str_of};
use crate::user::DggUser;

/// The first element of a manifest entry's `image` array. DGG only has one resolution per image,
/// so there are no 2x/3x variants.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DggImageRef {
    /// Where the image is.
    pub url: String,
    /// 0 if the manifest doesn't say.
    pub width: i32,
    /// 0 if the manifest doesn't say.
    pub height: i32,
}

impl DggImageRef {
    /// Whether there is an image.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !self.url.is_empty()
    }
}

/// One entry of `https://cdn.destiny.gg/emotes/emotes.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DggEmoteDef {
    /// The word that turns into the emote. Case-sensitive.
    pub prefix: String,
    /// Missing for some emotes.
    pub creator: String,
    /// 0 means everyone may use it.
    pub minimum_sub_tier: i32,
    /// Only Patreon members (or privileged users) may use it. Not present in every entry.
    pub patreon_only: bool,
    /// The image.
    pub image: DggImageRef,
}

/// One entry of `https://cdn.destiny.gg/flairs/flairs.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DggFlairDef {
    /// What appears in a user's `features` (`flair17`, `admin`, ...).
    pub name: String,
    /// The label.
    pub label: String,
    /// Null in the manifest for most flairs.
    pub description: String,
    /// chat-gui doesn't read this when drawing messages, so neither do we.
    pub hidden: bool,
    /// Lower number = more important.
    pub priority: i32,
    /// `#RRGGBB`, empty if the flair has no colour.
    pub color: String,
    /// The nick is drawn with the rainbow paint.
    pub rainbow_color: bool,
    /// The badge image.
    pub image: DggImageRef,
    /// The CSS `order` of the badge (only filled in from `flairs.css`). chat-gui draws the badges
    /// in a flex row, so lower numbers come first; flairs without a value have 0.
    pub order: i32,
}

impl DggFlairDef {
    /// Whether the flair colours the nick.
    #[must_use]
    pub fn colors_nick(&self) -> bool {
        self.rainbow_color || !self.color.is_empty()
    }
}

fn parse_image(entry: &Value) -> DggImageRef {
    let Some(first) = entry
        .get("image")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
    else {
        return DggImageRef::default();
    };
    DggImageRef {
        url: str_of(first, "url"),
        width: i32_of(first, "width"),
        height: i32_of(first, "height"),
    }
}

/// Parses the emote manifest. Entries without a `prefix` are skipped, as are entries that aren't
/// objects. The order of the manifest is kept.
#[must_use]
pub fn parse_emotes(json: &[Value]) -> Vec<DggEmoteDef> {
    json.iter()
        .filter(|e| e.is_object())
        .filter_map(|entry| {
            let prefix = str_of(entry, "prefix");
            if prefix.is_empty() {
                return None;
            }
            Some(DggEmoteDef {
                prefix,
                creator: str_of(entry, "creator"),
                minimum_sub_tier: i32_of(entry, "minimumSubTier"),
                patreon_only: bool_of(entry, "patreonOnly"),
                image: parse_image(entry),
            })
        })
        .collect()
}

/// Parses the flair manifest. Entries without a `name` are skipped. The order of the manifest is
/// kept.
#[must_use]
pub fn parse_flairs(json: &[Value]) -> Vec<DggFlairDef> {
    json.iter()
        .filter(|e| e.is_object())
        .filter_map(|entry| {
            let name = str_of(entry, "name");
            if name.is_empty() {
                return None;
            }
            Some(DggFlairDef {
                name,
                label: str_of(entry, "label"),
                // `description` is null for most flairs, which reads as empty.
                description: str_of(entry, "description"),
                hidden: bool_of(entry, "hidden"),
                priority: i32_of(entry, "priority"),
                color: str_of(entry, "color"),
                rainbow_color: bool_of(entry, "rainbowColor"),
                image: parse_image(entry),
                order: 0,
            })
        })
        .collect()
}

fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        match rest[start + 2..].find("*/") {
            Some(end) => rest = &rest[start + 2 + end + 2..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// Plain `.flair.<name> { body }` rules, in order: `(name, body)`. `.user.<name>` and the like
/// don't match because of the `.flair.` part, and neither does `.flair.x:hover`.
fn flair_rules(css: &str) -> Vec<(&str, &str)> {
    const MARK: &str = ".flair.";
    let mut rules = Vec::new();
    let mut from = 0;
    while let Some(found) = css[from..].find(MARK) {
        let at = from + found;
        from = at + MARK.len();
        if css[..at].chars().next_back().is_some_and(is_name_char) {
            continue;
        }
        let after = &css[from..];
        let name_len = after
            .find(|c: char| !is_name_char(c))
            .unwrap_or(after.len());
        if name_len == 0 {
            continue;
        }
        let tail = after[name_len..].trim_start();
        let Some(body_start) = tail.strip_prefix('{') else {
            continue;
        };
        let Some(body_end) = body_start.find('}') else {
            continue;
        };
        rules.push((&after[..name_len], &body_start[..body_end]));
        from = css.len() - body_start.len() + body_end + 1;
    }
    rules
}

/// The text after `prop:` for the first declaration of `prop` in a rule body (the property name
/// must start the body or follow `;` or whitespace, so `border-width` is not `width`).
fn declaration<'a>(body: &'a str, prop: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(found) = body[from..].find(prop) {
        let at = from + found;
        from = at + prop.len();
        let boundary = body[..at]
            .chars()
            .next_back()
            .is_none_or(|c| c == ';' || c.is_whitespace());
        if !boundary {
            continue;
        }
        if let Some(value) = body[from..].trim_start().strip_prefix(':') {
            return Some(value.trim_start());
        }
    }
    None
}

fn leading_int(text: &str) -> Option<i32> {
    let (sign, digits) = text.strip_prefix('-').map_or(("", text), |d| ("-", d));
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    if end == 0 {
        return None;
    }
    format!("{sign}{}", &digits[..end]).parse().ok()
}

fn px_value(body: &str, prop: &str) -> Option<i32> {
    let value = declaration(body, prop)?;
    let end = value
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(value.len());
    if end == 0 || !value[end..].starts_with("px") {
        return None;
    }
    value[..end].parse().ok()
}

fn background_image(body: &str) -> Option<&str> {
    let value = declaration(body, "background-image")?.strip_prefix("url(")?;
    let value = value.trim_start().trim_start_matches(['"', '\'']);
    let end = value.find(['"', '\'', ')'])?;
    let url = value[..end].trim();
    (!url.is_empty()).then_some(url)
}

fn has_display_none(body: &str) -> bool {
    let mut from = 0;
    while let Some(found) = body[from..].find("display") {
        from += found + "display".len();
        if let Some(v) = body[from..].trim_start().strip_prefix(':')
            && v.trim_start().starts_with("none")
        {
            return true;
        }
    }
    false
}

/// Reads the badge images out of `flairs.css`: every `.flair.<name>` rule that has a
/// `background-image` gives one entry (`name` and `label` are the class name, the size comes from
/// `width`/`height`). `base_url` is where the stylesheet was loaded from; relative image URLs are
/// resolved against it, like a browser does. Rules that hide the flair (`display: none`) or have no
/// image and no `order` are skipped. For a name that has several rules, the last value of each
/// property wins. The order of first appearance is kept.
#[must_use]
pub fn parse_flair_css(css: &str, base_url: &str) -> Vec<DggFlairDef> {
    let base = Url::parse(base_url).ok();
    let clean = strip_comments(css);

    struct Entry {
        def: DggFlairDef,
        hidden: bool,
        has_order: bool,
    }
    let mut entries: Vec<Entry> = Vec::new();

    for (name, body) in flair_rules(&clean) {
        let index = entries
            .iter()
            .position(|e| e.def.name == name)
            .unwrap_or_else(|| {
                let def = DggFlairDef {
                    name: name.to_owned(),
                    label: name.to_owned(),
                    ..DggFlairDef::default()
                };
                entries.push(Entry {
                    def,
                    hidden: false,
                    has_order: false,
                });
                entries.len() - 1
            });
        let entry = &mut entries[index];

        if has_display_none(body) {
            entry.hidden = true;
        }
        if let Some(rel) = background_image(body) {
            entry.def.image.url = base
                .as_ref()
                .and_then(|b| b.join(rel).ok())
                .map_or_else(|| rel.to_owned(), |u| u.to_string());
        }
        if let Some(order) = declaration(body, "order").and_then(leading_int) {
            entry.def.order = order;
            entry.has_order = true;
        }
        if let Some(w) = px_value(body, "width") {
            entry.def.image.width = w;
        }
        if let Some(h) = px_value(body, "height") {
            entry.def.image.height = h;
        }
    }

    entries
        .into_iter()
        .filter(|e| !e.hidden && (e.def.image.is_valid() || e.has_order))
        .map(|e| e.def)
        .collect()
}

/// chat-gui's `EmoteService.emotesForUser`: privileged users may use every emote, everyone else
/// needs Patreon (for Patreon-only emotes) or a high enough sub tier.
#[must_use]
pub fn can_use_emote(emote: &DggEmoteDef, user: &DggUser) -> bool {
    if user.is_privileged() {
        return true;
    }
    if emote.patreon_only {
        return user.patreon_member;
    }
    emote.minimum_sub_tier <= user.sub_tier
}

/// The flair whose colour the nick takes (chat-gui's `usernameColorFlair`): of the manifest flairs
/// the user has, the one with the lowest priority number that has a colour. Priority ties keep the
/// manifest order. `None` if there is none.
#[must_use]
pub fn nick_color_flair<'a>(
    flairs: &'a [DggFlairDef],
    features: &[String],
) -> Option<&'a DggFlairDef> {
    let mut best: Option<&DggFlairDef> = None;
    for flair in flairs {
        if !flair.colors_nick() || !features.contains(&flair.name) {
            continue;
        }
        // strictly lower only, so the first flair in the manifest wins a tie
        if best.is_none_or(|b| flair.priority < b.priority) {
            best = Some(flair);
        }
    }
    best
}
