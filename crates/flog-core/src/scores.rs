//! Flog 4.10.0's score tables (`Flog::SCORES` and `Flog::OTHER_SCORES`).

/// `Flog::SCORES`: the weight of a method call by name. Every other name is 1.
pub fn call_score(name: &str) -> f64 {
    match name {
        "define_method" | "eval" | "module_eval" | "class_eval" | "instance_eval" => 5.0,
        "send" => 3.0,
        "alias_method"
        | "extend"
        | "include"
        | "instance_method"
        | "instance_methods"
        | "method_added"
        | "method_defined?"
        | "method_removed"
        | "method_undefined"
        | "private_class_method"
        | "private_instance_methods"
        | "private_method_defined?"
        | "protected_instance_methods"
        | "protected_method_defined?"
        | "public_class_method"
        | "public_instance_methods"
        | "public_method_defined?"
        | "remove_method"
        | "undef_method"
        | "inject" => 2.0,
        _ => 1.0,
    }
}

/// `Flog::OTHER_SCORES`: the weight of each non-call construct.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OtherScore {
    Alias,
    Assignment,
    BlockPass,
    BlockCall,
    Branch,
    MagicNumber,
    Sclass,
    Super,
    ToProcIcky,
    ToProcLasgn,
    Yield,
}

impl OtherScore {
    /// The tally key Flog uses (the `OTHER_SCORES` symbol).
    pub fn name(self) -> &'static str {
        match self {
            OtherScore::Alias => "alias",
            OtherScore::Assignment => "assignment",
            OtherScore::BlockPass => "block_pass",
            OtherScore::BlockCall => "block_call",
            OtherScore::Branch => "branch",
            OtherScore::MagicNumber => "magic_number",
            OtherScore::Sclass => "sclass",
            OtherScore::Super => "super",
            OtherScore::ToProcIcky => "to_proc_icky!",
            OtherScore::ToProcLasgn => "to_proc_lasgn",
            OtherScore::Yield => "yield",
        }
    }

    pub fn score(self) -> f64 {
        match self {
            OtherScore::Alias => 2.0,
            OtherScore::Assignment => 1.0,
            OtherScore::BlockPass => 1.0,
            OtherScore::BlockCall => 1.0,
            OtherScore::Branch => 1.0,
            OtherScore::MagicNumber => 0.25,
            OtherScore::Sclass => 5.0,
            OtherScore::Super => 1.0,
            OtherScore::ToProcIcky => 10.0,
            OtherScore::ToProcLasgn => 15.0,
            OtherScore::Yield => 1.0,
        }
    }
}

/// `Flog#score_method`: the distance formula over a method's tally, with
/// `assignment` in A, `branch` and `block_call` in B, and everything else in C,
/// summed in tally order.
pub fn score_method<'a>(tally: impl IntoIterator<Item = (&'a str, f64)>) -> f64 {
    let (mut a, mut b, mut c) = (0.0_f64, 0.0_f64, 0.0_f64);
    for (name, score) in tally {
        match name {
            "assignment" => a += score,
            "branch" | "block_call" => b += score,
            _ => c += score,
        }
    }
    (a * a + b * b + c * c).sqrt()
}
