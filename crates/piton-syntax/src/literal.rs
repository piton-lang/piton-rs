//! The sense of a whole value when the value is not prose.
//!
//! The type of a value without a constraint comes from the text of the value.
//! `42` is a number. `true` is a boolean. `null` is no value. All other text is
//! a string. The evaluator uses this rule. The parser marks the same values in
//! the syntax tree. Thus the two share the rule here, and the two do not keep a copy.

use crate::kind::SyntaxKind;

/// Parses a Piton number literal. A number literal has an optional minus and
/// digits. A `_` can be between two digits. A maximum of one `.` can be in it,
/// with a digit on each side of it. `.5`, `5.`, `1e3` and `1__0` are not numbers.
// piton: Numbers.description
pub fn parse_number_literal(text: &str) -> Option<f64> {
    let text = text.trim();
    let digits = text.strip_prefix('-').unwrap_or(text);
    if !digits.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut seen_dot = false;
    let mut previous = ' ';
    for ch in digits.chars() {
        match ch {
            '0'..='9' => {}
            '_' if previous.is_ascii_digit() => {}
            '.' if !seen_dot && previous.is_ascii_digit() => seen_dot = true,
            _ => return None,
        }
        previous = ch;
    }
    if !previous.is_ascii_digit() {
        return None;
    }
    let cleaned: String = text.chars().filter(|c| *c != '_').collect();
    cleaned.parse::<f64>().ok()
}

/// The token kind of a value with exactly the text `text`, when the value is not prose.
// piton: Inference.description
// piton: Booleans.description
// piton: Null.description
pub fn whole_value_kind(text: &str) -> Option<SyntaxKind> {
    match text {
        "true" => Some(SyntaxKind::KW_TRUE),
        "false" => Some(SyntaxKind::KW_FALSE),
        "null" => Some(SyntaxKind::KW_NULL),
        _ if parse_number_literal(text).is_some() => Some(SyntaxKind::NUMBER),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_follow_the_language() {
        for number in ["3", "-1_000.50", "0.5", "42"] {
            assert!(parse_number_literal(number).is_some(), "{number}");
        }
        for text in [".5", "5.", "1e3", "1__0", "_1", "3 apples", "-", "1.2.3"] {
            assert!(parse_number_literal(text).is_none(), "{text}");
        }
    }

    #[test]
    fn whole_values_are_classified() {
        assert_eq!(whole_value_kind("true"), Some(SyntaxKind::KW_TRUE));
        assert_eq!(whole_value_kind("null"), Some(SyntaxKind::KW_NULL));
        assert_eq!(whole_value_kind("12"), Some(SyntaxKind::NUMBER));
        assert_eq!(whole_value_kind("true story"), None);
    }
}
