//! The lexer and the parser for expressions.
//!
//! Expressions are the only context-free part of Piton. Thus, this module uses
//! chumsky. The text outside `{...}` is sensitive to layout, and the line parser
//! reads it. The text inside `{...}` is a usual precedence grammar.

use chumsky::prelude::*;
use piton_core::{Diagnostic, Span};

use crate::ast::{BinaryOp, Expr, ExprKind, Sigil, Spanned, UnaryOp};

/// A token inside an expression.
///
/// The token keeps the payload as text, not as a parsed number. Thus, the token
/// type can derive `Hash` and `Eq`. The chumsky error type requires them.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ExprToken {
    pub kind: ExprTokenKind,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExprTokenKind {
    Ident,
    Number,
    Quoted,
    Dot,
    Comma,
    Plus,
    PlusPlus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    Question,
    Colon,
    EqEq,
    BangEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    AmpAmp,
    PipePipe,
    LParen,
    RParen,
    LBracket,
    RBracket,
    /// `${`, `#{`, or `@{`. It opens a nested conversion or reference.
    DollarBrace,
    HashBrace,
    AtBrace,
    RBrace,
    Unknown,
}

impl std::fmt::Display for ExprToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

/// Splits expression source into tokens.
///
/// `base` is the absolute offset of `source` in the file. Thus, the spans show
/// real positions.
pub fn lex(source: &str, base: usize) -> (Vec<(ExprToken, std::ops::Range<usize>)>, Vec<Diagnostic>) {
    let mut tokens = Vec::new();
    let diagnostics = Vec::new();
    let chars: Vec<char> = source.chars().collect();
    // This holds the byte offset of each char index. Thus, the spans stay in bytes.
    let mut offsets = Vec::with_capacity(chars.len() + 1);
    let mut offset = 0usize;
    for ch in &chars {
        offsets.push(offset);
        offset += ch.len_utf8();
    }
    offsets.push(offset);

    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        // piton: Numbers.representation
        // A minus is always part of a number. Where a value is necessary,
        // `-5` is a negative literal. No minus can come before an expression.
        // Thus, `-price` is a `-` with nothing on its left.
        let expects_value = tokens.last().is_none_or(|(token, _): &(ExprToken, _)| {
            !matches!(
                token.kind,
                ExprTokenKind::Ident
                    | ExprTokenKind::Number
                    | ExprTokenKind::Quoted
                    | ExprTokenKind::RParen
                    | ExprTokenKind::RBracket
                    | ExprTokenKind::RBrace
            )
        });
        let negative = ch == '-' && expects_value && chars.get(i + 1).is_some_and(|c| c.is_ascii_digit());
        let (kind, len) = match ch {
            '-' if negative => {
                let mut j = i + 1;
                while j < chars.len()
                    && (chars[j].is_ascii_digit() || chars[j] == '_' || chars[j] == '.')
                {
                    if chars[j] == '.' && !chars.get(j + 1).is_some_and(|c| c.is_ascii_digit()) {
                        break;
                    }
                    j += 1;
                }
                (ExprTokenKind::Number, j - i)
            }
            '0'..='9' => {
                let mut j = i;
                while j < chars.len()
                    && (chars[j].is_ascii_digit() || chars[j] == '_' || chars[j] == '.')
                {
                    // A dot continues the number only when a digit follows it.
                    // If not, the dot is property access on a numeric key.
                    if chars[j] == '.' && !chars.get(j + 1).is_some_and(|c| c.is_ascii_digit()) {
                        break;
                    }
                    j += 1;
                }
                (ExprTokenKind::Number, j - i)
            }
            '"' => {
                let mut j = i + 1;
                while j < chars.len() && chars[j] != '"' {
                    if chars[j] == '\\' {
                        j += 1;
                    }
                    j += 1;
                }
                let len = (j.min(chars.len()) + 1).min(chars.len()) - i;
                (ExprTokenKind::Quoted, len.max(1))
            }
            c if c.is_alphabetic() || c == '_' => {
                let mut j = i;
                loop {
                    while j < chars.len() && (chars[j].is_alphanumeric() || chars[j] == '_') {
                        j += 1;
                    }
                    // piton: Dictionaries.hyphenatedKeys
                    // A hyphen in the middle of a name is part of the name.
                    // Thus, `config.foo-bar` reads the key `foo-bar`.
                    // Subtraction must have spaces around it.
                    if j + 1 < chars.len()
                        && chars[j] == '-'
                        && (chars[j + 1].is_alphanumeric() || chars[j + 1] == '_')
                    {
                        j += 1;
                        continue;
                    }
                    break;
                }
                (ExprTokenKind::Ident, j - i)
            }
            '$' if chars.get(i + 1) == Some(&'{') => (ExprTokenKind::DollarBrace, 2),
            '#' if chars.get(i + 1) == Some(&'{') => (ExprTokenKind::HashBrace, 2),
            '@' if chars.get(i + 1) == Some(&'{') => (ExprTokenKind::AtBrace, 2),
            '}' => (ExprTokenKind::RBrace, 1),
            '.' => (ExprTokenKind::Dot, 1),
            ',' => (ExprTokenKind::Comma, 1),
            '+' if chars.get(i + 1) == Some(&'+') => (ExprTokenKind::PlusPlus, 2),
            '+' => (ExprTokenKind::Plus, 1),
            '-' => (ExprTokenKind::Minus, 1),
            '*' => (ExprTokenKind::Star, 1),
            '/' => (ExprTokenKind::Slash, 1),
            '%' => (ExprTokenKind::Percent, 1),
            '?' => (ExprTokenKind::Question, 1),
            ':' => (ExprTokenKind::Colon, 1),
            '(' => (ExprTokenKind::LParen, 1),
            ')' => (ExprTokenKind::RParen, 1),
            '[' => (ExprTokenKind::LBracket, 1),
            ']' => (ExprTokenKind::RBracket, 1),
            '=' if chars.get(i + 1) == Some(&'=') => (ExprTokenKind::EqEq, 2),
            '!' if chars.get(i + 1) == Some(&'=') => (ExprTokenKind::BangEq, 2),
            '!' => (ExprTokenKind::Bang, 1),
            '<' if chars.get(i + 1) == Some(&'=') => (ExprTokenKind::LtEq, 2),
            '<' => (ExprTokenKind::Lt, 1),
            '>' if chars.get(i + 1) == Some(&'=') => (ExprTokenKind::GtEq, 2),
            '>' => (ExprTokenKind::Gt, 1),
            '&' if chars.get(i + 1) == Some(&'&') => (ExprTokenKind::AmpAmp, 2),
            '|' if chars.get(i + 1) == Some(&'|') => (ExprTokenKind::PipePipe, 2),
            _ => (ExprTokenKind::Unknown, 1),
        };
        i = (start + len).min(chars.len()).max(start + 1);
        let text: String = chars[start..i.min(chars.len())].iter().collect();
        let range = (base + offsets[start])..(base + offsets[i.min(chars.len())]);
        tokens.push((ExprToken { kind, text }, range));
    }
    (tokens, diagnostics)
}

fn token(kind: ExprTokenKind) -> impl Parser<ExprToken, ExprToken, Error = Simple<ExprToken>> + Clone
{
    filter(move |t: &ExprToken| t.kind == kind)
}

fn binary_of(kind: ExprTokenKind) -> BinaryOp {
    match kind {
        ExprTokenKind::Plus => BinaryOp::Add,
        ExprTokenKind::PlusPlus => BinaryOp::Concat,
        ExprTokenKind::Minus => BinaryOp::Subtract,
        ExprTokenKind::Star => BinaryOp::Multiply,
        ExprTokenKind::Slash => BinaryOp::Divide,
        ExprTokenKind::Percent => BinaryOp::Modulo,
        ExprTokenKind::EqEq => BinaryOp::Equal,
        ExprTokenKind::BangEq => BinaryOp::NotEqual,
        ExprTokenKind::Lt => BinaryOp::Less,
        ExprTokenKind::LtEq => BinaryOp::LessEqual,
        ExprTokenKind::Gt => BinaryOp::Greater,
        ExprTokenKind::GtEq => BinaryOp::GreaterEqual,
        ExprTokenKind::AmpAmp => BinaryOp::And,
        ExprTokenKind::PipePipe => BinaryOp::Or,
        other => unreachable!("{other:?} is not a binary operator"),
    }
}

/// Parses a number literal. The language permits underscores as digit
/// separators, to make numbers easier to read. This function accepts them.
pub fn parse_number(text: &str) -> Option<f64> {
    let cleaned: String = text.chars().filter(|c| *c != '_').collect();
    cleaned.parse::<f64>().ok()
}

// piton: Strings.quotes
fn unquote(text: &str) -> String {
    let inner = text
        .strip_prefix('"')
        .map(|rest| rest.strip_suffix('"').unwrap_or(rest))
        .unwrap_or(text);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn binary_level<P>(
    next: P,
    ops: &'static [ExprTokenKind],
) -> impl Parser<ExprToken, Expr, Error = Simple<ExprToken>> + Clone
where
    P: Parser<ExprToken, Expr, Error = Simple<ExprToken>> + Clone,
{
    let op = filter(move |t: &ExprToken| ops.contains(&t.kind));
    next.clone()
        .then(op.then(next).repeated())
        .foldl(|lhs, (op, rhs)| {
            let span = Span::new(lhs.span.start, rhs.span.end);
            Expr {
                span,
                kind: ExprKind::Binary(binary_of(op.kind), Box::new(lhs), Box::new(rhs)),
            }
        })
}

/// Builds the expression grammar.
// piton: Operators.precedence
pub fn parser() -> impl Parser<ExprToken, Expr, Error = Simple<ExprToken>> + Clone {
    recursive(|expr| {
        let ident = token(ExprTokenKind::Ident);

        let atom = choice((
            token(ExprTokenKind::Number).map_with_span(|t: ExprToken, span: std::ops::Range<usize>| Expr {
                span: span.into(),
                kind: parse_number(&t.text).map_or(ExprKind::Error, ExprKind::Number),
            }),
            token(ExprTokenKind::Quoted).map_with_span(|t: ExprToken, span: std::ops::Range<usize>| {
                Expr {
                    span: span.into(),
                    kind: ExprKind::Quoted(unquote(&t.text)),
                }
            }),
            ident.map_with_span(|t: ExprToken, span: std::ops::Range<usize>| {
                let kind = match t.text.as_str() {
                    "true" => ExprKind::Bool(true),
                    "false" => ExprKind::Bool(false),
                    "null" => ExprKind::Null,
                    "this" => ExprKind::This,
                    "self" => ExprKind::SelfRef,
                    "super" => ExprKind::Super,
                    _ => ExprKind::Name(t.text.clone()),
                };
                Expr {
                    span: span.into(),
                    kind,
                }
            }),
            expr.clone()
                .separated_by(token(ExprTokenKind::Comma))
                .allow_trailing()
                .delimited_by(
                    token(ExprTokenKind::LBracket),
                    token(ExprTokenKind::RBracket),
                )
                .map_with_span(|items, span: std::ops::Range<usize>| Expr {
                    span: span.into(),
                    kind: ExprKind::List(items),
                }),
            expr.clone()
                .delimited_by(token(ExprTokenKind::LParen), token(ExprTokenKind::RParen))
                .map_with_span(|inner: Expr, span: std::ops::Range<usize>| Expr {
                    span: span.into(),
                    kind: ExprKind::Paren(Box::new(inner)),
                }),
            filter(|t: &ExprToken| {
                matches!(
                    t.kind,
                    ExprTokenKind::DollarBrace | ExprTokenKind::HashBrace | ExprTokenKind::AtBrace
                )
            })
            .then(expr.clone())
            .then_ignore(token(ExprTokenKind::RBrace))
            .map_with_span(|(open, inner): (ExprToken, Expr), span: std::ops::Range<usize>| {
                let sigil = match open.kind {
                    ExprTokenKind::DollarBrace => Sigil::Stringify,
                    ExprTokenKind::HashBrace => Sigil::Numeric,
                    _ => Sigil::Reference,
                };
                Expr {
                    span: span.into(),
                    kind: ExprKind::Nested(sigil, Box::new(inner)),
                }
            }),
        ));

        // piton: PropertyAccessOperator.description
        // Property access binds more tightly than all operators.
        let access = atom
            .then(
                token(ExprTokenKind::Dot)
                    .ignore_then(
                        filter(|t: &ExprToken| {
                            matches!(t.kind, ExprTokenKind::Ident | ExprTokenKind::Number)
                        })
                        .map_with_span(|t: ExprToken, span: std::ops::Range<usize>| {
                            Spanned::new(span.into(), t.text)
                        }),
                    )
                    .repeated(),
            )
            .foldl(|base, field| {
                let span = Span::new(base.span.start, field.span.end);
                Expr {
                    span,
                    kind: ExprKind::Field(Box::new(base), field),
                }
            });

        let unary = filter(|t: &ExprToken| t.kind == ExprTokenKind::Bang)
        .map_with_span(|t: ExprToken, span: std::ops::Range<usize>| (t, Span::from(span)))
        .repeated()
        .then(access)
        .foldr(|(op, op_span), operand| {
            let span = Span::new(op_span.start, operand.span.end);
            let _ = op;
            let op = UnaryOp::Not;
            Expr {
                span,
                kind: ExprKind::Unary(op, Box::new(operand)),
            }
        });

        // piton: ArithmeticOperators.orderOfPrecedence
        let product = binary_level(
            unary,
            &[
                ExprTokenKind::Star,
                ExprTokenKind::Slash,
                ExprTokenKind::Percent,
            ],
        );
        let sum = binary_level(
            product,
            &[
                ExprTokenKind::Plus,
                ExprTokenKind::PlusPlus,
                ExprTokenKind::Minus,
            ],
        );
        let comparison = binary_level(
            sum,
            &[
                ExprTokenKind::Lt,
                ExprTokenKind::LtEq,
                ExprTokenKind::Gt,
                ExprTokenKind::GtEq,
            ],
        );
        let equality = binary_level(
            comparison,
            &[ExprTokenKind::EqEq, ExprTokenKind::BangEq],
        );
        let and = binary_level(equality, &[ExprTokenKind::AmpAmp]);
        let or = binary_level(and, &[ExprTokenKind::PipePipe]);

        // piton: TernaryOperator.description
        // The ternary is right-associative. Thus, you can chain it in the two slots.
        or.clone()
            .then(
                token(ExprTokenKind::Question)
                    .ignore_then(expr.clone())
                    .then_ignore(token(ExprTokenKind::Colon))
                    .then(expr)
                    .or_not(),
            )
            .map(|(condition, branches)| match branches {
                None => condition,
                Some((consequent, alternative)) => {
                    let span = Span::new(condition.span.start, alternative.span.end);
                    Expr {
                        span,
                        kind: ExprKind::Ternary(
                            Box::new(condition),
                            Box::new(consequent),
                            Box::new(alternative),
                        ),
                    }
                }
            })
    })
    .then_ignore(end())
}

/// Parses one expression. When the source does not parse, it returns a
/// recovered [`ExprKind::Error`] node and a diagnostic.
pub fn parse(source: &str, base: usize, file: &std::path::Path) -> (Expr, Vec<Diagnostic>) {
    let span = Span::new(base, base + source.len());
    let (tokens, mut diagnostics) = lex(source, base);
    if tokens.is_empty() {
        diagnostics.push(Diagnostic::error(
            "empty-expression",
            "expression is empty",
            file,
            span,
        ));
        return (
            Expr {
                span,
                kind: ExprKind::Error,
            },
            diagnostics,
        );
    }

    // piton: Expressions.description
    // The parser and the evaluator go down one level of the stack for each
    // level of nesting. Thus a limit on the nesting keeps the stack safe.
    // Brackets and the ternary nest in the parser. All other operators nest
    // only in the tree that the parser makes.
    let nesting = tokens
        .iter()
        .scan(0usize, |depth, (token, _)| {
            match token.kind {
                ExprTokenKind::LParen
                | ExprTokenKind::LBracket
                | ExprTokenKind::DollarBrace
                | ExprTokenKind::HashBrace
                | ExprTokenKind::AtBrace
                | ExprTokenKind::Question => *depth += 1,
                ExprTokenKind::RParen | ExprTokenKind::RBracket | ExprTokenKind::RBrace => {
                    *depth = depth.saturating_sub(1)
                }
                _ => {}
            }
            Some(*depth)
        })
        .max()
        .unwrap_or(0);
    if nesting > MAX_DEPTH {
        diagnostics.push(too_deep(file, span));
        return (Expr { span, kind: ExprKind::Error }, diagnostics);
    }

    let eoi = base + source.len();
    let stream = chumsky::Stream::from_iter(eoi..eoi + 1, tokens.into_iter());
    match parser().parse(stream) {
        Ok(expr) if depth(&expr) > MAX_DEPTH => {
            release(expr);
            diagnostics.push(too_deep(file, span));
            (Expr { span, kind: ExprKind::Error }, diagnostics)
        }
        Ok(expr) => (expr, diagnostics),
        Err(errors) => {
            for error in errors {
                let range = error.span();
                diagnostics.push(Diagnostic::error(
                    "invalid-expression",
                    describe(&error),
                    file,
                    Span::new(range.start, range.end.max(range.start + 1)),
                ));
            }
            (
                Expr {
                    span,
                    kind: ExprKind::Error,
                },
                diagnostics,
            )
        }
    }
}

/// The largest number of levels that one expression can nest.
pub const MAX_DEPTH: usize = 256;

fn too_deep(file: &std::path::Path, span: Span) -> Diagnostic {
    Diagnostic::error(
        "too-deep",
        format!("this expression nests more than {MAX_DEPTH} levels deep"),
        file,
        span,
    )
    .with_help("split it into variables or properties")
}

/// The children of an expression node.
fn children(expr: &Expr) -> Vec<&Expr> {
    match &expr.kind {
        ExprKind::Field(inner, _)
        | ExprKind::Unary(_, inner)
        | ExprKind::Paren(inner)
        | ExprKind::Nested(_, inner) => vec![inner],
        ExprKind::Binary(_, left, right) => vec![left, right],
        ExprKind::Ternary(a, b, c) => vec![a, b, c],
        ExprKind::List(items) => items.iter().collect(),
        _ => Vec::new(),
    }
}

/// The number of levels of the tree of `expr`. The walk has no recursion.
fn depth(expr: &Expr) -> usize {
    let mut deepest = 0;
    let mut stack = vec![(expr, 1usize)];
    while let Some((node, level)) = stack.pop() {
        deepest = deepest.max(level);
        stack.extend(children(node).into_iter().map(|child| (child, level + 1)));
    }
    deepest
}

/// Drops a tree without recursion. The usual drop of a very deep tree goes
/// down the stack once for each level.
fn release(expr: Expr) {
    let mut stack = vec![expr];
    while let Some(mut node) = stack.pop() {
        match std::mem::replace(&mut node.kind, ExprKind::Error) {
            ExprKind::Field(inner, _)
            | ExprKind::Unary(_, inner)
            | ExprKind::Paren(inner)
            | ExprKind::Nested(_, inner) => stack.push(*inner),
            ExprKind::Binary(_, left, right) => stack.extend([*left, *right]),
            ExprKind::Ternary(a, b, c) => stack.extend([*a, *b, *c]),
            ExprKind::List(items) => stack.extend(items),
            _ => {}
        }
    }
}

fn describe(error: &Simple<ExprToken>) -> String {
    match error.found() {
        Some(token) => format!("unexpected `{}` in expression", token.text),
        None => "unexpected end of expression".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn parse_ok(source: &str) -> Expr {
        let (expr, diagnostics) = parse(source, 0, Path::new("test.pi"));
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        expr
    }

    #[test]
    fn arithmetic_precedence_follows_mathematics() {
        let expr = parse_ok("1 + 2 * 3");
        match expr.kind {
            ExprKind::Binary(BinaryOp::Add, _, rhs) => {
                assert!(matches!(rhs.kind, ExprKind::Binary(BinaryOp::Multiply, ..)));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn parentheses_alter_order() {
        let expr = parse_ok("(1 + 2) * 3");
        assert!(matches!(
            expr.kind,
            ExprKind::Binary(BinaryOp::Multiply, ..)
        ));
    }

    #[test]
    fn property_access_binds_tightest() {
        let expr = parse_ok("myDictionary.list + [4, 5, 6]");
        match expr.kind {
            ExprKind::Binary(BinaryOp::Add, lhs, rhs) => {
                assert!(matches!(lhs.kind, ExprKind::Field(..)));
                assert!(matches!(rhs.kind, ExprKind::List(ref items) if items.len() == 3));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn keywords_become_their_own_nodes() {
        assert!(matches!(parse_ok("super.items").kind, ExprKind::Field(..)));
        assert!(matches!(parse_ok("self").kind, ExprKind::SelfRef));
        assert!(matches!(parse_ok("this").kind, ExprKind::This));
        assert!(matches!(parse_ok("null").kind, ExprKind::Null));
    }

    #[test]
    fn ternary_chains_on_the_right() {
        let expr = parse_ok("a ? b : c ? d : e");
        match expr.kind {
            ExprKind::Ternary(_, _, alternative) => {
                assert!(matches!(alternative.kind, ExprKind::Ternary(..)));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn numbers_allow_underscore_separators() {
        assert_eq!(parse_number("1_200_000.00"), Some(1_200_000.0));
        assert_eq!(parse_number("0.14"), Some(0.14));
    }

    #[test]
    fn quoted_strings_keep_their_text() {
        assert_eq!(
            parse_ok("\"false\"").kind,
            ExprKind::Quoted("false".to_string())
        );
    }

    #[test]
    fn hyphens_inside_names_are_part_of_the_name() {
        match parse_ok("config.foo-bar").kind {
            ExprKind::Field(_, field) => assert_eq!(field.value, "foo-bar"),
            other => panic!("unexpected {other:?}"),
        }
        assert!(matches!(parse_ok("a - b").kind, ExprKind::Binary(BinaryOp::Subtract, ..)));
    }

    #[test]
    fn sigils_nest_inside_expressions() {
        match parse_ok("@{Button} == @{Card.color}").kind {
            ExprKind::Binary(BinaryOp::Equal, lhs, rhs) => {
                assert!(matches!(lhs.kind, ExprKind::Nested(Sigil::Reference, _)));
                assert!(matches!(rhs.kind, ExprKind::Nested(Sigil::Reference, _)));
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(matches!(parse_ok("\"a\" + ${true}").kind, ExprKind::Binary(..)));
    }

    #[test]
    fn a_minus_is_only_part_of_a_number() {
        assert_eq!(parse_ok("-5").kind, ExprKind::Number(-5.0));
        assert!(matches!(parse_ok("2 - -1").kind, ExprKind::Binary(BinaryOp::Subtract, _, _)));
        assert!(matches!(parse_ok("2 -1").kind, ExprKind::Binary(BinaryOp::Subtract, _, _)));
        let (_, diagnostics) = parse("-price", 0, Path::new("test.pi"));
        assert!(!diagnostics.is_empty(), "there is no minus in front of an expression");
    }

    #[test]
    fn deep_nesting_is_an_error_and_not_a_crash() {
        // A thread with a small stack shows that no part goes down the stack
        // once for each level.
        let result = std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(|| {
                let file = Path::new("test.pi");
                let deep = [
                    format!("{}1{}", "[".repeat(20_000), "]".repeat(20_000)),
                    format!("{}true", "!".repeat(20_000)),
                    format!("x{}", ".a".repeat(20_000)),
                    format!("1{}", " + 1".repeat(20_000)),
                    format!("{}1", "true ? 1 : ".repeat(20_000)),
                ];
                for source in &deep {
                    let (expr, diagnostics) = parse(source, 0, file);
                    assert!(matches!(expr.kind, ExprKind::Error));
                    assert!(diagnostics.iter().any(|d| d.code == "too-deep"), "{diagnostics:?}");
                }
                let fine = format!("{}1{}", "(".repeat(MAX_DEPTH - 1), ")".repeat(MAX_DEPTH - 1));
                assert!(parse(&fine, 0, file).1.is_empty());
            })
            .expect("thread")
            .join();
        assert!(result.is_ok());
    }

    #[test]
    fn invalid_expressions_recover() {
        let (expr, diagnostics) = parse("1 +", 0, Path::new("test.pi"));
        assert!(matches!(expr.kind, ExprKind::Error));
        assert!(!diagnostics.is_empty());
    }
}
