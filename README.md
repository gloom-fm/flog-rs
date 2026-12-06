# flog_rs

Flog 4.10.0's complexity scores, computed in Rust directly from Prism's syntax
tree. For any Ruby file, `flog_rs` returns the same method labels, per-method
tallies and scores (identical 64-bit floats), totals and method locations as
Flog 4.10.0 running under the same Ruby version.

## Credit

The code in `flog_rs` was generated from the work of Ryan Davis:
[Flog](https://github.com/seattlerb/flog) 4.10.0, the Ruby gem whose
scoring rules, method labels and totals it reproduces. All credit for the
design of those rules goes to him.

`flog_rs` ports code from these projects, whose copyright holders keep
their rights under each project's license:

| Project | Copyright | License |
| --- | --- | --- |
| [Flog](https://github.com/seattlerb/flog) | Ryan Davis, seattle.rb | MIT |
| [Prism](https://github.com/ruby/prism) (`Prism::Translation::RubyParser`) | Ruby developers | MIT |
| [Ruby](https://github.com/ruby/ruby) (`sort_by`'s introsort) | Yukihiro Matsumoto | BSD-2-Clause |

The full notices are in `THIRD_PARTY_NOTICES.md`.

## Layout

```
crates/flog-core/   engine: Prism tree -> tallies -> scores (no ruby_parser tree)
crates/flog-cli/    flog-rs binary: JSON output, files scored in parallel
ext/flog_rs/        Ruby binding (Magnus, rb_sys): FlogRs::Flog, the ::Flog API RubyCritic uses
lib/flog_rs.rb      loads the extension
parity/             oracle runner, comparer, rule fixtures, rule notes
test/               Ruby tests: FlogRs::Flog against ::Flog on every fixture
```

## Installing

As a Ruby gem (builds the extension with Cargo, so it needs Rust 1.85 or
later):

```sh
gem install flog_rs
```

As a Rust library or the `flog-rs` binary:

```sh
cargo add flog-core
cargo install flog-cli
```

## Building

Rust 1.85 or later (magnus 0.9 requires it) and Ruby 3.1 or later.

```sh
bundle install
bundle exec rake compile     # builds lib/flog_rs/flog_rs.so
bundle exec rake test        # compares with the real flog gem
cargo test && cargo clippy --all-targets
cargo build --release -p flog-cli
```

If bindgen reports `'stdarg.h' file not found`, libclang cannot find its own
headers; point it at them, for example
`BINDGEN_EXTRA_CLANG_ARGS="-I/usr/lib/clang/22/include"`. Ruby 3.2's headers
also need `-include stdbool.h` there with clang 22.

## Ruby API

```ruby
require "flog_rs"

flog = FlogRs::Flog.new(all: true, continue: true, methods: true)
flog.flog(*paths)          # score files and calculate totals
flog.reset                 # clear all results
flog.total_score           # Float (Integer 0 when nothing scored, as in Flog)
flog.totals                # { "Foo#bar" => 12.3, ... }
flog.average
flog.calls                 # { "Foo#bar" => { branch: 1.1, ... } }
flog.each_by_score(max = nil) { |label, score, tally| ... }
flog.method_locations      # { "Foo#bar" => "app/foo.rb:10-24" }

FlogRs.flog_many(paths, options)  # { path => FlogRs::Flog }, scored in parallel
FlogRs::FLOG_COMPAT               # "4.10.0"
```

flog-core scores each file and returns every individual addition. The
extension (`ext/flog_rs/src/flog.rs`) replays them onto running sums and
computes totals with the same floating-point operations in the same order,
so merged files and scores match Flog bit for bit. The results live in the
instance variables Flog uses, as Hashes with Flog's defaults, so Integer 0
results and `calls` creating a tally for a new label also match.

`each_by_score` orders equal scores as Ruby's `sort_by` does, which depends
on the Ruby version (`crates/flog-core/src/ruby_sort.rs`): Ruby 3.3 and
later use their own introsort for Float keys; Ruby 3.2 uses glibc's
`qsort_r`.

## CLI

```sh
flog-rs [--all] [--methods] [--continue] [--threshold=N] [--ruby-version=V] PATHS...
flog-rs --per-file [--methods=both|true|false] [--ruby-version=V] PATHS...
```

`--ruby-version` matters: `Prism.parse` uses the running Ruby's syntax, so
Flog's numbers differ between Ruby versions (under 3.3, `it` in a block is a
scored method call). The gem passes `RUBY_VERSION` automatically.

## Parity harness

```sh
cd parity && bundle install
./run.sh                       # rule fixtures (default)
./run.sh path/to/code ...      # any files or directories
```

`run.sh` scores the files with real Flog (`oracle.rb`, pinned to flog 4.10.0
and prism 2.1.0) and with `flog-rs --per-file`, then `compare.rb` diffs every
label, tally (as float text, so exact bits), score, location and total, with
`methods` on and off. Differences are grouped by the first tally name that
differs.

`ruby generate_fixtures.rb` rewrites `parity/fixtures/`. `RULES.md` lists every
rule and its fixtures; `QUIRKS.md` lists Flog behavior matched on purpose;
`../DIVERGENCES.md` lists the deliberate differences outside the contract.

## License

MIT (see `LICENSE`). `flog_rs` ports code from Flog and other projects;
their notices are in `THIRD_PARTY_NOTICES.md`.
