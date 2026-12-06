//! `flog-rs`: Flog 4.10.0 scores as JSON.
//!
//!   flog-rs [--all] [--methods] [--continue] [--threshold=N] [--ruby-version=V] PATHS...
//!   flog-rs --per-file [--methods=both|true|false] [--ruby-version=V] PATHS...
//!
//! `--ruby-version` is the `RUBY_VERSION` whose syntax Flog would parse with
//! (default: latest). Under Ruby 3.3, for example, `it` in a block is a call.
//!
//! The default mode merges all files into one report, as one `Flog` instance
//! would. `--per-file` scores each file on its own with `all` and `continue`
//! on and writes one JSON line per file and `methods` setting, in the format
//! `parity/oracle.rb` writes, so the two can be compared as text.
//!
//! Directories are expanded to the `.rb` files under them, sorted.
//! Files are scored in parallel and merged in input order.

use std::path::Path;
use std::process::ExitCode;

use flog_core::ruby_format::float_to_s;
use flog_core::{score_file, FileOutcome, FileResult, Flog, DEFAULT_THRESHOLD};
use rayon::prelude::*;
use serde_json::{json, Map, Value};

struct Arguments {
    all: bool,
    methods: bool,
    continue_on_error: bool,
    threshold: f64,
    per_file: bool,
    per_file_methods: Vec<bool>,
    ruby_version: String,
    paths: Vec<String>,
}

fn parse_arguments() -> Result<Arguments, String> {
    let mut arguments = Arguments {
        all: false,
        methods: false,
        continue_on_error: false,
        threshold: DEFAULT_THRESHOLD,
        per_file: false,
        per_file_methods: vec![true, false],
        ruby_version: "latest".to_string(),
        paths: Vec::new(),
    };
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "--all" | "-a" => arguments.all = true,
            "--methods" | "--methods-only" | "-m" => arguments.methods = true,
            "--continue" | "-c" => arguments.continue_on_error = true,
            "--per-file" => arguments.per_file = true,
            "--json" => {}
            "--methods=both" => arguments.per_file_methods = vec![true, false],
            "--methods=true" => arguments.per_file_methods = vec![true],
            "--methods=false" => arguments.per_file_methods = vec![false],
            other if other.starts_with("--ruby-version=") => {
                arguments.ruby_version = other["--ruby-version=".len()..].to_string();
            }
            other if other.starts_with("--threshold=") => {
                let value = &other["--threshold=".len()..];
                let percent: f64 = value.parse().map_err(|_| format!("bad threshold: {value}"))?;
                arguments.threshold = percent / 100.0;
            }
            other if other.starts_with('-') && other != "-" => {
                return Err(format!("unknown option: {other}"))
            }
            path => arguments.paths.push(path.to_string()),
        }
    }
    Ok(arguments)
}

fn expand_paths(paths: &[String]) -> Vec<String> {
    let mut files = Vec::new();
    for path in paths {
        if Path::new(path).is_dir() {
            let mut found = Vec::new();
            collect_ruby_files(Path::new(path), &mut found);
            found.sort();
            files.extend(found);
        } else {
            files.push(path.clone());
        }
    }
    files
}

fn collect_ruby_files(directory: &Path, found: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(directory) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_ruby_files(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rb") {
            found.push(path.to_string_lossy().into_owned());
        }
    }
}

fn main() -> ExitCode {
    let arguments = match parse_arguments() {
        Ok(arguments) => arguments,
        Err(message) => {
            eprintln!("flog-rs: {message}");
            return ExitCode::from(2);
        }
    };
    let files = expand_paths(&arguments.paths);

    if arguments.per_file {
        print_per_file_records(&files, &arguments.per_file_methods, &arguments.ruby_version);
        return ExitCode::SUCCESS;
    }

    let results: Vec<FileResult> =
        files.par_iter().map(|file| score_file(file, arguments.methods, &arguments.ruby_version)).collect();
    let mut flog = Flog::new();
    for result in &results {
        match &result.outcome {
            FileOutcome::SyntaxError { message, looks_like_erb } => {
                if !arguments.continue_on_error && !looks_like_erb {
                    eprintln!("ERROR: parsing ruby file {}", result.path);
                    eprintln!("ERROR! Aborting. You may want to run with --continue.");
                    eprintln!("{message}");
                    return ExitCode::FAILURE;
                }
                eprintln!("ERROR: parsing ruby file {}: {message}", result.path);
            }
            FileOutcome::Raised(exception) => {
                flog.merge(result);
                eprintln!("{}: {} ({})", exception.class, exception.message, result.path);
                return ExitCode::FAILURE;
            }
            FileOutcome::Scored | FileOutcome::Unreadable => {}
        }
        flog.merge(result);
    }
    flog.calculate_total_scores();
    println!("{}", merged_report(&flog, &arguments));
    ExitCode::SUCCESS
}

/// One JSON line per file and `methods` setting, matching `parity/oracle.rb`.
fn print_per_file_records(files: &[String], modes: &[bool], ruby_version: &str) {
    let records: Vec<Vec<String>> = files
        .par_iter()
        .map(|file| {
            modes
                .iter()
                .map(|methods| {
                    per_file_record(&score_file(file, *methods, ruby_version), *methods).to_string()
                })
                .collect()
        })
        .collect();
    for lines in records {
        for line in lines {
            println!("{line}");
        }
    }
}

fn per_file_record(result: &FileResult, methods: bool) -> Value {
    if let FileOutcome::Raised(exception) = &result.outcome {
        return json!({
            "path": result.path,
            "methods": methods,
            "error": format!("{}: {}", exception.class, exception.message),
        });
    }
    let mut flog = Flog::new();
    flog.merge(result);
    flog.calculate_total_scores();
    let mut record = report_body(&flog);
    let object = record.as_object_mut().unwrap();
    let mut ordered = Map::new();
    ordered.insert("path".into(), json!(result.path));
    ordered.insert("methods".into(), json!(methods));
    ordered.insert(
        "skipped".into(),
        json!(matches!(result.outcome, FileOutcome::SyntaxError { .. })),
    );
    ordered.append(object);
    Value::Object(ordered)
}

/// `total_score`, then each method in Flog's `calls` order, then every
/// recorded method location.
fn report_body(flog: &Flog) -> Value {
    let totals = flog.totals().expect("totals calculated");
    let methods: Vec<Value> = flog
        .calls()
        .iter()
        .map(|(label, tally)| {
            let tally: Vec<Value> =
                tally.iter().map(|(name, score)| json!([name, float_to_s(*score)])).collect();
            json!({
                "label": label,
                "location": flog.method_locations().get(label),
                "score": float_to_s(totals[label]),
                "tally": tally,
            })
        })
        .collect();
    let locations: Vec<Value> =
        flog.method_locations().iter().map(|(label, location)| json!([label, location])).collect();
    let mut body = Map::new();
    body.insert("total_score".into(), json!(float_to_s(flog.total_score())));
    body.insert("methods_list".into(), Value::Array(methods));
    body.insert("method_locations".into(), Value::Array(locations));
    Value::Object(body)
}

fn merged_report(flog: &Flog, arguments: &Arguments) -> Value {
    let mut body = report_body(flog);
    let count = flog.calls().len();
    let average = if count == 0 { 0.0 } else { flog.total_score() / count as f64 };
    let object = body.as_object_mut().unwrap();
    object.insert("average".into(), json!(float_to_s(average)));
    let threshold = if arguments.all { None } else { Some(flog.total_score() * arguments.threshold) };
    object.insert("threshold".into(), json!(threshold.map(float_to_s)));
    body
}
