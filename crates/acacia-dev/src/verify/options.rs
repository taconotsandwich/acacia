use std::{
    num::NonZeroUsize,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::{json, Value};

use super::{
    schedule::step_schedules,
    step::Step,
    verify_steps::{
        acceptance_steps, all_steps, coreclr_steps, dogfood_runtime_steps, dogfood_steps,
        editor_steps, fast_steps, feature_isolation_steps, gpu_readback_steps, gpu_runtime_steps,
        gpu_shell_steps, gpu_software_steps, gpu_steps, input_steps, linux_steps, mac_steps,
        macro_diagnostics_steps, packed_player_steps, physics_steps, project_test_steps,
        quality_steps, release_steps, replay_steps, tilemap_steps, ui_doc_steps, ui_linux_steps,
        ui_mac_steps, viewport_steps, windows_steps,
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum VerifyTier {
    Fast,
    Editor,
    Replay,
    UiDoc,
    Input,
    Viewport,
    Tilemap,
    Physics,
    PackedPlayer,
    TestFramework,
    Acceptance,
    CoreClr,
    Gpu,
    GpuSoftware,
    GpuRuntime,
    GpuReadback,
    GpuShell,
    UiLinux,
    UiMac,
    Dogfood,
    DogfoodRuntime,
    FeatureIsolation,
    MacroDiagnostics,
    Release,
    Quality,
    Mac,
    Linux,
    Windows,
    AllAvailable,
}

impl VerifyTier {
    pub(crate) const ALL: &'static [Self] = &[
        Self::Fast,
        Self::Editor,
        Self::Replay,
        Self::UiDoc,
        Self::Input,
        Self::Viewport,
        Self::Tilemap,
        Self::Physics,
        Self::PackedPlayer,
        Self::TestFramework,
        Self::Acceptance,
        Self::CoreClr,
        Self::Gpu,
        Self::GpuSoftware,
        Self::GpuRuntime,
        Self::GpuReadback,
        Self::GpuShell,
        Self::UiLinux,
        Self::UiMac,
        Self::Dogfood,
        Self::DogfoodRuntime,
        Self::FeatureIsolation,
        Self::MacroDiagnostics,
        Self::Release,
        Self::Quality,
        Self::Mac,
        Self::Linux,
        Self::Windows,
        Self::AllAvailable,
    ];

    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        match value {
            "fast" => Ok(Self::Fast),
            "editor" => Ok(Self::Editor),
            "replay" => Ok(Self::Replay),
            "ui-doc" => Ok(Self::UiDoc),
            "input" => Ok(Self::Input),
            "viewport" => Ok(Self::Viewport),
            "tilemap" => Ok(Self::Tilemap),
            "physics" => Ok(Self::Physics),
            "packed-player" => Ok(Self::PackedPlayer),
            "test-framework" => Ok(Self::TestFramework),
            "acceptance" => Ok(Self::Acceptance),
            "coreclr" => Ok(Self::CoreClr),
            "gpu" => Ok(Self::Gpu),
            "gpu-software" => Ok(Self::GpuSoftware),
            "gpu-runtime" => Ok(Self::GpuRuntime),
            "gpu-readback" => Ok(Self::GpuReadback),
            "gpu-shell" => Ok(Self::GpuShell),
            "ui-linux" => Ok(Self::UiLinux),
            "ui-mac" => Ok(Self::UiMac),
            "dogfood" => Ok(Self::Dogfood),
            "dogfood-runtime" => Ok(Self::DogfoodRuntime),
            "feature-isolation" => Ok(Self::FeatureIsolation),
            "macro-diagnostics" => Ok(Self::MacroDiagnostics),
            "release" => Ok(Self::Release),
            "quality" => Ok(Self::Quality),
            "mac" => Ok(Self::Mac),
            "linux" => Ok(Self::Linux),
            "windows" => Ok(Self::Windows),
            "all" => Ok(Self::AllAvailable),
            other => Err(format!(
                "unknown check tier '{other}' (expected fast, editor, replay, ui-doc, input, viewport, tilemap, physics, packed-player, test-framework, acceptance, coreclr, gpu, gpu-software, gpu-runtime, gpu-readback, gpu-shell, ui-linux, ui-mac, dogfood, dogfood-runtime, feature-isolation, macro-diagnostics, release, quality, mac, linux, windows, or all)"
            )),
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Editor => "editor",
            Self::Replay => "replay",
            Self::UiDoc => "ui-doc",
            Self::Input => "input",
            Self::Viewport => "viewport",
            Self::Tilemap => "tilemap",
            Self::Physics => "physics",
            Self::PackedPlayer => "packed-player",
            Self::TestFramework => "test-framework",
            Self::Acceptance => "acceptance",
            Self::CoreClr => "coreclr",
            Self::Gpu => "gpu",
            Self::GpuSoftware => "gpu-software",
            Self::GpuRuntime => "gpu-runtime",
            Self::GpuReadback => "gpu-readback",
            Self::GpuShell => "gpu-shell",
            Self::UiLinux => "ui-linux",
            Self::UiMac => "ui-mac",
            Self::Dogfood => "dogfood",
            Self::DogfoodRuntime => "dogfood-runtime",
            Self::FeatureIsolation => "feature-isolation",
            Self::MacroDiagnostics => "macro-diagnostics",
            Self::Release => "release",
            Self::Quality => "quality",
            Self::Mac => "mac",
            Self::Linux => "linux",
            Self::Windows => "windows",
            Self::AllAvailable => "all",
        }
    }

    pub(crate) fn is_aggregate(self) -> bool {
        matches!(
            self,
            Self::Mac | Self::Linux | Self::Windows | Self::AllAvailable
        )
    }

    pub(super) fn description(self) -> &'static str {
        match self {
            Self::Fast => "Baseline formatting, lint, unit, and binding checks",
            Self::Editor => "Editor CLI, runtime, shell, and route checks",
            Self::Replay => "Route schema and session replay checks",
            Self::UiDoc => "UI document style and snapshot checks",
            Self::Input => "Input routes and injection checks",
            Self::Viewport => "Headless viewport model and command checks",
            Self::Tilemap => "Tilemap rendering, picking, collision, and shader checks",
            Self::Physics => "2D and 3D physics backend checks",
            Self::PackedPlayer => "Real packaged video player lifecycle check",
            Self::TestFramework => {
                "Project test SDK, lifecycle, and authored runtime qualification"
            }
            Self::Acceptance => "Deterministic acceptance scenario checks",
            Self::CoreClr => "Managed runtime loading and injection checks",
            Self::Gpu => "All focused GPU checks",
            Self::GpuSoftware => "All focused GPU checks on a software adapter",
            Self::GpuRuntime => "GPU runtime initialization checks",
            Self::GpuReadback => "GPU render readback checks",
            Self::GpuShell => "GPU editor shell checks",
            Self::UiLinux => "Linux graphical editor checks",
            Self::UiMac => "macOS graphical editor checks",
            Self::Dogfood => "Backend conformance dogfood checks",
            Self::DogfoodRuntime => "Managed dogfood runtime checks",
            Self::FeatureIsolation => "Single-feature build isolation checks",
            Self::MacroDiagnostics => "Pinned Rust compiler diagnostics for authored macros",
            Self::Release => "Release build and bundle contract checks",
            Self::Quality => "Dependency-boundary, warnings, and supply-chain gates",
            Self::Mac => "macOS aggregate requiring its native host evidence",
            Self::Linux => "Linux aggregate requiring its native host evidence",
            Self::Windows => {
                "Windows platform aggregate driven through a configured target-device runner"
            }
            Self::AllAvailable => "All checks, allowing unavailable host requirements",
        }
    }

    pub(crate) fn steps(self) -> Vec<Step> {
        match self {
            Self::Fast => fast_steps(),
            Self::Editor => editor_steps(),
            Self::Replay => replay_steps(),
            Self::UiDoc => ui_doc_steps(),
            Self::Input => input_steps(),
            Self::Viewport => viewport_steps(),
            Self::Tilemap => tilemap_steps(),
            Self::Physics => physics_steps(),
            Self::PackedPlayer => packed_player_steps(),
            Self::TestFramework => project_test_steps(),
            Self::Acceptance => acceptance_steps(),
            Self::CoreClr => coreclr_steps(),
            Self::Gpu => gpu_steps(),
            Self::GpuSoftware => gpu_software_steps(),
            Self::GpuRuntime => gpu_runtime_steps(),
            Self::GpuReadback => gpu_readback_steps(),
            Self::GpuShell => gpu_shell_steps(),
            Self::UiLinux => ui_linux_steps(),
            Self::UiMac => ui_mac_steps(),
            Self::Dogfood => dogfood_steps(),
            Self::DogfoodRuntime => dogfood_runtime_steps(),
            Self::FeatureIsolation => feature_isolation_steps(),
            Self::MacroDiagnostics => macro_diagnostics_steps(),
            Self::Release => release_steps(),
            Self::Quality => quality_steps(),
            Self::Mac => mac_steps(),
            Self::Linux => linux_steps(),
            Self::Windows => windows_steps(),
            Self::AllAvailable => all_steps(),
        }
    }

    pub(super) fn tolerates_unavailable_requirements(self) -> bool {
        self == Self::AllAvailable
    }

    pub(crate) fn host_requirement_error(self) -> Option<String> {
        match self {
            Self::Mac if !cfg!(all(target_os = "macos", target_arch = "aarch64")) => Some(
                "the mac tier requires an aarch64 macOS host so its native evidence cannot be skipped"
                    .to_string(),
            ),
            Self::Linux
                if !cfg!(all(
                    target_os = "linux",
                    target_arch = "x86_64",
                    target_env = "gnu"
                )) =>
            {
                Some(
                    "the linux tier requires an x86_64 GNU/Linux host so its native evidence cannot be skipped"
                        .to_string(),
                )
            }
            _ => None,
        }
    }
}

const VERIFY_PLAN_VALUE_OPTIONS: &[&str] = &["--only", "--skip", "--timeout", "--jobs"];
const VERIFY_CHECK_VALUE_OPTIONS: &[&str] =
    &["--only", "--skip", "--timeout", "--jobs", "--log-dir"];

#[derive(Clone, Debug, Eq, PartialEq, clap::Parser)]
#[command(
    disable_help_flag = true,
    disable_version_flag = true,
    args_override_self = true,
    color = clap::ColorChoice::Never
)]
pub(crate) struct VerifyOptions {
    #[arg(skip = VerifyTier::Fast)]
    pub(crate) tier: VerifyTier,
    #[arg(skip = VerifyMode::Check)]
    pub(crate) mode: VerifyMode,
    #[arg(long)]
    pub(crate) keep_going: bool,
    #[arg(long)]
    pub(crate) all: bool,
    #[arg(long)]
    pub(crate) no_cache: bool,
    #[arg(long)]
    pub(crate) no_prewarm: bool,
    #[arg(long)]
    pub(crate) json: bool,
    #[arg(long)]
    pub(crate) help: bool,
    #[arg(long)]
    pub(crate) only: Vec<String>,
    #[arg(long)]
    pub(crate) skip: Vec<String>,
    #[arg(long = "timeout", value_parser = parse_timeout)]
    pub(crate) timeout_override: Option<Duration>,
    #[arg(long)]
    pub(crate) jobs: Option<NonZeroUsize>,
    #[arg(skip)]
    pub(crate) log_dir: Option<PathBuf>,
    #[arg(long = "log-dir", value_name = "LOG_DIR")]
    log_dir_arg: Option<String>,
    #[arg(value_name = "TIER", value_parser = VerifyTier::parse)]
    tiers: Vec<VerifyTier>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum VerifyMode {
    Check,
    Plan,
}

impl VerifyMode {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Check => "check",
            Self::Plan => "plan",
        }
    }
}

impl VerifyOptions {
    pub(crate) fn parse(args: Vec<String>) -> Result<Self, String> {
        Self::parse_for(args, VerifyMode::Check)
    }

    pub(crate) fn parse_plan(args: Vec<String>) -> Result<Self, String> {
        Self::parse_for(args, VerifyMode::Plan)
    }

    fn parse_for(args: Vec<String>, mode: VerifyMode) -> Result<Self, String> {
        let value_options = match mode {
            VerifyMode::Check => VERIFY_CHECK_VALUE_OPTIONS,
            VerifyMode::Plan => VERIFY_PLAN_VALUE_OPTIONS,
        };
        let clap_args = acacia_dev_bundle::prepare_clap_args(&args, value_options);
        if mode == VerifyMode::Plan {
            reject_plan_check_options(&clap_args)?;
        }
        let mut options = acacia_dev_bundle::parse_clap::<Self>(mode.name(), &clap_args)?;
        let mut tiers = std::mem::take(&mut options.tiers).into_iter();
        let tier = tiers.next().unwrap_or(VerifyTier::Fast);
        if let Some(unexpected) = tiers.next() {
            return Err(format!(
                "{} accepts at most one tier; unexpected '{}'",
                mode.name(),
                unexpected.name()
            ));
        }
        options.tier = tier;
        options.mode = mode;
        options.log_dir = options.log_dir_arg.take().map(PathBuf::from);
        Ok(options)
    }

    pub(super) fn effective_timeout(&self, step: &Step) -> Duration {
        self.timeout_override.unwrap_or(step.timeout)
    }
}

fn reject_plan_check_options(args: &[String]) -> Result<(), String> {
    for arg in args {
        if ["--keep-going", "--all", "--no-cache", "--no-prewarm"]
            .iter()
            .any(|option| {
                arg == *option
                    || arg
                        .strip_prefix(*option)
                        .is_some_and(|suffix| suffix.starts_with('='))
            })
            || arg == "--log-dir"
            || arg.starts_with("--log-dir=")
        {
            return Err(format!("unknown plan option '{arg}'"));
        }
    }
    Ok(())
}

fn parse_timeout(value: &str) -> Result<Duration, String> {
    let seconds = value
        .parse::<u64>()
        .map_err(|err| format!("invalid timeout {value:?}: {err}"))?;
    if seconds == 0 {
        return Err("timeout must be at least 1 second".to_string());
    }
    Ok(Duration::from_secs(seconds))
}

pub(crate) fn filter_steps(
    steps: Vec<Step>,
    only: &[String],
    skip: &[String],
) -> Result<Vec<Step>, String> {
    let unmatched = only
        .iter()
        .filter(|filter| !steps.iter().any(|step| step_matches(step, filter)))
        .map(|filter| format!("`--only={filter}`"))
        .chain(
            skip.iter()
                .filter(|filter| !steps.iter().any(|step| step_matches(step, filter)))
                .map(|filter| format!("`--skip={filter}`")),
        )
        .collect::<Vec<_>>();
    if !unmatched.is_empty() {
        return Err(format!(
            "step filters did not match any verifier step in the catalog: {}",
            unmatched.join(", ")
        ));
    }

    let steps = steps
        .into_iter()
        .filter(|step| only.is_empty() || only.iter().any(|filter| step_matches(step, filter)))
        .filter(|step| !skip.iter().any(|filter| step_matches(step, filter)))
        .collect::<Vec<_>>();
    if steps.is_empty() {
        return Err("step filters selected no steps".to_string());
    }
    Ok(steps)
}

fn step_matches(step: &Step, filter: &str) -> bool {
    let filter = filter.to_ascii_lowercase();
    step.id.as_str().contains(&filter)
}

pub(super) fn default_log_dir(root: &Path, tier: VerifyTier) -> PathBuf {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default();
    root.join("target").join("acacia-dev").join(format!(
        "check-{}-{timestamp}-{}",
        tier.name(),
        std::process::id()
    ))
}

pub(crate) fn verify_plan_json(tier: VerifyTier, steps: &[Step], options: &VerifyOptions) -> Value {
    let schedules = step_schedules(steps);
    json!({
        "tier": tier.name(),
        "mode": options.mode.name(),
        "host": crate::cargo_target::current_host_triple(),
        "keepGoing": options.keep_going,
        "only": &options.only,
        "skip": &options.skip,
        "steps": steps.iter().zip(&schedules).map(|(step, schedule)| {
            json!({
                "id": step.id.as_str(),
                "name": step.name,
                "command": step.command_words(),
                "evidencePolicy": step.evidence_policy.to_json(),
                "display": step.display_with_timeout(options.effective_timeout(step)),
                "timeoutSeconds": options.effective_timeout(step).as_secs(),
                "requires": step.required_environment(),
                "producedArtifacts": step.produced_artifact_words(),
                "requiredArtifacts": step.required_artifact_words(),
                "dependencies": schedule.dependencies.iter()
                    .map(|index| steps[*index].id.as_str())
                    .collect::<Vec<_>>(),
                "exclusiveResources": schedule.exclusive_resources.iter()
                    .map(|resource| resource.name())
                    .collect::<Vec<_>>(),
            })
        }).collect::<Vec<_>>(),
    })
}
