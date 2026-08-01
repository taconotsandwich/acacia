use std::{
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
        gpu_shell_steps, gpu_steps, input_steps, linux_steps, mac_steps, physics_steps,
        quality_steps, release_steps, replay_steps, tilemap_steps, ui_doc_steps, ui_linux_steps,
        ui_mac_steps, viewport_steps,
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
    Acceptance,
    CoreClr,
    Gpu,
    GpuRuntime,
    GpuReadback,
    GpuShell,
    UiLinux,
    UiMac,
    Dogfood,
    DogfoodRuntime,
    FeatureIsolation,
    Release,
    Quality,
    Mac,
    Linux,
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
        Self::Acceptance,
        Self::CoreClr,
        Self::Gpu,
        Self::GpuRuntime,
        Self::GpuReadback,
        Self::GpuShell,
        Self::UiLinux,
        Self::UiMac,
        Self::Dogfood,
        Self::DogfoodRuntime,
        Self::FeatureIsolation,
        Self::Release,
        Self::Quality,
        Self::Mac,
        Self::Linux,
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
            "acceptance" => Ok(Self::Acceptance),
            "coreclr" => Ok(Self::CoreClr),
            "gpu" => Ok(Self::Gpu),
            "gpu-runtime" => Ok(Self::GpuRuntime),
            "gpu-readback" => Ok(Self::GpuReadback),
            "gpu-shell" => Ok(Self::GpuShell),
            "ui-linux" => Ok(Self::UiLinux),
            "ui-mac" => Ok(Self::UiMac),
            "dogfood" => Ok(Self::Dogfood),
            "dogfood-runtime" => Ok(Self::DogfoodRuntime),
            "feature-isolation" => Ok(Self::FeatureIsolation),
            "release" => Ok(Self::Release),
            "quality" => Ok(Self::Quality),
            "mac" => Ok(Self::Mac),
            "linux" => Ok(Self::Linux),
            "all" => Ok(Self::AllAvailable),
            other => Err(format!(
                "unknown check tier '{other}' (expected fast, editor, replay, ui-doc, input, viewport, tilemap, physics, acceptance, coreclr, gpu, gpu-runtime, gpu-readback, gpu-shell, ui-linux, ui-mac, dogfood, dogfood-runtime, feature-isolation, release, quality, mac, linux, or all)"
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
            Self::Acceptance => "acceptance",
            Self::CoreClr => "coreclr",
            Self::Gpu => "gpu",
            Self::GpuRuntime => "gpu-runtime",
            Self::GpuReadback => "gpu-readback",
            Self::GpuShell => "gpu-shell",
            Self::UiLinux => "ui-linux",
            Self::UiMac => "ui-mac",
            Self::Dogfood => "dogfood",
            Self::DogfoodRuntime => "dogfood-runtime",
            Self::FeatureIsolation => "feature-isolation",
            Self::Release => "release",
            Self::Quality => "quality",
            Self::Mac => "mac",
            Self::Linux => "linux",
            Self::AllAvailable => "all",
        }
    }

    pub(crate) fn is_aggregate(self) -> bool {
        matches!(self, Self::Mac | Self::Linux | Self::AllAvailable)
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
            Self::Acceptance => "Deterministic acceptance scenario checks",
            Self::CoreClr => "Managed runtime loading and injection checks",
            Self::Gpu => "All focused GPU checks",
            Self::GpuRuntime => "GPU runtime initialization checks",
            Self::GpuReadback => "GPU render readback checks",
            Self::GpuShell => "GPU editor shell checks",
            Self::UiLinux => "Linux graphical editor checks",
            Self::UiMac => "macOS graphical editor checks",
            Self::Dogfood => "Backend conformance dogfood checks",
            Self::DogfoodRuntime => "Managed dogfood runtime checks",
            Self::FeatureIsolation => "Single-feature build isolation checks",
            Self::Release => "Release build and bundle contract checks",
            Self::Quality => "Dependency-boundary, warnings, and supply-chain gates",
            Self::Mac => "macOS aggregate requiring its native host evidence",
            Self::Linux => "Linux aggregate requiring its native host evidence",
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
            Self::Acceptance => acceptance_steps(),
            Self::CoreClr => coreclr_steps(),
            Self::Gpu => gpu_steps(),
            Self::GpuRuntime => gpu_runtime_steps(),
            Self::GpuReadback => gpu_readback_steps(),
            Self::GpuShell => gpu_shell_steps(),
            Self::UiLinux => ui_linux_steps(),
            Self::UiMac => ui_mac_steps(),
            Self::Dogfood => dogfood_steps(),
            Self::DogfoodRuntime => dogfood_runtime_steps(),
            Self::FeatureIsolation => feature_isolation_steps(),
            Self::Release => release_steps(),
            Self::Quality => quality_steps(),
            Self::Mac => mac_steps(),
            Self::Linux => linux_steps(),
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct VerifyOptions {
    pub(crate) tier: VerifyTier,
    pub(crate) mode: VerifyMode,
    pub(crate) keep_going: bool,
    pub(crate) all: bool,
    pub(crate) no_cache: bool,
    pub(crate) no_prewarm: bool,
    pub(crate) json: bool,
    pub(crate) help: bool,
    pub(crate) only: Vec<String>,
    pub(crate) skip: Vec<String>,
    pub(crate) timeout_override: Option<Duration>,
    pub(crate) log_dir: Option<PathBuf>,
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

impl Default for VerifyOptions {
    fn default() -> Self {
        Self {
            tier: VerifyTier::Fast,
            mode: VerifyMode::Check,
            keep_going: false,
            all: false,
            no_cache: false,
            no_prewarm: false,
            json: false,
            help: false,
            only: Vec::new(),
            skip: Vec::new(),
            timeout_override: None,
            log_dir: None,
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
        let mut options = Self {
            mode,
            ..Self::default()
        };
        let mut has_explicit_tier = false;
        let mut index = 0;
        while index < args.len() {
            let arg = &args[index];
            match arg.as_str() {
                "--" => {}
                "--keep-going" if mode == VerifyMode::Check => options.keep_going = true,
                // The tier named "all" is positional; this flag is the cache bypass.
                "--all" if mode == VerifyMode::Check => options.all = true,
                "--no-cache" if mode == VerifyMode::Check => options.no_cache = true,
                "--no-prewarm" if mode == VerifyMode::Check => options.no_prewarm = true,
                "--json" => options.json = true,
                "-h" | "--help" => options.help = true,
                "--only" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--only requires a step-ID substring".to_string())?;
                    options.only.push(value.to_string());
                }
                "--skip" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--skip requires a step-ID substring".to_string())?;
                    options.skip.push(value.to_string());
                }
                "--timeout" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--timeout requires seconds".to_string())?;
                    options.timeout_override = Some(parse_timeout(value)?);
                }
                "--log-dir" if mode == VerifyMode::Check => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--log-dir requires a path".to_string())?;
                    options.log_dir = Some(PathBuf::from(value));
                }
                value if value.starts_with("--only=") => {
                    options.only.push(value["--only=".len()..].to_string());
                }
                value if value.starts_with("--skip=") => {
                    options.skip.push(value["--skip=".len()..].to_string());
                }
                value if value.starts_with("--timeout=") => {
                    options.timeout_override = Some(parse_timeout(&value["--timeout=".len()..])?);
                }
                value if mode == VerifyMode::Check && value.starts_with("--log-dir=") => {
                    options.log_dir = Some(PathBuf::from(&value["--log-dir=".len()..]));
                }
                value if !value.starts_with('-') => {
                    if has_explicit_tier {
                        return Err(format!(
                            "{} accepts at most one tier; unexpected '{value}'",
                            mode.name()
                        ));
                    }
                    options.tier = VerifyTier::parse(value)?;
                    has_explicit_tier = true;
                }
                other => return Err(format!("unknown {} option '{other}'", mode.name())),
            }
            index += 1;
        }
        Ok(options)
    }

    pub(super) fn effective_timeout(&self, step: &Step) -> Duration {
        self.timeout_override.unwrap_or(step.timeout)
    }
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
        "host": super::evidence::current_host_triple(),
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
