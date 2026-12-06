//! The `rescue RubyParser::SyntaxError` clause of `Flog#flog_ruby`: what
//! Flog warns and whether it re-raises when a file fails to parse.

/// The syntax error exception, as the `rescue` clause reads it.
#[derive(Clone, Copy, Debug)]
pub struct SyntaxErrorException<'a> {
    /// The file Flog was scoring.
    pub path: &'a str,
    /// `e.message`: `"file:line :: message"` (see [`crate::FileOutcome::SyntaxError`]).
    pub message: &'a str,
    /// `e.class.to_s`.
    pub class_name: &'a str,
    /// `e.inspect`.
    pub inspect: &'a str,
    /// `e.backtrace`.
    pub backtrace: &'a [String],
}

/// What Flog does with a syntax error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyntaxErrorHandling {
    /// The messages Flog passes to `warn`, in order.
    pub warnings: Vec<String>,
    /// Whether Flog re-raises the exception after the warnings.
    pub raises: bool,
}

/// Flog 4.10.0's `rescue` clause. A file that looks like an ERB template
/// (`e.inspect =~ /<\%|%\>/ or ruby =~ /<\%|%\>/`) is skipped. Any other
/// file is skipped when `continue` is set, and re-raises otherwise. `quiet`
/// leaves out every warning except the one before re-raising.
pub fn handle_syntax_error(
    exception: &SyntaxErrorException,
    looks_like_erb: bool,
    quiet: bool,
    continue_on_error: bool,
) -> SyntaxErrorHandling {
    let first_five = &exception.backtrace[..exception.backtrace.len().min(5)];
    let mut warnings = Vec::new();

    if looks_like_erb {
        if !quiet {
            warnings.push(format!("{} at {}", exception.inspect, first_five.join(", ")));
            warnings.push("\n...stupid lemmings and their bad erb templates... skipping".to_string());
        }
        return SyntaxErrorHandling { warnings, raises: false };
    }

    if !quiet {
        warnings.push(format!("ERROR: parsing ruby file {}", exception.path));
    }
    if !continue_on_error {
        warnings.push("ERROR! Aborting. You may want to run with --continue.".to_string());
        return SyntaxErrorHandling { warnings, raises: true };
    }
    if !quiet {
        warnings.push(format!(
            "{}: {} at:\n  {}",
            exception.class_name,
            exception.message.trim(),
            first_five.join("\n  ")
        ));
    }
    SyntaxErrorHandling { warnings, raises: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn backtrace() -> Vec<String> {
        (1..=6).map(|frame| format!("frame{frame}")).collect()
    }

    fn exception(backtrace: &[String]) -> SyntaxErrorException<'_> {
        SyntaxErrorException {
            path: "a.rb",
            message: "a.rb:1 :: unexpected end ",
            class_name: "FlogRs::SyntaxError",
            inspect: "#<FlogRs::SyntaxError: a.rb:1 :: unexpected end >",
            backtrace,
        }
    }

    #[test]
    fn erb_is_skipped_with_two_warnings() {
        let backtrace = backtrace();
        let handling = handle_syntax_error(&exception(&backtrace), true, false, false);
        assert_eq!(
            handling.warnings,
            [
                "#<FlogRs::SyntaxError: a.rb:1 :: unexpected end > at frame1, frame2, frame3, frame4, frame5",
                "\n...stupid lemmings and their bad erb templates... skipping",
            ]
        );
        assert!(!handling.raises);
    }

    #[test]
    fn erb_is_skipped_silently_when_quiet() {
        let backtrace = backtrace();
        let handling = handle_syntax_error(&exception(&backtrace), true, true, false);
        assert_eq!(handling, SyntaxErrorHandling { warnings: vec![], raises: false });
    }

    #[test]
    fn continue_skips_with_the_trimmed_message_and_five_frames() {
        let backtrace = backtrace();
        let handling = handle_syntax_error(&exception(&backtrace), false, false, true);
        assert_eq!(
            handling.warnings,
            [
                "ERROR: parsing ruby file a.rb",
                "FlogRs::SyntaxError: a.rb:1 :: unexpected end at:\n  frame1\n  frame2\n  frame3\n  frame4\n  frame5",
            ]
        );
        assert!(!handling.raises);
    }

    #[test]
    fn continue_skips_silently_when_quiet() {
        let backtrace = backtrace();
        let handling = handle_syntax_error(&exception(&backtrace), false, true, true);
        assert_eq!(handling, SyntaxErrorHandling { warnings: vec![], raises: false });
    }

    #[test]
    fn without_continue_it_raises() {
        let backtrace = backtrace();
        let handling = handle_syntax_error(&exception(&backtrace), false, false, false);
        assert_eq!(
            handling.warnings,
            ["ERROR: parsing ruby file a.rb", "ERROR! Aborting. You may want to run with --continue."]
        );
        assert!(handling.raises);
    }

    #[test]
    fn without_continue_quiet_still_warns_before_raising() {
        let backtrace = backtrace();
        let handling = handle_syntax_error(&exception(&backtrace), false, true, false);
        assert_eq!(handling.warnings, ["ERROR! Aborting. You may want to run with --continue."]);
        assert!(handling.raises);
    }
}
