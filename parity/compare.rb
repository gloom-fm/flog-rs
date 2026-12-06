# frozen_string_literal: true

# Compares oracle records with flog-rs records, field by field.
#
#   ruby compare.rb ORACLE.jsonl OURS.jsonl
#
# Records are matched by path and `methods` setting. Floats are compared as
# text, which compares their exact bits. Differences are grouped by the first
# tally name that differs, which usually names the rule at fault. Exits 1 when
# anything differs.

require "json"

def load(path)
  File.readlines(path, chomp: true).reject(&:empty?).to_h do |line|
    record = JSON.parse(line)
    [[record["path"], record["methods"]], record]
  end
end

def error_class(record)
  record["error"]&.split(":", 2)&.first
end

def compare_record(oracle, ours, differences)
  file = "#{oracle["path"]} (methods: #{oracle["methods"]})"
  add = lambda do |group, field, expected, actual|
    differences[group] << { file:, field:, oracle: expected, ours: actual }
  end

  if oracle["error"] || ours["error"]
    unless error_class(oracle) == error_class(ours)
      add.call("error", "error", oracle["error"], ours["error"])
    end
    return
  end

  add.call("skipped", "skipped", oracle["skipped"], ours["skipped"]) if oracle["skipped"] != ours["skipped"]

  oracle_methods = oracle["methods_list"].to_h { |m| [m["label"], m] }
  ours_methods = ours["methods_list"].to_h { |m| [m["label"], m] }

  if oracle_methods.keys != ours_methods.keys
    add.call("labels", "labels", oracle_methods.keys, ours_methods.keys)
  end

  oracle_methods.each do |label, expected|
    actual = ours_methods[label] or next
    if expected["tally"] != actual["tally"]
      expected_tally = expected["tally"].to_h
      actual_tally = actual["tally"].to_h
      first_name = (expected_tally.keys | actual_tally.keys).find { |name| expected_tally[name] != actual_tally[name] }
      group = first_name ? "tally: #{first_name}" : "tally order"
      add.call(group, "#{label} tally", expected["tally"], actual["tally"])
    elsif expected["score"] != actual["score"]
      add.call("score", "#{label} score", expected["score"], actual["score"])
    end
    if expected["location"] != actual["location"]
      add.call("location", "#{label} location", expected["location"], actual["location"])
    end
  end

  if oracle["method_locations"] != ours["method_locations"]
    add.call("method_locations", "method_locations", oracle["method_locations"], ours["method_locations"])
  end
  if oracle["total_score"] != ours["total_score"] && oracle_methods.keys == ours_methods.keys
    add.call("total_score", "total_score", oracle["total_score"], ours["total_score"])
  end
end

oracle_path, ours_path = ARGV
oracle = load(oracle_path)
ours = load(ours_path)
differences = Hash.new { |hash, key| hash[key] = [] }

oracle.each do |key, expected|
  actual = ours[key]
  if actual.nil?
    differences["missing record"] << { file: key.inspect, field: "record", oracle: "present", ours: "missing" }
  else
    compare_record(expected, actual, differences)
  end
end

if differences.empty?
  puts "OK: #{oracle.size} records match"
  exit 0
end

total = differences.values.sum(&:size)
puts "#{total} differences in #{differences.size} groups"
differences.sort_by { |_, items| -items.size }.each do |group, items|
  puts "\n== #{group} (#{items.size})"
  items.first(ENV.fetch("SHOW", "3").to_i).each do |item|
    puts "  #{item[:file]}: #{item[:field]}"
    puts "    oracle: #{item[:oracle].inspect}"
    puts "    ours:   #{item[:ours].inspect}"
  end
end
exit 1
