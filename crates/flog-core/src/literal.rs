//! Literal values Flog reads: whether a number is 0 or -1 (`process_lit`), and
//! the text of a named block's first argument (`dsl_name?` and `in_method`).

use ruby_prism::Node;

use crate::ruby_format::{float_to_s, integer_to_s};
use crate::translation::{interpolated_string_value, range_is_literal, string_value, transparent_child};

/// `process_lit` skips numbers equal to 0 or -1 (`when 0, -1`), which also
/// matches 0.0, -1.0, 0r, -1r and 0i because the comparison is `==`.
pub fn is_zero_or_minus_one(node: &Node<'_>) -> bool {
    match node {
        Node::IntegerNode { .. } => {
            let (negative, limbs) = integer_digits(node.as_integer_node().unwrap().value());
            integer_is(negative, &limbs, 0) || integer_is(negative, &limbs, -1)
        }
        Node::FloatNode { .. } => {
            let value = node.as_float_node().unwrap().value();
            value == 0.0 || value == -1.0
        }
        Node::RationalNode { .. } => {
            let rational = node.as_rational_node().unwrap();
            let (numerator_negative, numerator) = integer_digits(rational.numerator());
            let (_, denominator) = integer_digits(rational.denominator());
            let numerator_is_zero = numerator.iter().all(|limb| *limb == 0);
            let numerator_is_minus_denominator =
                numerator_negative && trimmed(&numerator) == trimmed(&denominator);
            numerator_is_zero || numerator_is_minus_denominator
        }
        // Complex(0, x) == 0 only when x == 0; it never equals -1.
        Node::ImaginaryNode { .. } => {
            let numeric = node.as_imaginary_node().unwrap().numeric();
            numeric_is_zero(&numeric)
        }
        _ => false,
    }
}

fn numeric_is_zero(node: &Node<'_>) -> bool {
    match node {
        Node::IntegerNode { .. } => {
            let (negative, limbs) = integer_digits(node.as_integer_node().unwrap().value());
            integer_is(negative, &limbs, 0)
        }
        Node::FloatNode { .. } => node.as_float_node().unwrap().value() == 0.0,
        Node::RationalNode { .. } => {
            let (_, numerator) = integer_digits(node.as_rational_node().unwrap().numerator());
            numerator.iter().all(|limb| *limb == 0)
        }
        _ => false,
    }
}

/// A Prism integer's sign and little-endian base 2**32 digits.
fn integer_digits(value: ruby_prism::Integer<'_>) -> (bool, Vec<u32>) {
    let (negative, limbs) = value.to_u32_digits();
    (negative, limbs.to_vec())
}

fn trimmed(limbs: &[u32]) -> &[u32] {
    let mut end = limbs.len();
    while end > 1 && limbs[end - 1] == 0 {
        end -= 1;
    }
    &limbs[..end]
}

fn integer_is(negative: bool, limbs: &[u32], target: i64) -> bool {
    let limbs = trimmed(limbs);
    match target {
        0 => limbs.iter().all(|limb| *limb == 0),
        -1 => negative && limbs == [1],
        _ => unreachable!("only 0 and -1 are compared"),
    }
}

/// The value `dsl_name?` returns for a block's first argument, as the text
/// `in_method` uses for the method name (`name.to_s`, or `inspect` for a
/// Regexp).
pub struct DslName {
    pub text: String,
    /// `process_iter` adds `(name)` to the class name only for String and
    /// Symbol values.
    pub is_string_or_symbol: bool,
}

/// `dsl_name?` for one argument: the value of a `:lit` or `:str` sexp, after
/// taking a hash's first key.
pub fn dsl_name(first_argument: &Node<'_>, in_pattern: bool) -> Option<DslName> {
    match first_argument {
        Node::HashNode { .. } | Node::KeywordHashNode { .. } => {
            let elements = match first_argument {
                Node::HashNode { .. } => first_argument.as_hash_node().unwrap().elements(),
                _ => first_argument.as_keyword_hash_node().unwrap().elements(),
            };
            // `first_arg[1]` is the first key, or the kwsplat sexp for `**h`.
            let assoc = elements.first()?.as_assoc_node()?;
            literal_text(&assoc.key(), in_pattern)
        }
        _ => literal_text(first_argument, in_pattern),
    }
}

fn literal_text(node: &Node<'_>, in_pattern: bool) -> Option<DslName> {
    let string_or_symbol = |bytes: &[u8]| DslName {
        text: String::from_utf8_lossy(bytes).into_owned(),
        is_string_or_symbol: true,
    };
    let other = |text: String| DslName { text, is_string_or_symbol: false };

    match node {
        Node::SymbolNode { .. } => Some(string_or_symbol(node.as_symbol_node().unwrap().unescaped())),
        Node::InterpolatedSymbolNode { .. } => {
            let parts = node.as_interpolated_symbol_node().unwrap().parts();
            interpolated_string_value(&parts).map(|bytes| string_or_symbol(&bytes))
        }
        Node::StringNode { .. } | Node::InterpolatedStringNode { .. } | Node::SourceFileNode { .. } => {
            string_value(node).map(|bytes| string_or_symbol(&bytes))
        }
        Node::IntegerNode { .. } => {
            let (negative, limbs) = integer_digits(node.as_integer_node().unwrap().value());
            Some(other(integer_to_s(negative, &limbs)))
        }
        Node::FloatNode { .. } => Some(other(float_to_s(node.as_float_node().unwrap().value()))),
        Node::RationalNode { .. } => {
            let rational = node.as_rational_node().unwrap();
            let (negative, numerator) = integer_digits(rational.numerator());
            let (_, denominator) = integer_digits(rational.denominator());
            Some(other(format!(
                "{}/{}",
                integer_to_s(negative, &numerator),
                integer_to_s(false, &denominator)
            )))
        }
        Node::ImaginaryNode { .. } => {
            let numeric = node.as_imaginary_node().unwrap().numeric();
            let imaginary = literal_text(&numeric, in_pattern)?.text;
            Some(other(format!("0+{imaginary}i")))
        }
        Node::RegularExpressionNode { .. } => {
            let regexp = node.as_regular_expression_node().unwrap();
            Some(other(regexp_inspect(
                regexp.unescaped(),
                regexp.is_multi_line(),
                regexp.is_ignore_case(),
                regexp.is_extended(),
            )))
        }
        Node::RangeNode { .. } => {
            let range = node.as_range_node().unwrap();
            if !range_is_literal(&range, in_pattern) {
                return None;
            }
            let bound = |bound: Option<Node<'_>>| match bound {
                Some(integer @ Node::IntegerNode { .. }) => literal_text(&integer, in_pattern)
                    .map(|name| name.text)
                    .unwrap_or_default(),
                _ => String::new(),
            };
            let operator = if range.is_exclude_end() { "..." } else { ".." };
            Some(other(format!("{}{}{}", bound(range.left()), operator, bound(range.right()))))
        }
        Node::SourceLineNode { .. } => Some(other(node.location().start_line().to_string())),
        _ => transparent_child(node).and_then(|child| literal_text(&child, in_pattern)),
    }
}

/// `Regexp#inspect` for the translator's `Regexp.new(node.unescaped,
/// node.options)`: `/source/` plus the `m`, `i` and `x` flags in that order.
fn regexp_inspect(unescaped: &[u8], multi_line: bool, ignore_case: bool, extended: bool) -> String {
    let source = String::from_utf8_lossy(unescaped);
    let mut text = String::from("/");
    if source.bytes().any(|byte| byte == b'/' || (byte.is_ascii() && !is_ascii_print(byte))) {
        push_escaped_regexp_source(&mut text, &source);
    } else {
        text.push_str(&source);
    }
    text.push('/');
    if multi_line {
        text.push('m');
    }
    if ignore_case {
        text.push('i');
    }
    if extended {
        text.push('x');
    }
    text
}

/// The escaping `Regexp#inspect` applies (`rb_reg_expr_str`) once the source
/// holds a `/` or a non-printable ASCII character: a backslash and the
/// character after it are kept, `/` becomes `\/`, other non-printable ASCII
/// characters except whitespace become `\xHH`, and non-ASCII characters
/// become `\uHHHH` or `\u{H...}`.
fn push_escaped_regexp_source(text: &mut String, source: &str) {
    let mut chars = source.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                text.push(c);
                if let Some(escaped) = chars.next() {
                    text.push(escaped);
                }
            }
            '/' => text.push_str("\\/"),
            ' '..='~' | '\t' | '\n' | '\u{0b}' | '\u{0c}' | '\r' => text.push(c),
            '\0'..='\u{7f}' => text.push_str(&format!("\\x{:02X}", c as u32)),
            '\u{80}'..='\u{ffff}' => text.push_str(&format!("\\u{:04X}", c as u32)),
            _ => text.push_str(&format!("\\u{{{:X}}}", c as u32)),
        }
    }
}

fn is_ascii_print(byte: u8) -> bool {
    (b' '..=b'~').contains(&byte)
}
