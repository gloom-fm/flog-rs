# frozen_string_literal: true

require_relative "lib/flog_rs/version"

Gem::Specification.new do |spec|
  spec.name = "flog_rs"
  spec.version = FlogRs::VERSION
  spec.summary = "Flog #{FlogRs::FLOG_COMPAT} complexity scores, computed in Rust from Prism's syntax tree"
  spec.description = <<~TEXT
    FlogRs reproduces Flog #{FlogRs::FLOG_COMPAT}'s method labels, scores, totals and
    method locations exactly, without translating Prism's tree to ruby_parser's.
  TEXT
  spec.authors = ["Eric Burns"]
  spec.homepage = "https://gloom.fm"
  spec.license = "MIT"
  spec.required_ruby_version = ">= 3.3"

  spec.files = Dir[
    "lib/**/*.rb",
    "ext/flog_rs/**/*.{rb,rs,toml}",
    "crates/flog-core/**/*.{rs,toml}",
    "crates/flog-cli/**/*.{rs,toml}",
    "Cargo.toml", "Cargo.lock",
    "README.md", "DIVERGENCES.md", "LICENSE", "THIRD_PARTY_NOTICES.md"
  ]
  spec.require_paths = ["lib"]
  spec.extensions = ["ext/flog_rs/extconf.rb"]

  spec.metadata["source_code_uri"] = "https://github.com/gloom-fm/flog-rs"
  spec.metadata["bug_tracker_uri"] = "https://github.com/gloom-fm/flog-rs/issues"
  spec.metadata["rubygems_mfa_required"] = "true"

  spec.add_dependency "rb_sys", "~> 0.9.130"
end
