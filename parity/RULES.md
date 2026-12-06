# Scoring rules (Flog 4.10.0 on prism 2.1.0)

Each rule says how `flog-core` scores a Prism node, which is how Flog 4.10.0
scores the tree `Prism::Translation::RubyParser` builds from that node.
"Verified" means the rule's fixtures and the syntax sweep match the oracle
exactly (labels, tallies as float text, scores, locations).

Notation: *m* is the current nesting factor. "+0.1" means the children are
scored at *m* + 0.1 (`penalize_by`: add on entry, restore the saved value on
exit). Fixture names refer to `parity/fixtures/<name>.rb`.

## Nesting from statement lists

| Where 2+ statements appear | Extra factor | Fixtures |
| --- | --- | --- |
| File top level | +0.1 for everything in the file, classes and methods included | `multiple_top_level`, `single_top_level` |
| Block, lambda, `BEGIN`/`END` body | +0.1 (on top of the block's +0.1) | `block_two_statements`, `lambda_two_statements` |
| `if`/`unless`/`else` branch, `while`/`until` body, `for` body | +0.1 | `if_two_statements`, `while_two_statements`, `for_two_statements` |
| `begin` body, `rescue`'s protected body, `else` after `rescue` | +0.1 | `begin_plain`, `rescue_two_statements` |
| `class << self` body | +0.1 | `sclass_two_statements` |
| Parentheses `(a; b)`, interpolation `"#{a; b}"`, `undef a, b` | +0.1 | `parentheses_multi`, `string_interp_code`, `undef_names` |
| Method body, class/module body, `when`/`in`/`rescue` clause bodies | none | `def_params`, `case_when_two_statements`, `rescue_two_statements` |

## Definitions

| Node | Rule | Status |
| --- | --- | --- |
| `ClassNode` | Push the name; superclass at +1.0; body spread (no statement-list penalty). `A::B` joins with `::`; `::A` keeps `A`; `::A::B` becomes `colon3::A::B`; other parents flatten (`m::M` gives `call::::m::M`). | Verified (`class_superclass`, `class_paths`, `class_paths_unusual`) |
| `ModuleNode` | Push the name; body spread. | Verified (`module_nested`) |
| `SingletonClassNode` | Receiver and body at +0.5 inside a fresh method scope; then `sclass` 5 scored to the *enclosing* scope (dropped under `methods` at class level). Methods inside are `::name`, also inside nested classes. | Verified (`sclass_*`) |
| `DefNode` | Push `name` (`::name` inside `class << self` or with a receiver; a receiver is scored first, outside the method). Location `file:name_line-end_line`. Optional parameter defaults score as assignments; keyword defaults score their value only. | Verified (`def_*`) |

## Calls and blocks

| Node | Rule | Status |
| --- | --- | --- |
| `CallNode` | Receiver at +0.2 (+0.3 for `&.`), arguments and `&blk` at +0.2, then the method weight at *m*. Method names share the tally with construct names, so a call to `branch` counts as B. | Verified (`call_*`) |
| `!~` | Scored as `=~` (inside a `not`). | Verified (`call_not_match`) |
| `=~` with one argument, no block, and a string-literal receiver or a regexp receiver/argument | Not a call: children only. | Verified (`call_match_forms`) |
| Attribute write `a.b = c`, `a[i] = c` | `assignment` 1; receiver, arguments, value at *m*; the method name is not scored. `a&.b = c`: children only. | Verified (`call_attr_write`, `call_safe_attr_write`) |
| Call with a block | `block_call` 1, the call at *m*, parameters and body at +0.1. | Verified (`block_*`) |
| Named block: receiverless call with a block whose first argument is a symbol or string (or a hash whose first key is), where every enclosing node is a class, module, block or statement list | No `block_call`. Class scope `name(arg)` and method `arg`; the call itself, parameters and body score inside at *m*. Labels: `describe#Foo`, `describe(Foo)::it#works` (only the last `(...)` is stripped). Numeric first arguments name the method but not the class (`Spec::task#5`). An argument containing `::` drops the `#`. Not inside a method, `class << self`, constant assignment or any expression. A regexp argument is named by `Regexp#inspect` of `Regexp.new(unescaped)` (`get#/c\/d/`). | Verified (`dsl_symbol`, `dsl_regexp`) |
| `LambdaNode` | `block_call` 1; no `lambda` call; parameters and body at +0.1. | Verified (`lambda_*`) |
| `SuperNode` | `super` 1, then arguments at *m*. | Verified (`super_args`) |
| `ForwardingSuperNode` | Nothing; with a block, `block_call` 1 and the block at +0.1. | Verified (`zsuper`, `block_on_zsuper`) |
| `YieldNode` | `yield` 1, then arguments. | Verified (`yield_args`) |
| `BlockArgumentNode` | `block_pass` 1. +15 for a local assignment; +10 for a block, lambda, interpolated symbol/string, hash, `&.` call or branching node; nothing more for variables, constants, `self`, `nil`, symbols and calls. Any other argument (a global variable, a plain string, an array...) makes Flog raise. | Verified (`block_pass_*`, `raise_block_pass_gvar`) |
| Block parameters | Optional parameters are assignments; destructuring `|(a, b)|` is 1 plus 1 per name (splats included). | Verified (`block_default_param`, `block_destructuring*`) |
| `it`, `_1` | Parse-version dependent: under Ruby 3.3 `it` is a method call (scored 1); under 3.4+ it reads a parameter (nothing). `_1` never scores. | Verified for 3.3 (`block_it`, `block_numbered`) |

## Assignments

| Node | Rule | Status |
| --- | --- | --- |
| Local, instance variable write | `assignment` 1, then the value. | Verified (`lasgn`, `iasgn`) |
| Global, class variable write | Value only. | Verified (`gasgn`, `cvasgn*`) |
| Constant write | `assignment` 1; numbers directly on the right are not magic numbers. When the value is a block call or lambda, the assignment and value score inside a class scope named after the constant (`X#none`, `X#y`). | Verified (`cdecl_*`) |
| `x op= y` on locals, instance variables, constants | `assignment` 1 plus the operator call (receiver and argument at +0.2). | Verified (`op_lvar`, `op_ivar`, `cdecl_ops`) |
| `x op= y` on globals, class variables | The operator call only. | Verified (`op_gvar`, `op_cvar`) |
| `x \|\|= y`, `x &&= y` on variables and constants | `assignment` 1 (none for globals and class variables), then the value. No `branch`. | Verified (`op_lvar_or_and`, `op_ivar`) |
| Operator writes on calls, index targets, constant paths | No assignment and no call: receiver, arguments, `&blk` and value only. | Verified (`op_call*`, `op_index*`, `cdecl_ops`) |
| `MultiWriteNode` | `assignment` 1, plus 1 per local, instance variable, attribute or index target (and per nested group, plus its targets); then the value. A constant target makes Flog raise. | Verified (`masgn_*`, `raise_constant_masgn`) |

## Branches

| Node | Rule | Status |
| --- | --- | --- |
| `IfNode`, `UnlessNode`, ternary, modifiers | `branch` 1; condition at *m*; branches at +0.1 (`unless` visits its `else` first). `elsif` nests: another `branch` at +0.1. | Verified (`if_*`, `elsif_1`–`elsif_3`, `unless_else`) |
| `CaseNode` / `WhenNode` | `case`: `branch` 1, subject at *m*, `when`s and `else` at +0.1. Each `when`: `branch` 1, conditions and body at a further +0.1. | Verified (`case_when*`) |
| `CaseMatchNode` / `InNode` | `case`: `branch` 1, subject, `in` clauses and `else` at +0.1. `in`: no score of its own. Patterns: each bound variable is an assignment, `\|` is a branch, ranges and numbers are not folded, guards are branches. | Verified (`case_in*`) |
| `a in P`, `a => P` | `branch` 1; value at *m*; pattern at +0.1. | Verified (`match_predicate`) |
| `AndNode`, `OrNode` | Chains nest to the right: `a && b && c` is `branch` at *m*, `a` at +0.1, `branch` at +0.1, `b` and `c` at +0.2. Parentheses and `begin` around a chain join it. | Verified (`and_*`, `or_chain_mixed`) |
| `WhileNode`, `UntilNode` | `branch` 1; condition and body at +0.1. | Verified (`while_*`) |
| `ForNode` | No branch; the loop variable is an assignment. | Verified (`for_*`) |
| `BeginNode` with `rescue` | `branch` 1; protected body, each `rescue` clause and `else` at +0.1; `=> e` is an assignment; `ensure` has no score or penalty. | Verified (`rescue_*`, `ensure_*`, `def_rescue`) |
| `RescueModifierNode` | `branch` 1; both sides at +0.1. | Verified (`rescue_modifier`) |

## Literals and the rest

| Node | Rule | Status |
| --- | --- | --- |
| Integer, float, rational, imaginary, `__LINE__` | `magic_number` 0.25 unless equal to 0 or -1 (so 0.0, -1.0, 0r, 0i too) and unless directly under a constant assignment. | Verified (`magic_*`) |
| `RangeNode` | Integer/`nil` bounds: one literal, no points. Otherwise the bounds score. Inside patterns, never folded. | Verified (`ranges`, `case_in_range`) |
| `AliasMethodNode` | `alias` 2. `alias $a $b`: nothing. | Verified (`alias_*`) |
| Strings, symbols, regexps, variable reads | Nothing; interpolated code scores normally. | Verified (`strings`, `string_*`) |
| Anything else | Children at *m*. | Verified (syntax sweep) |

## Files

* A parse error (first Prism error, `partial_script: true`, the running
  Ruby's syntax version) skips the file under `continue`.
* Flog raises (`NoMethodError`, `RuntimeError`) on constant targets in
  multiple assignment and on unusual `&` arguments; points scored before the
  exception are kept. FlogRs raises the same classes.
* In a source that is not all ASCII, the translator's `attach_comments` can
  raise before scoring starts (`NoMethodError` for a comment ending past the
  character length, `ArgumentError` for an invalid byte sequence); the file
  then has no points. FlogRs reads the encoding Prism detected
  (`pm_parser_encoding_name`) and counts characters as Ruby does: UTF-8
  directly, other encodings with Prism's character widths, each byte of an
  invalid sequence as one character. Verified for UTF-8, binary, US-ASCII,
  ISO-8859-1 and valid Shift_JIS (`comment_*`, `raise_comment_*`).
