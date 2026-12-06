# frozen_string_literal: true

# Writes parity/fixtures/*.rb: one small file per scoring rule and variant.
# Each snippet is placed inside a method and at the top level, so runs with
# `methods` on and off both exercise it.
#
#   ruby generate_fixtures.rb

FIXTURES = {
  # ---- calls ----
  "call_plain" => "foo",
  "call_receiver" => "a.b.c(1, 2)",
  "call_safe" => "a&.b(c)",
  "call_weights" => "send(:x); eval('1'); define_method(:a) {}; inject(1); include M; extend N; instance_eval {}",
  "call_weights_magic" => "x.alias_method :a, :b; x.private_class_method :y; x.remove_method :z; method_defined?(:q)",
  "call_index" => "a[1]; a[b][c]",
  "call_operators" => "a + b * c - d / 2; -x; !y; a <=> b",
  "call_not_match" => "a !~ b; a !~ /x/",
  "call_match_forms" => "'s' =~ x; /r/ =~ y; z =~ /r/; z =~ w; /a\#{1}b/ =~ q",
  "call_names_like_categories" => "branch; assignment(1); block_call",
  "call_splat_args" => "foo(*a, **b, &c)",
  "call_keyword_args" => "foo(a: 1, b: bar, 'c' => 2)",
  "call_shorthand_hash" => "x = 1; foo(x:, y:)",
  "call_parenthesized_receiver" => "(a + b).c",
  "call_constant_receiver" => "Foo::Bar.baz(1); Foo::bar; ::Foo.new",
  "call_paren_call" => "a.(1); a::b",
  "call_attr_write" => "a.b = 1; self.c = d; a[1] = 2; a[1, 2] = 3",
  "call_attr_write_svalue" => "a.b = 1, 2; a.c = *d",
  "call_safe_attr_write" => "a&.b = 1",
  "call_heredoc_arg" => "foo(<<~EOS)\n  text \#{bar}\nEOS",
  # ---- blocks ----
  "block_one_statement" => "a.each { |x| foo(x) }",
  "block_two_statements" => "a.each do |x|\n  foo(x)\n  bar(x)\nend",
  "block_no_params" => "loop { foo }",
  "block_empty_pipes" => "a.each { || foo }",
  "block_numbered" => "a.map { _1 + _2 }",
  "block_it" => "a.map { it * 2 }",
  "block_default_param" => "a.each { |x = 1, y: 2| x }",
  "block_destructuring" => "a.each { |(b, c), d| b }",
  "block_destructuring_splat" => "a.each { |(b, *c), (d, *)| b }",
  "block_shadow" => "a.each { |x; y| y = x }",
  "block_nested" => "a.each { |x| x.each { |y| y.map { |z| z } } }",
  "block_safe_call" => "a&.each { |x| x }",
  "block_empty_body" => "a.each { }",
  "block_rescue_body" => "a.each do |x|\n  foo\nrescue\n  bar\nend",
  "block_on_super" => "super(1) { |x| x }",
  "block_on_zsuper" => "super { |x| x }",
  "lambda_simple" => "x = -> { 1 }",
  "lambda_params" => "x = ->(a, b = 2) { a + b }",
  "lambda_two_statements" => "x = lambda do\n  foo\n  bar\nend",
  "lambda_stabby_do" => "x = -> do foo; bar; end",
  "proc_call" => "x = proc { |a| a }",
  # ---- named blocks (DSL) ----
  "dsl_symbol" => :top_level_dsl,
  # ---- block_pass ----
  "block_pass_lvar" => "x = 1; foo(&x)",
  "block_pass_ivar_cvar_self" => "foo(&@a); foo(&self); foo(&nil)",
  "block_pass_const" => "foo(&Foo); foo(&Foo::Bar)",
  "block_pass_symbol" => "foo(&:bar)",
  "block_pass_call" => "foo(&method(:bar)); foo(&a.b)",
  "block_pass_lasgn" => "foo(&(x = bar))",
  "block_pass_iter" => "foo(&proc { 1 })",
  "block_pass_lambda" => "foo(&-> { 1 })",
  "block_pass_dsym_dstr" => "foo(&:\"a\#{b}\"); foo(&\"a\#{b}\")",
  "block_pass_hash" => "foo(&{ a: 1 })",
  "block_pass_branching" => "foo(&(a ? b : c)); foo(&(a || b)); foo(&(a && b))",
  "block_pass_safe_call" => "foo(&a&.b)",
  "block_pass_anonymous" => "def f(&) = g(&)",
  "block_pass_it" => "a.each { foo(&it) }",
  # ---- assignments ----
  "lasgn" => "a = 1; b = a",
  "iasgn" => "@a = 1; @b = foo",
  "gasgn" => "$a = 1; $b = foo",
  "cvasgn" => "@@a = 1; @@b = foo",
  "cvasgn_in_method" => :cvar_in_method,
  "cdecl_literal" => :cdecl_literal,
  "cdecl_iter" => :cdecl_iter,
  "cdecl_lambda" => :cdecl_lambda,
  "cdecl_path_iter" => :cdecl_path_iter,
  "cdecl_ops" => :cdecl_ops,
  "masgn_simple" => "a, b = 1, 2",
  "masgn_splat" => "a, *b = c; *d, e = f",
  "masgn_nested" => "a, (b, c) = d",
  "masgn_targets" => "@a, $b, @@c, d.e, f[1] = g",
  "masgn_lone_splat" => "a, b = *c",
  "masgn_to_ary" => "a, b = c",
  "masgn_implicit_rest" => "a, = b",
  "op_lvar" => "a = 0; a += 1; a -= b; a *= 2",
  "op_lvar_or_and" => "a ||= 1; b &&= c",
  "op_ivar" => "@a += 1; @b ||= 2; @c &&= d",
  "op_gvar" => "$a += 1; $b ||= 2; $c &&= d",
  "op_cvar" => "@@a += 1; @@b ||= 2; @@c &&= d",
  "op_call" => "a.b += 1; a.c ||= 2; a.d &&= e",
  "op_call_safe" => "a&.b += 1; a&.c ||= 2",
  "op_call_op_asgn" => "a.b += c 1; a::b += 1",
  "op_index" => "a[1] += 2; a[b] ||= c; a[] &&= d; a[1, 2] += 3",
  "op_index_block" => "a[&b] ||= c",
  "assign_svalue" => "a = 1, 2; b = *c",
  # ---- branches ----
  "if_simple" => "if a then b else c end",
  "if_modifier" => "b if a; c unless d",
  "if_ternary" => "a ? b : c",
  "if_two_statements" => "if a\n  b\n  c\nelse\n  d\n  e\nend",
  "elsif_1" => "if a then b elsif c then d end",
  "elsif_2" => "if a then b elsif c then d elsif e then f end",
  "elsif_3" => "if a then b elsif c then d elsif e then f elsif g then h else i end",
  "unless_else" => "unless a then b else c end",
  "case_when" => "case a\nwhen 1 then b\nwhen 2, 3 then c\nelse d\nend",
  "case_when_two_statements" => "case a\nwhen 1\n  b\n  c\nelse\n  d\n  e\nend",
  "case_no_subject" => "case\nwhen a then b\nend",
  "case_when_splat" => "case a\nwhen *b then c\nend",
  "case_in" => "case a\nin Integer then b\nin [1, 2] then c\nin {x: 1} then d\nelse e\nend",
  "case_in_binding" => "case a\nin [x, y] then x\nin {name:} then name\nin Foo => z then z\nend",
  "case_in_alternation" => "case a\nin 1 | 2 | 3 then b\nend",
  "case_in_range" => "case a\nin 1..5 then b\nin ..3 then c\nend",
  "case_in_guard" => "case a\nin x if x > 1 then b\nin y unless y then c\nend",
  "case_in_find" => "case a\nin [*, 1, *post] then b\nend",
  "case_in_pin" => "x = 1\ncase a\nin ^x then b\nin ^(x + 1) then c\nend",
  "case_in_const_path" => "case a\nin Foo::Bar then b\nin Foo::Bar[1] then c\nin Foo::Bar(x:) then x\nend",
  "match_predicate" => "a in Integer; b => [c, d]",
  "and_or" => "a && b; c || d; e and f; g or h",
  "and_chain_3" => "a && b && c",
  "and_chain_4" => "a && b && c && d",
  "or_chain_mixed" => "a || b && c || d",
  "and_parenthesized" => "(a && b) && c; a && (b && c); (a && b) && (c && d)",
  "and_begin" => "begin; a && b; end && c",
  "not_keyword" => "not a",
  "while_until" => "while a do b end; until c do d end",
  "while_modifier" => "b while a; c until d",
  "while_begin_modifier" => "begin\n  a\n  b\nend while c",
  "while_two_statements" => "while a\n  b\n  c\nend",
  "for_loop" => "for x in a do foo(x) end",
  "for_two_statements" => "for x, y in a\n  foo(x)\n  bar(y)\nend",
  "flip_flop" => "if (a == 1)..(a == 2) then b end; if 1..2 then c end",
  # ---- rescue ----
  "rescue_simple" => "begin\n  a\nrescue\n  b\nend",
  "rescue_class_ref" => "begin\n  a\nrescue Foo, Bar => e\n  b\nend",
  "rescue_two_statements" => "begin\n  a\n  b\nrescue\n  c\n  d\nend",
  "rescue_multiple" => "begin\n  a\nrescue Foo\n  b\nrescue Bar => e\n  c\nelse\n  d\nensure\n  e\nend",
  "rescue_splat" => "begin\n  a\nrescue *ERRORS => e\n  b\nend",
  "rescue_ref_targets" => "begin; a; rescue => @e; end; begin; b; rescue => self.c; end; begin; d; rescue => E; end",
  "rescue_modifier" => "a rescue b",
  "rescue_retry" => "begin\n  a\nrescue\n  retry\nend",
  "ensure_only" => "begin\n  a\nensure\n  b\nend",
  "ensure_empty_body" => "begin\nensure\n  b\nend",
  "rescue_empty_body" => "begin\nrescue\n  b\nend",
  "begin_plain" => "begin\n  a\n  b\nend",
  "begin_single" => "begin\n  a\nend",
  "def_rescue" => :def_rescue,
  # ---- definitions ----
  "def_params" => :def_params,
  "def_endless" => :def_endless,
  "def_self" => :def_self,
  "def_on_object" => :def_on_object,
  "def_operator" => :def_operator,
  "def_nested" => :def_nested,
  "class_superclass" => :class_superclass,
  "class_paths" => :class_paths,
  "class_reopened" => :class_reopened,
  "class_paths_unusual" => :class_paths_unusual,
  "module_nested" => :module_nested,
  "sclass_self" => :sclass_self,
  "sclass_two_statements" => :sclass_two_statements,
  "sclass_nested_class" => :sclass_nested_class,
  "sclass_on_object" => :sclass_on_object,
  # ---- other constructs ----
  "super_args" => "super(1, a); super(); super(&b)",
  "zsuper" => "super",
  "yield_args" => "yield; yield 1, a",
  "alias_method_kw" => "alias a b; alias :c :d",
  "alias_global" => "alias $a $b",
  "undef_names" => "undef a; undef b, c",
  "defined_kw" => "defined?(a.b)",
  "return_next_break" => "return 1; next a, b; break *c; return *d",
  "magic_numbers" => "foo(2, 2.5, 3r, 4i, 1e3, 0x10)",
  "magic_zero_minus_one" => "foo(0, -1, 0.0, -1.0, 0r, -1r, 0i, -2)",
  "magic_bignum" => "foo(123456789012345678901234567890, -1)",
  "magic_source_line" => "foo(__LINE__)",
  "magic_in_array_hash" => "x = [1, 2]; y = { a: 3 }",
  "ranges" => "a = 1..10; b = 1...x; c = (1..); d = (..5); e = (nil..3); f = (a..b)",
  "range_empty_paren" => "a = ()..1",
  "strings" => "a = 'x'; b = \"y\#{z}\"; c = :\"s\#{t}\"; d = `ls`; e = /r\#{s}/",
  "string_interp_code" => "a = \"\#{foo(1)} and \#{b; c}\"",
  "string_interp_nested" => "a = \"x\#{\"y\#{z(1)}\"}\"",
  "string_adjacent" => "a = 'x' \"y\#{z}\"",
  "regexp_match_last_line" => "if /x/ then a end; if /x\#{y}/ then b end",
  "match_write" => "if /(?<n>x)/ =~ s then n end",
  "xstring_interp" => "a = `ls \#{dir}`",
  "symbols" => "a = :b; c = %i[d e]; f = %w[g h]",
  "hash_splat" => "a = { **b, c: 1 }",
  "array_splat" => "a = [*b, 1]",
  "nth_backref" => "a = $1; b = $&",
  "self_nil_true" => "a = self; b = nil; c = true; d = false",
  "source_file_encoding" => "a = __FILE__; b = __ENCODING__",
  "pre_post_execution" => :pre_post_execution,
  "parentheses_multi" => "a = (b; c)",
  "parentheses_empty" => "a = ()",
  "forwarding" => :forwarding,
  "multiple_top_level" => :multiple_top_level,
  "single_top_level" => :single_top_level,
  "empty_file" => :empty_file,
  "comment_only" => :comment_only,
  "syntax_error" => :syntax_error,
  "syntax_error_erb" => :syntax_error_erb,
  "raise_constant_masgn" => :raise_constant_masgn,
  "raise_block_pass_gvar" => :raise_block_pass_gvar,
  # ---- comments before class/module/def in non-ASCII sources ----
  "comment_multibyte" => :comment_multibyte,
  "comment_multibyte_code_between" => :comment_multibyte_code_between,
  "raise_comment_past_end" => :raise_comment_past_end,
  "raise_comment_past_end_class" => :raise_comment_past_end_class,
  "raise_comment_invalid_utf8" => :raise_comment_invalid_utf8,
  "raise_comment_gap_invalid_utf8" => :raise_comment_gap_invalid_utf8,
  "raise_comment_us_ascii" => :raise_comment_us_ascii,
  "comment_binary_invalid_utf8" => :comment_binary_invalid_utf8,
  "raise_comment_binary_valid_utf8" => :raise_comment_binary_valid_utf8,
  "comment_latin1" => :comment_latin1,
  "raise_comment_shift_jis" => :raise_comment_shift_jis,
  "dsl_regexp" => :dsl_regexp,
}.freeze

SPECIAL = {
  top_level_dsl: <<~RUBY,
    task :build do
      sh "make"
    end

    namespace :db do
      task migrate: :env do
        run 1
      end
    end

    describe "Foo" do
      it "works" do
        expect(1).to eq 2
      end

      context "nested" do
        before { setup }
      end
    end

    class Spec
      describe Foo do
        let(:x) { 1 }
      end

      describe "Foo::Bar" do
        thing 3
      end

      task 5 do
        work
      end
    end

    module M
      foo "a" do
        bar
      end
    end
  RUBY
  cvar_in_method: "def m\n  @@a = 1\n  @@b += 2\nend\n",
  cdecl_literal: "X = 5\nY = [1, 2]\nZ = 1, 2\nW = -3\nV = 2.5\nmodule M\n  A = 7\nend\n",
  cdecl_iter: "X = Class.new do\n  def y\n    1\n  end\n  foo 2\nend\nStruct.new(:a)\nY = Struct.new(:a) do\n  def b = 3\nend\n",
  cdecl_lambda: "X = -> { 1 }\nY = lambda { |a| a }\n",
  cdecl_path_iter: "Foo::X = Class.new do\n  def y = 1\nend\n::Z = Data.define(:a) do\n  def b = 2\nend\n",
  cdecl_ops: "X ||= 5\nY &&= 6\nZ += 7\nFoo::A ||= 8\nFoo::B += 9\nFoo::C &&= 1\nX ||= Class.new { def q = 2 }\n",
  def_rescue: "def m\n  a\nrescue Foo => e\n  b\n  c\nelse\n  d\nensure\n  e\nend\n\ndef n\n  a\n  b\nensure\n  c\nend\n",
  def_params: "def m(a, b = 1, *c, d, e:, f: 2, **g, &h)\n  a\nend\n\ndef n((a, b), c = foo(3))\nend\n\ndef o(*, **, &)\nend\n\ndef p(...)\n  q(...)\nend\n\ndef r(**nil); end\n",
  def_endless: "def m = 1\ndef n(a) = a + 2\ndef o = (a; b)\n",
  def_self: "class Foo\n  def self.bar\n    1\n  end\n  def self.baz = 2\nend\n",
  def_on_object: "def foo.bar\n  1\nend\ndef (baz).qux\n  2\nend\n",
  def_operator: "class Foo\n  def ==(o) = o\n  def [](i) = i\n  def []=(i, v) = v\n  def +@ = 1\n  def a=(v)\n    @a = v\n  end\n  def b? = 2\n  def c! = 3\nend\n",
  def_nested: "def a\n  def b\n    1\n  end\n  2\nend\n",
  class_superclass: "class Foo < Bar\nend\nclass Baz < Struct.new(:a, :b)\n  def c = 1\nend\nclass Q < (x ? Y : Z)\nend\n",
  class_paths: "class A::B\n  def c = 1\nend\nclass ::D\n  def e = 2\nend\nclass ::F::G\n  def h = 3\nend\nclass A::B::C\n  def i = 4\nend\nmodule J::K\n  def l = 5\nend\nclass self::M\n  def n = 6\nend\n",
  class_paths_unusual: "module m::M\n  def a = 1\nend\nmodule A[]::B\n  def b = 2\nend\nmodule A[1]::B\n  def c = 3\nend\nclass x.y::Z\n  def d = 4\nend\nclass a::B::C\n  def e = 5\nend\nclass foo(:s, 'str')::D\n  def f = 6\nend\nclass nil::E\n  def g = 7\nend\n",
  class_reopened: "class Foo\n  def a\n    1\n  end\nend\n\nclass Foo\n  def a\n    2\n  end\nend\n",
  module_nested: "module A\n  module B\n    class C\n      def d\n        e\n      end\n    end\n  end\n  def self.f = 1\nend\n",
  sclass_self: "class Foo\n  class << self\n    def bar\n      1\n    end\n  end\nend\n",
  sclass_two_statements: "class Foo\n  class << self\n    def bar = 1\n    def baz\n      2\n    end\n  end\n  def qux = 3\nend\n",
  sclass_nested_class: "class Foo\n  class << self\n    class Inner\n      def x = 1\n    end\n  end\nend\n",
  sclass_on_object: "class << foo\n  def bar = 1\nend\nclass << self\n  attr_reader :x\nend\n",
  pre_post_execution: "BEGIN { a }\nEND { b; c }\nfoo\n",
  forwarding: "def m(...)\n  n(...)\n  o(1, ...)\nend\ndef p(*, **)\n  q(*, **)\nend\n",
  multiple_top_level: "require 'x'\nfoo 1\nclass A\n  def b\n    c 2\n  end\nend\n",
  single_top_level: "class A\n  def b\n    c 2\n  end\nend\n",
  empty_file: "",
  comment_only: "# just a comment\n",
  syntax_error: "def m\n  foo(\nend\n",
  syntax_error_erb: "<% foo %>\ndef m\n  bar(\n",
  raise_constant_masgn: "def m\n  a 1\nend\nA, B = 1, 2\ndef n\n  b\nend\n",
  raise_block_pass_gvar: "def m\n  foo(&$x)\nend\n",
  comment_multibyte: "# caf\u00e9\ndef m\n  a\nend\n",
  comment_multibyte_code_between: "# c\nx = '\u00e9'\ndef m\n  a\nend\n",
  raise_comment_past_end: "def a\n  b\nend\nx = '#{"\u00e9" * 30}'\n# c\ndef m = 1\n",
  raise_comment_past_end_class: "x = '#{"\u00e9" * 30}'\n# c\nclass A\n  def m = 1\nend\n",
  raise_comment_invalid_utf8: "# \xff\ndef m\n  a\nend\n".b,
  raise_comment_gap_invalid_utf8: "x = 1 # \xff\n# c\ndef m = 1\n".b,
  raise_comment_us_ascii: "# coding: us-ascii\n# caf\u00e9\ndef m = 1\n".b,
  comment_binary_invalid_utf8: "# encoding: binary\nx = '#{"\xff" * 30}'\n# c\ndef m = 1\n".b,
  raise_comment_binary_valid_utf8: "# encoding: binary\nx = '#{"\u00e9" * 30}'\n# c\ndef m = 1\n".b,
  comment_latin1: "# coding: iso-8859-1\nx = '#{"\xe9" * 30}'\n# c\ndef m = 1\n".b,
  raise_comment_shift_jis: "# coding: shift_jis\nx = '#{"\x82\xa0" * 30}'\n# c\ndef m = 1\n".b,
  dsl_regexp: "get /a\\/b/ do\n  x\nend\nget %r{c/d} do\n  y\nend\nget(/\u00e9\\//) do\n  z\nend\nclass A\n  get %r{e/f}i do\n    w\n  end\nend\n",
}.freeze

dir = File.join(__dir__, "fixtures")
Dir.glob(File.join(dir, "*.rb")).each { |f| File.delete(f) }

FIXTURES.each do |name, snippet|
  source =
    if snippet.is_a?(Symbol)
      SPECIAL.fetch(snippet)
    else
      body = snippet.gsub(/^/, "  ")
      "def fixture\n#{body}\nend\n\n#{snippet}\n"
    end
  File.binwrite(File.join(dir, "#{name}.rb"), source)
end

puts "#{FIXTURES.size} fixtures written to #{dir}"
