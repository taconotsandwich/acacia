use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::{json, Value};

use super::{
    step::Step,
    verify_steps::{
        all_steps, android_steps, build_matrix_steps, coreclr_steps, device_smoke_steps,
        dogfood_runtime_steps, dogfood_steps, editor_steps, fast_steps, feature_isolation_steps,
        gpu_readback_steps, gpu_runtime_steps, gpu_shell_steps, gpu_steps, input_steps,
        linux_steps, mac_steps, physics_steps, release_steps, replay_steps, tilemap_steps,
        ui_doc_steps, ui_linux_steps, ui_mac_steps, viewport_steps,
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
    BuildMatrix,
    DeviceSmoke,
    Mac,
    Linux,
    Android,
    AllAvailable,
    AllStrict,
}

impl VerifyTier {
    pub(super) const ALL: &'static [Self] = &[
        Self::Fast,
        Self::Editor,
        Self::Replay,
        Self::UiDoc,
        Self::Input,
        Self::Viewport,
        Self::Tilemap,
        Self::Physics,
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
        Self::BuildMatrix,
        Self::DeviceSmoke,
        Self::Mac,
        Self::Linux,
        Self::Android,
        Self::AllAvailable,
        Self::AllStrict,
    ];

    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        match value.strip_prefix("verify-").unwrap_or(value) {
            "fast" => Ok(Self::Fast),
            "editor" => Ok(Self::Editor),
            "replay" | "session-replay" | "routes" | "route-schema" => Ok(Self::Replay),
            "ui-doc" | "ui-document" | "uidoc" | "css" => Ok(Self::UiDoc),
            "input" | "play-input" | "input-routes" => Ok(Self::Input),
            "viewport" | "viewport-model" | "canvas" => Ok(Self::Viewport),
            "tilemap" | "tilemaps" | "tiles" => Ok(Self::Tilemap),
            "physics" | "physics2d" | "physics3d" => Ok(Self::Physics),
            "coreclr" => Ok(Self::CoreClr),
            "gpu" => Ok(Self::Gpu),
            "gpu-runtime" | "runtime-gpu" => Ok(Self::GpuRuntime),
            "gpu-readback" | "readback-gpu" => Ok(Self::GpuReadback),
            "gpu-shell" | "shell-gpu" => Ok(Self::GpuShell),
            "ui-linux" | "linux-ui" | "ui" => Ok(Self::UiLinux),
            "ui-mac" | "mac-ui" | "ui-macos" | "macos-ui" => Ok(Self::UiMac),
            "dogfood" => Ok(Self::Dogfood),
            "dogfood-runtime" | "runtime-dogfood" | "chess-runtime" => Ok(Self::DogfoodRuntime),
            "feature-isolation" | "feature-isolation-builds" | "isolation" => {
                Ok(Self::FeatureIsolation)
            }
            "release" => Ok(Self::Release),
            "build-matrix" | "platform-builds" | "player-builds" => Ok(Self::BuildMatrix),
            "device-smoke" | "sim-smoke" | "simulator-smoke" => Ok(Self::DeviceSmoke),
            "mac" | "macos" => Ok(Self::Mac),
            "linux" => Ok(Self::Linux),
            "android" => Ok(Self::Android),
            "all" | "all-available" => Ok(Self::AllAvailable),
            "all-strict" => Ok(Self::AllStrict),
            other => Err(format!(
                "unknown verify tier '{other}' (expected fast, editor, replay, ui-doc, input, viewport, tilemap, physics, coreclr, gpu, gpu-runtime, gpu-readback, gpu-shell, ui-linux, ui-mac, dogfood, dogfood-runtime, feature-isolation, release, build-matrix, device-smoke, mac, linux, android, all-available, all-strict, or all)"
            )),
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Editor => "editor",
            Self::Replay => "replay",
            Self::UiDoc => "ui-doc",
            Self::Input => "input",
            Self::Viewport => "viewport",
            Self::Tilemap => "tilemap",
            Self::Physics => "physics",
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
            Self::BuildMatrix => "build-matrix",
            Self::DeviceSmoke => "device-smoke",
            Self::Mac => "mac",
            Self::Linux => "linux",
            Self::Android => "android",
            Self::AllAvailable => "all-available",
            Self::AllStrict => "all-strict",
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
            Self::BuildMatrix => build_matrix_steps(),
            Self::DeviceSmoke => device_smoke_steps(),
            Self::Mac => mac_steps(),
            Self::Linux => linux_steps(),
            Self::Android => android_steps(),
            Self::AllAvailable | Self::AllStrict => all_steps(),
        }
    }

    pub(super) fn allows_unavailable(self) -> bool {
        matches!(self, Self::AllAvailable)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct VerifyOptions {
    pub(crate) tier: VerifyTier,
    pub(crate) list: bool,
    pub(crate) dry_run: bool,
    pub(crate) keep_going: bool,
    pub(crate) json: bool,
    pub(crate) actions: bool,
    pub(crate) help: bool,
    pub(crate) only: Vec<String>,
    pub(crate) skip: Vec<String>,
    pub(crate) timeout_override: Option<Duration>,
    pub(crate) log_dir: Option<PathBuf>,
}

impl Default for VerifyOptions {
    fn default() -> Self {
        Self {
            tier: VerifyTier::Fast,
            list: false,
            dry_run: false,
            keep_going: false,
            json: false,
            actions: false,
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
        let mut options = Self::default();
        let mut index = 0;
        while index < args.len() {
            let arg = &args[index];
            match arg.as_str() {
                "--list" => options.list = true,
                "--dry-run" => options.dry_run = true,
                "--keep-going" => options.keep_going = true,
                "--json" => options.json = true,
                "--actions" => options.actions = true,
                "help" | "-h" | "--help" => options.help = true,
                "--only" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--only requires a step-name substring".to_string())?;
                    options.only.push(value.to_string());
                }
                "--skip" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--skip requires a step-name substring".to_string())?;
                    options.skip.push(value.to_string());
                }
                "--timeout" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--timeout requires seconds".to_string())?;
                    options.timeout_override = Some(parse_timeout(value)?);
                }
                "--log-dir" => {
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
                value if value.starts_with("--log-dir=") => {
                    options.log_dir = Some(PathBuf::from(&value["--log-dir=".len()..]));
                }
                value if !value.starts_with('-') => options.tier = VerifyTier::parse(value)?,
                other => return Err(format!("unknown verify option '{other}'")),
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
        return Err("verify step filters selected no steps".to_string());
    }
    Ok(steps)
}

fn step_matches(step: &Step, filter: &str) -> bool {
    let filter = filter.to_ascii_lowercase();
    step.name.to_ascii_lowercase().contains(&filter)
        || step.program.to_ascii_lowercase().contains(&filter)
        || step
            .args
            .iter()
            .any(|arg| arg.to_ascii_lowercase().contains(&filter))
}

pub(super) fn default_log_dir(root: &Path, tier: VerifyTier) -> PathBuf {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default();
    root.join("target").join("acacia-dev").join(format!(
        "verify-{}-{timestamp}-{}",
        tier.name(),
        std::process::id()
    ))
}

pub(crate) fn verify_plan_json(tier: VerifyTier, steps: &[Step], options: &VerifyOptions) -> Value {
    json!({
        "tier": tier.name(),
        "mode": if options.dry_run { "dry-run" } else if options.list { "list" } else { "run" },
        "keepGoing": options.keep_going,
        "only": &options.only,
        "skip": &options.skip,
        "steps": steps.iter().map(|step| {
            json!({
                "name": step.name,
                "command": step.command_words(),
                "display": step.display_with_timeout(options.effective_timeout(step)),
                "timeoutSeconds": options.effective_timeout(step).as_secs(),
                "requires": step.required_environment(),
            })
        }).collect::<Vec<_>>(),
    })
}
