# frozen_string_literal: true

# Oracle runner: scores files with the reference Flog and writes one JSON
# record per file, in the same format `flog-rs --json` writes.
#
#   bundle exec ruby oracle.rb [--methods=both|true|false] FILE...
#
# Each line of output is one JSON object:
#   {"path": ..., "methods": true|false, "skipped": bool,
#    "total_score": "1.5",
#    "methods_list": [{"label": ..., "location": ..., "score": "1.2",
#                      "tally": [["name", "0.25"], ...]}, ...],
#    "method_locations": [["label", "file:1-3"], ...]}
#
# A file where Flog raises an exception gives {"path", "methods", "error"}.
#
# Floats are written with Float#to_s so they compare as text (exact bits).
# Hash order is Flog's insertion order.

$VERBOSE = nil
require "json"
require "flog"

def float_text(value)
  value.is_a?(Float) ? value.to_s : value.to_f.to_s
end

def record_for(path, methods)
  flog = Flog.new(all: true, continue: true, methods: methods, quiet: true)
  skipped = false

  # Flog swallows syntax errors when `continue` is set. Detect them by
  # parsing with the same options Flog uses.
  result = Prism.parse_file(path, partial_script: true)
  skipped = true if result.failure?

  flog.flog(path)

  {
    "path" => path,
    "methods" => methods,
    "skipped" => skipped,
    "total_score" => float_text(flog.total_score),
    "methods_list" => flog.calls.map do |label, tally|
      {
        "label" => label,
        "location" => flog.method_locations[label],
        "score" => float_text(flog.totals[label]),
        "tally" => tally.map { |name, score| [name.to_s, float_text(score)] },
      }
    end,
    "method_locations" => flog.method_locations.to_a,
  }
end

modes = [true, false]
paths = ARGV.reject do |arg|
  next false unless arg.start_with?("--methods=")

  value = arg.delete_prefix("--methods=")
  modes = { "both" => [true, false], "true" => [true], "false" => [false] }.fetch(value)
end

paths.each do |path|
  modes.each do |methods|
    record =
      begin
        record_for(path, methods)
      rescue StandardError => e
        { "path" => path, "methods" => methods, "error" => "#{e.class}: #{e.message}" }
      end
    puts JSON.generate(record)
  end
end
