# frozen_string_literal: true

require_relative "flog_rs/version"

# Precompiled gems ship one library per Ruby minor version.
begin
  require_relative "flog_rs/#{RUBY_VERSION[/\d+\.\d+/]}/flog_rs"
rescue LoadError
  require_relative "flog_rs/flog_rs"
end

# Flog 4.10.0's scores, computed in Rust from Prism's syntax tree.
#
# The extension defines FlogRs::Flog, which has the public API of ::Flog that
# tools such as RubyCritic use, FlogRs::SyntaxError and FlogRs.flog_many
# (see ext/flog_rs/src/flog.rs).
