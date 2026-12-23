// SPDX-License-Identifier: MIT
//! Tokens, the parser and the type check: `Tokenizer`, `FilterParser` and each expression's
//! `synthesizeType` and `filterString`.

use pcre2::bytes::{Regex, RegexBuilder};

use super::Type;

/// A regular expression as written, or the operator of a token.
const TOKENS: &str =
    r#"((r|ri)?")(\\"|[^"])*"|[\w.]+|(<=?|>=?|!=?|==|\|\||&&|\+|-|\*|/|%)+|[()]|[{},]"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Op {
    And,
    Or,
    Plus,
    Minus,
    Multiply,
    Divide,
    Mod,
    Eq,
    NotEq,
    Lt,
    Gt,
    Lte,
    Gte,
    Contains,
    StartsWith,
    EndsWith,
    Match,
}

impl Op {
    fn text(self) -> &'static str {
        match self {
            Self::And => "&&",
            Self::Or => "||",
            Self::Plus => "+",
            Self::Minus => "-",
            Self::Multiply => "*",
            Self::Divide => "/",
            Self::Mod => "%",
            Self::Eq => "==",
            Self::NotEq => "!=",
            Self::Lt => "<",
            Self::Gt => ">",
            Self::Lte => "<=",
            Self::Gte => ">=",
            Self::Contains => "contains",
            Self::StartsWith => "startswith",
            Self::EndsWith => "endswith",
            Self::Match => "match",
        }
    }

    fn is_math(self) -> bool {
        matches!(
            self,
            Self::Plus | Self::Minus | Self::Multiply | Self::Divide | Self::Mod
        )
    }
}

/// The identifiers of `VALID_IDENTIFIERS_MAP`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    AuthorBadges,
    AuthorExternalBadges,
    AuthorColor,
    AuthorName,
    AuthorUserId,
    AuthorNoColor,
    AuthorSubbed,
    AuthorSubLength,
    BitsAmount,
    ChannelName,
    ChannelWatching,
    ChannelLive,
    /// One of the `flags.` identifiers; empty for the deprecated ones.
    Flag(chat_model::flags::MessageFlags),
    MessageContent,
    MessageLength,
    RewardTitle,
    RewardCost,
    RewardId,
}

impl Field {
    fn value_type(self) -> Type {
        match self {
            Self::AuthorBadges | Self::AuthorExternalBadges => Type::StringList,
            Self::AuthorColor => Type::Color,
            Self::AuthorName
            | Self::AuthorUserId
            | Self::ChannelName
            | Self::MessageContent
            | Self::RewardTitle
            | Self::RewardId => Type::String,
            Self::AuthorSubLength | Self::BitsAmount | Self::MessageLength | Self::RewardCost => {
                Type::Int
            }
            Self::AuthorNoColor
            | Self::AuthorSubbed
            | Self::ChannelWatching
            | Self::ChannelLive
            | Self::Flag(_) => Type::Bool,
        }
    }

    fn named(name: &str) -> Option<Self> {
        use chat_model::flags::MessageFlags as F;
        Some(match name {
            "author.badges" => Self::AuthorBadges,
            "author.external_badges" => Self::AuthorExternalBadges,
            "author.color" => Self::AuthorColor,
            "author.name" => Self::AuthorName,
            "author.user_id" => Self::AuthorUserId,
            "author.no_color" => Self::AuthorNoColor,
            "author.subbed" => Self::AuthorSubbed,
            "author.sub_length" => Self::AuthorSubLength,
            "bits.amount" => Self::BitsAmount,
            "channel.name" => Self::ChannelName,
            "channel.watching" => Self::ChannelWatching,
            "channel.live" => Self::ChannelLive,
            "flags.action" => Self::Flag(F::ACTION),
            "flags.highlighted" => Self::Flag(F::HIGHLIGHTED),
            "flags.points_redeemed" => Self::Flag(F::REDEEMED_HIGHLIGHT),
            "flags.sub_message" => Self::Flag(F::SUBSCRIPTION),
            "flags.system_message" => Self::Flag(F::SYSTEM),
            "flags.reward_message" => Self::Flag(F::REDEEMED_CHANNEL_POINT_REWARD),
            "flags.first_message" => Self::Flag(F::FIRST_MESSAGE),
            "flags.elevated_message" | "flags.hype_chat" => Self::Flag(F::empty()),
            "flags.cheer_message" => Self::Flag(F::CHEER_MESSAGE),
            "flags.whisper" => Self::Flag(F::WHISPER),
            "flags.reply" => Self::Flag(F::REPLY_MESSAGE),
            "flags.automod" => Self::Flag(F::AUTO_MOD),
            "flags.restricted" => Self::Flag(F::RESTRICTED_MESSAGE),
            "flags.monitored" => Self::Flag(F::MONITORED_MESSAGE),
            "flags.shared" => Self::Flag(F::SHARED_MESSAGE),
            "flags.similar" => Self::Flag(F::SIMILAR),
            "flags.watch_streak" => Self::Flag(F::WATCH_STREAK),
            "flags.announcement" => Self::Flag(F::ANNOUNCEMENT),
            "message.content" => Self::MessageContent,
            "message.length" => Self::MessageLength,
            "reward.title" => Self::RewardTitle,
            "reward.cost" => Self::RewardCost,
            "reward.id" => Self::RewardId,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Binary(Op),
    Not,
    Open,
    Close,
    ListStart,
    ListEnd,
    Comma,
    Str,
    Int(i32),
    Identifier(Field),
    Regex,
    Unknown,
}

impl Kind {
    fn of(token: &str) -> Self {
        let op = |op| Self::Binary(op);
        match token {
            "&&" => op(Op::And),
            "||" => op(Op::Or),
            "(" => Self::Open,
            ")" => Self::Close,
            "{" => Self::ListStart,
            "}" => Self::ListEnd,
            "," => Self::Comma,
            "+" => op(Op::Plus),
            "-" => op(Op::Minus),
            "*" => op(Op::Multiply),
            "/" => op(Op::Divide),
            "%" => op(Op::Mod),
            "==" => op(Op::Eq),
            "!=" => op(Op::NotEq),
            "<" => op(Op::Lt),
            ">" => op(Op::Gt),
            "<=" => op(Op::Lte),
            ">=" => op(Op::Gte),
            "contains" => op(Op::Contains),
            "startswith" => op(Op::StartsWith),
            "endswith" => op(Op::EndsWith),
            "match" => op(Op::Match),
            "!" => Self::Not,
            _ if (token.starts_with("r\"") || token.starts_with("ri\""))
                && token.ends_with('"') =>
            {
                Self::Regex
            }
            _ if token.len() >= 2 && token.starts_with('"') && token.ends_with('"') => Self::Str,
            _ => Field::named(token)
                .map(Self::Identifier)
                .or_else(|| token.parse().ok().map(Self::Int))
                .unwrap_or(Self::Unknown),
        }
    }

    /// The name used in errors (`tokenTypeToInfoString`).
    fn info(self) -> &'static str {
        match self {
            Self::Binary(op) => match op {
                Op::And => "And",
                Op::Or => "Or",
                Op::Plus => "Plus",
                Op::Minus => "Minus",
                Op::Multiply => "Multiply",
                Op::Divide => "Divide",
                Op::Mod => "Mod",
                Op::Eq => "Eq",
                Op::NotEq => "NotEq",
                Op::Lt => "LessThan",
                Op::Gt => "GreaterThan",
                Op::Lte => "LessThanEq",
                Op::Gte => "GreaterThanEq",
                Op::Contains => "Contains",
                Op::StartsWith => "StartsWith",
                Op::EndsWith => "EndsWith",
                Op::Match => "Match",
            },
            Self::Not => "Not",
            Self::Open => "<left parenthesis>",
            Self::Close => "<right parenthesis>",
            Self::ListStart => "<list start>",
            Self::ListEnd => "<list end>",
            Self::Comma => "<comma>",
            Self::Str => "<string>",
            Self::Int(_) => "<int>",
            Self::Identifier(_) => "<identifier>",
            Self::Regex | Self::Unknown => "<unknown>",
        }
    }
}

#[derive(Debug, Clone)]
pub(super) enum Expr {
    Int(i32),
    Str(String),
    Regex {
        source: String,
        insensitive: bool,
        /// `None` for an invalid pattern, which matches nothing.
        regex: Option<Regex>,
    },
    Field(&'static str, Field),
    List(Vec<Expr>),
    Not(Box<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
}

/// The part that has no type, and why.
pub(super) struct IllTyped<'a> {
    pub expr: &'a Expr,
    pub message: &'static str,
}

impl Expr {
    pub(super) fn synthesize_type(&self) -> Result<Type, IllTyped<'_>> {
        let ill = |message| {
            Err(IllTyped {
                expr: self,
                message,
            })
        };
        match self {
            Self::Int(_) => Ok(Type::Int),
            Self::Str(_) => Ok(Type::String),
            Self::Regex { .. } => Ok(Type::RegularExpression),
            Self::Field(_, field) => Ok(field.value_type()),
            Self::List(items) => {
                let types = items
                    .iter()
                    .map(Self::synthesize_type)
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(match types.as_slice() {
                    [Type::RegularExpression, Type::Int] => Type::MatchingSpecifier,
                    all if all.iter().all(|&t| t == Type::String) => Type::StringList,
                    _ => Type::List,
                })
            }
            Self::Not(right) => match right.synthesize_type()? {
                Type::Bool => Ok(Type::Bool),
                _ => ill("Can only negate boolean values"),
            },
            Self::Binary(op, left, right) => {
                let left = left.synthesize_type()?;
                let right = right.synthesize_type()?;
                let both = |t| left == t && right == t;
                match op {
                    Op::Plus if left == Type::String => Ok(Type::String),
                    Op::Plus if both(Type::Int) => Ok(Type::Int),
                    Op::Plus => ill("Can only add Ints or concatenate a String"),
                    Op::Minus | Op::Multiply | Op::Divide | Op::Mod if both(Type::Int) => {
                        Ok(Type::Int)
                    }
                    Op::Minus | Op::Multiply | Op::Divide | Op::Mod => {
                        ill("Can only perform operation with Ints")
                    }
                    Op::And | Op::Or if both(Type::Bool) => Ok(Type::Bool),
                    Op::And | Op::Or => ill("Can only perform logical operations with Bools"),
                    Op::Eq | Op::NotEq => Ok(Type::Bool),
                    Op::Lt | Op::Gt | Op::Lte | Op::Gte if both(Type::Int) => Ok(Type::Bool),
                    Op::Lt | Op::Gt | Op::Lte | Op::Gte => {
                        ill("Can only perform comparisons with Ints")
                    }
                    Op::StartsWith | Op::EndsWith if left.is_list() || both(Type::String) => {
                        Ok(Type::Bool)
                    }
                    Op::StartsWith | Op::EndsWith => {
                        ill("Can only perform starts/ends with a List or two Strings")
                    }
                    Op::Contains if left.is_list() || both(Type::String) => Ok(Type::Bool),
                    Op::Contains => ill("Can only perform contains with a List or two Strings"),
                    Op::Match if left != Type::String => {
                        ill("Left argument of match must be a String")
                    }
                    Op::Match if right == Type::RegularExpression => Ok(Type::Bool),
                    Op::Match if right == Type::MatchingSpecifier => Ok(Type::String),
                    Op::Match => {
                        ill("Can only match on a RegularExpression or a MatchingSpecifier")
                    }
                }
            }
        }
    }

    /// The expression written out again, with every operation in parentheses.
    pub(super) fn filter_string(&self) -> String {
        let quoted = |text: &str| text.replace('"', "\\\"");
        match self {
            Self::Int(value) => value.to_string(),
            Self::Str(value) => format!("\"{}\"", quoted(value)),
            Self::Regex {
                source,
                insensitive,
                ..
            } => {
                let prefix = if *insensitive { "ri" } else { "r" };
                format!("{prefix}\"{}\"", quoted(source))
            }
            Self::Field(name, _) => (*name).to_owned(),
            Self::List(items) => {
                let items: Vec<String> = items.iter().map(Self::filter_string).collect();
                format!("{{{}}}", items.join(", "))
            }
            Self::Not(right) => format!("(!{})", right.filter_string()),
            Self::Binary(op, left, right) => format!(
                "({} {} {})",
                left.filter_string(),
                op.text(),
                right.filter_string()
            ),
        }
    }
}

/// The identifier as a static string, for writing it out again.
fn static_name(name: &str) -> &'static str {
    const NAMES: [&str; 36] = [
        "author.badges",
        "author.external_badges",
        "author.color",
        "author.name",
        "author.user_id",
        "author.no_color",
        "author.subbed",
        "author.sub_length",
        "bits.amount",
        "channel.name",
        "channel.watching",
        "channel.live",
        "flags.action",
        "flags.highlighted",
        "flags.points_redeemed",
        "flags.sub_message",
        "flags.system_message",
        "flags.reward_message",
        "flags.first_message",
        "flags.elevated_message",
        "flags.hype_chat",
        "flags.cheer_message",
        "flags.whisper",
        "flags.reply",
        "flags.automod",
        "flags.restricted",
        "flags.monitored",
        "flags.shared",
        "flags.similar",
        "flags.watch_streak",
        "flags.announcement",
        "message.content",
        "message.length",
        "reward.title",
        "reward.cost",
        "reward.id",
    ];
    NAMES
        .iter()
        .find(|&&known| known == name)
        .copied()
        .unwrap_or("")
}

/// Parentheses and lists inside each other deeper than this are refused, so that a filter from a
/// file can't overflow the stack.
const MAX_DEPTH: usize = 64;

struct Parser<'a> {
    tokens: Vec<(&'a str, Kind)>,
    at: usize,
    depth: usize,
    /// The first thing that went wrong.
    error: Option<String>,
}

/// `text` without its first `skip` bytes and the closing quote, with `\"` made `"`.
fn unquote(text: &str, skip: usize) -> String {
    text.get(skip..text.len().saturating_sub(1))
        .unwrap_or_default()
        .replace("\\\"", "\"")
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<(&'a str, Kind)> {
        self.tokens.get(self.at).copied()
    }

    fn peek_kind(&self) -> Option<Kind> {
        self.peek().map(|(_, kind)| kind)
    }

    fn fail(&mut self, message: impl Into<String>) {
        if self.error.is_none() {
            self.error = Some(message.into());
        }
    }

    fn expression(&mut self, top: bool) -> Expr {
        let mut expr = self.and();
        while self.peek_kind() == Some(Kind::Binary(Op::Or)) {
            self.at += 1;
            let next = self.and();
            expr = Expr::Binary(Op::Or, Box::new(expr), Box::new(next));
        }
        if top && let Some((token, _)) = self.peek() {
            self.fail(format!("Unexpected token at end: {token}"));
        }
        expr
    }

    fn and(&mut self) -> Expr {
        let mut expr = self.unary();
        while self.peek_kind() == Some(Kind::Binary(Op::And)) {
            self.at += 1;
            let next = self.unary();
            expr = Expr::Binary(Op::And, Box::new(expr), Box::new(next));
        }
        expr
    }

    fn unary(&mut self) -> Expr {
        if self.peek_kind() == Some(Kind::Not) {
            self.at += 1;
            return Expr::Not(Box::new(self.condition()));
        }
        self.condition()
    }

    fn condition(&mut self) -> Expr {
        let mut value = self.value();
        while let Some((token, kind)) = self.peek() {
            match kind {
                Kind::Binary(Op::And | Op::Or) | Kind::Not | Kind::Close => break,
                Kind::Binary(op) => {
                    self.at += 1;
                    let next = self.value();
                    value = Expr::Binary(op, Box::new(value), Box::new(next));
                    // Arithmetic chains; a comparison ends the condition.
                    if !op.is_math() {
                        break;
                    }
                }
                _ => {
                    self.fail(format!(
                        "Expected an operator but got {token} {}",
                        kind.info()
                    ));
                    break;
                }
            }
        }
        value
    }

    fn nested(&mut self, inner: fn(&mut Self) -> Expr) -> Expr {
        if self.depth >= MAX_DEPTH {
            self.fail("Too deeply nested");
            self.at = self.tokens.len();
            return Expr::Int(0);
        }
        self.depth += 1;
        let expr = inner(self);
        self.depth -= 1;
        expr
    }

    fn parentheses(&mut self) -> Expr {
        self.at += 1;
        let expr = self.expression(false);
        match self.peek() {
            Some((_, Kind::Close)) => self.at += 1,
            Some((token, _)) => {
                self.fail(format!("Missing closing parentheses: got {token}"));
            }
            None => self.fail("Missing closing parentheses at end of statement"),
        }
        expr
    }

    fn value(&mut self) -> Expr {
        let Some((token, kind)) = self.peek() else {
            self.fail("Unexpected end of statement");
            return Expr::Int(0);
        };
        match kind {
            Kind::Open => return self.nested(Self::parentheses),
            Kind::ListStart => return self.nested(Self::list),
            _ => self.at += 1,
        }
        match kind {
            Kind::Int(value) => Expr::Int(value),
            Kind::Str => Expr::Str(unquote(token, 1)),
            Kind::Identifier(field) => Expr::Field(static_name(token), field),
            Kind::Regex => {
                let insensitive = token.starts_with("ri");
                let source = unquote(token, if insensitive { 3 } else { 2 });
                // As `QRegularExpression` without Unicode properties.
                let regex = RegexBuilder::new()
                    .utf(true)
                    .caseless(insensitive)
                    .build(&source)
                    .ok();
                Expr::Regex {
                    source,
                    insensitive,
                    regex,
                }
            }
            _ => {
                self.fail(format!("Expected value but got {token} {}", kind.info()));
                Expr::Int(0)
            }
        }
    }

    fn list(&mut self) -> Expr {
        self.at += 1;
        let mut items = Vec::new();
        while let Some(kind) = self.peek_kind() {
            if kind == Kind::ListEnd {
                self.at += 1;
                return Expr::List(items);
            }
            if !items.is_empty() {
                if kind != Kind::Comma {
                    break;
                }
                self.at += 1;
            }
            items.push(self.value());
        }
        match self.peek() {
            Some((token, _)) => self.fail(format!("Missing closing list braces: got {token}")),
            None => self.fail("Missing closing list braces at end of statement"),
        }
        Expr::List(Vec::new())
    }
}

pub(super) fn parse(text: &str) -> Result<Expr, String> {
    let pattern = RegexBuilder::new()
        .utf(true)
        .build(TOKENS)
        .map_err(|error| error.to_string())?;
    let mut tokens = Vec::new();
    for found in pattern.find_iter(text.as_bytes()) {
        let found = found.map_err(|error| error.to_string())?;
        if let Some(token) = text.get(found.start()..found.end()) {
            tokens.push((token, Kind::of(token)));
        }
    }
    let mut parser = Parser {
        tokens,
        at: 0,
        depth: 0,
        error: None,
    };
    let expr = parser.expression(true);
    match parser.error {
        Some(error) => Err(error),
        None => Ok(expr),
    }
}
