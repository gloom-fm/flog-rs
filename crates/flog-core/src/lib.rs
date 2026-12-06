//! Flog 4.10.0's complexity scores, computed directly from Prism's syntax tree.
//!
//! [`score_source`] scores one file. [`Flog`] merges file results in input
//! order the way one `Flog` instance does when given several files, then
//! computes totals with the same floating-point operations in the same order.

mod attach_comments;
mod literal;
pub mod ruby_format;
pub mod ruby_sort;
mod scorer;
pub mod scores;
mod syntax_error;
mod translation;

use indexmap::IndexMap;

pub use scorer::FlogException;
pub use syntax_error::{handle_syntax_error, SyntaxErrorException, SyntaxErrorHandling};
use scorer::{Scorer, Tallies};

/// The Flog version whose numbers this crate reproduces.
pub const FLOG_COMPAT: &str = "4.10.0";

/// `Flog::DEFAULT_THRESHOLD`.
pub const DEFAULT_THRESHOLD: f64 = 0.60;

/// What happened to one file.
#[derive(Clone, Debug, PartialEq)]
pub enum FileOutcome {
    /// The file was parsed and scored (an empty file scores nothing).
    Scored,
    /// The file could not be read; Flog skips it without a message
    /// (`next unless File.readable? file`).
    Unreadable,
    /// Prism reported a parse error. Flog raises
    /// `RubyParser::SyntaxError, "file:line :: message"`, then skips the file
    /// when `continue` is set or the error looks like an ERB template.
    SyntaxError { message: String, looks_like_erb: bool },
    /// Flog raised an exception while scoring. Points added before the
    /// exception are kept, as they are in Flog.
    Raised(FlogException),
}

/// One file's scores, before merging.
#[derive(Clone, Debug)]
pub struct FileResult {
    pub path: String,
    pub outcome: FileOutcome,
    calls: Tallies,
    method_locations: IndexMap<String, String>,
}

impl FileResult {
    /// Labels in first-seen order with their tallies, summed in Flog's order.
    pub fn calls(&self) -> IndexMap<&str, IndexMap<&str, f64>> {
        self.calls
            .iter()
            .map(|(label, tally)| {
                let summed = tally
                    .iter()
                    .map(|(name, additions)| (name.as_str(), sum_additions(0.0, additions)))
                    .collect();
                (label.as_str(), summed)
            })
            .collect()
    }

    pub fn method_locations(&self) -> &IndexMap<String, String> {
        &self.method_locations
    }

    /// Each label's tally with every individual addition, in Flog's order.
    /// Replaying these additions onto running sums merges files exactly as
    /// one Flog instance would.
    pub fn additions(&self) -> &IndexMap<String, IndexMap<String, Vec<f64>>> {
        &self.calls
    }
}

fn sum_additions(start: f64, additions: &[f64]) -> f64 {
    additions.iter().fold(start, |sum, addition| sum + addition)
}

/// The Prism syntax version that `Prism.parse` uses by default under the
/// given Ruby version (`RUBY_VERSION`). Prism's default, "nearest", is the
/// running Ruby's own syntax, 3.3 for older Rubies, and the latest syntax for
/// Rubies newer than Prism knows. `"latest"` selects the latest syntax.
///
/// Flog's scores depend on this: under Ruby 3.3, `it` in a block is a method
/// call (scored); under 3.4 it is a block parameter (not scored).
pub fn syntax_version_for_ruby(ruby_version: &str) -> ruby_prism::Version {
    use ruby_prism::Version;
    let mut parts = ruby_version.split('.');
    let major_minor = (parts.next(), parts.next());
    match major_minor {
        (Some("3"), Some("3")) => Version::CRuby3_3,
        (Some("3"), Some("4")) => Version::CRuby3_4,
        (Some("3"), Some("5")) | (Some("4"), Some("0")) => Version::CRuby4_0,
        (Some("4"), Some("1")) => Version::CRuby4_1,
        _ if ruby_version != "latest" && ruby_version < "3.3" => Version::CRuby3_3,
        _ => Version::Latest,
    }
}

/// Scores Ruby source the way `Flog#flog_ruby` does. `path` is used for
/// method locations and `__FILE__`. `methods_only` is Flog's `methods`
/// option: points scored outside a method are dropped. `ruby_version` is the
/// `RUBY_VERSION` Flog would run under (see [`syntax_version_for_ruby`]).
pub fn score_source(source: &[u8], path: &str, methods_only: bool, ruby_version: &str) -> FileResult {
    let options = ruby_prism::Options::default()
        .filepath(path)
        .partial_script(true)
        .version(syntax_version_for_ruby(ruby_version))
        .build();
    let parse_result = ruby_prism::parse_with_options(source, &options);

    if let Some(error) = parse_result.errors().next() {
        // Prism::Translation::RubyParser#translate raises on the first error.
        let message = format!(
            "{}:{} :: {}",
            path,
            error.location().start_line(),
            String::from_utf8_lossy(error.message())
        );
        let looks_like_erb = contains_erb_marker(message.as_bytes()) || contains_erb_marker(source);
        return FileResult {
            path: path.to_string(),
            outcome: FileOutcome::SyntaxError { message, looks_like_erb },
            calls: Tallies::new(),
            method_locations: IndexMap::new(),
        };
    }

    // Translation raises before Flog scores anything.
    if let Some(exception) = attach_comments::attach_comments_exception(source, &parse_result) {
        return FileResult {
            path: path.to_string(),
            outcome: FileOutcome::Raised(exception),
            calls: Tallies::new(),
            method_locations: IndexMap::new(),
        };
    }

    let mut scorer = Scorer::new(path, methods_only);
    scorer.score_program(&parse_result.node());
    let outcome = match scorer.exception.take() {
        Some(exception) => FileOutcome::Raised(exception),
        None => FileOutcome::Scored,
    };
    FileResult { path: path.to_string(), outcome, calls: scorer.calls, method_locations: scorer.method_locations }
}

/// `e.inspect =~ /<\%|%\>/ or ruby =~ /<\%|%\>/` in `Flog#flog_ruby`.
fn contains_erb_marker(bytes: &[u8]) -> bool {
    bytes.windows(2).any(|pair| pair == b"<%" || pair == b"%>")
}

/// Reads and scores a file. A file that can't be read is `Unreadable`.
pub fn score_file(path: &str, methods_only: bool, ruby_version: &str) -> FileResult {
    match std::fs::read(path) {
        Ok(source) => score_source(&source, path, methods_only, ruby_version),
        Err(_) => FileResult {
            path: path.to_string(),
            outcome: FileOutcome::Unreadable,
            calls: Tallies::new(),
            method_locations: IndexMap::new(),
        },
    }
}

/// The results of one `Flog` instance across files, merged in input order.
#[derive(Clone, Debug, Default)]
pub struct Flog {
    calls: IndexMap<String, IndexMap<String, f64>>,
    method_locations: IndexMap<String, String>,
    totals: Option<IndexMap<String, f64>>,
    total_score: f64,
}

impl Flog {
    pub fn new() -> Self {
        Self::default()
    }

    /// `Flog#reset`.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Adds one file's results as if Flog had processed the file next: each
    /// addition is replayed onto the running sums, and the file's method
    /// locations replace earlier ones with the same label.
    pub fn merge(&mut self, result: &FileResult) {
        for (label, tally) in &result.calls {
            let merged = self.calls.entry(label.clone()).or_default();
            for (name, additions) in tally {
                let sum = merged.entry(name.clone()).or_insert(0.0);
                *sum = sum_additions(*sum, additions);
            }
        }
        for (label, location) in &result.method_locations {
            self.method_locations.insert(label.clone(), location.clone());
        }
    }

    /// `Flog#calculate_total_scores`. Like Flog, does nothing once totals
    /// exist until `reset`.
    pub fn calculate_total_scores(&mut self) {
        if self.totals.is_some() {
            return;
        }
        let mut totals = IndexMap::new();
        let mut total_score = 0.0;
        for (label, tally) in &self.calls {
            let score = scores::score_method(tally.iter().map(|(name, value)| (name.as_str(), *value)));
            totals.insert(label.clone(), score);
            total_score += score;
        }
        self.totals = Some(totals);
        self.total_score = total_score;
    }

    pub fn calls(&self) -> &IndexMap<String, IndexMap<String, f64>> {
        &self.calls
    }

    pub fn method_locations(&self) -> &IndexMap<String, String> {
        &self.method_locations
    }

    /// `Flog#totals`, or `None` before `calculate_total_scores`.
    pub fn totals(&self) -> Option<&IndexMap<String, f64>> {
        self.totals.as_ref()
    }

    /// `Flog#total_score`. Flog's value is the Integer 0 when there are no
    /// methods; callers that need that distinction check `calls().is_empty()`.
    pub fn total_score(&self) -> f64 {
        self.total_score
    }

    /// The labels and scores `Flog#each_by_score(max)` yields: from the
    /// highest score down, with equal scores in the order Ruby's `sort_by`
    /// leaves them under `ruby_version`, ending with the label whose score
    /// brings the sum of yielded scores to `max` (when `max` is given).
    ///
    /// Panics before `calculate_total_scores`, where Flog raises
    /// `NoMethodError` on `nil`.
    pub fn each_by_score(&self, max: Option<f64>, ruby_version: &str) -> Vec<(&str, f64)> {
        let totals = self.totals.as_ref().expect("each_by_score called before calculate_total_scores");
        let scores: Vec<(&str, f64)> = self.calls.keys().map(|label| (label.as_str(), totals[label])).collect();
        let keys: Vec<f64> = scores.iter().map(|(_, score)| -score).collect();

        let mut yielded = Vec::with_capacity(scores.len());
        let mut current = 0.0;
        for index in ruby_sort::sort_by_numeric_keys(&keys, ruby_version) {
            yielded.push(scores[index]);
            current += scores[index].1;
            if max.is_some_and(|max| current >= max) {
                break;
            }
        }
        yielded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &[u8] = b"class A\n  def one\n    a\n  end\n\n  def three\n    a; b; c\n  end\n\n  def two\n    a; b\n  end\nend\n";

    fn flog() -> Flog {
        let mut flog = Flog::new();
        flog.merge(&score_source(SOURCE, "a.rb", true, "3.4.0"));
        flog.calculate_total_scores();
        flog
    }

    fn labels<'a>(yielded: &[(&'a str, f64)]) -> Vec<&'a str> {
        yielded.iter().map(|(label, _)| *label).collect()
    }

    #[test]
    fn each_by_score_yields_from_the_highest_score_down() {
        let flog = flog();
        let yielded = flog.each_by_score(None, "3.4.0");
        assert_eq!(labels(&yielded), ["A#three", "A#two", "A#one"]);
        let totals = flog.totals().unwrap();
        assert!(yielded.iter().all(|(label, score)| totals[*label] == *score));
    }

    #[test]
    fn each_by_score_stops_once_the_yielded_scores_reach_max() {
        let flog = flog();
        let three = flog.totals().unwrap()["A#three"];
        assert_eq!(labels(&flog.each_by_score(Some(three), "3.4.0")), ["A#three"]);
        assert_eq!(labels(&flog.each_by_score(Some(three + 0.1), "3.4.0")), ["A#three", "A#two"]);
    }

    #[test]
    #[should_panic(expected = "calculate_total_scores")]
    fn each_by_score_panics_before_totals() {
        Flog::new().each_by_score(None, "3.4.0");
    }
}
