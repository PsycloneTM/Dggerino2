// SPDX-License-Identifier: MIT
//! Selectors: the types of `dggcss` in `DggEmoteCss.hpp`, and the "Selectors" and "Pseudo-classes
//! that look at the message's elements" sections of `DggEmoteCss.cpp`.

use crate::lex::{
    Decl, from_bytes, is_ident_char, is_space, part, split_top_level, tail, to_lower, trim,
};

/// `[name]`, `[name=value]`, ...
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Attr {
    /// The attribute name.
    pub name: String,
    /// Empty for `[name]`, otherwise `=`, `~=`, `^=`, ...
    pub op: String,
    /// The value, without quotes.
    pub value: String,
}

/// Like `div.a.b[c=d]:hover`, without the element name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Compound {
    /// Whether the compound starts with the universal selector `*`.
    pub universal: bool,
    /// The class names.
    pub classes: Vec<String>,
    /// The attribute selectors.
    pub attrs: Vec<Attr>,
    /// The raw text of every pseudo-class / pseudo-element (`:hover`, `:not(.a)`, ...).
    pub pseudos: Vec<String>,
    /// The pseudo-classes of `pseudos` that are evaluated against the message's elements
    /// (everything but `:hover`).
    pub structural: Vec<PseudoClass>,
}

/// One compound of a complex selector with the combinator in front of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectorPart {
    /// The combinator between the previous part and this one: ` `, `>`, `~` or `+`. Meaningless
    /// (0) for the first part of a rule. For the first part of a `:has()` argument it's the
    /// leading combinator (0: any descendant).
    pub combinator: u8,
    /// The compound selector.
    pub compound: Compound,
}

/// A complex selector: `a + b > c`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComplexSelector {
    /// Its parts, left to right.
    pub parts: Vec<SelectorPart>,
}

/// What a [`PseudoClass`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PseudoKind {
    /// `:not()`
    Not,
    /// `:is()`
    #[default]
    Is,
    /// `:where()` (same matching as `:is()`, zero specificity)
    Where,
    /// `:has()`
    Has,
    /// `:first-child`
    FirstChild,
    /// `:last-child`
    LastChild,
    /// `:only-child`
    OnlyChild,
    /// `:first-of-type`
    FirstOfType,
    /// `:last-of-type`
    LastOfType,
    /// `:only-of-type`
    OnlyOfType,
    /// `:nth-child()`
    NthChild,
    /// `:nth-last-child()`
    NthLastChild,
    /// `:nth-of-type()`
    NthOfType,
    /// `:nth-last-of-type()`
    NthLastOfType,
}

/// `:not()`, `:is()`, `:has()` and the structural pseudo-classes (`:first-child`,
/// `:nth-of-type(2n)`, ...).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PseudoClass {
    /// Which one it is.
    pub kind: PseudoKind,
    /// The `a` of the `an + b` of the `:nth-*` ones.
    pub a: i32,
    /// The `b` of the `an + b` of the `:nth-*` ones.
    pub b: i32,
    /// The arguments of `:not()`, `:is()` and `:has()`.
    pub args: Vec<ComplexSelector>,
}

/// A style rule for one selector of a rule's selector list. Only selectors of the supported
/// shape get here (see `DggEmoteCss::parse`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rule {
    /// The selector's parts.
    pub parts: Vec<SelectorPart>,
    /// The specificity (a count, as the C++ code has it).
    pub specificity: i32,
    /// The position in the stylesheet.
    pub order: i32,
    /// Whether the rule can match differently for different users.
    pub depends_on_context: bool,
    /// 0 for the emote itself, 1 for its `::before`, 2 for its `::after`.
    pub pseudo: u8,
    /// The declarations.
    pub decls: Vec<Decl>,
}

/// One stop of a `@keyframes` block.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KeyframeStop {
    /// 0 to 100.
    pub percent: f64,
    /// The declarations.
    pub decls: Vec<Decl>,
}

struct RawPart {
    combinator: u8,
    text: String,
}

/// Returns the byte immediately after one CSS escape (including a hexadecimal escape's optional
/// whitespace terminator). The input is valid UTF-8, and `slash` points at a backslash.
fn css_escape_end(bytes: &[u8], slash: usize) -> Option<usize> {
    let mut i = slash.checked_add(1)?;
    let first = *bytes.get(i)?;
    if first.is_ascii_hexdigit() {
        let mut digits = 0;
        while i < bytes.len() && digits < 6 && bytes[i].is_ascii_hexdigit() {
            i += 1;
            digits += 1;
        }
        if i < bytes.len() && is_space(bytes[i]) {
            if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
                i += 2;
            } else {
                i += 1;
            }
        }
        return Some(i);
    }
    if matches!(first, b'\n' | b'\r' | 0x0c) {
        return Some(if first == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
            i + 2
        } else {
            i + 1
        });
    }
    let width = if first < 0x80 {
        1
    } else if first < 0xe0 {
        2
    } else if first < 0xf0 {
        3
    } else {
        4
    };
    Some((i + width).min(bytes.len()))
}

/// Decodes CSS escapes in an identifier or attribute value. Escaped newlines are only valid in
/// quoted strings, where they are line continuations.
fn decode_css_escapes(raw: &str, allow_line_continuation: bool) -> Option<String> {
    let mut chars = raw.char_indices().peekable();
    let mut out = String::with_capacity(raw.len());
    while let Some((_, ch)) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let (_, escaped) = chars.next()?;
        if escaped.is_ascii_hexdigit() {
            let mut codepoint = escaped.to_digit(16)?;
            let mut digits = 1;
            while digits < 6 {
                let Some((_, next)) = chars.peek().copied() else {
                    break;
                };
                let Some(value) = next.to_digit(16) else {
                    break;
                };
                chars.next();
                codepoint = (codepoint << 4) | value;
                digits += 1;
            }
            if let Some((_, ws)) = chars.peek().copied()
                && matches!(ws, ' ' | '\t' | '\n' | '\r' | '\u{000c}')
            {
                chars.next();
                if ws == '\r' && chars.peek().is_some_and(|(_, next)| *next == '\n') {
                    chars.next();
                }
            }
            let decoded = char::from_u32(codepoint)
                .filter(|ch| *ch != '\0')
                .unwrap_or('\u{fffd}');
            out.push(decoded);
        } else if matches!(escaped, '\n' | '\r' | '\u{000c}') {
            if !allow_line_continuation {
                return None;
            }
            if escaped == '\r' && chars.peek().is_some_and(|(_, next)| *next == '\n') {
                chars.next();
            }
        } else {
            out.push(escaped);
        }
    }
    Some(out)
}

fn tokenize_selector(sel: &str) -> Vec<RawPart> {
    let mut out = Vec::new();
    let mut cur: Vec<u8> = Vec::new();
    let mut comb = 0u8;
    let mut depth = 0i32;
    let mut quote = 0u8;
    let mut escaped = false;
    let bytes = sel.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let c = bytes[i];
        if quote != 0 {
            cur.push(c);
            if escaped {
                escaped = false;
            } else if c == b'\\' {
                escaped = true;
            } else if c == quote || c == b'\n' || c == b'\r' {
                quote = 0;
            }
            i += 1;
            continue;
        }
        if c == b'\\' {
            if let Some(end) = css_escape_end(bytes, i) {
                cur.extend_from_slice(&bytes[i..end]);
                i = end;
                continue;
            }
            cur.push(c);
            i += 1;
            continue;
        }
        if c == b'"' || c == b'\'' {
            quote = c;
            cur.push(c);
            i += 1;
            continue;
        }
        if c == b'(' || c == b'[' {
            depth += 1;
        } else if c == b')' || c == b']' {
            depth -= 1;
        }

        let combinator = c == b'>' || c == b'+' || c == b'~';
        if depth == 0 && is_space(c) {
            if !cur.is_empty() {
                out.push(RawPart {
                    combinator: comb,
                    text: from_bytes(std::mem::take(&mut cur)),
                });
                // After a compound, whitespace is the pending combinator unless an explicit
                // combinator replaces it before the next compound.
                comb = b' ';
            }
            i += 1;
            continue;
        }
        if depth == 0 && combinator {
            if !cur.is_empty() {
                out.push(RawPart {
                    combinator: comb,
                    text: from_bytes(std::mem::take(&mut cur)),
                });
                comb = c;
            } else if comb == 0 || comb == b' ' {
                // A leading combinator is meaningful inside :has(); ordinary selectors reject it.
                // Whitespace around a combinator is insignificant.
                comb = c;
            } else {
                // Preserve an empty part so malformed consecutive combinators are rejected.
                out.push(RawPart {
                    combinator: 0,
                    text: String::new(),
                });
                comb = c;
            }
            i += 1;
            continue;
        }
        cur.push(c);
        i += 1;
    }
    if !cur.is_empty() {
        out.push(RawPart {
            combinator: comb,
            text: from_bytes(cur),
        });
    } else if comb != 0 && comb != b' ' {
        // A trailing explicit combinator has no right-hand compound. Trailing whitespace is
        // insignificant and must not create an empty descendant selector.
        out.push(RawPart {
            combinator: 0,
            text: String::new(),
        });
    }
    out
}

fn parse_attr(inner: &str) -> Option<Attr> {
    let inner = trim(inner);
    let bytes = inner.as_bytes();
    let mut i = 0;
    while i < bytes.len() && (is_ident_char(bytes[i]) || bytes[i] == b'\\') {
        if bytes[i] == b'\\' {
            i = css_escape_end(bytes, i)?;
        } else {
            i += 1;
        }
    }
    if i == 0 {
        return None;
    }
    let name = decode_css_escapes(part(inner, 0, i), false)?;
    let mut attr = Attr {
        name,
        ..Attr::default()
    };
    while i < bytes.len() && is_space(bytes[i]) {
        i += 1;
    }
    if i == bytes.len() {
        return Some(attr);
    }

    let pair = bytes.get(i..i.saturating_add(2)).unwrap_or(&[]);
    let (operator, operator_len) = if pair == b"~=" {
        ("~=", 2)
    } else if pair == b"|=" {
        ("|=", 2)
    } else if pair == b"^=" {
        ("^=", 2)
    } else if pair == b"$=" {
        ("$=", 2)
    } else if pair == b"*=" {
        ("*=", 2)
    } else if bytes.get(i) == Some(&b'=') {
        ("=", 1)
    } else {
        return None;
    };
    attr.op = operator.to_owned();
    i += operator_len;
    while i < bytes.len() && is_space(bytes[i]) {
        i += 1;
    }
    if i == bytes.len() {
        return None;
    }

    if bytes[i] == b'"' || bytes[i] == b'\'' {
        let quote = bytes[i];
        i += 1;
        let start = i;
        while i < bytes.len() {
            if bytes[i] == b'\\' {
                i = css_escape_end(bytes, i)?;
            } else if bytes[i] == quote {
                break;
            } else if matches!(bytes[i], b'\n' | b'\r' | 0x0c) {
                return None;
            } else {
                i += 1;
            }
        }
        if i == bytes.len() {
            return None;
        }
        attr.value = decode_css_escapes(part(inner, start, i), true)?;
        i += 1;
    } else {
        let start = i;
        while i < bytes.len() && !is_space(bytes[i]) {
            if bytes[i] == b'\\' {
                i = css_escape_end(bytes, i)?;
            } else if matches!(bytes[i], b'"' | b'\'' | b'[' | b']' | b'(' | b')') {
                return None;
            } else {
                i += 1;
            }
        }
        if i == start {
            return None;
        }
        attr.value = decode_css_escapes(part(inner, start, i), false)?;
    }
    while i < bytes.len() && is_space(bytes[i]) {
        i += 1;
    }
    (i == bytes.len()).then_some(attr)
}

pub(crate) fn parse_compound(c: &str) -> Option<Compound> {
    if c.is_empty() {
        return None;
    }
    let b = c.as_bytes();
    let n = b.len();
    let mut out = Compound::default();
    let mut i = 0;
    if i < n && b[i] == b'*' {
        out.universal = true;
        i += 1;
    }

    while i < n {
        let ch = b[i];
        if ch == b'.' {
            i += 1;
            let start = i;
            while i < n && (is_ident_char(b[i]) || b[i] == b'\\') {
                if b[i] == b'\\' {
                    i = css_escape_end(b, i)?;
                } else {
                    i += 1;
                }
            }
            if i == start {
                return None;
            }
            out.classes
                .push(decode_css_escapes(part(c, start, i), false)?);
        } else if ch == b'[' {
            let mut j = i + 1;
            let mut quote = 0u8;
            while j < n {
                let d = b[j];
                if d == b'\\' {
                    j = css_escape_end(b, j)?;
                    continue;
                }
                if quote != 0 {
                    if d == quote || d == b'\n' || d == b'\r' {
                        quote = 0;
                    }
                } else if d == b'"' || d == b'\'' {
                    quote = d;
                } else if d == b']' {
                    break;
                }
                j += 1;
            }
            if j >= n {
                return None;
            }
            out.attrs.push(parse_attr(part(c, i + 1, j))?);
            i = j + 1;
        } else if ch == b':' {
            let mut j = i + 1;
            if j < n && b[j] == b':' {
                j += 1;
            }
            let name_start = j;
            while j < n && is_ident_char(b[j]) {
                j += 1;
            }
            if j == name_start {
                return None;
            }
            if j < n && b[j] == b'(' {
                let mut depth = 0i32;
                let mut brackets = 0i32;
                let mut quote = 0u8;
                let mut escaped = false;
                while j < n {
                    let byte = b[j];
                    if quote != 0 {
                        if escaped {
                            escaped = false;
                        } else if byte == b'\\' {
                            escaped = true;
                        } else if byte == quote || byte == b'\n' || byte == b'\r' {
                            quote = 0;
                        }
                    } else if escaped {
                        escaped = false;
                    } else if byte == b'\\' {
                        escaped = true;
                    } else if byte == b'"' || byte == b'\'' {
                        quote = byte;
                    } else if byte == b'[' {
                        brackets += 1;
                    } else if byte == b']' {
                        brackets -= 1;
                        if brackets < 0 {
                            return None;
                        }
                    } else if brackets == 0 && byte == b'(' {
                        depth += 1;
                    } else if brackets == 0 && byte == b')' {
                        depth -= 1;
                    }
                    j += 1;
                    if depth == 0 {
                        break;
                    }
                }
                if depth != 0 || brackets != 0 || quote != 0 {
                    return None;
                }
            }
            out.pseudos.push(part(c, i, j).to_owned());
            i = j;
        } else {
            return None;
        }
    }
    Some(out)
}

/// `odd`, `even`, `3`, `2n`, `-n+2`, `6n-5` as `an + b`.
pub(crate) fn parse_nth(raw: &str) -> Option<(i32, i32)> {
    let text: String = raw
        .bytes()
        .filter(|&c| !is_space(c))
        .map(|c| char::from(c.to_ascii_lowercase()))
        .collect();
    if text == "odd" {
        return Some((2, 1));
    }
    if text == "even" {
        return Some((2, 0));
    }
    if text.is_empty() {
        return None;
    }

    fn to_int(part: &str) -> Option<i32> {
        let part = part.strip_prefix('+').unwrap_or(part);
        if part.is_empty() {
            return None;
        }
        // `from_chars` takes an optional `-` and digits, nothing else
        let digits = part.strip_prefix('-').unwrap_or(part);
        if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        part.parse::<i32>().ok()
    }

    let Some(n) = text.find('n') else {
        return to_int(&text).map(|b| (0, b));
    };

    let a_text = part(&text, 0, n);
    let a = if a_text == "-" {
        -1
    } else if !a_text.is_empty() && a_text != "+" {
        to_int(a_text)?
    } else {
        1
    };

    let b = if n + 1 < text.len() {
        to_int(tail(&text, n + 1))?
    } else {
        0
    };
    Some((a, b))
}

fn parse_complex(text: &str, why: &mut String) -> Option<ComplexSelector> {
    let mut out = ComplexSelector::default();
    for raw in tokenize_selector(text) {
        let Some(mut compound) = parse_compound(&raw.text) else {
            *why = "unparsable selector".to_owned();
            return None;
        };
        if !fill_structural(&mut compound, why, None) {
            return None;
        }
        out.parts.push(SelectorPart {
            combinator: raw.combinator,
            compound,
        });
    }
    if out.parts.is_empty() {
        *why = "empty selector".to_owned();
        return None;
    }
    Some(out)
}

/// Parses the pseudo-classes of a compound into `structural`. Returns false (with `why` set)
/// for one that isn't understood. `:hover` is left to the caller. A pseudo-element is an error
/// unless `pseudo_element` is given: then `::before` / `:before` set it to 1 and `::after` /
/// `:after` to 2 (and are not otherwise looked at).
pub(crate) fn fill_structural(
    c: &mut Compound,
    why: &mut String,
    mut pseudo_element: Option<&mut u8>,
) -> bool {
    c.structural.clear();
    let pseudos = c.pseudos.clone();
    for pseudo in &pseudos {
        if pseudo.eq_ignore_ascii_case(":hover") {
            continue;
        }
        let lowered = to_lower(pseudo);
        if lowered.starts_with("::") || lowered == ":before" || lowered == ":after" {
            if let Some(slot) = pseudo_element.as_deref_mut() {
                if lowered == "::before" || lowered == ":before" {
                    *slot = 1;
                    continue;
                }
                if lowered == "::after" || lowered == ":after" {
                    *slot = 2;
                    continue;
                }
            }
            *why = "pseudo-element".to_owned();
            return false;
        }

        let paren = pseudo.find('(');
        let name = to_lower(part(pseudo, 1, paren.unwrap_or(pseudo.len())));
        let arg = match paren {
            Some(p) if pseudo.ends_with(')') => part(pseudo, p + 1, pseudo.len() - 1),
            _ => "",
        };

        let mut pc = PseudoClass::default();
        match name.as_str() {
            "not" | "is" | "where" | "has" => {
                if paren.is_none() {
                    *why = format!("pseudo-class {name}");
                    return false;
                }
                pc.kind = match name.as_str() {
                    "not" => PseudoKind::Not,
                    "where" => PseudoKind::Where,
                    "has" => PseudoKind::Has,
                    _ => PseudoKind::Is,
                };
                for piece in split_top_level(arg, b',') {
                    let Some(complex) = parse_complex(trim(&piece), why) else {
                        return false;
                    };
                    if pc.kind != PseudoKind::Has
                        && complex
                            .parts
                            .first()
                            .is_some_and(|first| first.combinator != 0)
                    {
                        *why = format!("pseudo-class {name}");
                        return false;
                    }
                    pc.args.push(complex);
                }
                if pc.args.is_empty() {
                    *why = format!("pseudo-class {name}");
                    return false;
                }
            }
            "first-child" => {
                if paren.is_some() {
                    *why = format!("pseudo-class {name}");
                    return false;
                }
                pc.kind = PseudoKind::FirstChild;
            }
            "last-child" => {
                if paren.is_some() {
                    *why = format!("pseudo-class {name}");
                    return false;
                }
                pc.kind = PseudoKind::LastChild;
            }
            "only-child" => {
                if paren.is_some() {
                    *why = format!("pseudo-class {name}");
                    return false;
                }
                pc.kind = PseudoKind::OnlyChild;
            }
            "first-of-type" => {
                if paren.is_some() {
                    *why = format!("pseudo-class {name}");
                    return false;
                }
                pc.kind = PseudoKind::FirstOfType;
            }
            "last-of-type" => {
                if paren.is_some() {
                    *why = format!("pseudo-class {name}");
                    return false;
                }
                pc.kind = PseudoKind::LastOfType;
            }
            "only-of-type" => {
                if paren.is_some() {
                    *why = format!("pseudo-class {name}");
                    return false;
                }
                pc.kind = PseudoKind::OnlyOfType;
            }
            "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
                let nth = if paren.is_some() {
                    parse_nth(arg)
                } else {
                    None
                };
                let Some((a, b)) = nth else {
                    *why = format!("pseudo-class {name}");
                    return false;
                };
                pc.kind = match name.as_str() {
                    "nth-child" => PseudoKind::NthChild,
                    "nth-last-child" => PseudoKind::NthLastChild,
                    "nth-of-type" => PseudoKind::NthOfType,
                    _ => PseudoKind::NthLastOfType,
                };
                pc.a = a;
                pc.b = b;
            }
            _ => {
                *why = format!("pseudo-class {name}");
                return false;
            }
        }
        c.structural.push(pc);
    }
    true
}

/// Classes, attributes and pseudo-classes count one each; `:not()`, `:is()` and `:has()` count
/// like their most specific argument; `:where()` and `*` contribute zero specificity.
pub(crate) fn compound_specificity(c: &Compound) -> i32 {
    let mut n = i32::try_from(c.classes.len() + c.attrs.len()).unwrap_or(i32::MAX);
    n = n.saturating_add(
        i32::try_from(
            c.pseudos
                .iter()
                .filter(|p| p.eq_ignore_ascii_case(":hover"))
                .count(),
        )
        .unwrap_or(i32::MAX),
    );
    for pc in &c.structural {
        if pc.kind == PseudoKind::Where {
            continue;
        }
        if pc.args.is_empty() {
            n = n.saturating_add(1);
            continue;
        }
        let best = pc.args.iter().map(complex_specificity).max().unwrap_or(0);
        n = n.saturating_add(best);
    }
    n
}

pub(crate) fn complex_specificity(complex: &ComplexSelector) -> i32 {
    complex.parts.iter().fold(0i32, |n, p| {
        n.saturating_add(compound_specificity(&p.compound))
    })
}

/// What [`analyse_selector`] makes of a selector.
#[derive(Debug, Default)]
pub(crate) struct Analysis {
    /// Empty if the selector is supported, else why not.
    pub rejected: String,
    pub emote: String,
    pub parts: Vec<SelectorPart>,
    pub specificity: i32,
    pub hover: bool,
    pub depends_on_context: bool,
    /// 0 for the emote itself, 1 for its `::before`, 2 for its `::after`.
    pub pseudo: u8,
}

fn has(list: &[String], needle: &str) -> bool {
    list.iter().any(|c| c == needle)
}

/// Checks that a selector has the shape DGG's per-emote rules have, and extracts what's needed
/// to evaluate it.
pub(crate) fn analyse_selector(selector: &str) -> Analysis {
    let mut out = Analysis::default();
    let raw = tokenize_selector(selector);
    if raw.is_empty() {
        out.rejected = "empty selector".to_owned();
        return out;
    }
    if raw[0].combinator != 0 {
        out.rejected = "leading combinator".to_owned();
        return out;
    }

    for p in raw {
        let Some(compound) = parse_compound(&p.text) else {
            out.rejected = "unparsable selector".to_owned();
            return out;
        };
        out.parts.push(SelectorPart {
            combinator: p.combinator,
            compound,
        });
    }
    // The subject: `.emote.NAME` (a class can be repeated to make the rule more specific)
    let Some(last) = out.parts.last() else {
        out.rejected = "empty selector".to_owned();
        return out;
    };
    let subject = &last.compound;
    let mut subject_emote = String::new();
    let mut subject_ok = subject.attrs.is_empty() && has(&subject.classes, "emote");
    for cls in &subject.classes {
        if cls == "emote" {
            continue;
        }
        if subject_emote.is_empty() {
            subject_emote.clone_from(cls);
        } else if subject_emote != *cls {
            subject_ok = false;
        }
    }
    if !subject_ok || subject_emote.is_empty() {
        out.rejected = "selector isn't for a single emote".to_owned();
        return out;
    }
    out.emote = subject_emote;

    let count = out.parts.len();
    for part_index in 0..count {
        let mut why = String::new();
        let mut pseudo_element = 0u8;
        if !fill_structural(
            &mut out.parts[part_index].compound,
            &mut why,
            Some(&mut pseudo_element),
        ) {
            out.rejected = why;
            return out;
        }
        if pseudo_element != 0 {
            if part_index + 1 != count {
                // `.emote::before + .x` and the like never match anything
                out.rejected = "pseudo-element".to_owned();
                return out;
            }
            out.pseudo = pseudo_element;
        }
        let compound = &out.parts[part_index].compound;
        if compound
            .pseudos
            .iter()
            .any(|p| p.eq_ignore_ascii_case(":hover"))
        {
            out.hover = true;
        }
        if !compound.structural.is_empty() {
            out.depends_on_context = true;
        }
    }

    // Everything above the subject must be a part of chat-gui's message DOM that we know: the
    // message, the nick, the text, or another emote.
    for i in 0..count.saturating_sub(1) {
        let c = &out.parts[i].compound;
        let is_emote = has(&c.classes, "emote");
        let is_greentext = has(&c.classes, "greentext");
        let is_message = has(&c.classes, "msg-chat")
            || has(&c.classes, "msg-emote")
            || (c.classes.is_empty() && !c.attrs.is_empty());
        let is_user = has(&c.classes, "user");
        let is_chat_user = has(&c.classes, "chat-user");
        let is_text = c.classes.len() == 1 && c.classes[0] == "text";

        if is_message && !is_user && !is_text && !is_emote && !is_greentext {
            for attr in &c.attrs {
                // the nick's name is only compared for equality; the combo attributes of a
                // combo line take every operator
                let known = if attr.name == "data-username" {
                    attr.op == "="
                } else {
                    attr.name == "data-combo" || attr.name == "data-combo-group"
                };
                if !known {
                    out.rejected = format!("attribute {}", attr.name);
                    return out;
                }
            }
            if has(&c.classes, "text") {
                out.rejected = "selector context".to_owned();
                return out;
            }
            if !c.attrs.is_empty() {
                out.depends_on_context = true;
            }
            if c.classes
                .iter()
                .any(|cls| cls != "msg-chat" && cls != "msg-user")
            {
                out.depends_on_context = true;
            }
        } else if is_emote
            && !is_message
            && !is_user
            && !is_text
            && !is_greentext
            && c.attrs.is_empty()
        {
            // another emote of the message
            out.depends_on_context = true;
        } else if is_user && !is_message && !is_emote && c.attrs.is_empty() {
            if c.classes.len() > 1 {
                out.depends_on_context = true;
            }
        } else if is_chat_user
            && !is_message
            && !is_emote
            && !is_user
            && c.classes.len() == 1
            && c.attrs.is_empty()
        {
            // a name in the text (`@nick`, or the nick of somebody in chat): chat-gui makes it
            // a `<span class="chat-user">`, a sibling of the emotes (`.chat-user +
            // .emote.NoTears`)
            out.depends_on_context = true;
        } else if is_text && c.attrs.is_empty() {
            // always there
        } else if is_greentext && c.classes.len() == 1 && c.attrs.is_empty() {
            // only there in greentext
            out.depends_on_context = true;
        } else if c.classes.is_empty()
            && c.attrs.is_empty()
            && (c.universal
                || !c.structural.is_empty()
                || c.pseudos.iter().any(|p| p.eq_ignore_ascii_case(":hover")))
        {
            // universal selector (`*`, `*:first-child`, ...) matches any message DOM node
        } else {
            out.rejected = "selector context".to_owned();
            return out;
        }
    }

    for i in 1..count {
        let comb = out.parts[i].combinator;
        let prev = &out.parts[i - 1].compound;
        if comb == b'+'
            || (comb == b'~'
                && (has(&prev.classes, "emote")
                    || (prev.classes.is_empty() && prev.attrs.is_empty())))
        {
            out.depends_on_context = true;
        }
    }

    out.specificity = out.parts.iter().fold(0i32, |n, p| {
        n.saturating_add(compound_specificity(&p.compound))
    });
    out
}
