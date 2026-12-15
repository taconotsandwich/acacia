use acacia_dev_support::{simple_task, trim_separator};

/// The tasks `check` runs. The justfile sends `actions` to acacia-dev-formal,
/// and tiers, `check tiers` and a bare `check` to the step runner.
const CHECK_TASKS: &str = "complexity|toolchain|environment";

pub(crate) fn check(mut args: Vec<String>) -> Result<(), String> {
    trim_separator(&mut args);
    let command = args.first().cloned().unwrap_or_default();
    let run: fn(Vec<String>) -> Result<(), String> = match command.as_str() {
        "complexity" => crate::complexity::complexity,
        "toolchain" => crate::toolchain::check,
        "environment" => crate::toolchain::environment::check,
        _ => {
            return Err(format!("check requires one of <{CHECK_TASKS}>; received {args:?}"));
        }
    };
    args.remove(0);
    if let Some(description) = gate_description(&command) {
        simple_task(&format!("check {command}"), description, args, || {
            run(Vec::new()).map_err(Into::into)
        })
        .map_err(|error| error.to_string())
    } else {
        run(args)
    }
}

fn gate_description(command: &str) -> Option<&'static str> {
    match command {
        "complexity" => Some("Check function complexity against the workspace ceiling."),
        "toolchain" => Some("Verify active toolchains and tools match repository pins."),
        _ => None,
    }
}
