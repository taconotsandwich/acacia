fn fail_disputed_step(step: &'static str) -> ! {
    panic!(
        "acceptance step `{step}` is disputed and unreviewed; no executable adapter binding has \
         been approved"
    )
}

fn require_reviewed_step(result: Result<(), String>) {
    result.unwrap_or_else(|error| panic!("{error}"));
}

macro_rules! disputed_given {
    ($name:ident, $text:literal) => {
        #[cucumber::given($text)]
        fn $name(_: &mut acacia_acceptance::AcceptanceWorld) {
            crate::steps::fail_disputed_step($text);
        }
    };
}

macro_rules! disputed_when {
    ($name:ident, $text:literal) => {
        #[cucumber::when($text)]
        fn $name(_: &mut acacia_acceptance::AcceptanceWorld) {
            crate::steps::fail_disputed_step($text);
        }
    };
}

macro_rules! disputed_then {
    ($name:ident, $text:literal) => {
        #[cucumber::then($text)]
        fn $name(_: &mut acacia_acceptance::AcceptanceWorld) {
            crate::steps::fail_disputed_step($text);
        }
    };
}

macro_rules! disputed_given_regex {
    ($name:ident, $pattern:literal, $step:literal) => {
        #[cucumber::given(regex = $pattern)]
        fn $name(_: &mut acacia_acceptance::AcceptanceWorld) {
            crate::steps::fail_disputed_step($step);
        }
    };
}

macro_rules! disputed_when_regex {
    ($name:ident, $pattern:literal, $step:literal) => {
        #[cucumber::when(regex = $pattern)]
        fn $name(_: &mut acacia_acceptance::AcceptanceWorld) {
            crate::steps::fail_disputed_step($step);
        }
    };
}

macro_rules! disputed_then_regex {
    ($name:ident, $pattern:literal, $step:literal) => {
        #[cucumber::then(regex = $pattern)]
        fn $name(_: &mut acacia_acceptance::AcceptanceWorld) {
            crate::steps::fail_disputed_step($step);
        }
    };
}

mod disputed;
mod reviewed_assets;
mod reviewed_cli;
mod reviewed_input;
mod reviewed_loopback;
mod reviewed_native_scripts;
mod reviewed_navigation;
mod reviewed_persistence;
mod reviewed_runtime;
mod reviewed_semantic_ui;
mod reviewed_unroutable_script;
