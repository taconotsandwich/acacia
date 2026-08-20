#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CargoSelectionCommand {
    Test,
    Check,
    Build,
    Clippy,
}
impl CargoSelectionCommand {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Test => "test",
            Self::Check => "check",
            Self::Build => "build",
            Self::Clippy => "clippy",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum CargoTargetSelector<'a> {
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
pub(crate) struct CargoCommandSelection<'a> {
    pub(crate) packages: Vec<&'a str>,
    pub(crate) workspace: bool,
    pub(crate) all_packages: bool,
    pub(crate) excludes: Vec<&'a str>,
    pub(crate) features: Vec<&'a str>,
    pub(crate) targets: Vec<CargoTargetSelector<'a>>,
    pub(crate) no_default_features: bool,
    pub(crate) all_features: bool,
    pub(crate) manifest_path: Option<&'a str>,
    pub(crate) target: Option<&'a str>,
    pub(crate) target_dir: Option<&'a str>,
    pub(crate) configs: Vec<&'a str>,
    pub(crate) lockfile_path: Option<&'a str>,
    pub(crate) unstable_options: Vec<&'a str>,
    pub(crate) profile: Option<&'a str>,
    pub(crate) jobs: Option<&'a str>,
    pub(crate) color: Option<&'a str>,
    pub(crate) message_format: Option<&'a str>,
    pub(crate) release: bool,
    pub(crate) quiet: bool,
    pub(crate) verbose: bool,
    pub(crate) execution_flags: Vec<&'a str>,
}
#[derive(Debug, Default)]
pub(crate) struct CommandSelection<'a> {
    pub(crate) cargo: CargoCommandSelection<'a>,
    pub(crate) filter: Option<&'a str>,
    pub(crate) filter_before_harness: bool,
    pub(crate) exact: bool,
    pub(crate) ignored_only: bool,
    pub(crate) include_ignored: bool,
    pub(crate) skips: Vec<&'a str>,
    test_threads: Option<&'a str>,
    format: Option<&'a str>,
    color: Option<&'a str>,
    shuffle_seed: Option<&'a str>,
    tags: Option<&'a str>,
    nocapture: bool,
}

pub(crate) fn command_selection<'a>(args: &[&'a str]) -> Result<CommandSelection<'a>, String> {
    command_selection_with_dialect(CargoSelectionCommand::Test, args, HarnessDialect::Libtest)
}

pub(crate) fn custom_harness_command_selection<'a>(
    args: &[&'a str],
) -> Result<CommandSelection<'a>, String> {
    command_selection_with_dialect(CargoSelectionCommand::Test, args, HarnessDialect::Custom)
}

pub(crate) fn cargo_command_selection<'a>(
    command: CargoSelectionCommand,
    args: &[&'a str],
) -> Result<CommandSelection<'a>, String> {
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
) -> Result<CommandSelection<'a>, String> {
    if args.first().copied() != Some(command.name()) {
        return Err(format!(
            "Cargo selection expected `{}`, found {:?}",
            command.name(),
            args.first()
        ));
    }
    let separators = args
        .iter()
        .enumerate()
        .filter_map(|(index, arg)| (*arg == "--").then_some(index))
        .collect::<Vec<_>>();
    if separators.len() > 1 {
        return Err("Cargo command contains duplicate `--` separators".to_owned());
    }

    let split = separators.first().copied().unwrap_or(args.len());
    let mut selection = CommandSelection::default();
    parse_cargo_args(
        command,
        args.get(1..split).unwrap_or_default(),
        &mut selection,
    )?;
    if split < args.len() {
        if command != CargoSelectionCommand::Test {
            return Err(format!(
                "Cargo `{}` selection does not allow arguments after `--`",
                command.name()
            ));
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
) -> Result<(), String> {
    let mut index = 0;
    while index < args.len() {
        let argument = args[index];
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
            return Err(format!(
                "libtest harness option `{argument}` must appear after `--`"
            ));
        }
        if argument.starts_with('-') {
            return Err(format!(
                "Cargo `{}` command uses unparsed Cargo option `{argument}`",
                command.name()
            ));
        }
        if command != CargoSelectionCommand::Test {
            return Err(format!(
                "Cargo `{}` command contains stray positional token `{argument}`",
                command.name()
            ));
        }
        record_filter(selection, argument, true)?;
        index += 1;
    }
    Ok(())
}

fn parse_harness_args<'a>(
    args: &[&'a str],
    dialect: HarnessDialect,
    selection: &mut CommandSelection<'a>,
) -> Result<(), String> {
    let mut index = 0;
    while index < args.len() {
        let argument = args[index];
        if dialect == HarnessDialect::Custom
            && argument != "--tags"
            && !argument.starts_with("--tags=")
        {
            return Err(format!(
                "custom harness uses unknown or unmodeled option `{argument}`"
            ));
        }
        if let Some((option, value)) = attached_harness_value(argument) {
            ensure_harness_option_allowed(dialect, option)?;
            record_harness_value(selection, option, value)?;
            index += 1;
            continue;
        }
        if is_harness_value_option(argument) {
            ensure_harness_option_allowed(dialect, argument)?;
            let value = required_value(args, index, argument, "libtest")?;
            record_harness_value(selection, argument, value)?;
            index += 2;
            continue;
        }
        match argument {
            "--exact" => set_flag(&mut selection.exact, "--exact", "libtest")?,
            "--ignored" => set_flag(&mut selection.ignored_only, "--ignored", "libtest")?,
            "--include-ignored" => set_flag(
                &mut selection.include_ignored,
                "--include-ignored",
                "libtest",
            )?,
            "--nocapture" => set_flag(&mut selection.nocapture, "--nocapture", "libtest")?,
            "--bench" | "--exclude-should-panic" => {
                return Err(format!(
                    "libtest command uses unmodeled harness selection mode `{argument}`"
                ));
            }
            "--logfile" | "-Z" => {
                return Err(format!(
                    "libtest command uses unmodeled harness output mode `{argument}`"
                ));
            }
            _ if argument.starts_with("--bench=")
                || argument.starts_with("--exclude-should-panic=") =>
            {
                return Err(format!(
                    "libtest command uses unmodeled harness selection mode `{argument}`"
                ));
            }
            _ if argument.starts_with("--logfile=")
                || (argument.starts_with("-Z") && argument.len() > 2) =>
            {
                return Err(format!(
                    "libtest command uses unmodeled harness output mode `{argument}`"
                ));
            }
            _ if argument.starts_with('-') => {
                return Err(format!(
                    "libtest command uses unknown or unmodeled harness option `{argument}`"
                ));
            }
            _ => record_filter(selection, argument, false)?,
        }
        index += 1;
    }
    Ok(())
}

fn required_value<'a>(
    args: &[&'a str],
    index: usize,
    option: &str,
    owner: &str,
) -> Result<&'a str, String> {
    let Some(value) = args.get(index + 1).copied() else {
        return Err(format!("{owner} option `{option}` is missing a value"));
    };
    if value.is_empty() || value.starts_with('-') {
        return Err(format!("{owner} option `{option}` has an invalid value"));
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
        if let Some(value) = argument
            .strip_prefix(option)
            .and_then(|tail| tail.strip_prefix('='))
        {
            return Some((option, value));
        }
    }
    for option in ["-p", "-F", "-j", "-Z"] {
        if let Some(value) = argument
            .strip_prefix(option)
            .filter(|value| !value.is_empty())
        {
            return Some((option, value.strip_prefix('=').unwrap_or(value)));
        }
    }
    None
}

fn ensure_option_allowed(command: CargoSelectionCommand, option: &str) -> Result<(), String> {
    if is_cargo_value_option(option) {
        Ok(())
    } else {
        Err(format!(
            "Cargo `{}` command does not allow value option `{option}`",
            command.name()
        ))
    }
}

fn record_cargo_value<'a>(
    selection: &mut CargoCommandSelection<'a>,
    option: &str,
    value: &'a str,
) -> Result<(), String> {
    if value.is_empty() {
        return Err(format!("Cargo option `{option}` has an empty value"));
    }
    match option {
        "-p" | "--package" => push_unique(&mut selection.packages, value, option),
        "-F" | "--features" => push_unique(&mut selection.features, value, option),
        "--bin" => push_target(selection, CargoTargetSelector::Bin(value), option),
        "--test" => push_target(
            selection,
            CargoTargetSelector::IntegrationTest(value),
            option,
        ),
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
        _ => Err(format!("Cargo value option `{option}` was not consumed")),
    }
}

fn record_cargo_flag<'a>(
    selection: &mut CargoCommandSelection<'a>,
    command: CargoSelectionCommand,
    argument: &'a str,
) -> Result<bool, String> {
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
            return Err("Cargo `test` command does not allow `--keep-going`".to_owned());
        }
        "--no-run" | "--no-fail-fast" if command == CargoSelectionCommand::Test => {
            push_unique(&mut selection.execution_flags, argument, argument)?
        }
        "--no-deps" | "--fix" | "--allow-dirty" | "--allow-staged"
            if command == CargoSelectionCommand::Clippy =>
        {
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
        if let Some(value) = argument
            .strip_prefix(option)
            .and_then(|tail| tail.strip_prefix('='))
        {
            return Some((option, value));
        }
    }
    None
}

fn ensure_harness_option_allowed(dialect: HarnessDialect, option: &str) -> Result<(), String> {
    if option == "--tags" && dialect != HarnessDialect::Custom {
        Err("libtest command uses unknown or unmodeled harness option `--tags`".to_owned())
    } else {
        Ok(())
    }
}

fn record_harness_value<'a>(
    selection: &mut CommandSelection<'a>,
    option: &str,
    value: &'a str,
) -> Result<(), String> {
    if value.is_empty() {
        return Err(format!("libtest option `{option}` has an empty value"));
    }
    match option {
        "--skip" => record_skip(&mut selection.skips, value),
        "--test-threads" => set_value(&mut selection.test_threads, value, option),
        "--format" => set_value(&mut selection.format, value, option),
        "--color" => set_value(&mut selection.color, value, option),
        "--shuffle-seed" => set_value(&mut selection.shuffle_seed, value, option),
        "--tags" => set_value(&mut selection.tags, value, option),
        _ => Err(format!("libtest value option `{option}` was not consumed")),
    }
}

fn record_skip<'a>(skips: &mut Vec<&'a str>, value: &'a str) -> Result<(), String> {
    if skips.contains(&value) {
        Err(format!("libtest command duplicates skip `{value}`"))
    } else {
        skips.push(value);
        Ok(())
    }
}

fn record_filter<'a>(
    selection: &mut CommandSelection<'a>,
    filter: &'a str,
    before_harness: bool,
) -> Result<(), String> {
    if filter.is_empty() {
        return Err("libtest command contains an empty positional filter".to_owned());
    }
    if let Some(previous) = selection.filter.replace(filter) {
        if previous == filter {
            return Err(format!(
                "libtest command duplicates positional filter `{filter}`"
            ));
        }
        return Err(format!(
            "libtest command contains multiple positional filters `{previous}` and `{filter}`"
        ));
    }
    selection.filter_before_harness = before_harness;
    Ok(())
}

fn validate_conflicts(selection: &CommandSelection<'_>) -> Result<(), String> {
    let cargo = &selection.cargo;
    if cargo.workspace && cargo.all_packages {
        return Err("Cargo command cannot combine `--workspace` and `--all`".to_owned());
    }
    if cargo.no_default_features && cargo.all_features {
        return Err(
            "Cargo command cannot combine `--no-default-features` and `--all-features`".to_owned(),
        );
    }
    if !cargo.packages.is_empty()
        && (cargo.workspace || cargo.all_packages || !cargo.excludes.is_empty())
    {
        return Err(
            "Cargo command cannot combine exact package selection with workspace or exclusions"
                .to_owned(),
        );
    }
    if !cargo.excludes.is_empty() && !cargo.workspace && !cargo.all_packages {
        return Err("Cargo `--exclude` requires `--workspace` or `--all`".to_owned());
    }
    if cargo.release && cargo.profile.is_some() {
        return Err("Cargo command cannot combine `--release` and `--profile`".to_owned());
    }
    if cargo.quiet && cargo.verbose {
        return Err("Cargo command cannot combine quiet and verbose output".to_owned());
    }
    if selection.ignored_only && selection.include_ignored {
        return Err(
            "libtest command cannot combine `--ignored` and `--include-ignored`".to_owned(),
        );
    }
    if cargo.targets.contains(&CargoTargetSelector::Doc) && cargo.targets.len() != 1 {
        return Err("Cargo `--doc` cannot be combined with another target selector".to_owned());
    }
    if cargo.targets.contains(&CargoTargetSelector::Doc)
        && cargo.execution_flags.contains(&"--no-run")
    {
        return Err("Cargo `--doc` cannot be combined with `--no-run`".to_owned());
    }
    let fixing = cargo.execution_flags.contains(&"--fix");
    if !fixing
        && cargo
            .execution_flags
            .iter()
            .any(|flag| matches!(*flag, "--allow-dirty" | "--allow-staged"))
    {
        return Err("Cargo Clippy cleanliness overrides require `--fix`".to_owned());
    }
    Ok(())
}

fn push_target<'a>(
    selection: &mut CargoCommandSelection<'a>,
    target: CargoTargetSelector<'a>,
    option: &str,
) -> Result<(), String> {
    if selection.targets.contains(&target) {
        Err(format!(
            "Cargo command duplicates target selector `{option}`"
        ))
    } else {
        selection.targets.push(target);
        Ok(())
    }
}

fn push_unique<'a>(values: &mut Vec<&'a str>, value: &'a str, option: &str) -> Result<(), String> {
    if values.contains(&value) {
        Err(format!(
            "Cargo command duplicates `{option}` value `{value}`"
        ))
    } else {
        values.push(value);
        Ok(())
    }
}

fn set_value<'a>(field: &mut Option<&'a str>, value: &'a str, option: &str) -> Result<(), String> {
    if let Some(previous) = field.replace(value) {
        Err(format!(
            "Cargo command duplicates `{option}` values `{previous}` and `{value}`"
        ))
    } else {
        Ok(())
    }
}

fn set_flag(field: &mut bool, flag: &str, owner: &str) -> Result<(), String> {
    if std::mem::replace(field, true) {
        Err(format!("{owner} command duplicates flag `{flag}`"))
    } else {
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../../tests/verify/evidence/configuration/selection/command/mod.rs"]
mod tests;
