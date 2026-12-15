use super::CargoSelectionError;

#[path = "command/harness.rs"]
mod harness;
use harness::parse_harness_args;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CargoSelectionCommand {
    Test,
    Check,
    Build,
    Clippy,
}
impl CargoSelectionCommand {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Test => "test",
            Self::Check => "check",
            Self::Build => "build",
            Self::Clippy => "clippy",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum CargoTargetSelector<'a> {
    Lib,
    Doc,
    Bins,
    Tests,
    Examples,
    Benches,
    AllTargets,
    Bin(&'a str),
    IntegrationTest(&'a str),
    Example(&'a str),
    Bench(&'a str),
}
#[derive(Debug, Default)]
pub struct CargoCommandSelection<'a> {
    pub packages: Vec<&'a str>,
    pub workspace: bool,
    pub all_packages: bool,
    pub excludes: Vec<&'a str>,
    pub features: Vec<&'a str>,
    pub targets: Vec<CargoTargetSelector<'a>>,
    pub no_default_features: bool,
    pub all_features: bool,
    pub manifest_path: Option<&'a str>,
    pub target: Option<&'a str>,
    pub target_dir: Option<&'a str>,
    pub configs: Vec<&'a str>,
    pub lockfile_path: Option<&'a str>,
    pub unstable_options: Vec<&'a str>,
    pub profile: Option<&'a str>,
    pub jobs: Option<&'a str>,
    pub color: Option<&'a str>,
    pub message_format: Option<&'a str>,
    pub release: bool,
    pub quiet: bool,
    pub verbose: bool,
    pub execution_flags: Vec<&'a str>,
}
#[derive(Debug, Default)]
pub struct CommandSelection<'a> {
    pub cargo: CargoCommandSelection<'a>,
    /// The positional libtest filters, in order; a test runs if it matches
    /// any of them.
    pub filters: Vec<&'a str>,
    /// Whether the first filter is Cargo's TESTNAME before `--`.
    pub filter_before_harness: bool,
    pub exact: bool,
    pub ignored_only: bool,
    pub include_ignored: bool,
    pub skips: Vec<&'a str>,
    test_threads: Option<&'a str>,
    format: Option<&'a str>,
    color: Option<&'a str>,
    shuffle_seed: Option<&'a str>,
    tags: Option<&'a str>,
    nocapture: bool,
}

pub fn command_selection<'a>(args: &[&'a str]) -> Result<CommandSelection<'a>, CargoSelectionError> {
    command_selection_with_dialect(CargoSelectionCommand::Test, args, HarnessDialect::Libtest)
}

pub fn custom_harness_command_selection<'a>(args: &[&'a str]) -> Result<CommandSelection<'a>, CargoSelectionError> {
    command_selection_with_dialect(CargoSelectionCommand::Test, args, HarnessDialect::Custom)
}

pub fn cargo_command_selection<'a>(
    command: CargoSelectionCommand,
    args: &[&'a str],
) -> Result<CommandSelection<'a>, CargoSelectionError> {
    command_selection_with_dialect(command, args, HarnessDialect::Libtest)
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum HarnessDialect {
    Libtest,
    Custom,
}

fn command_selection_with_dialect<'a>(
    command: CargoSelectionCommand,
    args: &[&'a str],
    dialect: HarnessDialect,
) -> Result<CommandSelection<'a>, CargoSelectionError> {
    let nextest = command == CargoSelectionCommand::Test && args.starts_with(&["nextest", "run"]);
    if !nextest && args.first().copied() != Some(command.name()) {
        return Err(CargoSelectionError::UnexpectedCommand {
            expected: command.name(),
            found: args.first().map(|arg| (*arg).to_owned()),
        });
    }
    let separators = args
        .iter()
        .enumerate()
        .filter_map(|(index, arg)| (*arg == "--").then_some(index))
        .collect::<Vec<_>>();
    if separators.len() > 1 {
        return Err(CargoSelectionError::DuplicateSeparator);
    }

    let split = separators.first().copied().unwrap_or(args.len());
    let mut selection = CommandSelection::default();
    parse_cargo_args(
        command,
        args.get(if nextest { 2 } else { 1 }..split).unwrap_or_default(),
        &mut selection,
        nextest,
    )?;
    if split < args.len() {
        if command != CargoSelectionCommand::Test {
            return Err(CargoSelectionError::DisallowedHarnessArgs {
                command: command.name(),
            });
        }
        parse_harness_args(&args[split + 1..], dialect, &mut selection)?;
    }
    validate_conflicts(&selection)?;
    Ok(selection)
}

fn parse_cargo_args<'a>(
    command: CargoSelectionCommand,
    args: &[&'a str],
    selection: &mut CommandSelection<'a>,
    nextest: bool,
) -> Result<(), CargoSelectionError> {
    let mut index = 0;
    while index < args.len() {
        let argument = args[index];
        if nextest && argument == "--no-capture" {
            push_unique(&mut selection.cargo.execution_flags, argument, argument)?;
            index += 1;
            continue;
        }
        if let Some((option, value)) = attached_cargo_value(argument) {
            ensure_option_allowed(command, option)?;
            record_cargo_value(&mut selection.cargo, option, value)?;
            index += 1;
            continue;
        }
        if is_cargo_value_option(argument) {
            ensure_option_allowed(command, argument)?;
            let value = required_value(args, index, argument, "Cargo")?;
            record_cargo_value(&mut selection.cargo, argument, value)?;
            index += 2;
            continue;
        }
        if record_cargo_flag(&mut selection.cargo, command, argument)? {
            index += 1;
            continue;
        }
        if is_harness_argument(argument) {
            return Err(CargoSelectionError::HarnessOptionBeforeSeparator {
                option: argument.to_owned(),
            });
        }
        if argument.starts_with('-') {
            return Err(CargoSelectionError::UnparsedCargoOption {
                command: command.name(),
                option: argument.to_owned(),
            });
        }
        if command != CargoSelectionCommand::Test {
            return Err(CargoSelectionError::StrayPositional {
                command: command.name(),
                token: argument.to_owned(),
            });
        }
        record_filter(selection, argument, true)?;
        index += 1;
    }
    Ok(())
}

fn required_value<'a>(
    args: &[&'a str],
    index: usize,
    option: &str,
    owner: &'static str,
) -> Result<&'a str, CargoSelectionError> {
    let Some(value) = args.get(index + 1).copied() else {
        return Err(CargoSelectionError::MissingOptionValue {
            owner,
            option: option.to_owned(),
        });
    };
    if value.is_empty() || value.starts_with('-') {
        return Err(CargoSelectionError::InvalidOptionValue {
            owner,
            option: option.to_owned(),
        });
    }
    Ok(value)
}

fn is_cargo_value_option(argument: &str) -> bool {
    matches!(
        argument,
        "-p" | "--package"
            | "--bin"
            | "--test"
            | "--example"
            | "--bench"
            | "-F"
            | "--features"
            | "--target"
            | "--target-dir"
            | "--manifest-path"
            | "--profile"
            | "-j"
            | "--jobs"
            | "--exclude"
            | "--config"
            | "--color"
            | "--message-format"
            | "--lockfile-path"
            | "-Z"
    )
}

fn attached_cargo_value(argument: &str) -> Option<(&str, &str)> {
    for option in [
        "--package",
        "--bin",
        "--test",
        "--example",
        "--bench",
        "--features",
        "--target",
        "--target-dir",
        "--manifest-path",
        "--profile",
        "--jobs",
        "--exclude",
        "--config",
        "--color",
        "--message-format",
        "--lockfile-path",
    ] {
        if let Some(value) = argument.strip_prefix(option).and_then(|tail| tail.strip_prefix('=')) {
            return Some((option, value));
        }
    }
    for option in ["-p", "-F", "-j", "-Z"] {
        if let Some(value) = argument.strip_prefix(option).filter(|value| !value.is_empty()) {
            return Some((option, value.strip_prefix('=').unwrap_or(value)));
        }
    }
    None
}

fn ensure_option_allowed(command: CargoSelectionCommand, option: &str) -> Result<(), CargoSelectionError> {
    if is_cargo_value_option(option) {
        Ok(())
    } else {
        Err(CargoSelectionError::DisallowedValueOption {
            command: command.name(),
            option: option.to_owned(),
        })
    }
}

fn record_cargo_value<'a>(
    selection: &mut CargoCommandSelection<'a>,
    option: &str,
    value: &'a str,
) -> Result<(), CargoSelectionError> {
    if value.is_empty() {
        return Err(CargoSelectionError::EmptyOptionValue {
            owner: "Cargo",
            option: option.to_owned(),
        });
    }
    match option {
        "-p" | "--package" => push_unique(&mut selection.packages, value, option),
        "-F" | "--features" => push_unique(&mut selection.features, value, option),
        "--bin" => push_target(selection, CargoTargetSelector::Bin(value), option),
        "--test" => push_target(selection, CargoTargetSelector::IntegrationTest(value), option),
        "--example" => push_target(selection, CargoTargetSelector::Example(value), option),
        "--bench" => push_target(selection, CargoTargetSelector::Bench(value), option),
        "--exclude" => push_unique(&mut selection.excludes, value, option),
        "--config" => push_unique(&mut selection.configs, value, option),
        "-Z" => push_unique(&mut selection.unstable_options, value, option),
        "--manifest-path" => set_value(&mut selection.manifest_path, value, option),
        "--target" => set_value(&mut selection.target, value, option),
        "--target-dir" => set_value(&mut selection.target_dir, value, option),
        "--lockfile-path" => set_value(&mut selection.lockfile_path, value, option),
        "--profile" => set_value(&mut selection.profile, value, option),
        "-j" | "--jobs" => set_value(&mut selection.jobs, value, "--jobs"),
        "--color" => set_value(&mut selection.color, value, option),
        "--message-format" => set_value(&mut selection.message_format, value, option),
        _ => Err(CargoSelectionError::UnconsumedValueOption {
            owner: "Cargo",
            option: option.to_owned(),
        }),
    }
}

fn record_cargo_flag<'a>(
    selection: &mut CargoCommandSelection<'a>,
    command: CargoSelectionCommand,
    argument: &'a str,
) -> Result<bool, CargoSelectionError> {
    let target = match argument {
        "--lib" => Some(CargoTargetSelector::Lib),
        "--doc" if command == CargoSelectionCommand::Test => Some(CargoTargetSelector::Doc),
        "--bins" => Some(CargoTargetSelector::Bins),
        "--tests" => Some(CargoTargetSelector::Tests),
        "--examples" => Some(CargoTargetSelector::Examples),
        "--benches" => Some(CargoTargetSelector::Benches),
        "--all-targets" => Some(CargoTargetSelector::AllTargets),
        _ => None,
    };
    if let Some(target) = target {
        push_target(selection, target, argument)?;
        return Ok(true);
    }
    match argument {
        "--workspace" => set_flag(&mut selection.workspace, argument, "Cargo")?,
        "--all" => set_flag(&mut selection.all_packages, argument, "Cargo")?,
        "--no-default-features" => set_flag(&mut selection.no_default_features, argument, "Cargo")?,
        "--all-features" => set_flag(&mut selection.all_features, argument, "Cargo")?,
        "--release" | "-r" => set_flag(&mut selection.release, "--release", "Cargo")?,
        "--quiet" | "-q" => set_flag(&mut selection.quiet, "--quiet", "Cargo")?,
        "--verbose" | "-v" | "-vv" => set_flag(&mut selection.verbose, "--verbose", "Cargo")?,
        "--keep-going" if command == CargoSelectionCommand::Test => {
            return Err(CargoSelectionError::DisallowedFlag {
                command: "test",
                flag: "--keep-going",
            });
        }
        "--no-run" | "--no-fail-fast" if command == CargoSelectionCommand::Test => {
            push_unique(&mut selection.execution_flags, argument, argument)?
        }
        "--no-deps" | "--fix" | "--allow-dirty" | "--allow-staged" if command == CargoSelectionCommand::Clippy => {
            push_unique(&mut selection.execution_flags, argument, argument)?
        }
        "--locked"
        | "--offline"
        | "--frozen"
        | "--keep-going"
        | "--future-incompat-report"
        | "--ignore-rust-version"
        | "--timings" => push_unique(&mut selection.execution_flags, argument, argument)?,
        _ => return Ok(false),
    }
    Ok(true)
}

fn is_harness_argument(argument: &str) -> bool {
    matches!(
        argument,
        "--exact"
            | "--ignored"
            | "--include-ignored"
            | "--skip"
            | "--test-threads"
            | "--format"
            | "--color"
            | "--shuffle-seed"
            | "--tags"
            | "--nocapture"
    ) || [
        "--skip=",
        "--test-threads=",
        "--format=",
        "--color=",
        "--shuffle-seed=",
        "--tags=",
    ]
    .iter()
    .any(|prefix| argument.starts_with(prefix))
}

fn is_harness_value_option(argument: &str) -> bool {
    matches!(
        argument,
        "--skip" | "--test-threads" | "--format" | "--color" | "--shuffle-seed" | "--tags"
    )
}

fn attached_harness_value(argument: &str) -> Option<(&str, &str)> {
    for option in [
        "--skip",
        "--test-threads",
        "--format",
        "--color",
        "--shuffle-seed",
        "--tags",
    ] {
        if let Some(value) = argument.strip_prefix(option).and_then(|tail| tail.strip_prefix('=')) {
            return Some((option, value));
        }
    }
    None
}

fn ensure_harness_option_allowed(dialect: HarnessDialect, option: &str) -> Result<(), CargoSelectionError> {
    if option == "--tags" && dialect != HarnessDialect::Custom {
        Err(CargoSelectionError::UnknownHarnessOption {
            option: "--tags".to_owned(),
        })
    } else {
        Ok(())
    }
}

fn record_harness_value<'a>(
    selection: &mut CommandSelection<'a>,
    option: &str,
    value: &'a str,
) -> Result<(), CargoSelectionError> {
    if value.is_empty() {
        return Err(CargoSelectionError::EmptyOptionValue {
            owner: "libtest",
            option: option.to_owned(),
        });
    }
    match option {
        "--skip" => record_skip(&mut selection.skips, value),
        "--test-threads" => set_value(&mut selection.test_threads, value, option),
        "--format" => set_value(&mut selection.format, value, option),
        "--color" => set_value(&mut selection.color, value, option),
        "--shuffle-seed" => set_value(&mut selection.shuffle_seed, value, option),
        "--tags" => set_value(&mut selection.tags, value, option),
        _ => Err(CargoSelectionError::UnconsumedValueOption {
            owner: "libtest",
            option: option.to_owned(),
        }),
    }
}

fn record_skip<'a>(skips: &mut Vec<&'a str>, value: &'a str) -> Result<(), CargoSelectionError> {
    if skips.contains(&value) {
        Err(CargoSelectionError::DuplicateSkip {
            skip: value.to_owned(),
        })
    } else {
        skips.push(value);
        Ok(())
    }
}

fn record_filter<'a>(
    selection: &mut CommandSelection<'a>,
    filter: &'a str,
    before_harness: bool,
) -> Result<(), CargoSelectionError> {
    if filter.is_empty() {
        return Err(CargoSelectionError::EmptyPositionalFilter);
    }
    if selection.filters.contains(&filter) {
        return Err(CargoSelectionError::DuplicatePositionalFilter {
            filter: filter.to_owned(),
        });
    }
    if before_harness && selection.filter_before_harness {
        return Err(CargoSelectionError::MultiplePositionalFilters {
            first: selection.filters[0].to_owned(),
            second: filter.to_owned(),
        });
    }
    selection.filters.push(filter);
    selection.filter_before_harness |= before_harness;
    Ok(())
}

fn validate_conflicts(selection: &CommandSelection<'_>) -> Result<(), CargoSelectionError> {
    let cargo = &selection.cargo;
    if cargo.workspace && cargo.all_packages {
        return Err(CargoSelectionError::WorkspaceAndAllConflict);
    }
    if cargo.no_default_features && cargo.all_features {
        return Err(CargoSelectionError::NoDefaultAndAllFeaturesConflict);
    }
    if !cargo.packages.is_empty() && (cargo.workspace || cargo.all_packages || !cargo.excludes.is_empty()) {
        return Err(CargoSelectionError::PackageWithWorkspaceOrExcludeConflict);
    }
    if !cargo.excludes.is_empty() && !cargo.workspace && !cargo.all_packages {
        return Err(CargoSelectionError::ExcludeRequiresWorkspace);
    }
    if cargo.release && cargo.profile.is_some() {
        return Err(CargoSelectionError::ReleaseAndProfileConflict);
    }
    if cargo.quiet && cargo.verbose {
        return Err(CargoSelectionError::QuietAndVerboseConflict);
    }
    if selection.ignored_only && selection.include_ignored {
        return Err(CargoSelectionError::IgnoredFlagsConflict);
    }
    if cargo.targets.contains(&CargoTargetSelector::Doc) && cargo.targets.len() != 1 {
        return Err(CargoSelectionError::DocCombinedWithOtherTarget);
    }
    if cargo.targets.contains(&CargoTargetSelector::Doc) && cargo.execution_flags.contains(&"--no-run") {
        return Err(CargoSelectionError::DocCombinedWithNoRun);
    }
    let fixing = cargo.execution_flags.contains(&"--fix");
    if !fixing
        && cargo
            .execution_flags
            .iter()
            .any(|flag| matches!(*flag, "--allow-dirty" | "--allow-staged"))
    {
        return Err(CargoSelectionError::ClippyCleanlinessRequiresFix);
    }
    Ok(())
}

fn push_target<'a>(
    selection: &mut CargoCommandSelection<'a>,
    target: CargoTargetSelector<'a>,
    option: &str,
) -> Result<(), CargoSelectionError> {
    if selection.targets.contains(&target) {
        Err(CargoSelectionError::DuplicateTargetSelector {
            option: option.to_owned(),
        })
    } else {
        selection.targets.push(target);
        Ok(())
    }
}

fn push_unique<'a>(values: &mut Vec<&'a str>, value: &'a str, option: &str) -> Result<(), CargoSelectionError> {
    if values.contains(&value) {
        Err(CargoSelectionError::DuplicateOptionValue {
            option: option.to_owned(),
            value: value.to_owned(),
        })
    } else {
        values.push(value);
        Ok(())
    }
}

fn set_value<'a>(field: &mut Option<&'a str>, value: &'a str, option: &str) -> Result<(), CargoSelectionError> {
    if let Some(previous) = field.replace(value) {
        Err(CargoSelectionError::ConflictingOptionValues {
            option: option.to_owned(),
            previous: previous.to_owned(),
            value: value.to_owned(),
        })
    } else {
        Ok(())
    }
}

fn set_flag(field: &mut bool, flag: &str, owner: &'static str) -> Result<(), CargoSelectionError> {
    if std::mem::replace(field, true) {
        Err(CargoSelectionError::DuplicateFlag {
            owner,
            flag: flag.to_owned(),
        })
    } else {
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/cargo_selection/command/mod.rs"]
mod tests;
