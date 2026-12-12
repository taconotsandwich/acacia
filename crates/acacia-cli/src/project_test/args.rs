use std::{path::PathBuf, time::Duration};

use acacia_test::{TestGpuAdapter, TestHost, TestPresentation};
use acacia_test_runner::{TestRunRequest, TestRuntime, TestSuite, TestTarget};
use clap::{Args, Subcommand, ValueEnum};

#[derive(Debug, Subcommand)]
pub enum TestAction {
    #[command(hide = true)]
    Build(BuildArgs),
    /// List registered engine and Cargo Rust script tests.
    List(ListArgs),
    /// Run selected tests in isolated sessions. Failures return a nonzero exit code.
    Run(RunArgs),
}

impl TestAction {
    pub(super) fn build_timeout(&self) -> Duration {
        match self {
            Self::Build(args) => Duration::from_millis(args.build_timeout_ms),
            Self::List(args) => Duration::from_secs(args.selection.build_timeout_secs),
            Self::Run(args) => Duration::from_secs(args.selection.build_timeout_secs),
        }
    }
}

#[derive(Debug, Args)]
pub struct BuildArgs {
    #[arg(long, hide = true)]
    pub cancel_on_stdin_close: bool,
    #[arg(long, default_value_t = 1_800_000, value_parser = clap::value_parser!(u64).range(1..))]
    pub build_timeout_ms: u64,
    #[arg(long, default_value = ".")]
    pub project: PathBuf,
    #[arg(long, value_parser = parse_host, default_value = "app")]
    pub host: TestHost,
    #[arg(long, default_value = "native")]
    pub target: TestTarget,
    #[arg(long = "managed-runtime", default_value = "default")]
    pub runtime: TestRuntime,
}

#[derive(Debug, Args)]
pub struct Selection {
    /// Maximum seconds per project image build, separate from authored case timeouts.
    #[arg(long, default_value_t = 1800, value_parser = clap::value_parser!(u64).range(1..))]
    pub build_timeout_secs: u64,
    /// Project directory containing acacia.toml.
    #[arg(long, default_value = ".")]
    pub project: PathBuf,
    /// Select one suite: cargo (Rust script crate Cargo tests) or engine. Both when omitted.
    #[arg(long, value_parser = parse_suite)]
    pub suite: Option<TestSuite>,
    /// Select names or stable IDs containing this text (case-sensitive).
    #[arg(long)]
    pub filter: Option<String>,
    /// Require this tag. Repeat to require every specified tag.
    #[arg(long = "tag")]
    pub tags: Vec<String>,
    /// Select an exact stable ID. Repeat to select several tests.
    #[arg(long = "id")]
    pub ids: Vec<String>,
}

impl Selection {
    pub(super) fn into_request(self) -> TestRunRequest {
        TestRunRequest {
            suite: self.suite.unwrap_or(TestSuite::All),
            filter: self.filter,
            tags: self.tags,
            ids: self.ids,
            ..TestRunRequest::new(self.project)
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum OutputFormat {
    Human,
    Json,
    Jsonl,
}

#[derive(Debug, Args)]
pub struct ListArgs {
    #[command(flatten)]
    pub selection: Selection,
    /// Output a table, JSON descriptor array, or one JSON descriptor per line.
    #[arg(long, value_enum, default_value = "human")]
    pub format: OutputFormat,
}

#[derive(Debug, Args)]
pub struct RunArgs {
    #[command(flatten)]
    pub selection: Selection,
    /// Override the authored execution host.
    #[arg(long, value_parser = parse_host)]
    pub host: Option<TestHost>,
    /// Execution target. Web and mobile targets use the packaged Player host.
    #[arg(long, default_value = "native")]
    pub target: TestTarget,
    /// Managed Player runtime; an explicit selection uses a release build.
    #[arg(long = "managed-runtime", default_value = "default")]
    pub runtime: TestRuntime,
    /// Android serial or iOS simulator UDID; required if several devices match.
    #[arg(long)]
    pub device: Option<String>,
    /// Grant microphone access after each mobile test app install; requires --device.
    #[arg(long, requires = "device")]
    pub grant_microphone: bool,
    /// Override the authored presentation mode.
    #[arg(long, value_parser = parse_presentation)]
    pub presentation: Option<TestPresentation>,
    /// Require a hardware or software GPU adapter; unavailable adapters fail the case.
    #[arg(long, value_parser = parse_gpu_adapter)]
    pub gpu_adapter: Option<TestGpuAdapter>,
    /// Artifact directory. Defaults to caches/test-results/<run-id> in the project.
    #[arg(long)]
    pub artifact_root: Option<PathBuf>,
    /// Output progress and a summary, a final JSON report, or streamed JSON events.
    #[arg(long, value_enum, default_value = "human")]
    pub format: OutputFormat,
    /// Also save the final JSON report at this path.
    #[arg(long)]
    pub json_report: Option<PathBuf>,
    /// Also save the final JUnit XML report at this path.
    #[arg(long)]
    pub junit_report: Option<PathBuf>,
    /// ValidationCatalog JSON file whose required contracts must have passing Covers cases.
    #[arg(long)]
    pub contracts: Option<PathBuf>,
    /// Save contract claim coverage here. Defaults to <artifact-root>/coverage.json.
    #[arg(long, requires = "contracts")]
    pub coverage_report: Option<PathBuf>,
    /// Explicitly create or replace authored selected-state snapshot baselines.
    #[arg(long)]
    pub update_baselines: bool,
}

fn parse_host(value: &str) -> Result<TestHost, String> {
    match value {
        "app" => Ok(TestHost::App),
        "editor" => Ok(TestHost::Editor),
        "player" => Ok(TestHost::Player),
        _ => Err("host must be app, editor, or player".to_owned()),
    }
}

fn parse_presentation(value: &str) -> Result<TestPresentation, String> {
    match value {
        "headless" => Ok(TestPresentation::Headless),
        "offscreen" => Ok(TestPresentation::Offscreen),
        "windowed" => Ok(TestPresentation::Windowed),
        _ => Err("presentation must be headless, offscreen, or windowed".to_owned()),
    }
}

fn parse_gpu_adapter(value: &str) -> Result<TestGpuAdapter, String> {
    match value {
        "hardware" => Ok(TestGpuAdapter::Hardware),
        "software" => Ok(TestGpuAdapter::Software),
        _ => Err("GPU adapter must be hardware or software".to_owned()),
    }
}

fn parse_suite(value: &str) -> Result<TestSuite, String> {
    match value {
        "cargo" => Ok(TestSuite::Cargo),
        "engine" => Ok(TestSuite::Engine),
        _ => Err("suite must be cargo or engine".to_owned()),
    }
}
