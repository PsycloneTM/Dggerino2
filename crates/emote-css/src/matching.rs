// SPDX-License-Identifier: MIT
//! `DggEmoteContext` and the "Matching against a chat-gui message" section of `DggEmoteCss.cpp`.

use crate::lex::is_space;
use crate::selector::{Attr, ComplexSelector, Compound, PseudoClass, PseudoKind, SelectorPart};

/// What stands in [`DggEmoteContext::elements`] for a `chat-user` element. It has a space in it,
/// so it can never be the name of an emote.
pub const DGG_CHAT_USER_ELEMENT: &str = " chat-user";

/// The step class chat-gui gives a combo of `count` lines: 2, 5, 10, 20, 30 or 50.
///
/// This is `dggComboStep()` of `DggCombo.cpp`. It lives here because the style evaluation needs
/// it and `emote-css` can't depend on the `dgg` crate; the `dgg` crate re-uses it.
#[must_use]
pub const fn dgg_combo_step(count: i32) -> i32 {
    if count >= 50 {
        50
    } else if count >= 30 {
        30
    } else if count >= 20 {
        20
    } else if count >= 10 {
        10
    } else if count >= 5 {
        5
    } else {
        2
    }
}

/// `x2` for 2 to 4 lines, then `x5`, `x10`, `x20`, `x30` and `x50` (`dggComboGroup()`).
#[must_use]
pub fn dgg_combo_group(count: i32) -> String {
    format!("x{}", dgg_combo_step(count))
}

/// What chat-gui's page looks like around an emote, as far as the stylesheet can tell. chat-gui
/// renders every message as
///
/// ```text
/// <div class="msg-chat msg-user {features} [msg-me] [msg-historical]"
///      data-username="{lower-case nick}">
///   ... <a class="user {nick colour flair}">nick</a> ...
///   <span class="text"> ... <div class="emote NAME"> ... </span>
/// </div>
/// ```
///
/// and `emotes.css` selects on those classes and on `data-username`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DggEmoteContext {
    /// `data-username`: the author's nick in lower case.
    pub username: String,

    /// The classes of the message element besides `msg-chat` and `msg-user` (which every chat
    /// line has): the author's `features` (`flair42`, `subscriber`, ...), plus `msg-me` for a
    /// `/me` line and `msg-historical` for one that came out of the backlog.
    pub message_classes: Vec<String>,

    /// The elements that sit directly inside the message's text, in order: the name of the
    /// emote for an emote, an empty string for anything else that is an element in chat-gui's
    /// markup (a link). Words that are plain text are not elements. This is what selectors such
    /// as `.emote + .emote.Chatting` look at. Empty (with `element_index` -1) stands for a
    /// message that only holds the emote itself.
    ///
    /// A name of somebody in the text (`@nick`, or a nick of someone in chat) is
    /// [`DGG_CHAT_USER_ELEMENT`]: chat-gui makes it a `<span class="chat-user">`, which rules
    /// like `.chat-user + .emote.NoTears` look at.
    pub elements: Vec<String>,

    /// Which of `elements` is the emote being styled.
    pub element_index: i32,

    /// The text is greentext (the elements are then inside `.greentext`).
    pub greentext: bool,

    /// The only flair class chat-gui puts on the nick: the one that colours it
    /// (`usernameColorFlair`). Empty if there is none. Note that this is *not* every flair the
    /// user has, which is what `message_classes` holds.
    pub nick_color_flair: String,

    /// The shared animation-clock position at which this message's emote elements were created.
    /// CSS animations on sibling emotes begin together in the browser; the native renderer keeps
    /// this timestamp while their sprite sheets load asynchronously. `None` means that the caller
    /// has no message insertion timestamp and the image falls back to its load time.
    pub animation_start_position: Option<u64>,

    /// The emote sits in a combo line instead of a chat line. chat-gui's `ChatEmoteMessage` is
    ///
    /// ```text
    /// <div class="msg-chat msg-emote" [data-combo="N" data-combo-group="x5"]>
    ///   <time/> <span class="text"><div class="emote NAME"/></span>
    ///   <span class="chat-combo"/>
    /// </div>
    /// ```
    ///
    /// so there is no nick, no `msg-user`, no `data-username` and no author's classes:
    /// `username`, `message_classes`, `elements` and `greentext` are ignored.
    pub combo_message: bool,

    /// `data-combo`: the number of lines in the combo. 0 if the attributes aren't there.
    /// chat-gui only sets them from the third line on (the line that joins two messages has
    /// none) and when the combo is over.
    pub combo_count: i32,
}

impl Default for DggEmoteContext {
    fn default() -> Self {
        Self {
            username: String::new(),
            message_classes: Vec::new(),
            elements: Vec::new(),
            element_index: -1,
            greentext: false,
            nick_color_flair: String::new(),
            animation_start_position: None,
            combo_message: false,
            combo_count: 0,
        }
    }
}

/// The elements of a message that selectors can talk about:
/// message (M) > [nick (U), text (T) > [greentext (G) >] emotes (E) and links (L)].
#[derive(Debug, Default)]
pub(crate) struct Node {
    pub kind: u8,
    /// The element name, which `:*-of-type` counts by.
    pub tag: u8,
    pub classes: Vec<String>,
    pub username: String,
    /// The attributes of a combo line (`data-combo`, `data-combo-group`).
    pub attrs: Vec<(String, String)>,
    pub parent: Option<usize>,
    /// Position among the parent's children.
    pub pos: usize,
}

#[derive(Debug, Default)]
pub(crate) struct Dom {
    pub nodes: Vec<Node>,
    pub children: Vec<Vec<usize>>,
    pub emote: usize,
}

fn add_node(dom: &mut Dom, mut node: Node, parent: Option<usize>) -> usize {
    let index = dom.nodes.len();
    node.parent = parent;
    if let Some(p) = parent {
        let siblings = &mut dom.children[p];
        node.pos = siblings.len();
        siblings.push(index);
    }
    dom.nodes.push(node);
    dom.children.push(Vec::new());
    index
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

pub(crate) fn build_dom(emote: &str, ctx: &DggEmoteContext) -> Dom {
    let mut dom = Dom::default();

    let mut m = Node {
        kind: b'M',
        tag: b'd',
        ..Node::default()
    };
    if ctx.combo_message {
        // a combo line has no author: no nick, no `data-username`
        m.classes = strings(&["msg-chat", "msg-emote"]);
        if ctx.combo_count > 0 {
            m.attrs
                .push(("data-combo".to_owned(), ctx.combo_count.to_string()));
            m.attrs.push((
                "data-combo-group".to_owned(),
                dgg_combo_group(ctx.combo_count),
            ));
        }
    } else {
        m.classes = strings(&["msg-chat", "msg-user"]);
        m.classes.extend(ctx.message_classes.iter().cloned());
        m.username.clone_from(&ctx.username);
    }
    let m_index = add_node(&mut dom, m, None);

    if !ctx.combo_message {
        let mut u = Node {
            kind: b'U',
            tag: b'a',
            classes: strings(&["user"]),
            ..Node::default()
        };
        if !ctx.nick_color_flair.is_empty() {
            u.classes.push(ctx.nick_color_flair.clone());
        }
        add_node(&mut dom, u, Some(m_index));
    }

    let t = Node {
        kind: b'T',
        tag: b's',
        classes: strings(&["text"]),
        ..Node::default()
    };
    let mut container = add_node(&mut dom, t, Some(m_index));

    if ctx.greentext && !ctx.combo_message {
        let g = Node {
            kind: b'G',
            tag: b's',
            classes: strings(&["greentext"]),
            ..Node::default()
        };
        container = add_node(&mut dom, g, Some(container));
    }

    // The elements of the text. Without any information about the message the emote is the only
    // one.
    let mut elements = ctx.elements.clone();
    let mut index = ctx.element_index;
    let valid = !ctx.combo_message
        && usize::try_from(index)
            .ok()
            .and_then(|i| elements.get(i))
            .is_some_and(|e| e == emote);
    if !valid {
        elements = vec![emote.to_owned()];
        index = 0;
    }
    let index = usize::try_from(index).unwrap_or(0);
    for (i, element) in elements.iter().enumerate() {
        let e = if element == DGG_CHAT_USER_ELEMENT {
            Node {
                kind: b'L',
                tag: b's',
                classes: strings(&["chat-user"]),
                ..Node::default()
            }
        } else if element.is_empty() {
            Node {
                kind: b'L',
                tag: b'a',
                classes: strings(&["externallink"]),
                ..Node::default()
            }
        } else {
            Node {
                kind: b'E',
                tag: b'd',
                classes: vec!["emote".to_owned(), element.clone()],
                ..Node::default()
            }
        };
        let node = add_node(&mut dom, e, Some(container));
        if i == index {
            dom.emote = node;
        }
    }
    dom
}

fn is_subset(wanted: &[String], have: &[String]) -> bool {
    wanted.iter().all(|cls| have.contains(cls))
}

/// The nodes that share a parent with `node_index` (itself included).
fn siblings_of(dom: &Dom, node_index: usize) -> Vec<usize> {
    match dom.nodes[node_index].parent {
        None => vec![node_index],
        Some(p) => dom.children[p].clone(),
    }
}

fn nth_matches(a: i32, b: i32, position: i32) -> bool {
    if a == 0 {
        return position == b;
    }
    // 64 bit: `b` comes from the stylesheet and `position - b` can leave the range of an int
    let diff = i64::from(position) - i64::from(b);
    let a = i64::from(a);
    diff % a == 0 && diff / a >= 0
}

/// Whether anything matching `parts[i..]` hangs off `from` the way the combinators say (the
/// first one is the leading combinator of a `:has()`).
fn has_match(parts: &[SelectorPart], i: usize, dom: &Dom, from: usize) -> bool {
    let comb = match parts[i].combinator {
        0 => b' ',
        c => c,
    };

    let mut candidates: Vec<usize> = Vec::new();
    let node = &dom.nodes[from];
    match comb {
        b'+' | b'~' => {
            let siblings = siblings_of(dom, from);
            let pos = node.pos;
            if node.parent.is_some() {
                if comb == b'+' && pos + 1 < siblings.len() {
                    candidates.push(siblings[pos + 1]);
                } else if comb == b'~' {
                    candidates.extend(siblings.iter().skip(pos + 1).copied());
                }
            }
        }
        b'>' => candidates.clone_from(&dom.children[from]),
        _ => {
            let mut stack = dom.children[from].clone();
            while let Some(next) = stack.pop() {
                candidates.push(next);
                stack.extend(dom.children[next].iter().copied());
            }
        }
    }

    for candidate in candidates {
        if !compound_matches(&parts[i].compound, dom, candidate) {
            continue;
        }
        if i + 1 == parts.len() || has_match(parts, i + 1, dom, candidate) {
            return true;
        }
    }
    false
}

fn chain_matches(complex: &ComplexSelector, dom: &Dom, node_index: usize) -> bool {
    match complex.parts.len().checked_sub(1) {
        Some(last) => match_chain(&complex.parts, last, dom, node_index),
        None => false,
    }
}

fn eval_pseudo(pc: &PseudoClass, dom: &Dom, node_index: usize) -> bool {
    match pc.kind {
        PseudoKind::Not => {
            return !pc.args.iter().any(|a| chain_matches(a, dom, node_index));
        }
        PseudoKind::Is | PseudoKind::Where => {
            return pc.args.iter().any(|a| chain_matches(a, dom, node_index));
        }
        PseudoKind::Has => {
            return pc
                .args
                .iter()
                .any(|a| !a.parts.is_empty() && has_match(&a.parts, 0, dom, node_index));
        }
        _ => {}
    }

    let node = &dom.nodes[node_index];
    let siblings = siblings_of(dom, node_index);
    // 1-based, among all siblings.
    let position = match node.parent {
        None => 1,
        Some(_) => i32::try_from(node.pos + 1).unwrap_or(i32::MAX),
    };
    let count = i32::try_from(siblings.len()).unwrap_or(i32::MAX);
    let mut typed_position = 0i32;
    let mut typed_count = 0i32;
    for &sibling in &siblings {
        if dom.nodes[sibling].tag == node.tag {
            typed_count += 1;
        }
        if sibling == node_index {
            typed_position = typed_count;
        }
    }

    match pc.kind {
        PseudoKind::FirstChild => position == 1,
        PseudoKind::LastChild => position == count,
        PseudoKind::OnlyChild => count == 1,
        PseudoKind::FirstOfType => typed_position == 1,
        PseudoKind::LastOfType => typed_position == typed_count,
        PseudoKind::OnlyOfType => typed_count == 1,
        PseudoKind::NthChild => nth_matches(pc.a, pc.b, position),
        PseudoKind::NthLastChild => nth_matches(pc.a, pc.b, count - position + 1),
        PseudoKind::NthOfType => nth_matches(pc.a, pc.b, typed_position),
        PseudoKind::NthLastOfType => nth_matches(pc.a, pc.b, typed_count - typed_position + 1),
        PseudoKind::Not | PseudoKind::Is | PseudoKind::Where | PseudoKind::Has => false,
    }
}

/// One attribute selector against the message element, with the operators CSS has (`[a]`, `=`,
/// `~=`, `|=`, `^=`, `$=`, `*=`).
fn message_attr_matches(attr: &Attr, node: &Node) -> bool {
    if attr.name == "data-username" {
        // (only `=` gets here, see the analysis); a combo line has no author
        return attr.op == "=" && !node.username.is_empty() && attr.value == node.username;
    }

    let Some((_, value)) = node.attrs.iter().find(|(name, _)| *name == attr.name) else {
        return false;
    };

    let op = attr.op.as_str();
    let want = attr.value.as_str();
    if op.is_empty() {
        return true;
    }
    if op == "=" {
        return value == want;
    }
    if want.is_empty() {
        // `^=`, `$=`, `*=` and `~=` with nothing to look for match nothing
        return op == "|=" && value.is_empty();
    }
    match op {
        // one of the white-space separated words
        "~=" => value
            .as_bytes()
            .split(|&c| is_space(c))
            .any(|word| word == want.as_bytes()),
        "|=" => {
            value == want
                || (value.len() > want.len()
                    && value.starts_with(want)
                    && value.as_bytes().get(want.len()) == Some(&b'-'))
        }
        "^=" => value.starts_with(want),
        "$=" => value.ends_with(want),
        "*=" => value.contains(want),
        _ => false,
    }
}

pub(crate) fn compound_matches(c: &Compound, dom: &Dom, node_index: usize) -> bool {
    // Static stylesheet evaluation has no hover state, so nested `:hover` inside `:not()`,
    // `:is()`, `:where()`, or `:has()` never matches.
    if c.pseudos.iter().any(|p| p.eq_ignore_ascii_case(":hover")) {
        return false;
    }

    let node = &dom.nodes[node_index];
    let has = |name: &str| c.classes.iter().any(|cls| cls == name);

    let matches = if c.classes.is_empty() && c.attrs.is_empty() {
        matches!(node.kind, b'M' | b'U' | b'T' | b'G' | b'E' | b'L')
    } else {
        match node.kind {
            b'M' => {
                !has("user")
                    && !has("text")
                    && !has("emote")
                    && !has("greentext")
                    && is_subset(&c.classes, &node.classes)
                    && c.attrs.iter().all(|attr| message_attr_matches(attr, node))
            }
            b'U' => has("user") && c.attrs.is_empty() && is_subset(&c.classes, &node.classes),
            b'T' => c.classes.len() == 1 && c.classes[0] == "text" && c.attrs.is_empty(),
            b'G' => c.classes.len() == 1 && c.classes[0] == "greentext" && c.attrs.is_empty(),
            b'E' | b'L' => c.attrs.is_empty() && is_subset(&c.classes, &node.classes),
            _ => false,
        }
    };
    if !matches {
        return false;
    }

    c.structural
        .iter()
        .all(|pc| eval_pseudo(pc, dom, node_index))
}

pub(crate) fn match_chain(
    parts: &[SelectorPart],
    index: usize,
    dom: &Dom,
    node_index: usize,
) -> bool {
    let node = &dom.nodes[node_index];
    if !compound_matches(&parts[index].compound, dom, node_index) {
        return false;
    }
    if index == 0 {
        return true;
    }

    match parts[index].combinator {
        b' ' => {
            let mut ancestor = node.parent;
            while let Some(a) = ancestor {
                if match_chain(parts, index - 1, dom, a) {
                    return true;
                }
                ancestor = dom.nodes[a].parent;
            }
            false
        }
        b'>' => node
            .parent
            .is_some_and(|p| match_chain(parts, index - 1, dom, p)),
        b'+' => {
            let Some(p) = node.parent else {
                return false;
            };
            if node.pos == 0 {
                return false;
            }
            match_chain(parts, index - 1, dom, dom.children[p][node.pos - 1])
        }
        b'~' => {
            let Some(p) = node.parent else {
                return false;
            };
            dom.children[p]
                .iter()
                .take(node.pos)
                .any(|&k| match_chain(parts, index - 1, dom, k))
        }
        _ => false,
    }
}
