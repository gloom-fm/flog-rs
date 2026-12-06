//! Ruby binding for flog-core: defines `FlogRs::Flog`, `FlogRs::SyntaxError`
//! and `FlogRs.flog_many` (see `flog.rs`).

mod flog;

use magnus::{function, method, prelude::*, Attr, Error, Ruby};

#[magnus::init]
fn init(ruby: &Ruby) -> Result<(), Error> {
    let flog_rs = ruby.define_module("FlogRs")?;
    let native = flog_rs.define_module("Native")?;
    native.const_set("FLOG_COMPAT", flog_core::FLOG_COMPAT)?;

    // Raised for a parse error, as Flog raises RubyParser::SyntaxError.
    flog_rs.define_error("SyntaxError", ruby.exception_runtime_error())?;
    flog_rs.define_module_function("flog_many", function!(flog::flog_many, -1))?;

    let class = flog_rs.define_class("Flog", ruby.class_object())?;
    class.const_set("DEFAULT_THRESHOLD", flog::DEFAULT_THRESHOLD)?;
    class.define_attr("multiplier", Attr::ReadWrite)?;
    for reader in ["calls", "option", "mass", "method_scores", "scores", "total_score", "totals", "method_locations"] {
        class.define_attr(reader, Attr::Read)?;
    }
    class.define_attr("threshold", Attr::Write)?;
    class.define_method("initialize", method!(flog::initialize, -1))?;
    class.define_method("reset", method!(flog::reset, 0))?;
    class.define_method("flog", method!(flog::flog, -1))?;
    class.define_method("flog_ruby", method!(flog::flog_ruby, -1))?;
    class.define_method("flog_ruby!", method!(flog::flog_ruby_bang, -1))?;
    class.define_method("average", method!(flog::average, 0))?;
    class.define_method("calculate", method!(flog::calculate, 0))?;
    class.define_method("each_by_score", method!(flog::each_by_score, -1))?;
    class.define_method("max_method", method!(flog::max_method, 0))?;
    class.define_method("max_score", method!(flog::max_score, 0))?;
    class.define_method("threshold", method!(flog::threshold, 0))?;
    class.define_method("score_method", method!(flog::score_method, 1))?;
    class.define_method("calculate_total_scores", method!(flog::calculate_total_scores, 0))?;
    Ok(())
}
