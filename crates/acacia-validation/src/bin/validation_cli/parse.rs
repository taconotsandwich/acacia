use std::{ffi::OsString, path::PathBuf};

use acacia_validation::EvidenceMergeMode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ValidationCommand {
    CheckStructure {
        catalog: PathBuf,
        inventory: PathBuf,
        report_only: bool,
    },
    Run {
        scope: String,
        catalog: PathBuf,
        inventory: PathBuf,
        bundle: PathBuf,
        report_only: bool,
    },
    Merge {
        bundles: Vec<PathBuf>,
        mode: EvidenceMergeMode,
        report_only: bool,
    },
    SpecDiff {
        repository: PathBuf,
        from: String,
        target: SpecTarget,
        report_only: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SpecTarget {
    Revision(String),
    Worktree(PathBuf),
}

impl ValidationCommand {
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::CheckStructure { .. } => "check-structure",
            Self::Run { .. } => "run",
            Self::Merge { .. } => "merge",
            Self::SpecDiff { .. } => "spec-diff",
        }
    }

    pub(super) fn report_only(&self) -> bool {
        match self {
            Self::CheckStructure { report_only, .. }
            | Self::Run { report_only, .. }
            | Self::Merge { report_only, .. }
            | Self::SpecDiff { report_only, .. } => *report_only,
        }
    }
}

pub(super) fn parse(args: impl IntoIterator<Item = OsString>) -> Result<ValidationCommand, String> {
    let mut args = args.into_iter();
    let subcommand = args
        .next()
        .ok_or_else(|| format!("missing validation subcommand\n{}", usage()))?;
    let subcommand = utf8_value(subcommand, "subcommand")?;
    let remaining = args.collect::<Vec<_>>();
    match subcommand.as_str() {
        "check-structure" => parse_check_structure(remaining),
        "run" => parse_run(remaining),
        "merge" => parse_merge(remaining),
        "spec-diff" => parse_spec_diff(remaining),
        _ => Err(format!(
            "unknown validation subcommand `{subcommand}`\n{}",
            usage()
        )),
    }
}

pub(super) fn usage() -> &'static str {
    "usage:\n  validation check-structure --inventory <inventory> <catalog> [--report-only]\n  validation run --scope <host> --inventory <inventory> <catalog> <bundle> [--report-only]\n  validation merge <bundles>... [--mode development|release] [--report-only]\n  validation spec-diff --repository <path> --from <revision> (--to <revision> | --worktree <path>) [--report-only]"
}

fn parse_check_structure(args: Vec<OsString>) -> Result<ValidationCommand, String> {
    let mut catalog = None;
    let mut inventory = None;
    let mut report_only = false;
    let mut index = 0;
    while index < args.len() {
        if args[index] == "--inventory" {
            if inventory.is_some() {
                return Err("check-structure repeats --inventory".to_owned());
            }
            let value = args
                .get(index + 1)
                .cloned()
                .ok_or_else(|| "check-structure --inventory requires a value".to_owned())?;
            if value.is_empty() || is_flag(&value) {
                return Err("check-structure --inventory requires a non-empty path".to_owned());
            }
            inventory = Some(PathBuf::from(value));
            index += 2;
        } else if args[index] == "--report-only" {
            set_once(&mut report_only, "--report-only")?;
            index += 1;
        } else if is_flag(&args[index]) {
            return Err(unknown_option("check-structure", &args[index]));
        } else if catalog
            .replace(PathBuf::from(args[index].clone()))
            .is_some()
        {
            return Err("check-structure accepts exactly one catalog path".to_owned());
        } else {
            index += 1;
        }
    }
    Ok(ValidationCommand::CheckStructure {
        catalog: catalog.ok_or_else(|| "check-structure requires a catalog path".to_owned())?,
        inventory: inventory
            .ok_or_else(|| "check-structure requires --inventory <path>".to_owned())?,
        report_only,
    })
}

fn parse_run(args: Vec<OsString>) -> Result<ValidationCommand, String> {
    let mut scope = None;
    let mut inventory = None;
    let mut paths = Vec::new();
    let mut report_only = false;
    let mut index = 0;
    while index < args.len() {
        if args[index] == "--scope" {
            if scope.is_some() {
                return Err("run repeats --scope".to_owned());
            }
            let value = args
                .get(index + 1)
                .cloned()
                .ok_or_else(|| "run --scope requires a value".to_owned())?;
            scope = Some(nonflag_utf8(value, "run scope")?);
            index += 2;
        } else if args[index] == "--inventory" {
            if inventory.is_some() {
                return Err("run repeats --inventory".to_owned());
            }
            let value = args
                .get(index + 1)
                .cloned()
                .ok_or_else(|| "run --inventory requires a value".to_owned())?;
            if value.is_empty() || is_flag(&value) {
                return Err("run --inventory requires a non-empty path".to_owned());
            }
            inventory = Some(PathBuf::from(value));
            index += 2;
        } else if args[index] == "--report-only" {
            set_once(&mut report_only, "--report-only")?;
            index += 1;
        } else if is_flag(&args[index]) {
            return Err(unknown_option("run", &args[index]));
        } else {
            paths.push(PathBuf::from(args[index].clone()));
            index += 1;
        }
    }
    if paths.len() != 2 {
        return Err("run requires exactly one catalog path and one bundle path".to_owned());
    }
    Ok(ValidationCommand::Run {
        scope: scope.ok_or_else(|| "run requires --scope <host>".to_owned())?,
        catalog: paths.remove(0),
        inventory: inventory.ok_or_else(|| "run requires --inventory <path>".to_owned())?,
        bundle: paths.remove(0),
        report_only,
    })
}

fn parse_merge(args: Vec<OsString>) -> Result<ValidationCommand, String> {
    let mut bundles = Vec::new();
    let mut mode = None;
    let mut report_only = false;
    let mut index = 0;
    while index < args.len() {
        if args[index] == "--mode" {
            if mode.is_some() {
                return Err("merge repeats --mode".to_owned());
            }
            let value = args
                .get(index + 1)
                .cloned()
                .ok_or_else(|| "merge --mode requires a value".to_owned())?;
            mode = Some(match utf8_value(value, "merge mode")?.as_str() {
                "development" => EvidenceMergeMode::Development,
                "release" => EvidenceMergeMode::Release,
                other => return Err(format!("unknown merge mode `{other}`")),
            });
            index += 2;
        } else if args[index] == "--report-only" {
            set_once(&mut report_only, "--report-only")?;
            index += 1;
        } else if is_flag(&args[index]) {
            return Err(unknown_option("merge", &args[index]));
        } else {
            bundles.push(PathBuf::from(args[index].clone()));
            index += 1;
        }
    }
    if bundles.is_empty() {
        return Err("merge requires at least one evidence bundle path".to_owned());
    }
    Ok(ValidationCommand::Merge {
        bundles,
        mode: mode.unwrap_or(EvidenceMergeMode::Development),
        report_only,
    })
}

fn parse_spec_diff(args: Vec<OsString>) -> Result<ValidationCommand, String> {
    let mut repository = None;
    let mut from = None;
    let mut to = None;
    let mut worktree = None;
    let mut report_only = false;
    let mut index = 0;
    while index < args.len() {
        let flag = args[index]
            .to_str()
            .ok_or_else(|| "spec-diff option is not UTF-8".to_owned())?;
        match flag {
            "--repository" => {
                set_path_value(&mut repository, &args, &mut index, flag)?;
            }
            "--from" => {
                set_text_value(&mut from, &args, &mut index, flag)?;
            }
            "--to" => {
                set_text_value(&mut to, &args, &mut index, flag)?;
            }
            "--worktree" => {
                set_path_value(&mut worktree, &args, &mut index, flag)?;
            }
            "--report-only" => {
                set_once(&mut report_only, "--report-only")?;
                index += 1;
            }
            _ => return Err(unknown_option("spec-diff", &args[index])),
        }
    }
    let target = match (to, worktree) {
        (Some(revision), None) => SpecTarget::Revision(revision),
        (None, Some(path)) => SpecTarget::Worktree(path),
        _ => {
            return Err(
                "spec-diff requires exactly one of --to <revision> or --worktree <path>".to_owned(),
            )
        }
    };
    Ok(ValidationCommand::SpecDiff {
        repository: repository
            .ok_or_else(|| "spec-diff requires --repository <path>".to_owned())?,
        from: from.ok_or_else(|| "spec-diff requires --from <revision>".to_owned())?,
        target,
        report_only,
    })
}

fn set_text_value(
    destination: &mut Option<String>,
    args: &[OsString],
    index: &mut usize,
    flag: &str,
) -> Result<(), String> {
    if destination.is_some() {
        return Err(format!("spec-diff repeats {flag}"));
    }
    let value = args
        .get(*index + 1)
        .cloned()
        .ok_or_else(|| format!("{flag} requires a value"))?;
    *destination = Some(nonflag_utf8(value, flag)?);
    *index += 2;
    Ok(())
}

fn set_path_value(
    destination: &mut Option<PathBuf>,
    args: &[OsString],
    index: &mut usize,
    flag: &str,
) -> Result<(), String> {
    if destination.is_some() {
        return Err(format!("spec-diff repeats {flag}"));
    }
    let value = args
        .get(*index + 1)
        .cloned()
        .ok_or_else(|| format!("{flag} requires a value"))?;
    if value.is_empty() || is_flag(&value) {
        return Err(format!("{flag} requires a non-empty path"));
    }
    *destination = Some(PathBuf::from(value));
    *index += 2;
    Ok(())
}

fn set_once(destination: &mut bool, flag: &str) -> Result<(), String> {
    if *destination {
        Err(format!("option {flag} was supplied more than once"))
    } else {
        *destination = true;
        Ok(())
    }
}

fn nonempty_utf8(value: OsString, label: &str) -> Result<String, String> {
    let value = utf8_value(value, label)?;
    if value.trim().is_empty() {
        Err(format!("{label} must not be empty"))
    } else {
        Ok(value)
    }
}

fn nonflag_utf8(value: OsString, label: &str) -> Result<String, String> {
    if is_flag(&value) {
        return Err(format!("{label} requires a value"));
    }
    nonempty_utf8(value, label)
}

fn utf8_value(value: OsString, label: &str) -> Result<String, String> {
    value
        .into_string()
        .map_err(|_| format!("{label} is not valid UTF-8"))
}

fn is_flag(argument: &OsString) -> bool {
    argument
        .to_str()
        .is_some_and(|value| value.starts_with('-'))
}

fn unknown_option(command: &str, argument: &OsString) -> String {
    format!(
        "{command} received unknown option `{}`",
        argument.to_string_lossy()
    )
}
