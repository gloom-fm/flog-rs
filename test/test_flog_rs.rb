# frozen_string_literal: true

require "minitest/autorun"
require "flog_rs"
require "tmpdir"
require "stringio"

$VERBOSE = nil
require "flog"

# Compares FlogRs::Flog with the reference Flog on the rule fixtures.
class TestFlogRs < Minitest::Test
  FIXTURES = Dir[File.expand_path("../parity/fixtures/*.rb", __dir__)].sort

  # Fixtures where Flog itself raises are named raise_*.
  RAISING = FIXTURES.map { |path| File.basename(path) }.grep(/\Araise_/).freeze

  def flog_with(klass, options, *paths)
    flog = klass.new(options)
    flog.flog(*paths)
    flog
  end

  def assert_same_results(expected, actual)
    assert_equal expected.calls, actual.calls
    assert_equal expected.totals, actual.totals
    assert_equal expected.total_score, actual.total_score
    assert_equal expected.total_score.class, actual.total_score.class
    assert_equal expected.method_locations, actual.method_locations
    assert_equal expected.average, actual.average
    assert_equal expected.average.class, actual.average.class
  end

  FIXTURES.each do |path|
    name = File.basename(path, ".rb")

    define_method("test_#{name}_matches_flog") do
      [true, false].each do |methods|
        options = { all: true, continue: true, methods: methods, quiet: true }
        if RAISING.include?(File.basename(path))
          expected_error = assert_raises(StandardError) { flog_with(::Flog, options, path) }
          actual_error = assert_raises(StandardError) { flog_with(FlogRs::Flog, options, path) }
          assert_equal expected_error.class, actual_error.class
        else
          assert_same_results flog_with(::Flog, options, path), flog_with(FlogRs::Flog, options, path)
        end
      end
    end
  end

  def test_rubycritic_usage_matches_flog
    options = { all: true, continue: true, methods: true }
    expected = ::Flog.new(options)
    actual = FlogRs::Flog.new(options)
    (FIXTURES.reject { |path| RAISING.include?(File.basename(path)) }).each do |path|
      [expected, actual].each do |flog|
        flog.reset
        flog.flog(path)
      end
      assert_equal expected.total_score.round(2), actual.total_score.round(2)
      assert_equal expected.enum_for(:each_by_score).to_a, actual.enum_for(:each_by_score).to_a
      assert_equal expected.method_locations, actual.method_locations
    end
  end

  def test_merging_files_matches_flog
    paths = FIXTURES.reject { |path| RAISING.include?(File.basename(path)) }
    options = { all: true, continue: true, quiet: true }
    assert_same_results flog_with(::Flog, options, *paths), flog_with(FlogRs::Flog, options, *paths)
  end

  def test_threshold_and_calculate_match_flog
    paths = FIXTURES.first(20)
    expected = flog_with(::Flog, { continue: true, quiet: true }, *paths)
    actual = flog_with(FlogRs::Flog, { continue: true, quiet: true }, *paths)
    assert_equal expected.threshold, actual.threshold
    expected.calculate
    actual.calculate
    assert_equal expected.scores, actual.scores
    assert_equal expected.max_method, actual.max_method
  end

  def test_syntax_error_without_continue_raises
    path = FIXTURES.find { |p| p.end_with?("/syntax_error.rb") }
    assert_raises(FlogRs::SyntaxError) { flog_with(FlogRs::Flog, { quiet: true }, path) }
  end

  def test_flog_many_matches_individual_runs
    paths = FIXTURES.reject { |path| RAISING.include?(File.basename(path)) }
    options = { all: true, continue: true, methods: true, quiet: true }
    many = FlogRs.flog_many(paths, options)
    assert_equal paths, many.keys
    paths.each do |path|
      assert_same_results flog_with(::Flog, options, path), many[path]
    end
  end

  # Many methods with equal scores: each_by_score must leave ties in the
  # order Ruby's sort_by does, which differs between Ruby 3.2 and 3.3+.
  def test_each_by_score_orders_ties_as_flog
    Dir.mktmpdir do |dir|
      path = File.join(dir, "ties.rb")
      bodies = ["a = 1", "x.y", "if a then b end", "a = 1\n  x.y"]
      File.write(path, "class Ties\n" + (1..120).map { |i| "  def m#{i}\n  #{bodies[i % 4]}\n  end\n" }.join + "end\n")
      options = { all: true, continue: true, methods: true }
      expected = flog_with(::Flog, options, path)
      actual = flog_with(FlogRs::Flog, options, path)
      assert_equal expected.enum_for(:each_by_score).to_a, actual.enum_for(:each_by_score).to_a
      assert_equal expected.each_by_score { nil }, actual.each_by_score { nil }
      assert_equal expected.each_by_score(10) { nil }, actual.each_by_score(10) { nil }
      expected.calculate
      actual.calculate
      assert_equal expected.method_scores, actual.method_scores
      assert_equal expected.scores, actual.scores
      assert_equal expected.max_score, actual.max_score
    end
  end

  def test_each_by_score_without_block_raises_as_flog
    [::Flog, FlogRs::Flog].each do |klass|
      flog = klass.new(all: true)
      flog.flog_ruby("def a; b; end\n", "a.rb")
      flog.calculate_total_scores
      error = assert_raises(LocalJumpError) { flog.each_by_score }
      assert_equal "no block given (yield)", error.message
    end
  end

  def test_flog_twice_without_reset_keeps_stale_totals_as_flog
    paths = FIXTURES.reject { |path| RAISING.include?(File.basename(path)) }.first(6)
    flogs = [::Flog, FlogRs::Flog].map do |klass|
      flog = klass.new(all: true, continue: true, quiet: true)
      flog.flog(*paths.first(3))
      flog.flog(*paths.drop(3))
      flog
    end
    assert_same_results(*flogs)
    assert_equal flogs[0].enum_for(:each_by_score).to_a, flogs[1].enum_for(:each_by_score).to_a
  end

  def test_empty_results_match_flog
    [::Flog, FlogRs::Flog].map { |klass| klass.new(all: true) }.then do |expected, actual|
      assert_equal expected.average, actual.average
      assert_equal expected.average.class, actual.average.class
      assert_nil actual.total_score
      expected.calculate_total_scores
      actual.calculate_total_scores
      assert_same_results expected, actual
      assert_equal expected.max_method, actual.max_method
      assert_equal expected.threshold, actual.threshold
    end
    [::Flog, FlogRs::Flog].map { |klass| klass.new }.then do |expected, actual|
      [expected, actual].each(&:calculate_total_scores)
      assert_equal expected.threshold, actual.threshold
      assert_equal expected.threshold.class, actual.threshold.class
    end
  end

  def test_flog_ruby_and_score_method_match_flog
    source = "class A\n  def b(x)\n    x ? y = 1 : z.each { |q| q }\n  end\nend\n"
    flogs = [::Flog, FlogRs::Flog].map do |klass|
      flog = klass.new(continue: true)
      flog.flog_ruby(source, "a.rb")
      flog.flog_ruby!(source, "b.rb")
      flog.calculate_total_scores
      flog
    end
    assert_same_results(*flogs)
    tally = { assignment: 1.5, branch: 2.0, block_call: 0.5, lit_fixnum: 0.25 }
    assert_equal flogs[0].score_method(tally), flogs[1].score_method(tally)
    assert_equal flogs[0].option, flogs[1].option.merge(parser: flogs[0].option[:parser])
  end

  def test_erb_like_syntax_error_is_skipped_quietly
    flog = FlogRs::Flog.new(quiet: true)
    flog.flog_ruby("<%= foo %>\ndef (", "a.erb")
    flog.calculate_total_scores
    assert_equal 0, flog.total_score
  end

  def test_syntax_error_warnings_match_flog
    path = FIXTURES.find { |p| p.end_with?("/syntax_error.rb") }
    expected, actual = [::Flog, FlogRs::Flog].map do |klass|
      capture_io { flog_with(klass, { continue: true }, path) }.last.lines.first
    end
    assert_equal expected, actual
  end

  def test_subclass_initialize_and_stdin
    subclass = Class.new(FlogRs::Flog) do
      def initialize
        super(all: true, continue: true, methods: true)
      end
    end
    flog = subclass.new
    $stdin = StringIO.new("def a; b; end\n")
    flog.flog("-")
    assert_equal ["main#a"], flog.totals.keys
    assert_equal({ all: true, continue: true, methods: true }, flog.option)
  ensure
    $stdin = STDIN
  end

  def test_compat_constant
    assert_equal "4.10.0", FlogRs::FLOG_COMPAT
    assert_equal FlogRs::FLOG_COMPAT, FlogRs::Native::FLOG_COMPAT
  end
end
