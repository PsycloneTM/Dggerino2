// SPDX-License-Identifier: MIT
//! `calc()`, `min()`, `max()` and `clamp()` of lengths, times and numbers.

use crate::text::{is_space, lower, parse_number_prefix, trim};

/// What a `calc()` is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalcKind {
    /// A plain number (`calc(2 * 3)`, or a length divided by a length).
    Number,
    /// A length; the value is in px.
    Length,
    /// A time; the value is in milliseconds.
    Time,
}

/// The value of a `calc()`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CalcValue {
    /// The value (px, ms or unitless).
    pub value: f64,
    /// What it is.
    pub kind: CalcKind,
}

const MAX_DEPTH: i32 = 16;

/// A recursive descent parser over one expression. `ok` turns false on the first thing that isn't
/// understood and everything after that is ignored.
struct CalcParser<'a> {
    text: &'a str,
    pos: usize,
    ok: bool,
}

impl<'a> CalcParser<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            pos: 0,
            ok: true,
        }
    }

    fn byte(&self, at: usize) -> Option<u8> {
        self.text.as_bytes().get(at).copied()
    }

    fn parse_all(&mut self) -> Option<CalcValue> {
        // the whole text is one function call (`calc(...)`)
        let value = self.parse_factor(0);
        self.skip_space();
        if !self.ok || value.is_none() || self.pos != self.text.len() {
            return None;
        }
        value
    }

    fn skip_space(&mut self) {
        while self.byte(self.pos).is_some_and(is_space) {
            self.pos += 1;
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        self.skip_space();
        if self.byte(self.pos) == Some(c) {
            self.pos += 1;
            return true;
        }
        false
    }

    fn fail(&mut self) -> Option<CalcValue> {
        self.ok = false;
        None
    }

    fn finite(&mut self, value: CalcValue) -> Option<CalcValue> {
        if !value.value.is_finite() {
            return self.fail();
        }
        Some(value)
    }

    fn parse_sum(&mut self, depth: i32) -> Option<CalcValue> {
        let mut left = self.parse_product(depth);
        while self.ok {
            let Some(l) = left else { break };
            self.skip_space();
            let Some(op) = self.byte(self.pos) else { break };
            if op != b'+' && op != b'-' {
                break;
            }
            self.pos += 1;
            let Some(r) = self.parse_product(depth) else {
                return self.fail();
            };
            if l.kind != r.kind {
                return self.fail();
            }
            let value = if op == b'+' {
                l.value + r.value
            } else {
                l.value - r.value
            };
            left = self.finite(CalcValue {
                value,
                kind: l.kind,
            });
        }
        left
    }

    fn parse_product(&mut self, depth: i32) -> Option<CalcValue> {
        let mut left = self.parse_factor(depth);
        while self.ok {
            let Some(l) = left else { break };
            self.skip_space();
            let Some(op) = self.byte(self.pos) else { break };
            if op != b'*' && op != b'/' {
                break;
            }
            self.pos += 1;
            let Some(r) = self.parse_factor(depth) else {
                return self.fail();
            };
            if op == b'*' {
                if l.kind != CalcKind::Number && r.kind != CalcKind::Number {
                    return self.fail(); // px * px isn't a length
                }
                let kind = if l.kind == CalcKind::Number {
                    r.kind
                } else {
                    l.kind
                };
                left = self.finite(CalcValue {
                    value: l.value * r.value,
                    kind,
                });
            } else {
                if r.value == 0.0 {
                    return self.fail();
                }
                if r.kind == CalcKind::Number {
                    left = self.finite(CalcValue {
                        value: l.value / r.value,
                        kind: l.kind,
                    });
                } else if r.kind == l.kind {
                    left = self.finite(CalcValue {
                        value: l.value / r.value,
                        kind: CalcKind::Number,
                    });
                } else {
                    return self.fail();
                }
            }
        }
        left
    }

    /// The arguments of `min(a, b, ...)` and friends.
    fn parse_arguments(&mut self, depth: i32) -> Option<Vec<CalcValue>> {
        let mut out: Vec<CalcValue> = Vec::new();
        loop {
            let value = self.parse_sum(depth);
            let bad = match (&value, out.first()) {
                (None, _) => true,
                (Some(v), Some(first)) => v.kind != first.kind,
                _ => false,
            };
            if bad || !self.ok {
                self.ok = false;
                return None;
            }
            out.extend(value);
            if self.eat(b',') {
                continue;
            }
            return Some(out);
        }
    }

    fn parse_factor(&mut self, depth: i32) -> Option<CalcValue> {
        if depth > MAX_DEPTH {
            return self.fail();
        }
        self.skip_space();
        if self.pos >= self.text.len() {
            return self.fail();
        }

        // `(...)`
        if self.byte(self.pos) == Some(b'(') {
            self.pos += 1;
            let inner = self.parse_sum(depth + 1);
            if inner.is_none() || !self.eat(b')') {
                return self.fail();
            }
            return inner;
        }

        // `calc(...)`, `min(...)`, `max(...)`, `clamp(...)`
        let mut name_end = self.pos;
        while self
            .byte(name_end)
            .is_some_and(|c| c.is_ascii_alphabetic() || c == b'-')
        {
            name_end += 1;
        }
        if name_end > self.pos && self.byte(name_end) == Some(b'(') {
            let name = lower(&self.text[self.pos..name_end]);
            self.pos = name_end + 1;
            if matches!(name.as_str(), "calc" | "-webkit-calc" | "-moz-calc") {
                let inner = self.parse_sum(depth + 1);
                if inner.is_none() || !self.eat(b')') {
                    return self.fail();
                }
                return inner;
            }
            if matches!(name.as_str(), "min" | "max" | "clamp") {
                let args = self.parse_arguments(depth + 1);
                let Some(args) = args else { return self.fail() };
                if !self.eat(b')') {
                    return self.fail();
                }
                if name == "clamp" {
                    if args.len() != 3 {
                        return self.fail();
                    }
                    let lo = args[0].value;
                    let hi = args[2].value;
                    return Some(CalcValue {
                        value: lo.max(args[1].value.min(hi)),
                        kind: args[0].kind,
                    });
                }
                let mut out = args[0];
                for arg in &args {
                    out.value = if name == "min" {
                        out.value.min(arg.value)
                    } else {
                        out.value.max(arg.value)
                    };
                }
                return Some(out);
            }
            return self.fail(); // var(), env(), sin(), ...
        }

        // a number with its unit
        let Some((number, consumed)) = parse_number_prefix(&self.text[self.pos..]) else {
            return self.fail();
        };
        self.pos += consumed;
        let mut unit_end = self.pos;
        while self
            .byte(unit_end)
            .is_some_and(|c| c.is_ascii_alphabetic() || c == b'%')
        {
            unit_end += 1;
        }
        let unit = lower(&self.text[self.pos..unit_end]);
        self.pos = unit_end;

        match unit.as_str() {
            "" => self.finite(CalcValue {
                value: number,
                kind: CalcKind::Number,
            }),
            "px" => self.finite(CalcValue {
                value: number,
                kind: CalcKind::Length,
            }),
            "ms" => self.finite(CalcValue {
                value: number,
                kind: CalcKind::Time,
            }),
            "s" => self.finite(CalcValue {
                value: number * 1000.0,
                kind: CalcKind::Time,
            }),
            _ => self.fail(), // %, em, vw, deg, ...
        }
    }
}

/// True if `text` looks like a call of one of the functions [`eval_calc`] understands (so that a
/// caller can tell "not a calc" from "a broken calc").
#[must_use]
pub fn is_calc_expression(text: &str) -> bool {
    let text = trim(text);
    if text.len() < 5 || !text.ends_with(')') {
        return false;
    }
    let Some(open) = text.find('(') else {
        return false;
    };
    let name = lower(&text[..open]);
    matches!(
        name.as_str(),
        "calc" | "-webkit-calc" | "-moz-calc" | "min" | "max" | "clamp"
    )
}

/// The value of a `calc()`, `min()`, `max()` or `clamp()` expression, as one whole:
/// `calc(76px * -15)`, `calc(.035s * 57)`, `calc((100px - 4px) / 2)`.
///
/// Understood: `+ - * /`, parentheses, nesting, numbers and the units `px`, `s` and `ms`, with the
/// type rules of CSS. Percentages and other units are rejected, as is anything that isn't finite or
/// is too deeply nested. `var()` has to be replaced before. Returns `None` if `text` isn't (only)
/// such an expression.
#[must_use]
pub fn eval_calc(text: &str) -> Option<CalcValue> {
    let text = trim(text);
    // nothing real is this long
    if text.len() > 512 || !is_calc_expression(text) {
        return None;
    }
    CalcParser::new(text).parse_all()
}
