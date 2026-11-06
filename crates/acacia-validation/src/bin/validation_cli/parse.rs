use std::{ffi::OsString, path::PathBuf};

use acacia_validation::EvidenceMergeMode;
use clap::{Args, Parser, Subcommand, ValueEnum, builder::TypedValueParser};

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

pub(super) fn parse(
    args: impl IntoIterator<Item = OsString>,
) -> Result<ValidationCommand, clap::Error> {
    Cli::try_parse_from(std::iter::once(OsString::from("validation")).chain(args))
        .map(|cli| cli.command.into())
}

#[derive(Debug, Parser)]
#[command(
    name = "validation",
    version,
    about = "Gate the validation catalog, its evidence, and specification drift.",
    disable_help_subcommand = true,
    color = clap::ColorChoice::Never
)]
struct Cli {
    #[command(subcommand)]
    command: ParsedCommand,
}

#[derive(Debug, Subcommand)]
enum ParsedCommand {
    /// Check a catalog against a completeness inventory.
    CheckStructure {
        /// Completeness inventory the catalog is ratcheted against.
        #[arg(long, value_name = "inventory", value_parser = path_value())]
        inventory: PathBuf,
        /// Validation catalog to check.
        #[arg(value_name = "catalog", value_parser = path_value())]
        catalog: PathBuf,
        /// Report the verdict without failing the gate.
        #[arg(long)]
        report_only: bool,
    },
    /// Gate a catalog against one evidence bundle for one scope.
    Run {
        /// Scope the evidence must have been produced for.
        #[arg(long, value_name = "host", value_parser = text_value)]
        scope: String,
        /// Completeness inventory the catalog is ratcheted against.
        #[arg(long, value_name = "inventory", value_parser = path_value())]
        inventory: PathBuf,
        /// Validation catalog to gate.
        #[arg(value_name = "catalog", value_parser = path_value())]
        catalog: PathBuf,
        /// Evidence bundle to gate the catalog against.
        #[arg(value_name = "bundle", value_parser = path_value())]
        bundle: PathBuf,
        /// Report the verdict without failing the gate.
        #[arg(long)]
        report_only: bool,
    },
    /// Merge evidence bundles into a single bundle set.
    Merge {
        /// Evidence bundles to merge.
        #[arg(value_name = "bundles", required = true, value_parser = path_value())]
        bundles: Vec<PathBuf>,
        /// Strictness the merged set is held to.
        #[arg(long, value_name = "mode", default_value = "development")]
        mode: ParsedMergeMode,
        /// Report the verdict without failing the gate.
        #[arg(long)]
        report_only: bool,
    },
    /// Report specification candidates that changed since a revision.
    SpecDiff(SpecDiffArgs),
}

#[derive(Debug, Args)]
struct SpecDiffArgs {
    /// Repository holding the specification candidates.
    #[arg(long, value_name = "path", value_parser = path_value())]
    repository: PathBuf,
    /// Revision the comparison starts from.
    #[arg(long, value_name = "revision", value_parser = text_value)]
    from: String,
    #[command(flatten)]
    target: ParsedSpecTarget,
    /// Report the verdict without failing the gate.
    #[arg(long)]
    report_only: bool,
}

// The group makes clap require exactly one of the two targets.
#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
struct ParsedSpecTarget {
    /// Revision to compare against.
    #[arg(long, value_name = "revision", value_parser = text_value)]
    to: Option<String>,
    /// Worktree to compare against.
    #[arg(long, value_name = "path", value_parser = path_value())]
    worktree: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum ParsedMergeMode {
    Development,
    Release,
}

impl From<ParsedCommand> for ValidationCommand {
    fn from(command: ParsedCommand) -> Self {
        match command {
            ParsedCommand::CheckStructure {
                inventory,
                catalog,
                report_only,
            } => Self::CheckStructure {
                catalog,
                inventory,
                report_only,
            },
            ParsedCommand::Run {
                scope,
                inventory,
                catalog,
                bundle,
                report_only,
            } => Self::Run {
                scope,
                catalog,
                inventory,
                bundle,
                report_only,
            },
            ParsedCommand::Merge {
                bundles,
                mode,
                report_only,
            } => Self::Merge {
                bundles,
                mode: mode.into(),
                report_only,
            },
            ParsedCommand::SpecDiff(arguments) => Self::SpecDiff {
                repository: arguments.repository,
                from: arguments.from,
                target: arguments.target.into(),
                report_only: arguments.report_only,
            },
        }
    }
}

impl From<ParsedSpecTarget> for SpecTarget {
    fn from(target: ParsedSpecTarget) -> Self {
        match (target.to, target.worktree) {
            (Some(revision), None) => Self::Revision(revision),
            (None, Some(path)) => Self::Worktree(path),
            _ => unreachable!("the clap group admits exactly one spec-diff target"),
        }
    }
}

impl From<ParsedMergeMode> for EvidenceMergeMode {
    fn from(mode: ParsedMergeMode) -> Self {
        match mode {
            ParsedMergeMode::Development => Self::Development,
            ParsedMergeMode::Release => Self::Release,
        }
    }
}

/// Accepts any non-empty path, including one that is not valid UTF-8.
fn path_value() -> impl TypedValueParser<Value = PathBuf> {
    clap::builder::OsStringValueParser::new().try_map(|value: OsString| {
        if value.is_empty() {
            Err("path must not be empty")
        } else {
            Ok(PathBuf::from(value))
        }
    })
}

fn text_value(value: &str) -> Result<String, &'static str> {
    if value.trim().is_empty() {
        Err("value must not be empty")
    } else {
        Ok(value.to_owned())
    }
}
