# Flog behavior that FlogRs matches on purpose

These look like bugs or surprises, but Flog 4.10.0 does them, so FlogRs does
too. Each has a fixture in `parity/fixtures/`.

| Behavior | Cause in Flog / the translator | Fixture |
| --- | --- | --- |
| Scores depend on the Ruby version running Flog. Under Ruby 3.3 `it` in a block is a scored method call; under 3.4 it is a parameter. | `Prism.parse` defaults to the running Ruby's syntax ("nearest"). FlogRs takes the Ruby version as input; the gem passes `RUBY_VERSION`. | `block_it` |
| A file with two or more top-level statements (one `require` is enough) scores everything at 1.1 instead of 1.0. | The program becomes `s(:block, ...)`, and `process_block` adds 0.1. | `multiple_top_level` |
| `A, B = 1, 2` makes Flog raise `NoMethodError` (undefined method `sexp_type` for nil). | `process_cdecl` reads the value's type, and a multiple-assignment target has no value. | `raise_constant_masgn` |
| `foo(&$x)`, `foo(&"str")`, `foo(&[1])` make Flog raise `RuntimeError` (`block_pass_even_ickier!`). | `process_block_pass` raises on argument types it does not list. | `raise_block_pass_gvar` |
| `a.b += 1` and `a[i] ||= 1` score no assignment and no call. | They become `op_asgn`/`op_asgn1` sexps, which Flog has no rule for. | `op_call`, `op_index` |
| `$a += 1` and `@@a += 1` score the `+` call but no assignment; `a += 1` scores both. | `gasgn`/`cvdecl` have no Flog rule; `lasgn`/`iasgn` do. | `op_gvar`, `op_cvar`, `op_lvar` |
| `x ||= y` scores no branch. | It becomes `op_asgn_or`, which Flog only walks. | `op_lvar_or_and` |
| `class << self` adds 5 points to the enclosing scope, which `methods` mode then drops at class level. | `add_to_score :sclass` runs after the singleton scope is left. | `sclass_self` |
| Named-block labels keep every `(...)` but the last: `describe(Foo)::it#works`. A string argument containing `::` drops the `#`: `Spec::describeFoo::Bar`. | `klass_name` strips only a trailing `(...)`; `method_name` adds `#` only when the name has no `::`. | `dsl_symbol` |
| `class ::A::B` is labelled `colon3::A::B`; `module m::M` is `call::::m::M`. | `in_klass` flattens the sexp and removes only `:const` and `:colon2`. | `class_paths`, `class_paths_unusual` |
| A constant assigned a block call (`X = Class.new do ... end`) opens a class scope `X`, so its points go to `X#none` and are dropped in `methods` mode. | `process_cdecl` wraps an `iter` value in `in_klass`. | `cdecl_iter` |
| `case`/`in` clauses score no branch, but `case` does, and pattern guards and alternatives do. | `in` has no Flog rule; guards become `if`, alternatives `or`. | `case_in_guard`, `case_in_alternation` |
| A lambda scores `block_call` but no `lambda` call. | The translator builds `s(:iter, s(:lambda), ...)`, and `:lambda` has no rule. | `lambda_simple` |
| Method locations always have a line range, even for one-line methods (`file:3-3`). | The translator sets `line_max` on every node. | `def_endless` |
| A comment before a `class`, `module` or `def` in a source with multibyte characters can make Flog raise `NoMethodError` (undefined method `match?' for nil), and the file then scores no points, not even for code before the comment. It happens when the comment ends at a byte offset past the source's length in characters. | The translator's `attach_comments` slices `source_string` with Prism's byte offsets as character indexes; past the end the slice is `nil`. Translation finishes before Flog scores anything. | `raise_comment_past_end`, `raise_comment_past_end_class`, `raise_comment_binary_valid_utf8`, `raise_comment_shift_jis` |
| An invalid byte sequence in a comment before a `class`, `module` or `def`, or between such comments, makes Flog raise `ArgumentError` (invalid byte sequence in UTF-8, or in the magic comment's encoding), with no points for the file. A file marked `# encoding: binary` that is not valid UTF-8 never raises. | `attach_comments` runs `match?(/\S/)` and `gsub` on those slices. Prism makes a binary source that is valid UTF-8 a UTF-8 string, and keeps any other binary source as bytes. | `raise_comment_invalid_utf8`, `raise_comment_gap_invalid_utf8`, `raise_comment_us_ascii`, `comment_binary_invalid_utf8` |
| A regexp named-block argument is labelled with `Regexp#inspect`: `get %r{c/d}` is `get#/c\/d/`, and when the source has a `/` or a non-printable ASCII character, non-ASCII characters are escaped too (`get(/é\//)` is `get#/\u00E9\//`). | The translator builds `Regexp.new(node.unescaped, node.options)`, and `in_method` takes the literal's `inspect`. | `dsl_regexp` |
