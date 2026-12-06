//! Scores one file's Prism tree the way Flog 4.10.0 scores the ruby_parser
//! tree that `Prism::Translation::RubyParser` builds from it.
//!
//! Each `visit_*`/`process_*` method below corresponds to one translator
//! method and the Flog `process_*` method that handles its result. Flog's
//! `process` pushes the sexp type onto `context`; `in_context` does the same
//! here, because two rules read it: named blocks (`process_iter`) and magic
//! numbers directly under a constant assignment (`process_lit`).

use indexmap::IndexMap;
use ruby_prism::{
    BlockNode, BlockParametersNode, CallNode, Node, NodeList, ParametersNode, RescueNode,
    StatementsNode,
};

use crate::literal::{dsl_name, is_zero_or_minus_one};
use crate::scores::{call_score, OtherScore};
use crate::translation::{match_form, plain_call_type, sexp_type, transparent_child, MatchForm};

/// Per-label tallies in Flog's insertion order. Each name keeps its
/// individual additions so results from several files can be merged with the
/// same floating-point additions Flog performs.
pub type Tallies = IndexMap<String, IndexMap<String, Vec<f64>>>;

/// An exception Flog itself raises while processing a file (not a syntax
/// error), with the Ruby exception class it raises.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlogException {
    pub class: &'static str,
    pub message: String,
}

/// The value `process_cdecl` receives: the check `val.sexp_type == :iter`
/// decides whether the constant opens a class scope, and a missing value
/// (`A, B = ...`) crashes on `nil.sexp_type`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CdeclValue {
    Missing,
    Iter,
    Other,
}

pub struct Scorer<'a> {
    file: &'a str,
    methods_only: bool,
    multiplier: f64,
    context: Vec<&'static str>,
    in_pattern: bool,
    /// MethodBasedSexpProcessor's `@class_stack`, outermost first.
    class_stack: Vec<String>,
    /// MethodBasedSexpProcessor's `@method_stack`, outermost first.
    method_stack: Vec<String>,
    /// MethodBasedSexpProcessor's `@sclass` depth.
    sclass_depth: usize,
    signature_cache: Option<String>,
    pub calls: Tallies,
    pub method_locations: IndexMap<String, String>,
    pub exception: Option<FlogException>,
}

impl<'a> Scorer<'a> {
    pub fn new(file: &'a str, methods_only: bool) -> Self {
        Scorer {
            file,
            methods_only,
            multiplier: 1.0,
            context: Vec::new(),
            in_pattern: false,
            class_stack: Vec::new(),
            method_stack: Vec::new(),
            sclass_depth: 0,
            signature_cache: None,
            calls: IndexMap::new(),
            method_locations: IndexMap::new(),
            exception: None,
        }
    }

    // ------------------------------------------------------------------
    // Flog and MethodBasedSexpProcessor state
    // ------------------------------------------------------------------

    /// `Flog#add_to_score`.
    fn add_to_score(&mut self, name: &str, score: f64) {
        if self.exception.is_some() || (self.methods_only && self.method_stack.is_empty()) {
            return;
        }
        let increment = score * self.multiplier;
        let signature = self.signature();
        let tally = match self.calls.get_mut(signature.as_str()) {
            Some(tally) => tally,
            None => self.calls.entry(signature).or_default(),
        };
        match tally.get_mut(name) {
            Some(additions) => additions.push(increment),
            None => {
                tally.insert(name.to_string(), vec![increment]);
            }
        }
    }

    fn add_other(&mut self, kind: OtherScore) {
        self.add_to_score(kind.name(), kind.score());
    }

    /// `Flog#penalize_by`: add the bonus, run, then restore the saved value.
    fn penalize_by(&mut self, bonus: f64, body: impl FnOnce(&mut Self)) {
        let old = self.multiplier;
        self.multiplier += bonus;
        body(self);
        self.multiplier = old;
    }

    /// `SexpProcessor#in_context`, called by `process` for every sexp.
    fn in_context(&mut self, sexp_type: &'static str, body: impl FnOnce(&mut Self)) {
        self.context.push(sexp_type);
        body(self);
        self.context.pop();
    }

    /// `MethodBasedSexpProcessor#in_klass`, including `with_new_method_stack`.
    fn in_klass(&mut self, name: String, body: impl FnOnce(&mut Self)) {
        self.class_stack.push(name);
        let saved_methods = std::mem::take(&mut self.method_stack);
        self.signature_cache = None;
        body(self);
        self.method_stack = saved_methods;
        self.class_stack.pop();
        self.signature_cache = None;
    }

    /// `MethodBasedSexpProcessor#in_method`: push the name and record the
    /// location `"file:line-line_max"`.
    fn in_method(&mut self, name: String, line: i32, line_max: i32, body: impl FnOnce(&mut Self)) {
        self.method_stack.push(name);
        self.signature_cache = None;
        let signature = self.signature();
        if self.exception.is_none() {
            self.method_locations
                .insert(signature, format!("{}:{}-{}", self.file, line, line_max));
        }
        body(self);
        self.method_stack.pop();
        self.signature_cache = None;
    }

    /// `MethodBasedSexpProcessor#in_sklass`, including `with_new_method_stack`.
    fn in_sklass(&mut self, body: impl FnOnce(&mut Self)) {
        self.sclass_depth += 1;
        let saved_methods = std::mem::take(&mut self.method_stack);
        self.signature_cache = None;
        body(self);
        self.method_stack = saved_methods;
        self.sclass_depth -= 1;
        self.signature_cache = None;
    }

    /// `MethodBasedSexpProcessor#signature`: `klass_name + method_name`.
    fn signature(&mut self) -> String {
        if let Some(signature) = &self.signature_cache {
            return signature.clone();
        }
        let signature = format!("{}{}", self.klass_name(), self.method_name());
        self.signature_cache = Some(signature.clone());
        signature
    }

    /// `MethodBasedSexpProcessor#klass_name`: the class stack joined with
    /// `::`, then `sub(/\([^\)]+\)$/, "")`; `main` when empty.
    fn klass_name(&self) -> String {
        if self.class_stack.is_empty() {
            return "main".to_string();
        }
        strip_trailing_parenthesized(&self.class_stack.join("::"))
    }

    /// `MethodBasedSexpProcessor#method_name`: `#name` unless the name
    /// contains `::`; `#none` outside a method.
    fn method_name(&self) -> String {
        let name = self.method_stack.last().map(String::as_str).unwrap_or("none");
        if name.contains("::") {
            name.to_string()
        } else {
            format!("#{name}")
        }
    }

    fn raise(&mut self, class: &'static str, message: String) {
        if self.exception.is_none() {
            self.exception = Some(FlogException { class, message });
        }
    }

    // ------------------------------------------------------------------
    // Entry point
    // ------------------------------------------------------------------

    /// `Flog#flog_ruby!` after parsing: `process` the translated program.
    pub fn score_program(&mut self, program: &Node<'_>) {
        let statements = program.as_program_node().unwrap().statements();
        self.visit_statements(&statements);
    }

    // ------------------------------------------------------------------
    // Generic dispatch: `process(visit(node))`
    // ------------------------------------------------------------------

    fn visit_optional(&mut self, node: Option<Node<'_>>) {
        if let Some(node) = node {
            self.visit(&node);
        }
    }

    fn visit_each(&mut self, nodes: &NodeList<'_>) {
        for node in nodes.iter() {
            self.visit(&node);
        }
    }

    /// `visit_statements_node`: one statement is visited on its own; two or
    /// more become `s(:block, ...)`, which `process_block` scores at +0.1.
    fn visit_statements(&mut self, statements: &StatementsNode<'_>) {
        let body = statements.body();
        match body.len() {
            0 => {}
            1 => self.visit(&body.first().unwrap()),
            _ => self.in_context("block", |s| s.penalize_by(0.1, |s| s.visit_each(&body))),
        }
    }

    fn visit_optional_statements(&mut self, statements: Option<StatementsNode<'_>>) {
        if let Some(statements) = statements {
            self.visit_statements(&statements);
        }
    }

    /// A body the translator spreads into its parent's sexp (class, module
    /// and method bodies, `when`/`in`/`rescue` clause bodies): no `block`.
    fn visit_spread_body(&mut self, body: Option<Node<'_>>) {
        match body {
            None => {}
            Some(Node::StatementsNode { .. }) => {
                let statements = body.unwrap().as_statements_node().unwrap();
                self.visit_each(&statements.body());
            }
            Some(other) => self.visit(&other),
        }
    }

    fn visit(&mut self, node: &Node<'_>) {
        if self.exception.is_some() {
            return;
        }
        match node {
            // ---------------- definitions ----------------
            Node::ClassNode { .. } => self.visit_class(node),
            Node::ModuleNode { .. } => self.visit_module(node),
            Node::SingletonClassNode { .. } => self.visit_singleton_class(node),
            Node::DefNode { .. } => self.visit_def(node),

            // ---------------- calls ----------------
            Node::CallNode { .. } => {
                let call = node.as_call_node().unwrap();
                if call.name().as_slice() == b"!~" {
                    // s(:not, visit(node.copy(name: :"=~")))
                    self.in_context("not", |s| s.visit_call(&call, "=~"));
                } else {
                    let name = String::from_utf8_lossy(call.name().as_slice()).into_owned();
                    self.visit_call(&call, &name);
                }
            }
            Node::SuperNode { .. } => self.visit_super(node),
            Node::ForwardingSuperNode { .. } => {
                let super_node = node.as_forwarding_super_node().unwrap();
                if let Some(block) = super_node.block() {
                    self.in_context("iter", |s| {
                        s.process_iter_without_name(|s| s.in_context("zsuper", |_| {}), &block)
                    });
                }
            }
            Node::YieldNode { .. } => {
                let yield_node = node.as_yield_node().unwrap();
                self.in_context("yield", |s| {
                    s.add_other(OtherScore::Yield);
                    if let Some(arguments) = yield_node.arguments() {
                        s.visit_each(&arguments.arguments());
                    }
                });
            }
            Node::BlockArgumentNode { .. } => self.visit_block_argument(node),
            Node::LambdaNode { .. } => {
                let lambda = node.as_lambda_node().unwrap();
                self.in_context("iter", |s| {
                    s.add_other(OtherScore::BlockCall);
                    s.in_context("lambda", |_| {});
                    s.penalize_by(0.1, |s| {
                        s.visit_block_parameters_slot(lambda.parameters());
                        s.visit_optional_body(lambda.body());
                    });
                });
            }

            // ---------------- control flow ----------------
            Node::IfNode { .. } => {
                let if_node = node.as_if_node().unwrap();
                self.in_context("if", |s| {
                    s.add_other(OtherScore::Branch);
                    s.visit(&if_node.predicate());
                    s.penalize_by(0.1, |s| {
                        s.visit_optional_statements(if_node.statements());
                        match if_node.subsequent() {
                            None => {}
                            Some(Node::ElseNode { .. }) => {
                                let else_node = if_node.subsequent().unwrap();
                                let statements = else_node.as_else_node().unwrap().statements();
                                s.visit_optional_statements(statements);
                            }
                            Some(elsif) => s.visit(&elsif),
                        }
                    });
                });
            }
            Node::UnlessNode { .. } => {
                // s(:if, predicate, else_clause, statements)
                let unless = node.as_unless_node().unwrap();
                self.in_context("if", |s| {
                    s.add_other(OtherScore::Branch);
                    s.visit(&unless.predicate());
                    s.penalize_by(0.1, |s| {
                        if let Some(else_node) = unless.else_clause() {
                            s.visit_optional_statements(else_node.statements());
                        }
                        s.visit_optional_statements(unless.statements());
                    });
                });
            }
            Node::WhileNode { .. } => {
                let while_node = node.as_while_node().unwrap();
                self.process_while("while", &while_node.predicate(), while_node.statements());
            }
            Node::UntilNode { .. } => {
                let until = node.as_until_node().unwrap();
                self.process_while("until", &until.predicate(), until.statements());
            }
            Node::AndNode { .. } => self.process_and_or_chain(node, "and"),
            Node::OrNode { .. } => self.process_and_or_chain(node, "or"),
            Node::CaseNode { .. } => {
                let case = node.as_case_node().unwrap();
                self.in_context("case", |s| {
                    s.add_other(OtherScore::Branch);
                    s.visit_optional(case.predicate());
                    s.penalize_by(0.1, |s| {
                        s.visit_each(&case.conditions());
                        if let Some(else_node) = case.else_clause() {
                            s.visit_optional_statements(else_node.statements());
                        }
                    });
                });
            }
            Node::WhenNode { .. } => {
                // s(:when, s(:array, *conditions), *statements): process_when.
                let when = node.as_when_node().unwrap();
                self.in_context("when", |s| {
                    s.add_other(OtherScore::Branch);
                    s.penalize_by(0.1, |s| {
                        s.in_context("array", |s| s.visit_each(&when.conditions()));
                        s.visit_spread_body(when.statements().map(|st| st.as_node()));
                    });
                });
            }
            Node::CaseMatchNode { .. } => {
                let case = node.as_case_match_node().unwrap();
                self.in_context("case", |s| {
                    s.add_other(OtherScore::Branch);
                    s.visit_optional(case.predicate());
                    s.penalize_by(0.1, |s| {
                        s.visit_each(&case.conditions());
                        if let Some(else_node) = case.else_clause() {
                            s.visit_optional_statements(else_node.statements());
                        }
                    });
                });
            }
            Node::InNode { .. } => {
                // s(:in, pattern, *statements): no Flog rule, children only.
                let in_node = node.as_in_node().unwrap();
                self.in_context("in", |s| {
                    let pattern = in_node.pattern();
                    if let Node::ConstantPathNode { .. } = pattern {
                        s.in_context("const", |s| s.visit(&pattern));
                    } else {
                        s.visit_pattern(&pattern);
                    }
                    s.visit_spread_body(in_node.statements().map(|st| st.as_node()));
                });
            }
            Node::MatchPredicateNode { .. } => {
                let predicate = node.as_match_predicate_node().unwrap();
                self.process_one_pattern_case(&predicate.value(), &predicate.pattern());
            }
            Node::MatchRequiredNode { .. } => {
                let required = node.as_match_required_node().unwrap();
                self.process_one_pattern_case(&required.value(), &required.pattern());
            }
            Node::BeginNode { .. } => self.visit_begin(node),
            Node::RescueModifierNode { .. } => {
                // s(:rescue, expression, s(:resbody, s(:array), rescue_expression))
                let rescue = node.as_rescue_modifier_node().unwrap();
                self.in_context("rescue", |s| {
                    s.add_other(OtherScore::Branch);
                    s.penalize_by(0.1, |s| {
                        s.visit(&rescue.expression());
                        s.in_context("resbody", |s| {
                            s.in_context("array", |_| {});
                            s.visit(&rescue.rescue_expression());
                        });
                    });
                });
            }
            Node::ForNode { .. } => {
                // s(:for, collection, index, statements): no Flog rule.
                let for_node = node.as_for_node().unwrap();
                self.in_context("for", |s| {
                    s.visit(&for_node.collection());
                    s.visit(&for_node.index());
                    s.visit_optional_statements(for_node.statements());
                });
            }
            Node::BreakNode { .. } => {
                let arguments = node.as_break_node().unwrap().arguments();
                self.in_context("break", |s| s.visit_jump_arguments(arguments, false));
            }
            Node::NextNode { .. } => {
                let arguments = node.as_next_node().unwrap().arguments();
                self.in_context("next", |s| s.visit_jump_arguments(arguments, true));
            }
            Node::ReturnNode { .. } => {
                let arguments = node.as_return_node().unwrap().arguments();
                self.in_context("return", |s| s.visit_jump_arguments(arguments, true));
            }
            Node::PreExecutionNode { .. } => {
                let statements = node.as_pre_execution_node().unwrap().statements();
                self.process_execution_block("preexe", statements);
            }
            Node::PostExecutionNode { .. } => {
                let statements = node.as_post_execution_node().unwrap().statements();
                self.process_execution_block("postexe", statements);
            }

            // ---------------- assignments ----------------
            Node::LocalVariableWriteNode { .. } => {
                let write = node.as_local_variable_write_node().unwrap();
                self.process_assignment("lasgn", |s| s.visit_write_value(&write.value()));
            }
            Node::InstanceVariableWriteNode { .. } => {
                let write = node.as_instance_variable_write_node().unwrap();
                self.process_assignment("iasgn", |s| s.visit_write_value(&write.value()));
            }
            Node::ClassVariableWriteNode { .. } => {
                let write = node.as_class_variable_write_node().unwrap();
                self.in_context("cvdecl", |s| s.visit_write_value(&write.value()));
            }
            Node::GlobalVariableWriteNode { .. } => {
                let write = node.as_global_variable_write_node().unwrap();
                self.in_context("gasgn", |s| s.visit_write_value(&write.value()));
            }
            Node::ConstantWriteNode { .. } => {
                let write = node.as_constant_write_node().unwrap();
                let name = String::from_utf8_lossy(write.name().as_slice()).into_owned();
                let value = write.value();
                self.in_context("cdecl", |s| {
                    s.process_cdecl(name, s.cdecl_value(&value), |s| s.visit_write_value(&value))
                });
            }
            Node::ConstantPathWriteNode { .. } => {
                let write = node.as_constant_path_write_node().unwrap();
                let value = write.value();
                let target = write.target().as_node();
                self.in_context("cdecl", |s| match class_name_for_path(&target) {
                    Ok(name) => s.process_cdecl(name, s.cdecl_value(&value), |s| s.visit_write_value(&value)),
                    Err(message) => s.raise("RuntimeError", message),
                });
            }
            Node::LocalVariableOperatorWriteNode { .. } => {
                let write = node.as_local_variable_operator_write_node().unwrap();
                let operator = constant_text(write.binary_operator().as_slice());
                self.process_assignment("lasgn", |s| {
                    s.process_operator_call("lvar", &operator, |s| s.visit_write_value(&write.value()))
                });
            }
            Node::InstanceVariableOperatorWriteNode { .. } => {
                let write = node.as_instance_variable_operator_write_node().unwrap();
                let operator = constant_text(write.binary_operator().as_slice());
                self.process_assignment("iasgn", |s| {
                    s.process_operator_call("ivar", &operator, |s| s.visit_write_value(&write.value()))
                });
            }
            Node::ClassVariableOperatorWriteNode { .. } => {
                let write = node.as_class_variable_operator_write_node().unwrap();
                let operator = constant_text(write.binary_operator().as_slice());
                self.in_context("cvdecl", |s| {
                    s.process_operator_call("cvar", &operator, |s| s.visit_write_value(&write.value()))
                });
            }
            Node::GlobalVariableOperatorWriteNode { .. } => {
                let write = node.as_global_variable_operator_write_node().unwrap();
                let operator = constant_text(write.binary_operator().as_slice());
                self.in_context("gasgn", |s| {
                    s.process_operator_call("gvar", &operator, |s| s.visit(&write.value()))
                });
            }
            Node::ConstantOperatorWriteNode { .. } => {
                let write = node.as_constant_operator_write_node().unwrap();
                let operator = constant_text(write.binary_operator().as_slice());
                // process_cdecl: the value is a call, never an iter.
                self.in_context("cdecl", |s| {
                    s.add_other(OtherScore::Assignment);
                    s.process_operator_call("const", &operator, |s| s.visit_write_value(&write.value()));
                });
            }
            Node::LocalVariableAndWriteNode { .. } => {
                let write = node.as_local_variable_and_write_node().unwrap();
                self.process_logical_write("op_asgn_and", "lvar", |s| {
                    s.process_assignment("lasgn", |s| s.visit_write_value(&write.value()))
                });
            }
            Node::LocalVariableOrWriteNode { .. } => {
                let write = node.as_local_variable_or_write_node().unwrap();
                self.process_logical_write("op_asgn_or", "lvar", |s| {
                    s.process_assignment("lasgn", |s| s.visit_write_value(&write.value()))
                });
            }
            Node::InstanceVariableAndWriteNode { .. } => {
                let write = node.as_instance_variable_and_write_node().unwrap();
                self.process_logical_write("op_asgn_and", "ivar", |s| {
                    s.process_assignment("iasgn", |s| s.visit(&write.value()))
                });
            }
            Node::InstanceVariableOrWriteNode { .. } => {
                let write = node.as_instance_variable_or_write_node().unwrap();
                self.process_logical_write("op_asgn_or", "ivar", |s| {
                    s.process_assignment("iasgn", |s| s.visit(&write.value()))
                });
            }
            Node::ClassVariableAndWriteNode { .. } => {
                let write = node.as_class_variable_and_write_node().unwrap();
                self.process_logical_write("op_asgn_and", "cvar", |s| {
                    s.in_context("cvdecl", |s| s.visit_write_value(&write.value()))
                });
            }
            Node::ClassVariableOrWriteNode { .. } => {
                let write = node.as_class_variable_or_write_node().unwrap();
                self.process_logical_write("op_asgn_or", "cvar", |s| {
                    s.in_context("cvdecl", |s| s.visit_write_value(&write.value()))
                });
            }
            Node::GlobalVariableAndWriteNode { .. } => {
                let write = node.as_global_variable_and_write_node().unwrap();
                self.process_logical_write("op_asgn_and", "gvar", |s| {
                    s.in_context("gasgn", |s| s.visit_write_value(&write.value()))
                });
            }
            Node::GlobalVariableOrWriteNode { .. } => {
                let write = node.as_global_variable_or_write_node().unwrap();
                self.process_logical_write("op_asgn_or", "gvar", |s| {
                    s.in_context("gasgn", |s| s.visit_write_value(&write.value()))
                });
            }
            Node::ConstantAndWriteNode { .. } => {
                let write = node.as_constant_and_write_node().unwrap();
                let name = String::from_utf8_lossy(write.name().as_slice()).into_owned();
                let value = write.value();
                self.process_logical_write("op_asgn_and", "const", |s| {
                    s.in_context("cdecl", |s| s.process_cdecl(name, s.cdecl_value(&value), |s| s.visit(&value)))
                });
            }
            Node::ConstantOrWriteNode { .. } => {
                let write = node.as_constant_or_write_node().unwrap();
                let name = String::from_utf8_lossy(write.name().as_slice()).into_owned();
                let value = write.value();
                self.process_logical_write("op_asgn_or", "const", |s| {
                    s.in_context("cdecl", |s| s.process_cdecl(name, s.cdecl_value(&value), |s| s.visit(&value)))
                });
            }
            Node::ConstantPathOperatorWriteNode { .. } => {
                let write = node.as_constant_path_operator_write_node().unwrap();
                self.in_context("op_asgn", |s| {
                    s.visit(&write.target().as_node());
                    s.visit_write_value(&write.value());
                });
            }
            Node::ConstantPathAndWriteNode { .. } => {
                let write = node.as_constant_path_and_write_node().unwrap();
                self.in_context("op_asgn_and", |s| {
                    s.visit(&write.target().as_node());
                    s.visit_write_value(&write.value());
                });
            }
            Node::ConstantPathOrWriteNode { .. } => {
                let write = node.as_constant_path_or_write_node().unwrap();
                self.in_context("op_asgn_or", |s| {
                    s.visit(&write.target().as_node());
                    s.visit_write_value(&write.value());
                });
            }
            Node::CallOperatorWriteNode { .. } => {
                let write = node.as_call_operator_write_node().unwrap();
                let sexp = sexp_type(node, self.in_pattern).unwrap();
                self.in_context(sexp, |s| {
                    s.visit_optional(write.receiver());
                    s.visit_write_value(&write.value());
                });
            }
            Node::CallAndWriteNode { .. } => {
                let write = node.as_call_and_write_node().unwrap();
                let sexp = sexp_type(node, self.in_pattern).unwrap();
                self.in_context(sexp, |s| {
                    s.visit_optional(write.receiver());
                    s.visit_write_value(&write.value());
                });
            }
            Node::CallOrWriteNode { .. } => {
                let write = node.as_call_or_write_node().unwrap();
                let sexp = sexp_type(node, self.in_pattern).unwrap();
                self.in_context(sexp, |s| {
                    s.visit_optional(write.receiver());
                    s.visit_write_value(&write.value());
                });
            }
            Node::IndexOperatorWriteNode { .. } => {
                let write = node.as_index_operator_write_node().unwrap();
                self.process_index_write(
                    write.receiver(),
                    write.arguments().map(|a| a.arguments()),
                    write.block().map(|b| b.as_node()),
                    &write.value(),
                );
            }
            Node::IndexAndWriteNode { .. } => {
                let write = node.as_index_and_write_node().unwrap();
                self.process_index_write(
                    write.receiver(),
                    write.arguments().map(|a| a.arguments()),
                    write.block().map(|b| b.as_node()),
                    &write.value(),
                );
            }
            Node::IndexOrWriteNode { .. } => {
                let write = node.as_index_or_write_node().unwrap();
                self.process_index_write(
                    write.receiver(),
                    write.arguments().map(|a| a.arguments()),
                    write.block().map(|b| b.as_node()),
                    &write.value(),
                );
            }
            Node::MultiWriteNode { .. } => {
                let write = node.as_multi_write_node().unwrap();
                self.in_context("masgn", |s| {
                    s.add_other(OtherScore::Assignment);
                    s.in_context("array", |s| {
                        s.visit_each(&write.lefts());
                        if let Some(rest) = write.rest() {
                            if !matches!(rest, Node::ImplicitRestNode { .. }) {
                                s.visit(&rest);
                            }
                        }
                        s.visit_each(&write.rights());
                    });
                    let value = write.value();
                    match value.as_array_node() {
                        Some(array) if array.opening_loc().is_none() => {
                            let elements = array.elements();
                            let lone_splat = elements.len() == 1
                                && matches!(elements.first(), Some(Node::SplatNode { .. }));
                            if lone_splat {
                                s.visit(&elements.first().unwrap());
                            } else {
                                s.visit(&value);
                            }
                        }
                        _ => s.in_context("to_ary", |s| s.visit(&value)),
                    }
                });
            }
            Node::MultiTargetNode { .. } => {
                let target = node.as_multi_target_node().unwrap();
                self.in_context("masgn", |s| {
                    s.add_other(OtherScore::Assignment);
                    s.in_context("array", |s| {
                        s.visit_each(&target.lefts());
                        if let Some(rest) = target.rest() {
                            if !matches!(rest, Node::ImplicitRestNode { .. }) {
                                s.visit(&rest);
                            }
                        }
                        s.visit_each(&target.rights());
                    });
                });
            }

            // ---------------- assignment targets (no value) ----------------
            Node::LocalVariableTargetNode { .. }
            | Node::InstanceVariableTargetNode { .. }
            | Node::ClassVariableTargetNode { .. }
            | Node::GlobalVariableTargetNode { .. }
            | Node::ConstantTargetNode { .. }
            | Node::ConstantPathTargetNode { .. }
            | Node::CallTargetNode { .. }
            | Node::IndexTargetNode { .. } => self.visit_target(node, false),

            // ---------------- literals ----------------
            Node::IntegerNode { .. }
            | Node::FloatNode { .. }
            | Node::RationalNode { .. }
            | Node::ImaginaryNode { .. }
            | Node::SourceLineNode { .. } => self.in_context("lit", |s| s.process_numeric_lit(node)),
            Node::RangeNode { .. } => {
                let range = node.as_range_node().unwrap();
                if crate::translation::range_is_literal(&range, self.in_pattern) {
                    return;
                }
                let sexp = if range.is_exclude_end() { "dot3" } else { "dot2" };
                self.in_context(sexp, |s| {
                    for bound in [range.left(), range.right()].into_iter().flatten() {
                        let empty_parentheses = bound
                            .as_parentheses_node()
                            .is_some_and(|parentheses| parentheses.body().is_none());
                        if !empty_parentheses {
                            s.visit(&bound);
                        }
                    }
                });
            }
            Node::FlipFlopNode { .. } => {
                let flip_flop = node.as_flip_flop_node().unwrap();
                let sexp = sexp_type(node, self.in_pattern).unwrap();
                if sexp != "lit" {
                    self.in_context(sexp, |s| {
                        s.visit_optional(flip_flop.left());
                        s.visit_optional(flip_flop.right());
                    });
                }
            }
            Node::ArrayNode { .. } => {
                let array = node.as_array_node().unwrap();
                let sexp = if self.in_pattern { "array_pat" } else { "array" };
                self.in_context(sexp, |s| s.visit_each(&array.elements()));
            }
            Node::HashNode { .. } => {
                let elements = node.as_hash_node().unwrap().elements();
                self.in_context("hash", |s| s.visit_hash_elements(&elements));
            }
            Node::KeywordHashNode { .. } => {
                let elements = node.as_keyword_hash_node().unwrap().elements();
                self.in_context("hash", |s| s.visit_hash_elements(&elements));
            }
            Node::SplatNode { .. } => {
                let splat = node.as_splat_node().unwrap();
                self.in_context("splat", |s| s.visit_optional(splat.expression()));
            }
            Node::InterpolatedStringNode { .. } => {
                let parts = node.as_interpolated_string_node().unwrap().parts();
                self.visit_interpolated("dstr", &parts);
            }
            Node::InterpolatedSymbolNode { .. } => {
                let parts = node.as_interpolated_symbol_node().unwrap().parts();
                self.visit_interpolated("dsym", &parts);
            }
            Node::InterpolatedRegularExpressionNode { .. } => {
                let parts = node.as_interpolated_regular_expression_node().unwrap().parts();
                self.visit_interpolated("dregx", &parts);
            }
            Node::InterpolatedXStringNode { .. } => {
                let parts = node.as_interpolated_x_string_node().unwrap().parts();
                self.visit_interpolated("dxstr", &parts);
            }
            Node::InterpolatedMatchLastLineNode { .. } => {
                let parts = node.as_interpolated_match_last_line_node().unwrap().parts();
                self.in_context("match", |s| s.visit_interpolated("dregx", &parts));
            }

            // ---------------- other expressions ----------------
            Node::AliasMethodNode { .. } => {
                let alias = node.as_alias_method_node().unwrap();
                self.in_context("alias", |s| {
                    s.visit(&alias.new_name());
                    s.visit(&alias.old_name());
                    s.add_other(OtherScore::Alias);
                });
            }
            Node::UndefNode { .. } => {
                let names = node.as_undef_node().unwrap().names();
                if names.len() == 1 {
                    self.in_context("undef", |s| s.visit_each(&names));
                } else {
                    self.in_context("block", |s| {
                        s.penalize_by(0.1, |s| {
                            for name in names.iter() {
                                s.in_context("undef", |s| s.visit(&name));
                            }
                        })
                    });
                }
            }
            Node::DefinedNode { .. } => {
                let value = node.as_defined_node().unwrap().value();
                self.in_context("defined", |s| s.visit(&value));
            }
            Node::ParenthesesNode { .. } => {
                if let Some(body) = node.as_parentheses_node().unwrap().body() {
                    self.visit(&body);
                }
            }
            Node::StatementsNode { .. } => {
                self.visit_statements(&node.as_statements_node().unwrap());
            }
            Node::ProgramNode { .. } => self.score_program(node),
            Node::ShareableConstantNode { .. } => {
                self.visit(&node.as_shareable_constant_node().unwrap().write());
            }
            Node::ConstantPathNode { .. } => {
                let path = node.as_constant_path_node().unwrap();
                match path.parent() {
                    None => self.in_context("colon3", |_| {}),
                    Some(parent) => self.in_context("colon2", |s| s.visit(&parent)),
                }
            }
            Node::MatchWriteNode { .. } => {
                // s(:match2, receiver, argument)
                let call = node.as_match_write_node().unwrap().call();
                self.in_context("match2", |s| {
                    s.visit_optional(call.receiver());
                    if let Some(arguments) = call.arguments() {
                        s.visit_optional(arguments.arguments().first());
                    }
                });
            }
            Node::ElseNode { .. } => {
                self.visit_optional_statements(node.as_else_node().unwrap().statements());
            }
            Node::EnsureNode { .. } => {
                self.visit_optional_statements(node.as_ensure_node().unwrap().statements());
            }
            Node::EmbeddedStatementsNode { .. } => {
                let statements = node.as_embedded_statements_node().unwrap().statements();
                self.in_context("evstr", |s| s.visit_optional_statements(statements));
            }

            // ---------------- patterns ----------------
            Node::AlternationPatternNode { .. } => {
                // s(:or, left, right), without the re-association of `or`.
                let alternation = node.as_alternation_pattern_node().unwrap();
                self.in_context("or", |s| {
                    s.add_other(OtherScore::Branch);
                    s.penalize_by(0.1, |s| {
                        s.visit(&alternation.left());
                        s.visit(&alternation.right());
                    });
                });
            }
            Node::ArrayPatternNode { .. } => {
                let pattern = node.as_array_pattern_node().unwrap();
                self.in_context("array_pat", |s| {
                    s.visit_pattern_constant(pattern.constant());
                    s.visit_each(&pattern.requireds());
                    s.visit_each(&pattern.posts());
                });
            }
            Node::FindPatternNode { .. } => {
                let pattern = node.as_find_pattern_node().unwrap();
                self.in_context("find_pat", |s| {
                    s.visit_pattern_constant(pattern.constant());
                    s.visit_each(&pattern.requireds());
                });
            }
            Node::HashPatternNode { .. } => {
                let pattern = node.as_hash_pattern_node().unwrap();
                self.in_context("hash_pat", |s| {
                    s.visit_pattern_constant(pattern.constant());
                    s.visit_hash_elements(&pattern.elements());
                });
            }
            Node::CapturePatternNode { .. } => {
                // visit(target) << visit(value): s(:lasgn, name, value)
                let capture = node.as_capture_pattern_node().unwrap();
                self.process_assignment("lasgn", |s| s.visit(&capture.value()));
            }
            Node::PinnedExpressionNode { .. } => {
                let expression = node.as_pinned_expression_node().unwrap().expression();
                let saved = std::mem::replace(&mut self.in_pattern, false);
                self.visit(&expression);
                self.in_pattern = saved;
            }
            Node::PinnedVariableNode { .. } => {
                self.visit(&node.as_pinned_variable_node().unwrap().variable());
            }

            // ---------------- nodes that score nothing and have no children ----------------
            Node::AliasGlobalVariableNode { .. }
            | Node::BackReferenceReadNode { .. }
            | Node::ClassVariableReadNode { .. }
            | Node::ConstantReadNode { .. }
            | Node::EmbeddedVariableNode { .. }
            | Node::FalseNode { .. }
            | Node::ForwardingArgumentsNode { .. }
            | Node::ForwardingParameterNode { .. }
            | Node::GlobalVariableReadNode { .. }
            | Node::ImplicitNode { .. }
            | Node::ImplicitRestNode { .. }
            | Node::InstanceVariableReadNode { .. }
            | Node::ItLocalVariableReadNode { .. }
            | Node::LocalVariableReadNode { .. }
            | Node::MatchLastLineNode { .. }
            | Node::NilNode { .. }
            | Node::NumberedReferenceReadNode { .. }
            | Node::RedoNode { .. }
            | Node::RegularExpressionNode { .. }
            | Node::RetryNode { .. }
            | Node::SelfNode { .. }
            | Node::SourceEncodingNode { .. }
            | Node::SourceFileNode { .. }
            | Node::StringNode { .. }
            | Node::SymbolNode { .. }
            | Node::TrueNode { .. }
            | Node::XStringNode { .. } => {}

            // Parameters are visited through their parent definition or block.
            Node::ParametersNode { .. } => {
                let parameters = node.as_parameters_node().unwrap();
                self.in_context("args", |s| s.visit_parameters(&parameters));
            }
            Node::BlockParametersNode { .. } => {
                self.visit_block_parameters(&node.as_block_parameters_node().unwrap());
            }
            Node::OptionalParameterNode { .. } => {
                let parameter = node.as_optional_parameter_node().unwrap();
                self.process_assignment("lasgn", |s| s.visit(&parameter.value()));
            }
            Node::OptionalKeywordParameterNode { .. } => {
                let parameter = node.as_optional_keyword_parameter_node().unwrap();
                self.in_context("kwarg", |s| s.visit(&parameter.value()));
            }
            Node::RequiredKeywordParameterNode { .. }
            | Node::RequiredParameterNode { .. }
            | Node::RestParameterNode { .. }
            | Node::KeywordRestParameterNode { .. }
            | Node::BlockParameterNode { .. }
            | Node::NoBlockParameterNode { .. }
            | Node::NoKeywordsParameterNode { .. }
            | Node::BlockLocalVariableNode { .. }
            | Node::ItParametersNode { .. }
            | Node::NumberedParametersNode { .. } => {}

            // The translator never visits these on their own.
            Node::ArgumentsNode { .. }
            | Node::AssocNode { .. }
            | Node::AssocSplatNode { .. }
            | Node::BlockNode { .. }
            | Node::RescueNode { .. }
            | Node::ErrorRecoveryNode { .. } => {
                let message = format!("unexpected node visited directly: {node:?}");
                self.raise("RuntimeError", message);
            }
        }
    }

    // ------------------------------------------------------------------
    // Definitions
    // ------------------------------------------------------------------

    /// `visit_class_node` + Flog `process_class`: superclass at +1.0, then
    /// the body spread into the class sexp.
    fn visit_class(&mut self, node: &Node<'_>) {
        let class = node.as_class_node().unwrap();
        let name = match class_name(&class.constant_path()) {
            Ok(name) => name,
            Err(message) => return self.raise("RuntimeError", message),
        };
        self.in_context("class", |s| {
            s.in_klass(name, |s| {
                s.penalize_by(1.0, |s| s.visit_optional(class.superclass()));
                s.visit_spread_body(class.body());
            });
        });
    }

    fn visit_module(&mut self, node: &Node<'_>) {
        let module = node.as_module_node().unwrap();
        let name = match class_name(&module.constant_path()) {
            Ok(name) => name,
            Err(message) => return self.raise("RuntimeError", message),
        };
        self.in_context("module", |s| {
            s.in_klass(name, |s| s.visit_spread_body(module.body()));
        });
    }

    /// `visit_singleton_class_node` + Flog `process_sclass`: receiver and
    /// body at +0.5 inside `in_sklass`, then `sclass` outside it. The body is
    /// visited as one node, so 2+ statements form a `block` (+0.1).
    fn visit_singleton_class(&mut self, node: &Node<'_>) {
        let singleton = node.as_singleton_class_node().unwrap();
        self.in_context("sclass", |s| {
            s.in_sklass(|s| {
                s.penalize_by(0.5, |s| {
                    s.visit(&singleton.expression());
                    s.visit_optional_body(singleton.body());
                });
            });
            s.add_other(OtherScore::Sclass);
        });
    }

    /// `visit_def_node` + `MethodBasedSexpProcessor#process_defn`/`process_defs`.
    /// The line is the name's line; `line_max` is the definition's last line.
    fn visit_def(&mut self, node: &Node<'_>) {
        let def = node.as_def_node().unwrap();
        let bare_name = String::from_utf8_lossy(def.name_loc().as_slice()).into_owned();
        let line = def.name_loc().start_line();
        let line_max = node.location().end_line();
        let receiver = def.receiver();
        let sexp = if receiver.is_some() { "defs" } else { "defn" };

        self.in_context(sexp, |s| {
            let name = if receiver.is_some() || s.sclass_depth > 0 {
                format!("::{bare_name}")
            } else {
                bare_name
            };
            if let Some(receiver) = receiver {
                s.visit(&receiver);
            }
            s.in_method(name, line, line_max, |s| {
                s.in_context("args", |s| {
                    if let Some(parameters) = def.parameters() {
                        s.visit_parameters(&parameters);
                    }
                });
                s.visit_spread_body(def.body());
            });
        });
    }

    // ------------------------------------------------------------------
    // Calls and blocks
    // ------------------------------------------------------------------

    /// `visit_call_node`, under the given method name (`=~` for `!~`).
    fn visit_call(&mut self, call: &CallNode<'_>, name: &str) {
        if name == "=~" {
            if let Some(form) = match_form(call) {
                let receiver = call.receiver();
                let argument = call.arguments().and_then(|a| a.arguments().first());
                return self.in_context(form.sexp_type(), |s| match form {
                    MatchForm::ReceiverRegexp => {
                        s.visit_optional(receiver);
                        s.visit_optional(argument);
                    }
                    MatchForm::ArgumentFirst => {
                        s.visit_optional(argument);
                        s.visit_optional(receiver);
                    }
                });
            }
        }

        match call.block() {
            Some(Node::BlockNode { .. }) => {
                let block = call.block().unwrap().as_block_node().unwrap();
                self.in_context("iter", |s| s.process_call_iter(call, name, &block));
            }
            _ => {
                let call_sexp = plain_call_type(call);
                self.in_context(call_sexp, |s| s.process_call_sexp(call, name, call_sexp));
            }
        }
    }

    /// Flog's processing of the call sexp: `process_call`, `process_safe_call`,
    /// `process_attrasgn`, or the generic walk for `safe_attrasgn`.
    fn process_call_sexp(&mut self, call: &CallNode<'_>, name: &str, call_sexp: &'static str) {
        let arguments: Vec<Node<'_>> = call
            .arguments()
            .map(|arguments| arguments.arguments().iter().collect())
            .unwrap_or_default();
        let block_argument = match call.block() {
            Some(block @ Node::BlockArgumentNode { .. }) => Some(block),
            _ => None,
        };

        match call_sexp {
            "call" | "safe_call" => {
                let receiver_bonus = if call_sexp == "call" { 0.2 } else { 0.3 };
                self.penalize_by(receiver_bonus, |s| s.visit_optional(call.receiver()));
                self.penalize_by(0.2, |s| {
                    for argument in &arguments {
                        s.visit(argument);
                    }
                    if let Some(block) = &block_argument {
                        s.visit(block);
                    }
                });
                self.add_to_score(name, call_score(name));
            }
            _ => {
                // s(:attrasgn, receiver, name, *arguments, write_value)
                let (write_value, arguments) = match arguments.split_last() {
                    Some((last, rest)) => (Some(last), rest),
                    None => (None, &arguments[..]),
                };
                if call_sexp == "attrasgn" {
                    self.add_other(OtherScore::Assignment);
                }
                self.visit_optional(call.receiver());
                for argument in arguments {
                    self.visit(argument);
                }
                if let Some(block) = &block_argument {
                    self.visit(block);
                }
                if let Some(value) = write_value {
                    self.visit_write_value(value);
                }
            }
        }
    }

    /// Flog `process_iter` for a call with a literal block.
    fn process_call_iter(&mut self, call: &CallNode<'_>, name: &str, block: &BlockNode<'_>) {
        let call_sexp = plain_call_type(call);

        if call_sexp == "call" && call.receiver().is_none() && self.named_block_context() {
            let first_argument = call.arguments().and_then(|a| a.arguments().first());
            if let Some(dsl) = first_argument.and_then(|arg| dsl_name(&arg, self.in_pattern)) {
                // in_klass "name(arg)" { in_method arg { process_until_empty } }
                let class_entry = if dsl.is_string_or_symbol {
                    format!("{}({})", name, dsl.text)
                } else {
                    name.to_string()
                };
                let location = call.location();
                let (line, line_max) = (location.start_line(), location.end_line());
                self.in_klass(class_entry, |s| {
                    s.in_method(dsl.text, line, line_max, |s| {
                        s.in_context(call_sexp, |s| s.process_call_sexp(call, name, call_sexp));
                        s.visit_block_parameters_slot(block.parameters());
                        s.visit_optional_body(block.body());
                    });
                });
                return;
            }
        }

        self.process_iter_without_name(
            |s| s.in_context(call_sexp, |s| s.process_call_sexp(call, name, call_sexp)),
            block,
        );
    }

    /// The named-block test in `process_iter`: every enclosing sexp is a
    /// `class`, `module`, `scope`, `block` or `iter`.
    fn named_block_context(&self) -> bool {
        // `context` here excludes the `iter` itself, which is always allowed.
        self.context[..self.context.len() - 1]
            .iter()
            .all(|kind| matches!(*kind, "class" | "module" | "scope" | "block" | "iter"))
    }

    /// Flog `process_iter` without the named-block rule: `block_call`, the
    /// receiver sexp at the current factor, then parameters and body at +0.1.
    fn process_iter_without_name(
        &mut self,
        receiver: impl FnOnce(&mut Self),
        block: &BlockNode<'_>,
    ) {
        self.add_other(OtherScore::BlockCall);
        receiver(self);
        self.penalize_by(0.1, |s| {
            s.visit_block_parameters_slot(block.parameters());
            s.visit_optional_body(block.body());
        });
    }

    /// The parameter slot of an iter: `0` (deleted by `process_iter`) unless
    /// the block declares parameters.
    fn visit_block_parameters_slot(&mut self, parameters: Option<Node<'_>>) {
        if let Some(Node::BlockParametersNode { .. }) = parameters {
            let parameters = parameters.unwrap().as_block_parameters_node().unwrap();
            self.visit_block_parameters(&parameters);
        }
    }

    /// A body the translator visits as one node: statements (a `block` when
    /// 2+) or a `begin` with rescue/ensure.
    fn visit_optional_body(&mut self, body: Option<Node<'_>>) {
        match body {
            None => {}
            Some(Node::StatementsNode { .. }) => {
                self.visit_statements(&body.unwrap().as_statements_node().unwrap());
            }
            Some(other) => self.visit(&other),
        }
    }

    /// `visit_super_node` + Flog `process_super`: `super`, then arguments.
    fn visit_super(&mut self, node: &Node<'_>) {
        let super_node = node.as_super_node().unwrap();
        let arguments: Vec<Node<'_>> = super_node
            .arguments()
            .map(|arguments| arguments.arguments().iter().collect())
            .unwrap_or_default();
        let block = super_node.block();
        let process_super = |s: &mut Self, block_argument: Option<&Node<'_>>| {
            s.in_context("super", |s| {
                s.add_other(OtherScore::Super);
                for argument in &arguments {
                    s.visit(argument);
                }
                if let Some(block) = block_argument {
                    s.visit(block);
                }
            });
        };
        match &block {
            Some(Node::BlockNode { .. }) => {
                let block = block.as_ref().unwrap().as_block_node().unwrap();
                self.in_context("iter", |s| {
                    s.process_iter_without_name(|s| process_super(s, None), &block)
                });
            }
            Some(block_argument) => process_super(self, Some(block_argument)),
            None => process_super(self, None),
        }
    }

    /// `visit_block_argument_node` + Flog `process_block_pass`.
    fn visit_block_argument(&mut self, node: &Node<'_>) {
        let expression = node.as_block_argument_node().unwrap().expression();
        let in_pattern = self.in_pattern;
        self.in_context("block_pass", |s| {
            s.add_other(OtherScore::BlockPass);
            let Some(argument) = expression else { return };
            match sexp_type(&argument, in_pattern) {
                Some("lvar" | "dvar" | "ivar" | "cvar" | "self" | "const" | "colon2" | "nil")
                | Some("lit")
                | Some("call") => {}
                Some("lasgn") => s.add_other(OtherScore::ToProcLasgn),
                Some(
                    "iter" | "dsym" | "dstr" | "hash" | "safe_call" | "and" | "case" | "else"
                    | "if" | "or" | "rescue" | "until" | "when" | "while",
                ) => s.add_other(OtherScore::ToProcIcky),
                other => {
                    let kind = other.map(|k| format!("s(:{k}, ...)")).unwrap_or("nil".into());
                    return s.raise("RuntimeError", format!("{{:block_pass_even_ickier!=>{kind}}}"));
                }
            }
            s.visit(&argument);
        });
    }

    // ------------------------------------------------------------------
    // Parameters
    // ------------------------------------------------------------------

    /// `visit_block_parameters_node`: `s(:args, ...)` plus shadow locals.
    fn visit_block_parameters(&mut self, parameters: &BlockParametersNode<'_>) {
        self.in_context("args", |s| {
            if let Some(parameters) = parameters.parameters() {
                s.visit_parameters(&parameters);
            }
        });
    }

    /// The children of `visit_parameters_node`, in field order.
    fn visit_parameters(&mut self, parameters: &ParametersNode<'_>) {
        for required in parameters.requireds().iter() {
            self.visit_required_parameter(&required);
        }
        self.visit_each(&parameters.optionals());
        self.visit_optional(parameters.rest());
        for post in parameters.posts().iter() {
            self.visit_required_parameter(&post);
        }
        self.visit_each(&parameters.keywords());
        self.visit_optional(parameters.keyword_rest());
        self.visit_optional(parameters.block());
    }

    fn visit_required_parameter(&mut self, parameter: &Node<'_>) {
        match parameter {
            Node::MultiTargetNode { .. } => self.visit_destructured_parameter(parameter),
            other => self.visit(other),
        }
    }

    /// `visit_destructured_parameter` + Flog `process_masgn`, which turns each
    /// bare name into `s(:lasgn, name)`.
    fn visit_destructured_parameter(&mut self, node: &Node<'_>) {
        let target = node.as_multi_target_node().unwrap();
        let mut children: Vec<Node<'_>> = target.lefts().iter().collect();
        children.extend(target.rest());
        children.extend(target.rights().iter());

        self.in_context("masgn", |s| {
            s.add_other(OtherScore::Assignment);
            for child in &children {
                match child {
                    Node::RequiredParameterNode { .. } | Node::SplatNode { .. } => {
                        s.process_assignment("lasgn", |_| {});
                    }
                    Node::MultiTargetNode { .. } => s.visit_destructured_parameter(child),
                    // The translator's bare `raise`.
                    _ => return s.raise("RuntimeError", "unhandled exception".to_string()),
                }
            }
        });
    }

    // ------------------------------------------------------------------
    // Control flow helpers
    // ------------------------------------------------------------------

    /// `visit_and_node`/`visit_or_node` + Flog `process_and`/`process_or`.
    ///
    /// The translator re-associates Prism's left-nested chains so they nest
    /// to the right, so `a && b && c` scores as `a && (b && c)`. The scored
    /// shape is the in-order list of operands, each nested one level deeper.
    fn process_and_or_chain(&mut self, node: &Node<'_>, sexp: &'static str) {
        let mut operands = Vec::new();
        self.collect_chain_operands(node, sexp, &mut operands);
        self.process_chain(&operands, sexp);
    }

    fn collect_chain_operands<'pr>(
        &self,
        node: &Node<'pr>,
        sexp: &'static str,
        operands: &mut Vec<Node<'pr>>,
    ) {
        let (left, right) = match node {
            Node::AndNode { .. } => {
                let and = node.as_and_node().unwrap();
                (and.left(), and.right())
            }
            Node::OrNode { .. } => {
                let or = node.as_or_node().unwrap();
                (or.left(), or.right())
            }
            _ => {
                let child = transparent_child(node).expect("chain wrapper has one child");
                return self.collect_chain_operands(&child, sexp, operands);
            }
        };
        for operand in [left, right] {
            if sexp_type(&operand, self.in_pattern) == Some(sexp) {
                self.collect_chain_operands(&operand, sexp, operands);
            } else {
                operands.push(operand);
            }
        }
    }

    fn process_chain(&mut self, operands: &[Node<'_>], sexp: &'static str) {
        self.in_context(sexp, |s| {
            s.add_other(OtherScore::Branch);
            s.penalize_by(0.1, |s| {
                s.visit(&operands[0]);
                if operands.len() == 2 {
                    s.visit(&operands[1]);
                } else {
                    s.process_chain(&operands[1..], sexp);
                }
            });
        });
    }

    /// Flog `process_while`/`process_until`: condition and body at +0.1.
    fn process_while(
        &mut self,
        sexp: &'static str,
        predicate: &Node<'_>,
        statements: Option<StatementsNode<'_>>,
    ) {
        self.in_context(sexp, |s| {
            s.add_other(OtherScore::Branch);
            s.penalize_by(0.1, |s| {
                s.visit(predicate);
                s.visit_optional_statements(statements);
            });
        });
    }

    /// `foo in bar` and `foo => bar`:
    /// `s(:case, value, s(:in, pattern, nil), nil)` scored by `process_case`.
    fn process_one_pattern_case(&mut self, value: &Node<'_>, pattern: &Node<'_>) {
        self.in_context("case", |s| {
            s.add_other(OtherScore::Branch);
            s.visit(value);
            s.penalize_by(0.1, |s| s.in_context("in", |s| s.visit_pattern(pattern)));
        });
    }

    /// `BEGIN {}`/`END {}`: `s(:iter, s(:preexe), 0, statements)`.
    fn process_execution_block(&mut self, sexp: &'static str, statements: Option<StatementsNode<'_>>) {
        self.in_context("iter", |s| {
            s.add_other(OtherScore::BlockCall);
            s.in_context(sexp, |_| {});
            s.penalize_by(0.1, |s| s.visit_optional_statements(statements));
        });
    }

    /// `break`, `next` and `return` arguments.
    fn visit_jump_arguments(
        &mut self,
        arguments: Option<ruby_prism::ArgumentsNode<'_>>,
        splat_is_svalue: bool,
    ) {
        let Some(arguments) = arguments else { return };
        let arguments = arguments.arguments();
        if arguments.len() == 1 {
            let argument = arguments.first().unwrap();
            if splat_is_svalue && matches!(argument, Node::SplatNode { .. }) {
                self.in_context("svalue", |s| s.visit(&argument));
            } else {
                self.visit(&argument);
            }
        } else {
            self.in_context("array", |s| s.visit_each(&arguments));
        }
    }

    /// `visit_begin_node`: statements, then `rescue` (scored by Flog's
    /// `process_rescue`, a branch with children at +0.1), then `ensure`.
    fn visit_begin(&mut self, node: &Node<'_>) {
        let begin = node.as_begin_node().unwrap();
        let statements = begin.statements();
        let rescue = begin.rescue_clause();
        let else_statements = begin.else_clause().and_then(|e| e.statements());

        let visit_rescued = |s: &mut Self| match &rescue {
            Some(rescue) => s.in_context("rescue", |s| {
                s.add_other(OtherScore::Branch);
                s.penalize_by(0.1, |s| {
                    if let Some(statements) = &statements {
                        s.visit_statements(statements);
                    }
                    let mut clause = Some(rescue.as_node().as_rescue_node().unwrap());
                    while let Some(current) = clause {
                        s.visit_rescue_clause(&current);
                        clause = current.subsequent();
                    }
                    if let Some(else_statements) = &else_statements {
                        s.visit_statements(else_statements);
                    }
                });
            }),
            None => {
                if let Some(statements) = &statements {
                    s.visit_statements(statements);
                }
                if let Some(else_statements) = &else_statements {
                    s.visit_statements(else_statements);
                }
            }
        };

        match begin.ensure_clause() {
            None => visit_rescued(self),
            Some(ensure) => self.in_context("ensure", |s| {
                let keeps_body =
                    statements.is_some() || rescue.is_some() || begin.else_clause().is_some();
                if keeps_body {
                    visit_rescued(s);
                }
                s.visit_optional_statements(ensure.statements());
            }),
        }
    }

    /// `visit_rescue_node`: `s(:resbody, exceptions, *statements)`, where
    /// `=> ref` adds `ref = $!` to the exceptions.
    fn visit_rescue_clause(&mut self, rescue: &RescueNode<'_>) {
        let exceptions = rescue.exceptions();
        let reference = rescue.reference();
        self.in_context("resbody", |s| {
            let lone_splat =
                exceptions.len() == 1 && matches!(exceptions.first(), Some(Node::SplatNode { .. }));
            if lone_splat {
                let splat = exceptions.first().unwrap().as_splat_node().unwrap();
                s.in_context("splat", |s| {
                    s.visit_optional(splat.expression());
                    if let Some(reference) = &reference {
                        s.visit_target(reference, true);
                    }
                });
            } else {
                s.in_context("array", |s| {
                    s.visit_each(&exceptions);
                    if let Some(reference) = &reference {
                        s.visit_target(reference, true);
                    }
                });
            }
            s.visit_spread_body(rescue.statements().map(|st| st.as_node()));
        });
    }

    // ------------------------------------------------------------------
    // Assignment helpers
    // ------------------------------------------------------------------

    /// Flog `process_lasgn`/`process_iasgn` (`process_dasgn_curr`):
    /// `assignment`, then the value.
    fn process_assignment(&mut self, sexp: &'static str, value: impl FnOnce(&mut Self)) {
        self.in_context(sexp, |s| {
            s.add_other(OtherScore::Assignment);
            value(s);
        });
    }

    /// `x op= y` becomes `s(:call, s(:read, name), op, y)`, scored by
    /// `process_call`.
    fn process_operator_call(
        &mut self,
        read_sexp: &'static str,
        operator: &str,
        argument: impl FnOnce(&mut Self),
    ) {
        self.in_context("call", |s| {
            s.penalize_by(0.2, |s| s.in_context(read_sexp, |_| {}));
            s.penalize_by(0.2, argument);
            s.add_to_score(operator, call_score(operator));
        });
    }

    /// `x &&= y`/`x ||= y`: `s(:op_asgn_and, s(:read, name), write)`, which
    /// Flog walks without scoring the operator.
    fn process_logical_write(
        &mut self,
        sexp: &'static str,
        read_sexp: &'static str,
        write: impl FnOnce(&mut Self),
    ) {
        self.in_context(sexp, |s| {
            s.in_context(read_sexp, |_| {});
            write(s);
        });
    }

    /// Flog `process_cdecl`: when the value is an `iter`, the assignment and
    /// value are scored inside a class scope named after the constant.
    /// A missing value is Flog's `nil.sexp_type` crash.
    fn process_cdecl(&mut self, name: String, value: CdeclValue, visit_value: impl FnOnce(&mut Self)) {
        if value == CdeclValue::Missing {
            return self.raise("NoMethodError", "undefined method `sexp_type' for nil".to_string());
        }
        if value == CdeclValue::Iter {
            self.in_klass(name, |s| {
                s.add_other(OtherScore::Assignment);
                visit_value(s);
            });
        } else {
            self.add_other(OtherScore::Assignment);
            visit_value(self);
        }
    }

    fn cdecl_value(&self, value: &Node<'_>) -> CdeclValue {
        if sexp_type(value, self.in_pattern) == Some("iter") {
            CdeclValue::Iter
        } else {
            CdeclValue::Other
        }
    }

    /// An assignment target, as in `a, b = ...`, `for a in ...` or
    /// `rescue => a`. `receives_exception` is true for a rescue reference,
    /// which the translator gives the value `s(:gvar, :$!)`.
    fn visit_target(&mut self, node: &Node<'_>, receives_exception: bool) {
        match node {
            Node::LocalVariableTargetNode { .. } => self.process_assignment("lasgn", |_| {}),
            Node::InstanceVariableTargetNode { .. } => self.process_assignment("iasgn", |_| {}),
            Node::ClassVariableTargetNode { .. } => self.in_context("cvdecl", |_| {}),
            Node::GlobalVariableTargetNode { .. } => self.in_context("gasgn", |_| {}),
            Node::ConstantTargetNode { .. } => {
                let name = node.as_constant_target_node().unwrap().name();
                let name = String::from_utf8_lossy(name.as_slice()).into_owned();
                // `$!` is a gvar, never an iter.
                let value = if receives_exception { CdeclValue::Other } else { CdeclValue::Missing };
                self.in_context("cdecl", |s| s.process_cdecl(name, value, |_| {}));
            }
            Node::ConstantPathTargetNode { .. } => {
                let target = node.as_constant_path_target_node().unwrap();
                self.in_context("const", |s| match target.parent() {
                    None => s.in_context("colon3", |_| {}),
                    Some(parent) => s.in_context("colon2", |s| s.visit(&parent)),
                });
            }
            Node::CallTargetNode { .. } => {
                let target = node.as_call_target_node().unwrap();
                self.in_context("attrasgn", |s| {
                    s.add_other(OtherScore::Assignment);
                    s.visit(&target.receiver());
                });
            }
            Node::IndexTargetNode { .. } => {
                let target = node.as_index_target_node().unwrap();
                self.in_context("attrasgn", |s| {
                    s.add_other(OtherScore::Assignment);
                    s.visit(&target.receiver());
                    if let Some(arguments) = target.arguments() {
                        s.visit_each(&arguments.arguments());
                    }
                    if let Some(block) = target.block() {
                        s.visit(&block.as_node());
                    }
                });
            }
            // A splat, multiple target or other expression used as a target.
            other => self.visit(other),
        }
    }

    /// `foo[bar] op= baz`: `s(:op_asgn1, receiver, arglist, op, value)`,
    /// walked without scores of its own.
    fn process_index_write(
        &mut self,
        receiver: Option<Node<'_>>,
        arguments: Option<NodeList<'_>>,
        block: Option<Node<'_>>,
        value: &Node<'_>,
    ) {
        self.in_context("op_asgn1", |s| {
            s.visit_optional(receiver);
            if arguments.is_some() || block.is_some() {
                s.in_context("arglist", |s| {
                    if let Some(arguments) = &arguments {
                        s.visit_each(arguments);
                    }
                    s.visit_optional(block);
                });
            }
            s.visit_write_value(value);
        });
    }

    /// `visit_write_value`: a bracketless array on the right of `=` is
    /// wrapped in `s(:svalue, ...)`.
    fn visit_write_value(&mut self, value: &Node<'_>) {
        match value.as_array_node() {
            Some(array) if array.opening_loc().is_none() => {
                let elements = array.elements();
                let lone_splat =
                    elements.len() == 1 && matches!(elements.first(), Some(Node::SplatNode { .. }));
                self.in_context("svalue", |s| {
                    if lone_splat {
                        s.visit(&elements.first().unwrap());
                    } else {
                        s.visit(value);
                    }
                });
            }
            _ => self.visit(value),
        }
    }

    // ------------------------------------------------------------------
    // Literals
    // ------------------------------------------------------------------

    /// Flog `process_lit` for numbers: `magic_number`, except for 0 and -1
    /// and except directly under a constant assignment.
    fn process_numeric_lit(&mut self, node: &Node<'_>) {
        if is_zero_or_minus_one(node) {
            return;
        }
        // `context[1]`: the parent of this `lit`, below it on the stack.
        let parent = self.context.len().checked_sub(2).map(|i| self.context[i]);
        if parent != Some("cdecl") {
            self.add_other(OtherScore::MagicNumber);
        }
    }

    fn visit_hash_elements(&mut self, elements: &NodeList<'_>) {
        for element in elements.iter() {
            match &element {
                Node::AssocNode { .. } => {
                    let assoc = element.as_assoc_node().unwrap();
                    self.visit(&assoc.key());
                    self.visit(&assoc.value());
                }
                Node::AssocSplatNode { .. } => {
                    let splat = element.as_assoc_splat_node().unwrap();
                    self.in_context("kwsplat", |s| s.visit_optional(splat.value()));
                }
                Node::NoKeywordsParameterNode { .. } => {}
                other => self.visit(other),
            }
        }
    }

    /// The parts of an interpolated string, symbol, regexp or command. Only
    /// interpolated code can score; plain string parts never do.
    fn visit_interpolated(&mut self, sexp: &'static str, parts: &NodeList<'_>) {
        self.in_context(sexp, |s| s.visit_interpolated_parts(parts));
    }

    fn visit_interpolated_parts(&mut self, parts: &NodeList<'_>) {
        for part in parts.iter() {
            match &part {
                Node::EmbeddedStatementsNode { .. } => self.visit(&part),
                Node::InterpolatedStringNode { .. } => {
                    let inner = part.as_interpolated_string_node().unwrap().parts();
                    self.visit_interpolated_parts(&inner);
                }
                _ => {}
            }
        }
    }

    // ------------------------------------------------------------------
    // Patterns
    // ------------------------------------------------------------------

    fn visit_pattern(&mut self, pattern: &Node<'_>) {
        let saved = std::mem::replace(&mut self.in_pattern, true);
        self.visit(pattern);
        self.in_pattern = saved;
    }

    /// `visit_pattern_constant`: a constant path is wrapped in `s(:const, ...)`.
    fn visit_pattern_constant(&mut self, constant: Option<Node<'_>>) {
        match constant {
            None => {}
            Some(Node::ConstantReadNode { .. }) => {}
            Some(other) => self.in_context("const", |s| s.visit(&other)),
        }
    }
}

/// `String#sub(/\([^\)]+\)$/, "")`: remove the leftmost `(...)` group that
/// ends at the end of a line (`$` also matches before any newline).
fn strip_trailing_parenthesized(name: &str) -> String {
    let bytes = name.as_bytes();
    for open in 0..bytes.len() {
        if bytes[open] != b'(' {
            continue;
        }
        let Some(close_offset) = bytes[open + 1..].iter().position(|b| *b == b')') else {
            continue;
        };
        let close = open + 1 + close_offset;
        let has_content = close > open + 1;
        let at_line_end = close + 1 == bytes.len() || bytes[close + 1] == b'\n';
        if has_content && at_line_end {
            let mut stripped = String::with_capacity(name.len());
            stripped.push_str(&name[..open]);
            stripped.push_str(&name[close + 1..]);
            return stripped;
        }
    }
    name.to_string()
}

fn constant_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The class-stack entry `in_klass` makes from a class or module name.
fn class_name(constant_path: &Node<'_>) -> Result<String, String> {
    match constant_path {
        Node::ConstantReadNode { .. } => {
            Ok(constant_text(constant_path.as_constant_read_node().unwrap().name().as_slice()))
        }
        _ => class_name_for_path(constant_path),
    }
}

/// `in_klass` for a `colon2`/`colon3` sexp: `colon3` keeps its last name;
/// `colon2` is flattened, `:const` and `:colon2` removed, and the rest joined
/// with `::` (so `::A::B` becomes `colon3::A::B`).
fn class_name_for_path(path: &Node<'_>) -> Result<String, String> {
    let constant_path = path.as_constant_path_node().ok_or("unknown class path")?;
    let name = constant_path.name().map(|n| constant_text(n.as_slice())).unwrap_or_default();
    let Some(parent) = constant_path.parent() else {
        return Ok(name);
    };
    let mut tokens = Vec::new();
    flatten_parent(&parent, &mut tokens)?;
    tokens.push(name);
    Ok(tokens.join("::"))
}

/// The flattened tokens of a class path's parent (`Sexp#flatten`), with
/// `:const` and `:colon2` removed. `nil` flattens to an empty string, as
/// `Array#join` prints it.
fn flatten_parent(node: &Node<'_>, tokens: &mut Vec<String>) -> Result<(), String> {
    match node {
        Node::ConstantReadNode { .. } => {
            tokens.push(constant_text(node.as_constant_read_node().unwrap().name().as_slice()));
        }
        Node::ConstantPathNode { .. } => {
            let path = node.as_constant_path_node().unwrap();
            match path.parent() {
                None => tokens.push("colon3".to_string()),
                Some(parent) => flatten_parent(&parent, tokens)?,
            }
            tokens.push(path.name().map(|n| constant_text(n.as_slice())).unwrap_or_default());
        }
        Node::SelfNode { .. } => tokens.push("self".to_string()),
        Node::NilNode { .. } => tokens.push("nil".to_string()),
        Node::LocalVariableReadNode { .. } => {
            tokens.push("lvar".to_string());
            tokens.push(constant_text(node.as_local_variable_read_node().unwrap().name().as_slice()));
        }
        Node::IntegerNode { .. } | Node::SymbolNode { .. } | Node::StringNode { .. } => {
            let kind = if matches!(node, Node::StringNode { .. }) { "str" } else { "lit" };
            tokens.push(kind.to_string());
            let text = match node {
                Node::IntegerNode { .. } => {
                    let value = node.as_integer_node().unwrap().value();
                    let (negative, limbs) = value.to_u32_digits();
                    crate::ruby_format::integer_to_s(negative, limbs)
                }
                Node::SymbolNode { .. } => constant_text(node.as_symbol_node().unwrap().unescaped()),
                _ => constant_text(node.as_string_node().unwrap().unescaped()),
            };
            tokens.push(text);
        }
        Node::CallNode { .. } => {
            let call = node.as_call_node().unwrap();
            if call.block().is_some() || call.is_safe_navigation() || call.is_attribute_write() {
                return Err(format!("unsupported class path parent: {node:?}"));
            }
            tokens.push("call".to_string());
            match call.receiver() {
                None => tokens.push(String::new()),
                Some(receiver) => flatten_parent(&receiver, tokens)?,
            }
            tokens.push(constant_text(call.name().as_slice()));
            if let Some(arguments) = call.arguments() {
                for argument in arguments.arguments().iter() {
                    flatten_parent(&argument, tokens)?;
                }
            }
        }
        _ => return Err(format!("unsupported class path parent: {node:?}")),
    }
    Ok(())
}
