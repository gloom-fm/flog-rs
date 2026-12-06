//! `FlogRs::Flog`: the public API of `::Flog` 4.10.0 that tools such as
//! RubyCritic use. flog-core scores each file; this module merges each
//! file's additions into the instance's results and computes totals, ports
//! of the `Flog` methods of the same names.
//!
//! The results live in the same instance variables Flog uses (`@calls`,
//! `@totals`, `@total_score`, ...), as Ruby Hashes with Flog's defaults, so
//! they are the objects Flog's readers return: `calls` creates a tally for a
//! new label, `totals` answers 0 for a missing one, and `total_score` and
//! `average` are the Integer 0 when nothing was scored.

use flog_core::ruby_sort::sort_by_numeric_keys;
use flog_core::{score_file, score_source, FileOutcome, FileResult, FlogException, SyntaxErrorException};
use magnus::{
    prelude::*, r_regexp::Opts, scan_args::scan_args, value::ReprValue, Error, Float, RArray, RClass, RHash,
    RObject, RString, Ruby, Symbol, TryConvert, Value,
};
use rayon::prelude::*;

/// `Flog::DEFAULT_THRESHOLD`.
pub const DEFAULT_THRESHOLD: f64 = 0.60;

/// `Flog#initialize(option = {})`.
pub fn initialize(ruby: &Ruby, rb_self: RObject, args: &[Value]) -> Result<(), Error> {
    let args = scan_args::<(), (Option<Value>,), (), (), (), ()>(args)?;
    let option: Value = match args.optional.0 {
        Some(option) => option.funcall("dup", ())?,
        None => ruby.hash_new().as_value(),
    };
    rb_self.ivar_set("@option", option)?;
    rb_self.ivar_set("@mass", ruby.hash_new())?;
    rb_self.ivar_set("@method_locations", ruby.hash_new())?;
    let threshold: Value = option.funcall("[]", (ruby.to_symbol("threshold"),))?;
    let threshold = if threshold.to_bool() { threshold } else { ruby.float_from_f64(DEFAULT_THRESHOLD).as_value() };
    rb_self.ivar_set("@threshold", threshold)?;
    reset(ruby, rb_self)
}

/// `Flog#reset`: clears every result.
pub fn reset(ruby: &Ruby, rb_self: RObject) -> Result<(), Error> {
    rb_self.ivar_set("@totals", ruby.qnil())?;
    rb_self.ivar_set("@total_score", ruby.qnil())?;
    rb_self.ivar_set("@multiplier", 1.0)?;
    rb_self.ivar_set("@calls", hash_with_default_proc(ruby, new_tally)?)?;
    rb_self.ivar_set("@method_scores", hash_with_default_proc(ruby, new_method_score_list)?)?;
    rb_self.ivar_set("@scores", hash_with_zero_default(ruby)?)?;
    let method_locations: Value = rb_self.ivar_get("@method_locations")?;
    method_locations.funcall::<_, _, Value>("clear", ())?;
    Ok(())
}

/// `Hash.new { |h, k| h[k] = ... }` with `default` making the new value.
fn hash_with_default_proc(ruby: &Ruby, default: fn(&Ruby) -> Result<Value, Error>) -> Result<RHash, Error> {
    let block = ruby.proc_from_fn(move |ruby, args, _block| -> Result<Value, Error> {
        let (hash, key) = (RHash::from_value(args[0]).expect("Hash default proc receives the hash"), args[1]);
        let value = default(ruby)?;
        hash.aset(key, value)?;
        Ok(value)
    });
    ruby.class_hash().funcall_with_block("new", (), block)
}

/// A tally for a new label in `calls`: `Hash.new 0`.
fn new_tally(ruby: &Ruby) -> Result<Value, Error> {
    Ok(hash_with_zero_default(ruby)?.as_value())
}

/// A list for a new class in `method_scores`: `[]`.
fn new_method_score_list(ruby: &Ruby) -> Result<Value, Error> {
    Ok(ruby.ary_new().as_value())
}

/// `Hash.new 0`.
fn hash_with_zero_default(ruby: &Ruby) -> Result<RHash, Error> {
    let hash = ruby.hash_new();
    hash.funcall::<_, _, Value>("default=", (0,))?;
    Ok(hash)
}

/// `Flog#flog(*files)`: scores each readable file (or standard input for
/// `"-"`), then calculates totals.
pub fn flog(ruby: &Ruby, rb_self: RObject, files: &[Value]) -> Result<(), Error> {
    let file_class: RClass = ruby.class_object().const_get("File")?;
    let timeout: Value = option(ruby, rb_self, "timeout")?;
    for &file in files {
        let is_stdin = is_stdin_name(file);
        if !is_stdin && !file_class.funcall::<_, _, bool>("readable?", (file,))? {
            continue;
        }
        let source: RString = if is_stdin {
            ruby.eval::<Value>("$stdin")?.funcall("read", ())?
        } else {
            file_class.funcall("binread", (file,))?
        };
        flog_ruby(ruby, rb_self, &[source.as_value(), file, timeout])?;
    }
    calculate_total_scores(ruby, rb_self)
}

/// `file == "-"`.
fn is_stdin_name(file: Value) -> bool {
    // SAFETY: the bytes are compared before any Ruby code runs.
    RString::from_value(file).is_some_and(|name| unsafe { name.as_slice() } == b"-")
}

/// `option[name]`.
fn option(ruby: &Ruby, rb_self: RObject, name: &str) -> Result<Value, Error> {
    let option: Value = rb_self.ivar_get("@option")?;
    option.funcall("[]", (ruby.to_symbol(name),))
}

/// `Flog#flog_ruby(ruby, file = "-", timeout = 10)`: scores source and
/// handles a syntax error as Flog does (see [`handle_syntax_error`]).
pub fn flog_ruby(ruby: &Ruby, rb_self: RObject, args: &[Value]) -> Result<(), Error> {
    let (source, file) = source_and_file(ruby, args)?;
    let result = score(ruby, rb_self, source, file)?;
    if let FileOutcome::SyntaxError { message, .. } = &result.outcome {
        let erb_in_source = || ruby.reg_new("<%|%>", Opts::new()).and_then(|erb| erb.reg_match(source));
        return handle_syntax_error(ruby, rb_self, message, file, |exception_mentions_erb| {
            Ok(exception_mentions_erb || erb_in_source()?.is_some())
        });
    }
    add_file_result(ruby, rb_self, &result)
}

/// `Flog#flog_ruby!(ruby, file = "-", timeout = 10)`: scores source without
/// handling syntax errors. The timeout is accepted and ignored.
pub fn flog_ruby_bang(ruby: &Ruby, rb_self: RObject, args: &[Value]) -> Result<(), Error> {
    let (source, file) = source_and_file(ruby, args)?;
    let result = score(ruby, rb_self, source, file)?;
    if let FileOutcome::SyntaxError { message, .. } = &result.outcome {
        return Err(syntax_error(ruby, message)?.into());
    }
    add_file_result(ruby, rb_self, &result)
}

/// The `ruby` and `file` arguments of `flog_ruby` and `flog_ruby!`.
fn source_and_file(ruby: &Ruby, args: &[Value]) -> Result<(RString, Value), Error> {
    let args = scan_args::<(RString,), (Option<Value>, Option<Value>), (), (), (), ()>(args)?;
    let file = args.optional.0.unwrap_or_else(|| ruby.str_new("-").as_value());
    Ok((args.required.0, file))
}

/// Warns `** flogging FILE` when `verbose` is set, then scores the source
/// with flog-core.
fn score(ruby: &Ruby, rb_self: RObject, source: RString, file: Value) -> Result<FileResult, Error> {
    if option(ruby, rb_self, "verbose")?.to_bool() {
        warn(rb_self, format!("** flogging {}", file.to_r_string()?.to_string()?))?;
    }
    let path = file.to_r_string()?.to_string()?;
    let methods_only = option(ruby, rb_self, "methods")?.to_bool();
    // SAFETY: the bytes are copied before any Ruby code runs.
    let bytes = unsafe { source.as_slice() }.to_vec();
    Ok(score_source(&bytes, &path, methods_only, &ruby_version(ruby)?))
}

/// `RUBY_VERSION`, which decides the syntax Prism parses.
fn ruby_version(ruby: &Ruby) -> Result<String, Error> {
    ruby.class_object().const_get("RUBY_VERSION")
}

/// `Kernel#warn`, so the message goes to `$stderr` as Flog's do.
fn warn(rb_self: RObject, message: impl AsRef<str>) -> Result<(), Error> {
    rb_self.funcall::<_, _, Value>("warn", (message.as_ref(),))?;
    Ok(())
}

/// A `FlogRs::SyntaxError` with the message Flog's parser raises, with the
/// caller's backtrace (Flog prints it).
fn syntax_error(ruby: &Ruby, message: &str) -> Result<magnus::Exception, Error> {
    let class: magnus::ExceptionClass = flog_rs_module(ruby)?.const_get("SyntaxError")?;
    let exception = class.new_instance((message,))?;
    let backtrace: Value = ruby.module_kernel().funcall("caller", ())?;
    exception.funcall::<_, _, Value>("set_backtrace", (backtrace,))?;
    Ok(exception)
}

fn flog_rs_module(ruby: &Ruby) -> Result<magnus::RModule, Error> {
    ruby.class_object().const_get("FlogRs")
}

/// The `rescue RubyParser::SyntaxError` clause of `Flog#flog_ruby` (see
/// [`flog_core::handle_syntax_error`]): issues its warnings, then raises
/// when Flog re-raises. `looks_like_erb` gets whether the exception's
/// `inspect` mentions `<%` or `%>` and adds the check on the source, as
/// `e.inspect =~ /<\%|%\>/ or ruby =~ /<\%|%\>/` does.
fn handle_syntax_error(
    ruby: &Ruby,
    rb_self: RObject,
    message: &str,
    file: Value,
    looks_like_erb: impl FnOnce(bool) -> Result<bool, Error>,
) -> Result<(), Error> {
    let exception = syntax_error(ruby, message)?;
    let inspect: String = exception.funcall("inspect", ())?;
    let looks_like_erb = looks_like_erb(inspect.contains("<%") || inspect.contains("%>"))?;
    let path = file.to_r_string()?.to_string()?;
    let class_name: String = exception.class().funcall("to_s", ())?;
    let backtrace: Vec<String> = exception.funcall("backtrace", ())?;
    let handling = flog_core::handle_syntax_error(
        &SyntaxErrorException { path: &path, message, class_name: &class_name, inspect: &inspect, backtrace: &backtrace },
        looks_like_erb,
        option(ruby, rb_self, "quiet")?.to_bool(),
        option(ruby, rb_self, "continue")?.to_bool(),
    );
    for warning in &handling.warnings {
        warn(rb_self, warning)?;
    }
    if handling.raises {
        return Err(exception.into());
    }
    Ok(())
}

/// Merges one file's result into `calls` and `method_locations`, replaying
/// each addition as Flog's `@calls[signature][name] += score * @multiplier`
/// does, then raises the exception Flog raised while scoring, if any (Flog
/// keeps the points it added before).
fn add_file_result(ruby: &Ruby, rb_self: RObject, result: &FileResult) -> Result<(), Error> {
    let calls: RHash = rb_self.ivar_get("@calls")?;
    for (label, tally) in result.additions() {
        let merged: Value = calls.aref(label.as_str())?;
        for (name, additions) in tally {
            let key = ruby.to_symbol(name);
            for addition in additions {
                let sum = add(merged.funcall("[]", (key,))?, *addition)?;
                merged.funcall::<_, _, Value>("[]=", (key, sum))?;
            }
        }
    }
    let method_locations: RHash = rb_self.ivar_get("@method_locations")?;
    for (label, location) in result.method_locations() {
        method_locations.aset(label.as_str(), location.as_str())?;
    }
    match &result.outcome {
        FileOutcome::Raised(exception) => Err(flog_exception(ruby, exception)?),
        _ => Ok(()),
    }
}

/// `sum + addition` for a tally entry, which is a Float or Flog's default 0.
fn add(sum: Value, addition: f64) -> Result<f64, Error> {
    Ok(f64::try_convert(sum)? + addition)
}

/// The Ruby exception Flog raised while scoring.
fn flog_exception(ruby: &Ruby, exception: &FlogException) -> Result<Error, Error> {
    let class: magnus::ExceptionClass = ruby.class_object().const_get(exception.class)?;
    Ok(Error::new(class, exception.message.clone()))
}

/// `Flog#calculate_total_scores`: each method's score, and their sum. Does
/// nothing once totals exist, until `reset`.
pub fn calculate_total_scores(ruby: &Ruby, rb_self: RObject) -> Result<(), Error> {
    if rb_self.ivar_get::<_, Value>("@totals")?.to_bool() {
        return Ok(());
    }
    let totals = hash_with_zero_default(ruby)?;
    let mut total_score: Option<f64> = None;
    let calls: RHash = rb_self.ivar_get("@calls")?;
    calls.foreach(|label: Value, tally: Value| {
        let score = score_method(ruby, rb_self, tally)?;
        totals.aset(label, score)?;
        total_score = Some(total_score.unwrap_or(0.0) + score);
        Ok(magnus::r_hash::ForEach::Continue)
    })?;
    rb_self.ivar_set("@totals", totals)?;
    // `@total_score = 0` stays the Integer 0 when there are no methods.
    match total_score {
        Some(score) => rb_self.ivar_set("@total_score", score),
        None => rb_self.ivar_set("@total_score", 0),
    }
}

/// `Flog#score_method(tally)`: the distance formula, with `:assignment` in
/// A, `:branch` and `:block_call` in B, and every other name in C.
pub fn score_method(ruby: &Ruby, _rb_self: RObject, tally: Value) -> Result<f64, Error> {
    let (mut a, mut b, mut c) = (0.0_f64, 0.0_f64, 0.0_f64);
    let assignment = ruby.to_symbol("assignment");
    let branches = [ruby.to_symbol("branch"), ruby.to_symbol("block_call")];
    let pairs: RArray = tally.funcall("to_a", ())?;
    for pair in pairs {
        let (name, score): (Value, f64) = TryConvert::try_convert(pair)?;
        let name = Symbol::from_value(name);
        if name == Some(assignment) {
            a += score;
        } else if name.is_some_and(|name| branches.contains(&name)) {
            b += score;
        } else {
            c += score;
        }
    }
    Ok((a * a + b * b + c * c).sqrt())
}

/// `Flog#average`: `total_score / calls.size`, or the Integer 0 when no
/// method was scored.
pub fn average(ruby: &Ruby, rb_self: RObject) -> Result<Value, Error> {
    let calls: RHash = rb_self.ivar_get("@calls")?;
    if calls.is_empty() {
        return Ok(ruby.integer_from_i64(0).as_value());
    }
    let total_score: Value = rb_self.ivar_get("@total_score")?;
    match Float::from_value(total_score) {
        Some(total_score) => Ok(ruby.float_from_f64(total_score.to_f64() / calls.len() as f64).as_value()),
        // Integer 0 (totals calculated before these methods) or nil (never
        // calculated): Ruby's own `/` gives Flog's result or error.
        None => total_score.funcall("/", (calls.len(),)),
    }
}

/// `Flog#each_by_score(max = nil)`: yields each method's label, score and
/// tally from the highest score down (see [`each_by_score_with`]). Returns
/// the sorted `[label, tally]` pairs, or nil when it stopped early.
pub fn each_by_score(ruby: &Ruby, rb_self: RObject, args: &[Value]) -> Result<Value, Error> {
    let args = scan_args::<(), (Option<Value>,), (), (), (), ()>(args)?;
    let max = args.optional.0.unwrap_or_else(|| ruby.qnil().as_value());
    each_by_score_with(ruby, rb_self, max, |label, score, tally| {
        if !ruby.block_given() {
            return Err(Error::new(ruby.exception_local_jump_error(), "no block given (yield)"));
        }
        ruby.yield_values::<_, Value>((label, score, tally))?;
        Ok(())
    })
}

/// The body of `Flog#each_by_score`, calling `visit` where Flog yields:
/// methods sorted by `-totals[label]` (equal scores in the order Ruby's
/// `sort_by` leaves them), stopping once the scores visited add up to `max`
/// (when `max` is not nil).
fn each_by_score_with(
    ruby: &Ruby,
    rb_self: RObject,
    max: Value,
    mut visit: impl FnMut(Value, Value, Value) -> Result<(), Error>,
) -> Result<Value, Error> {
    let max = if max.to_bool() { Some(f64::try_convert(max)?) } else { None };
    let calls: RHash = rb_self.ivar_get("@calls")?;
    let totals: Value = rb_self.ivar_get("@totals")?;

    let mut entries = Vec::with_capacity(calls.len());
    let mut keys = Vec::with_capacity(calls.len());
    calls.foreach(|label: Value, tally: Value| {
        let score: Value = totals.funcall("[]", (label,))?;
        keys.push(-f64::try_convert(score)?);
        entries.push((label, tally));
        Ok(magnus::r_hash::ForEach::Continue)
    })?;
    let order = sort_by_numeric_keys(&keys, &ruby_version(ruby)?);

    let sorted = ruby.ary_new_capa(order.len());
    for &index in &order {
        let (label, tally) = entries[index];
        sorted.push(ruby.ary_new_from_values(&[label, tally]))?;
    }

    let mut current = 0.0;
    for &index in &order {
        let (label, tally) = entries[index];
        let score: Value = totals.funcall("[]", (label,))?;
        visit(label, score, tally)?;
        current += f64::try_convert(score)?;
        if max.is_some_and(|max| current >= max) {
            return Ok(ruby.qnil().as_value());
        }
    }
    Ok(sorted.as_value())
}

/// `Flog#threshold`: nil with `all`, otherwise `total_score` times the
/// threshold fraction.
pub fn threshold(ruby: &Ruby, rb_self: RObject) -> Result<Value, Error> {
    if option(ruby, rb_self, "all")?.to_bool() {
        return Ok(ruby.qnil().as_value());
    }
    let total_score: Value = rb_self.ivar_get("@total_score")?;
    let fraction: Value = rb_self.ivar_get("@threshold")?;
    match (Float::from_value(total_score), Float::from_value(fraction)) {
        (Some(total_score), Some(fraction)) => Ok(ruby.float_from_f64(total_score.to_f64() * fraction.to_f64()).as_value()),
        // The Integer 0 or nil: Ruby's own `*` gives Flog's result or error.
        _ => total_score.funcall("*", (fraction,)),
    }
}

/// `Flog#calculate`: the score of each class, and its methods' scores, from
/// the methods `each_by_score(threshold)` yields.
pub fn calculate(ruby: &Ruby, rb_self: RObject) -> Result<(), Error> {
    let threshold = threshold(ruby, rb_self)?;
    let method_scores: RHash = rb_self.ivar_get("@method_scores")?;
    let scores: RHash = rb_self.ivar_get("@scores")?;
    each_by_score_with(ruby, rb_self, threshold, |label, score, _tally| {
        let class_name = class_name(&String::try_convert(label)?).map(|name| ruby.str_new(name));
        let class_key = class_name.map_or_else(|| ruby.qnil().as_value(), |name| name.as_value());
        let list: RArray = method_scores.aref(class_key)?;
        list.push(ruby.ary_new_from_values(&[label, score]))?;
        let sum: Value = scores.aref(class_key)?;
        let sum: Value = match (Float::from_value(sum), Float::from_value(score)) {
            (Some(sum), Some(score)) => ruby.float_from_f64(sum.to_f64() + score.to_f64()).as_value(),
            // Integer scores: Ruby's own `+`.
            _ => sum.funcall("+", (score,))?,
        };
        scores.aset(class_key, sum)
    })?;
    Ok(())
}

/// `class_method.scan(/.+(?=#|::)/).first`: the label up to its last `#`
/// or `::`, within the first line that has one after its first character.
fn class_name(label: &str) -> Option<&str> {
    let mut line_start = 0;
    for line in label.split('\n') {
        let end = (1..line.len()).rev().find(|&end| {
            let rest = &line.as_bytes()[end..];
            rest.starts_with(b"#") || rest.starts_with(b"::")
        });
        if let Some(end) = end {
            return Some(&label[line_start..line_start + end]);
        }
        line_start += line.len() + 1;
    }
    None
}

/// `Flog#max_method`: the first `[label, score]` with the highest score.
pub fn max_method(ruby: &Ruby, rb_self: RObject) -> Result<Value, Error> {
    let totals: Value = rb_self.ivar_get("@totals")?;
    let Some(totals) = RHash::from_value(totals) else {
        // nil before totals are calculated: Ruby's NoMethodError.
        return totals.funcall("max_by", ());
    };
    let mut max: Option<(Value, Value, f64)> = None;
    totals.foreach(|label: Value, score: Value| {
        let value = f64::try_convert(score)?;
        if max.is_none_or(|(_, _, max)| value > max) {
            max = Some((label, score, value));
        }
        Ok(magnus::r_hash::ForEach::Continue)
    })?;
    Ok(match max {
        Some((label, score, _)) => ruby.ary_new_from_values(&[label, score]).as_value(),
        None => ruby.qnil().as_value(),
    })
}

/// `Flog#max_score`: `max_method.last`.
pub fn max_score(ruby: &Ruby, rb_self: RObject) -> Result<Value, Error> {
    max_method(ruby, rb_self)?.funcall("last", ())
}

/// `FlogRs.flog_many(paths, options = {})`: scores the files in parallel,
/// each on its own as `reset` then `flog(path)` would, and returns
/// `{ path => FlogRs::Flog }` in input order with totals calculated.
pub fn flog_many(ruby: &Ruby, args: &[Value]) -> Result<RHash, Error> {
    let args = scan_args::<(Vec<String>,), (Option<Value>,), (), (), (), ()>(args)?;
    let (paths, options) = (args.required.0, args.optional.0.unwrap_or_else(|| ruby.hash_new().as_value()));
    let methods_only = options.funcall::<_, _, Value>("[]", (ruby.to_symbol("methods"),))?.to_bool();
    let version = ruby_version(ruby)?;
    let results: Vec<FileResult> = paths.par_iter().map(|path| score_file(path, methods_only, &version)).collect();

    let flog_class: RClass = flog_rs_module(ruby)?.const_get("Flog")?;
    let many = ruby.hash_new();
    for result in &results {
        let flog = RObject::try_convert(flog_class.new_instance((options,))?)?;
        match &result.outcome {
            FileOutcome::Unreadable => {}
            FileOutcome::SyntaxError { message, looks_like_erb } => {
                let path = ruby.str_new(&result.path).as_value();
                handle_syntax_error(ruby, flog, message, path, |_| Ok(*looks_like_erb))?;
            }
            FileOutcome::Scored | FileOutcome::Raised(_) => add_file_result(ruby, flog, result)?,
        }
        calculate_total_scores(ruby, flog)?;
        many.aset(result.path.as_str(), flog)?;
    }
    Ok(many)
}

#[cfg(test)]
mod tests {
    use super::class_name;

    #[test]
    fn class_name_is_the_label_up_to_its_last_separator() {
        assert_eq!(class_name("Foo::Bar#baz"), Some("Foo::Bar"));
        assert_eq!(class_name("Foo::bar"), Some("Foo"));
        assert_eq!(class_name("A::B::c"), Some("A::B"));
        assert_eq!(class_name("main#none"), Some("main"));
        assert_eq!(class_name("Foo#==#x"), Some("Foo#=="));
        assert_eq!(class_name("none"), None);
        assert_eq!(class_name("#x"), None);
        assert_eq!(class_name("a\nB#c"), Some("B"));
    }
}
