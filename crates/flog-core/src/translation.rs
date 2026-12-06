//! What `Prism::Translation::RubyParser` (prism 2.1.0) would produce for a
//! Prism node, without building that tree.
//!
//! Flog 4.10.0 scores the ruby_parser tree that this translator builds. A few
//! Flog rules look at the translated node's type (`sexp_type`) or at a literal's
//! value, so this module answers those questions directly from the Prism node.
//! Each function cites the translator method it mirrors.

use ruby_prism::Node;

/// The translator's sexp type for `node`, or `None` where it returns Ruby `nil`
/// or a bare value (a Symbol for a required parameter, for example).
pub fn sexp_type(node: &Node<'_>, in_pattern: bool) -> Option<&'static str> {
    let kind = match node {
        Node::AliasGlobalVariableNode { .. } => "valias",
        Node::AliasMethodNode { .. } => "alias",
        Node::AlternationPatternNode { .. } => "or",
        Node::AndNode { .. } => "and",
        Node::ArrayNode { .. } => {
            if in_pattern {
                "array_pat"
            } else {
                "array"
            }
        }
        Node::ArrayPatternNode { .. } => "array_pat",
        Node::AssocSplatNode { .. } => "kwsplat",
        Node::BackReferenceReadNode { .. } => "back_ref",
        Node::BeginNode { .. } => return begin_type(node, in_pattern),
        Node::BlockArgumentNode { .. } => "block_pass",
        Node::BlockParametersNode { .. } => "args",
        Node::BreakNode { .. } => "break",
        Node::CallNode { .. } => return Some(call_type(&node.as_call_node().unwrap())),
        Node::CallAndWriteNode { .. } => {
            let write = node.as_call_and_write_node().unwrap();
            call_operator_write_type(
                write.call_operator_loc().map(|loc| loc.as_slice()),
                &write.value(),
                write.is_safe_navigation(),
            )
        }
        Node::CallOrWriteNode { .. } => {
            let write = node.as_call_or_write_node().unwrap();
            call_operator_write_type(
                write.call_operator_loc().map(|loc| loc.as_slice()),
                &write.value(),
                write.is_safe_navigation(),
            )
        }
        Node::CallOperatorWriteNode { .. } => {
            let write = node.as_call_operator_write_node().unwrap();
            call_operator_write_type(
                write.call_operator_loc().map(|loc| loc.as_slice()),
                &write.value(),
                write.is_safe_navigation(),
            )
        }
        Node::CallTargetNode { .. } => "attrasgn",
        Node::CapturePatternNode { .. } => "lasgn",
        Node::CaseMatchNode { .. } | Node::CaseNode { .. } => "case",
        Node::ClassNode { .. } => "class",
        Node::ClassVariableReadNode { .. } => "cvar",
        // cvasgn inside a method definition; the difference never affects a score.
        Node::ClassVariableWriteNode { .. }
        | Node::ClassVariableOperatorWriteNode { .. }
        | Node::ClassVariableTargetNode { .. } => "cvdecl",
        Node::ClassVariableAndWriteNode { .. } => "op_asgn_and",
        Node::ClassVariableOrWriteNode { .. } => "op_asgn_or",
        Node::ConstantReadNode { .. } => "const",
        Node::ConstantWriteNode { .. }
        | Node::ConstantOperatorWriteNode { .. }
        | Node::ConstantTargetNode { .. } => "cdecl",
        Node::ConstantAndWriteNode { .. } => "op_asgn_and",
        Node::ConstantOrWriteNode { .. } => "op_asgn_or",
        Node::ConstantPathNode { .. } => {
            if node.as_constant_path_node().unwrap().parent().is_none() {
                "colon3"
            } else {
                "colon2"
            }
        }
        Node::ConstantPathWriteNode { .. } => "cdecl",
        Node::ConstantPathOperatorWriteNode { .. } => "op_asgn",
        Node::ConstantPathAndWriteNode { .. } => "op_asgn_and",
        Node::ConstantPathOrWriteNode { .. } => "op_asgn_or",
        Node::ConstantPathTargetNode { .. } => "const",
        Node::DefNode { .. } => {
            if node.as_def_node().unwrap().receiver().is_none() {
                "defn"
            } else {
                "defs"
            }
        }
        Node::DefinedNode { .. } => "defined",
        Node::ElseNode { .. } => {
            let statements = node.as_else_node().unwrap().statements()?;
            return sexp_type(&statements.as_node(), in_pattern);
        }
        Node::EmbeddedStatementsNode { .. } | Node::EmbeddedVariableNode { .. } => "evstr",
        Node::EnsureNode { .. } => match node.as_ensure_node().unwrap().statements() {
            None => "nil",
            Some(statements) => return sexp_type(&statements.as_node(), in_pattern),
        },
        Node::FalseNode { .. } => "false",
        Node::FindPatternNode { .. } => "find_pat",
        Node::FlipFlopNode { .. } => {
            let flip_flop = node.as_flip_flop_node().unwrap();
            let integer_bounds = matches!(flip_flop.left(), Some(Node::IntegerNode { .. }))
                && matches!(flip_flop.right(), Some(Node::IntegerNode { .. }));
            if integer_bounds {
                "lit"
            } else if flip_flop.is_exclude_end() {
                "flip3"
            } else {
                "flip2"
            }
        }
        Node::FloatNode { .. } => "lit",
        Node::ForNode { .. } => "for",
        Node::ForwardingArgumentsNode { .. } | Node::ForwardingParameterNode { .. } => {
            "forward_args"
        }
        Node::ForwardingSuperNode { .. } => {
            if node.as_forwarding_super_node().unwrap().block().is_some() {
                "iter"
            } else {
                "zsuper"
            }
        }
        Node::GlobalVariableReadNode { .. } => "gvar",
        Node::GlobalVariableWriteNode { .. }
        | Node::GlobalVariableOperatorWriteNode { .. }
        | Node::GlobalVariableTargetNode { .. } => "gasgn",
        Node::GlobalVariableAndWriteNode { .. } => "op_asgn_and",
        Node::GlobalVariableOrWriteNode { .. } => "op_asgn_or",
        Node::HashNode { .. } | Node::KeywordHashNode { .. } => "hash",
        Node::HashPatternNode { .. } => "hash_pat",
        Node::IfNode { .. } | Node::UnlessNode { .. } => "if",
        Node::ImaginaryNode { .. } => "lit",
        Node::ImplicitNode { .. } | Node::ImplicitRestNode { .. } => return None,
        Node::InNode { .. } => "in",
        Node::IndexAndWriteNode { .. }
        | Node::IndexOperatorWriteNode { .. }
        | Node::IndexOrWriteNode { .. } => "op_asgn1",
        Node::IndexTargetNode { .. } => "attrasgn",
        Node::InstanceVariableReadNode { .. } => "ivar",
        Node::InstanceVariableWriteNode { .. }
        | Node::InstanceVariableOperatorWriteNode { .. }
        | Node::InstanceVariableTargetNode { .. } => "iasgn",
        Node::InstanceVariableAndWriteNode { .. } => "op_asgn_and",
        Node::InstanceVariableOrWriteNode { .. } => "op_asgn_or",
        Node::IntegerNode { .. } => "lit",
        Node::InterpolatedMatchLastLineNode { .. } => "match",
        Node::InterpolatedRegularExpressionNode { .. } => {
            let regexp = node.as_interpolated_regular_expression_node().unwrap();
            if interpolated_string_value(&regexp.parts()).is_some() {
                "lit"
            } else {
                "dregx"
            }
        }
        Node::InterpolatedStringNode { .. } => {
            let string = node.as_interpolated_string_node().unwrap();
            if interpolated_string_value(&string.parts()).is_some() {
                "str"
            } else {
                "dstr"
            }
        }
        Node::InterpolatedSymbolNode { .. } => {
            let symbol = node.as_interpolated_symbol_node().unwrap();
            if interpolated_string_value(&symbol.parts()).is_some() {
                "lit"
            } else {
                "dsym"
            }
        }
        Node::InterpolatedXStringNode { .. } => {
            let xstring = node.as_interpolated_x_string_node().unwrap();
            if interpolated_string_value(&xstring.parts()).is_some() {
                "xstr"
            } else {
                "dxstr"
            }
        }
        // Flog 4.10.0 patches the translator so `it` and `_1` read as lvar.
        Node::ItLocalVariableReadNode { .. } | Node::LocalVariableReadNode { .. } => "lvar",
        Node::LambdaNode { .. } => "iter",
        Node::LocalVariableWriteNode { .. }
        | Node::LocalVariableOperatorWriteNode { .. }
        | Node::LocalVariableTargetNode { .. } => "lasgn",
        Node::LocalVariableAndWriteNode { .. } => "op_asgn_and",
        Node::LocalVariableOrWriteNode { .. } => "op_asgn_or",
        Node::MatchLastLineNode { .. } => "match",
        Node::MatchPredicateNode { .. } | Node::MatchRequiredNode { .. } => "case",
        Node::MatchWriteNode { .. } => "match2",
        Node::ModuleNode { .. } => "module",
        Node::MultiTargetNode { .. } | Node::MultiWriteNode { .. } => "masgn",
        Node::NextNode { .. } => "next",
        Node::NilNode { .. } => "nil",
        Node::NoKeywordsParameterNode { .. } => {
            if in_pattern {
                "kwrest"
            } else {
                return None;
            }
        }
        Node::NumberedReferenceReadNode { .. } => "nth_ref",
        Node::OptionalKeywordParameterNode { .. } | Node::RequiredKeywordParameterNode { .. } => {
            "kwarg"
        }
        Node::OptionalParameterNode { .. } => "lasgn",
        Node::OrNode { .. } => "or",
        Node::ParametersNode { .. } => "args",
        Node::ParenthesesNode { .. } => match node.as_parentheses_node().unwrap().body() {
            None => "nil",
            Some(body) => return sexp_type(&body, in_pattern),
        },
        Node::PinnedExpressionNode { .. } => {
            return sexp_type(&node.as_pinned_expression_node().unwrap().expression(), false)
        }
        Node::PinnedVariableNode { .. } => {
            return sexp_type(&node.as_pinned_variable_node().unwrap().variable(), in_pattern)
        }
        Node::PostExecutionNode { .. } | Node::PreExecutionNode { .. } => "iter",
        Node::ProgramNode { .. } => {
            let statements = node.as_program_node().unwrap().statements();
            return sexp_type(&statements.as_node(), in_pattern);
        }
        Node::RangeNode { .. } => {
            let range = node.as_range_node().unwrap();
            if range_is_literal(&range, in_pattern) {
                "lit"
            } else if range.is_exclude_end() {
                "dot3"
            } else {
                "dot2"
            }
        }
        Node::RationalNode { .. } => "lit",
        Node::RedoNode { .. } => "redo",
        Node::RegularExpressionNode { .. } => "lit",
        Node::RescueModifierNode { .. } => "rescue",
        Node::RescueNode { .. } => "resbody",
        Node::RetryNode { .. } => "retry",
        Node::ReturnNode { .. } => "return",
        Node::SelfNode { .. } => "self",
        Node::ShareableConstantNode { .. } => {
            return sexp_type(&node.as_shareable_constant_node().unwrap().write(), in_pattern)
        }
        Node::SingletonClassNode { .. } => "sclass",
        Node::SourceEncodingNode { .. } => "colon2",
        Node::SourceFileNode { .. } => "str",
        Node::SourceLineNode { .. } => "lit",
        Node::SplatNode { .. } => "splat",
        Node::StatementsNode { .. } => {
            let body = node.as_statements_node().unwrap().body();
            return match body.len() {
                0 => None,
                1 => sexp_type(&body.first().unwrap(), in_pattern),
                _ => Some("block"),
            };
        }
        Node::StringNode { .. } => "str",
        Node::SuperNode { .. } => {
            if matches!(node.as_super_node().unwrap().block(), Some(Node::BlockNode { .. })) {
                "iter"
            } else {
                "super"
            }
        }
        Node::SymbolNode { .. } => "lit",
        Node::TrueNode { .. } => "true",
        Node::UndefNode { .. } => {
            if node.as_undef_node().unwrap().names().len() == 1 {
                "undef"
            } else {
                "block"
            }
        }
        Node::UntilNode { .. } => "until",
        Node::WhenNode { .. } => "when",
        Node::WhileNode { .. } => "while",
        Node::XStringNode { .. } => "xstr",
        Node::YieldNode { .. } => "yield",
        // These return bare values (Symbols), not sexps.
        Node::BlockLocalVariableNode { .. }
        | Node::BlockParameterNode { .. }
        | Node::KeywordRestParameterNode { .. }
        | Node::NoBlockParameterNode { .. }
        | Node::RequiredParameterNode { .. }
        | Node::RestParameterNode { .. } => return None,
        // The translator never visits these directly.
        Node::ArgumentsNode { .. }
        | Node::AssocNode { .. }
        | Node::BlockNode { .. }
        | Node::ErrorRecoveryNode { .. }
        | Node::ItParametersNode { .. }
        | Node::NumberedParametersNode { .. } => return None,
    };
    Some(kind)
}

/// `visit_begin_node`: the outermost sexp is `rescue` or `ensure` when those
/// clauses exist, otherwise the statements' own type (or `nil`).
fn begin_type(node: &Node<'_>, in_pattern: bool) -> Option<&'static str> {
    let begin = node.as_begin_node().unwrap();
    if begin.ensure_clause().is_some() {
        return Some("ensure");
    }
    if begin.rescue_clause().is_some() {
        return Some("rescue");
    }
    match begin.statements() {
        None => Some("nil"),
        Some(statements) => sexp_type(&statements.as_node(), in_pattern),
    }
}

/// `visit_call_node`: `!~` becomes `not`, some `=~` calls become `match2` or
/// `match3`, a literal block makes an `iter`, and otherwise `call` or
/// `attrasgn`, prefixed `safe_` for `&.`.
pub fn call_type(call: &ruby_prism::CallNode<'_>) -> &'static str {
    let name = call.name().as_slice();
    if name == b"!~" {
        return "not";
    }
    if name == b"=~" {
        if let Some(form) = match_form(call) {
            return form.sexp_type();
        }
    }
    if matches!(call.block(), Some(Node::BlockNode { .. })) {
        return "iter";
    }
    plain_call_type(call)
}

/// The call's own type before a literal block wraps it in an `iter`.
pub fn plain_call_type(call: &ruby_prism::CallNode<'_>) -> &'static str {
    match (call.is_attribute_write(), call.is_safe_navigation()) {
        (true, true) => "safe_attrasgn",
        (true, false) => "attrasgn",
        (false, true) => "safe_call",
        (false, false) => "call",
    }
}

/// The two `=~` rewrites in `visit_call_node`.
pub enum MatchForm {
    /// `s(:match2, receiver, argument)`: the receiver is a regexp literal.
    ReceiverRegexp,
    /// `s(:match3, argument, receiver)`: the receiver is a string literal, or
    /// the argument is a regexp literal.
    ArgumentFirst,
}

impl MatchForm {
    pub fn sexp_type(&self) -> &'static str {
        match self {
            MatchForm::ReceiverRegexp => "match2",
            MatchForm::ArgumentFirst => "match3",
        }
    }
}

/// Which `=~` rewrite applies, if any. Only called for calls named `=~`.
pub fn match_form(call: &ruby_prism::CallNode<'_>) -> Option<MatchForm> {
    let arguments = call.arguments()?.arguments();
    if arguments.len() != 1 || call.block().is_some() {
        return None;
    }
    match call.receiver() {
        Some(Node::StringNode { .. }) => return Some(MatchForm::ArgumentFirst),
        Some(Node::RegularExpressionNode { .. })
        | Some(Node::InterpolatedRegularExpressionNode { .. }) => {
            return Some(MatchForm::ReceiverRegexp)
        }
        _ => {}
    }
    match arguments.first() {
        Some(Node::RegularExpressionNode { .. })
        | Some(Node::InterpolatedRegularExpressionNode { .. }) => Some(MatchForm::ArgumentFirst),
        _ => None,
    }
}

/// `op_asgn?` in the translator: `op_asgn` when the call operator is `::` or
/// the value is a call with arguments and no parentheses; otherwise `op_asgn2`.
fn call_operator_write_type(
    call_operator: Option<&[u8]>,
    value: &Node<'_>,
    safe_navigation: bool,
) -> &'static str {
    if is_op_asgn(call_operator, value) {
        if safe_navigation {
            "safe_op_asgn"
        } else {
            "op_asgn"
        }
    } else if safe_navigation {
        "safe_op_asgn2"
    } else {
        "op_asgn2"
    }
}

/// `op_asgn?` in the translator.
pub fn is_op_asgn(call_operator: Option<&[u8]>, value: &Node<'_>) -> bool {
    if call_operator == Some(b"::".as_slice()) {
        return true;
    }
    match value.as_call_node() {
        Some(call) => call.opening_loc().is_none() && call.arguments().is_some(),
        None => false,
    }
}

/// `visit_range_node`: a range of integer or `nil` literals, outside a
/// pattern, becomes one Range literal.
pub fn range_is_literal(range: &ruby_prism::RangeNode<'_>, in_pattern: bool) -> bool {
    if in_pattern {
        return false;
    }
    let literal_bound = |bound: Option<Node<'_>>| {
        matches!(bound, Some(Node::IntegerNode { .. }) | Some(Node::NilNode { .. }))
    };
    literal_bound(range.left()) && literal_bound(range.right())
}

/// `visit_interpolated_parts`: when every part is plain string content, the
/// translator returns one string. Returns that string's bytes, or `None` when
/// the result keeps interpolated parts (`dstr`, `dsym`, `dregx`, `dxstr`).
pub fn interpolated_string_value(parts: &ruby_prism::NodeList<'_>) -> Option<Vec<u8>> {
    let mut value = Vec::new();
    for part in parts.iter() {
        match &part {
            Node::EmbeddedStatementsNode { .. } => {
                // `#{}` stays an evstr; `#{"a"}` contributes its string.
                let statements = part.as_embedded_statements_node().unwrap().statements()?;
                value.extend(string_value(&statements.as_node())?);
            }
            _ => value.extend(string_value(&part)?),
        }
    }
    Some(value)
}

/// The bytes of a node the translator turns into `s(:str, value)`.
pub fn string_value(node: &Node<'_>) -> Option<Vec<u8>> {
    match node {
        Node::StringNode { .. } => Some(node.as_string_node().unwrap().unescaped().to_vec()),
        Node::SourceFileNode { .. } => {
            Some(node.as_source_file_node().unwrap().filepath().to_vec())
        }
        Node::InterpolatedStringNode { .. } => {
            interpolated_string_value(&node.as_interpolated_string_node().unwrap().parts())
        }
        _ => transparent_child(node).and_then(|child| string_value(&child)),
    }
}

/// The single node a wrapper translates to, for wrappers that add no sexp of
/// their own: parentheses, a one-statement list, and a plain `begin`.
pub fn transparent_child<'pr>(node: &Node<'pr>) -> Option<Node<'pr>> {
    match node {
        Node::ParenthesesNode { .. } => node.as_parentheses_node().unwrap().body(),
        Node::StatementsNode { .. } => {
            let body = node.as_statements_node().unwrap().body();
            if body.len() == 1 {
                body.first()
            } else {
                None
            }
        }
        Node::BeginNode { .. } => {
            let begin = node.as_begin_node().unwrap();
            let plain = begin.rescue_clause().is_none() && begin.ensure_clause().is_none();
            if plain {
                begin.statements().map(|statements| statements.as_node())
            } else {
                None
            }
        }
        _ => None,
    }
}
