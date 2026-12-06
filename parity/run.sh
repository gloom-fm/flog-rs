#!/usr/bin/env bash
# Runs the oracle and flog-rs on the same files and compares the records.
#
#   parity/run.sh [FILE_OR_DIR...]     (default: parity/fixtures)
#
# Set OUT to keep the JSON records somewhere other than a temporary directory.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
root="$(dirname "$here")"
out="${OUT:-$(mktemp -d)}"
mkdir -p "$out"

if [ "$#" -eq 0 ]; then set -- "$here/fixtures"; fi

files="$out/files.txt"
for path in "$@"; do
  path="$(realpath "$path")"
  if [ -d "$path" ]; then find "$path" -name '*.rb' -type f; else echo "$path"; fi
done | sort > "$files"

(cd "$root" && cargo build --release -q -p flog-cli)

# Oracle: split across processes; each process scores its share of files.
jobs="${JOBS:-$(nproc)}"
split -n "l/$jobs" "$files" "$out/chunk."
for chunk in "$out"/chunk.*; do
  (cd "$here" && xargs -d '\n' -a "$chunk" bundle exec ruby oracle.rb > "$chunk.oracle.jsonl") &
done
wait
cat "$out"/chunk.*.oracle.jsonl > "$out/oracle.jsonl"
rm -f "$out"/chunk.*

# Flog parses with the syntax of the Ruby running it, so pass the oracle's.
ruby_version="$(cd "$here" && bundle exec ruby -e 'print RUBY_VERSION')"
xargs -d '\n' -a "$files" "$root/target/release/flog-rs" --per-file --ruby-version="$ruby_version" > "$out/ours.jsonl"

ruby "$here/compare.rb" "$out/oracle.jsonl" "$out/ours.jsonl"
