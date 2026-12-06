# flog-rs

> [!WARNING]
> This is a vibe coded, pseudo port of the [Flog](https://github.com/seattlerb/flog) Ruby gem. Use at your own risk. When things go right, credit goes to the authors this code is based on. When things go wrong, blame goes to you for installing it.

## Credit

The code in `flog-rs` was generated from Ryan Davis's work on [Flog](https://github.com/seattlerb/flog). All credit for the design of the rules this is based on goes to him.

See `THIRD_PARTY_NOTICES.md`, for all notices.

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

The Ruby gem builds the extension with Cargo, so you will need Rust 1.85 or later.

As a Ruby gem:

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

If `bindgen` reports `'stdarg.h' file not found`, `libclang` cannot find its own headers. You'll need to point it at them, for example (use the path of your installed clang):

```bash
export BINDGEN_EXTRA_CLANG_ARGS="-I/usr/lib/clang/22/include"
```

Ruby 3.2's headers also need `-include stdbool.h` there with clang 22.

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

## CLI

```sh
flog-rs [--all] [--methods] [--continue] [--threshold=N] [--ruby-version=V] PATHS...
flog-rs --per-file [--methods=both|true|false] [--ruby-version=V] PATHS...
```

## Parity harness

```sh
cd parity && bundle install
./run.sh                       # rule fixtures (default)
./run.sh path/to/code ...      # any files or directories
```

`run.sh` scores the files with both the original Flog gem (`oracle.rb`) and `flog-rs --per-file`, then `compare.rb` diffs the results.

On parity:
- `parity/RULES.md` lists every rule and fixture
- `parity/QUIRKS.md` lists behavior from Flog we're intentionally matching
- `DIVERGENCES.md` lists intentional differences
## License

MIT (see `LICENSE`). `flog-rs` ports code from Flog and other projects. Their notices are in `THIRD_PARTY_NOTICES.md`.
