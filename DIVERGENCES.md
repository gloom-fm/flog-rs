# Deliberate differences from Flog 4.10.0

Scores, labels, totals and method locations have no known differences. The
items below are outside the parity contract; each needs the owner's sign-off
before release.

| Difference | Flog 4.10.0 | FlogRs | Status |
| --- | --- | --- | --- |
| `Flog#mass` | `{ file => node count of the ruby_parser tree }` | Always `{}`: FlogRs never builds that tree. RubyCritic does not read it. | Awaiting sign-off |
| Message of the `block_pass_even_ickier!` exception | Includes the full sexp, e.g. `{:block_pass_even_ickier!=>s(:gvar, :$x)}` | Same exception class; the message names only the sexp type: `{:block_pass_even_ickier!=>s(:gvar, ...)}` | Awaiting sign-off |
| `timeout` argument of `flog_ruby`/`flog_ruby!` | Parsing is wrapped in `Timeout.timeout(timeout)` | Accepted and ignored | Awaiting sign-off |
| `option` | `Flog#initialize` adds `option[:parser] ||= NotRubyParser` | `option` is the options given, without `:parser` | Awaiting sign-off |
| `multiplier=` | Changes the weight of every point scored afterwards | Accepted and ignored: flog-core applies Flog's own multipliers while scoring | Awaiting sign-off |
| `score_method` with Integer tally values above 2**53 | Ruby squares and sums the Integers exactly | Sums and squares as 64-bit floats. Flog's own tallies are always Floats. | Awaiting sign-off |
| `each_by_score` order of equal scores under Ruby 3.2 on a platform without glibc | The platform's `qsort_r` | A stable sort, which is glibc's order | Awaiting sign-off |
| Backtrace of `FlogRs::SyntaxError` (printed in the warnings when `quiet` is off) | Frames inside ruby_parser and Prism's translator | The caller's frames | Awaiting sign-off |
