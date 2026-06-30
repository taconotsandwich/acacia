use std::{
    env,
    ffi::OsStr,
    fs::File,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

mod actions;
mod coverage;
mod engine_packages;
mod process_helpers;
mod ui_session;
mod verify_steps;

#[cfg(test)]
use self::actions::{
    action_coverage, ActionSpec, CaseKind, CoverageStatus, ACTIONS, TIERS_BUILD_MATRIX,
    TIERS_DEVICE_SMOKE, TIERS_DOGFOOD, TIERS_DOGFOOD_RUNTIME, TIERS_GPU_RUNTIME, TIERS_RELEASE,
    TIERS_TILEMAP, TIERS_UI_MAC, UNMAPPED_COVERAGE_DETAIL,
};
use self::actions::{actions_json, print_actions};
use self::engine_packages::{editor_build_plan, engine_package_report, engine_package_sync};
#[cfg(test)]
use self::engine_packages::{
    EditorBuildPlanFormat, EditorBuildPlanOptions, EnginePackageSyncOptions,
};
use self::process_helpers::{exit_status_label, step_log_paths};
use self::ui_session::ui_session_unavailable;
#[cfg(test)]
use self::ui_session::{
    linux_kde_session_unavailable, linux_kde_session_unavailable_from,
    macos_gui_session_unavailable, macos_gui_session_unavailable_from,
};
use self::verify_steps::*;
#[cfg(test)]
use acacia_engine_packages::{editor_build_profile_root, editor_cargo_features_for_packages};
use serde_json::{json, Value};
use wait_timeout::ChildExt;

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("acacia-dev: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(mut args: Vec<String>) -> Result<(), String> {
    let Some(command) = args.first().cloned() else {
        print_help();
        return Ok(());
    };
    args.remove(0);

    match command.as_str() {
        "actions" => actions(args),
        "build-bundle" => build_bundle(args),
        "check-bindgen" => check_bindgen(),
        "coverage" => coverage::coverage(args),
        "editor-build-plan" => editor_build_plan(args),
        "engine-package-report" => engine_package_report(args),
        "engine-package-sync" => engine_package_sync(args),
        "verify" => verify(args),
        "help" | "-h" | "--help" => {
            print_help();
            Ok(())
        }
        other => Err(format!("unknown command '{other}'")),
    }
}

fn build_bundle(args: Vec<String>) -> Result<(), String> {
    acacia_build::cmd_build_bundle(args)
}

fn workspace_root() -> Result<PathBuf, String> {
    let mut dir = env::current_dir().map_err(|err| err.to_string())?;
    loop {
        let manifest = dir.join("Cargo.toml");
        if manifest.exists() {
            let text = std::fs::read_to_string(&manifest)
                .map_err(|err| format!("read {}: {err}", manifest.display()))?;
            if text.contains("[workspace]") {
                return Ok(dir);
            }
        }
        if !dir.pop() {
            return Err("could not find workspace Cargo.toml".to_string());
        }
    }
}

fn require_tool_in_path(tool: &str) -> Result<(), String> {
    let paths = env::var_os("PATH").ok_or_else(|| "PATH is not set".to_string())?;
    if env::split_paths(&paths).any(|path| path.join(tool).is_file()) {
        return Ok(());
    }
    Err(format!("{tool} is required"))
}

fn run_status(root: &Path, program: &str, args: &[String]) -> Result<(), String> {
    let status = Command::new(program)
        .current_dir(root)
        .args(args)
        .status()
        .map_err(|err| format!("failed to start {program}: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "{program} {} failed with {}",
            args.join(" "),
            exit_status_label(status)
        ))
    }
}

fn verify(args: Vec<String>) -> Result<(), String> {
    let options = VerifyOptions::parse(args)?;
    if options.actions {
        if options.json {
            println!("{}", actions_json());
        } else {
            print_actions(false);
        }
        return Ok(());
    }
    if options.help {
        print_verify_help();
        return Ok(());
    }

    let steps = filter_steps(options.tier.steps(), &options.only, &options.skip)?;
    if options.json {
        println!("{}", verify_plan_json(options.tier, &steps, &options));
    } else {
        print_tier_with_options(options.tier, &steps, &options);
    }
    if options.list || options.dry_run {
        return Ok(());
    }

    let root = workspace_root()?;
    let log_dir = options
        .log_dir
        .clone()
        .unwrap_or_else(|| default_log_dir(&root, options.tier));
    std::fs::create_dir_all(&log_dir)
        .map_err(|err| format!("create verifier log dir {}: {err}", log_dir.display()))?;

    let started = Instant::now();
    let mut reports = Vec::new();

    for (index, step) in steps.iter().enumerate() {
        if !options.json {
            println!();
            println!(
                "[{}/{}] {}",
                index + 1,
                steps.len(),
                step.display_with_timeout(options.effective_timeout(step))
            );
        }
        let report = step.run(
            &root,
            &StepRunConfig {
                index,
                timeout: options.effective_timeout(step),
                log_dir: Some(&log_dir),
            },
        )?;
        if !options.json {
            print_step_report(&report);
        }
        let stop = report.outcome.blocks_success(options.tier) && !options.keep_going;
        reports.push(report);
        if stop {
            break;
        }
    }

    let summary = VerifySummary {
        tier: options.tier,
        duration: started.elapsed(),
        log_dir,
        reports,
    };
    if options.json {
        println!("{}", summary.to_json());
    } else {
        print_summary(&summary);
    }

    if summary.passed() {
        Ok(())
    } else {
        Err(summary.failure_message())
    }
}

fn print_help() {
    println!("acacia-dev");
    println!();
    println!("  acacia-dev actions [--coverage|--json]");
    println!("  acacia-dev build-bundle [--bundle-profile desktop|headless] [--clean] [--release] [--engine-packages <profile|package-list>]");
    println!("  acacia-dev check-bindgen");
    println!("  acacia-dev coverage [--rust-only|--dotnet-only] [--html] [--open]");
    println!("  acacia-dev editor-build-plan [--engine-packages <profile|package-list>] [--manifest-out <path>] [--format json|shell]");
    println!("  acacia-dev engine-package-report [--json]");
    println!("  acacia-dev engine-package-sync [--check|--write|--json]");
    println!("  acacia-dev verify [fast|editor|replay|ui-doc|input|viewport|tilemap|coreclr|gpu|gpu-runtime|gpu-readback|gpu-shell|ui-linux|ui-mac|dogfood|dogfood-runtime|release|build-matrix|device-smoke|mac|linux|android|all-available|all-strict|all] [--list|--dry-run|--keep-going|--json|--only <text>|--skip <text>|--timeout <seconds>|--log-dir <path>|--actions]");
}

fn check_bindgen() -> Result<(), String> {
    let root = workspace_root()?;
    let generated_root = root
        .join("target")
        .join("acacia-dev")
        .join(format!("bindgen-check-{}", std::process::id()));
    let rust_out = generated_root.join("bindings/output");
    let csharp_out = generated_root.join("dotnet/Acacia/Engine");
    let header_out = rust_out.join("acacia.h");
    let _ = std::fs::remove_dir_all(&generated_root);
    std::fs::create_dir_all(&rust_out)
        .map_err(|err| format!("create {}: {err}", rust_out.display()))?;
    std::fs::create_dir_all(&csharp_out)
        .map_err(|err| format!("create {}: {err}", csharp_out.display()))?;

    let status = Command::new("cargo")
        .current_dir(&root)
        .arg("run")
        .arg("-p")
        .arg("acacia-bindgen")
        .arg("--")
        .arg("--api-dir")
        .arg("crates/acacia-bindgen/api")
        .arg("--rust-out")
        .arg(&rust_out)
        .arg("--csharp-out")
        .arg(&csharp_out)
        .arg("--header-out")
        .arg(&header_out)
        .status()
        .map_err(|err| format!("run acacia-bindgen: {err}"))?;
    if !status.success() {
        let _ = std::fs::remove_dir_all(&generated_root);
        return Err(format!("acacia-bindgen failed with {status}"));
    }

    let mut drift = Vec::new();
    for name in [
        "layout_assertions.rs",
        "ffi_types.rs",
        "layout_hashes.rs",
        "managed_component_kinds.rs",
        "ffi_retain.rs",
        "acacia.h",
    ] {
        compare_generated_file(
            &root.join("bindings/output").join(name),
            &rust_out.join(name),
            &mut drift,
        )?;
    }
    for name in [
        "FfiTypes.g.cs",
        "NativeMethods.g.cs",
        "ManagedComponentKinds.g.cs",
    ] {
        compare_generated_file(
            &root.join("dotnet/Acacia/Engine").join(name),
            &csharp_out.join(name),
            &mut drift,
        )?;
    }
    let _ = std::fs::remove_dir_all(&generated_root);

    if drift.is_empty() {
        println!("generated bindings are current");
        Ok(())
    } else {
        Err(format!(
            "generated binding drift detected: {}",
            drift
                .iter()
                .map(|path: &PathBuf| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ))
    }
}

fn compare_generated_file(
    committed: &Path,
    generated: &Path,
    drift: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let committed_text = std::fs::read_to_string(committed)
        .map_err(|err| format!("read {}: {err}", committed.display()))?;
    let generated_text = std::fs::read_to_string(generated)
        .map_err(|err| format!("read {}: {err}", generated.display()))?;
    if committed_text != generated_text {
        drift.push(committed.to_path_buf());
    }
    Ok(())
}

fn actions(args: Vec<String>) -> Result<(), String> {
    let options = ActionOptions::parse(args)?;
    if options.help {
        print_actions_help();
    } else if options.json {
        println!("{}", actions_json());
    } else {
        print_actions(options.coverage);
    }
    Ok(())
}

fn print_actions_help() {
    println!("acacia-dev actions");
    println!();
    println!("  --coverage  include runnable/deferred/not-implemented coverage metadata");
    println!("  --json      emit machine-readable action inventory with coverage metadata");
    println!("  --help      show this help");
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct ActionOptions {
    coverage: bool,
    json: bool,
    help: bool,
}

impl ActionOptions {
    fn parse(args: Vec<String>) -> Result<Self, String> {
        let mut options = Self::default();
        for arg in args {
            match arg.as_str() {
                "--coverage" => options.coverage = true,
                "--json" => options.json = true,
                "help" | "-h" | "--help" => options.help = true,
                other => return Err(format!("unknown actions option '{other}'")),
            }
        }
        Ok(options)
    }
}

fn print_verify_help() {
    println!("Validation tiers:");
    for tier in VerifyTier::ALL {
        println!("  verify-{}:", tier.name());
        for step in tier.steps() {
            println!("    - {}", step.display());
        }
    }
}

fn print_tier_with_options(tier: VerifyTier, steps: &[Step], options: &VerifyOptions) {
    println!("verify-{}:", tier.name());
    for step in steps {
        println!(
            "  - {}",
            step.display_with_timeout(options.effective_timeout(step))
        );
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum VerifyTier {
    Fast,
    Editor,
    Replay,
    UiDoc,
    Input,
    Viewport,
    Tilemap,
    CoreClr,
    Gpu,
    GpuRuntime,
    GpuReadback,
    GpuShell,
    UiLinux,
    UiMac,
    Dogfood,
    DogfoodRuntime,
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
    const ALL: &'static [Self] = &[
        Self::Fast,
        Self::Editor,
        Self::Replay,
        Self::UiDoc,
        Self::Input,
        Self::Viewport,
        Self::Tilemap,
        Self::CoreClr,
        Self::Gpu,
        Self::GpuRuntime,
        Self::GpuReadback,
        Self::GpuShell,
        Self::UiLinux,
        Self::UiMac,
        Self::Dogfood,
        Self::DogfoodRuntime,
        Self::Release,
        Self::BuildMatrix,
        Self::DeviceSmoke,
        Self::Mac,
        Self::Linux,
        Self::Android,
        Self::AllAvailable,
        Self::AllStrict,
    ];

    fn parse(value: &str) -> Result<Self, String> {
        match value.strip_prefix("verify-").unwrap_or(value) {
            "fast" => Ok(Self::Fast),
            "editor" => Ok(Self::Editor),
            "replay" | "session-replay" | "routes" | "route-schema" => Ok(Self::Replay),
            "ui-doc" | "ui-document" | "uidoc" | "css" => Ok(Self::UiDoc),
            "input" | "play-input" | "input-routes" => Ok(Self::Input),
            "viewport" | "viewport-model" | "canvas" => Ok(Self::Viewport),
            "tilemap" | "tilemaps" | "tiles" => Ok(Self::Tilemap),
            "coreclr" => Ok(Self::CoreClr),
            "gpu" => Ok(Self::Gpu),
            "gpu-runtime" | "runtime-gpu" => Ok(Self::GpuRuntime),
            "gpu-readback" | "readback-gpu" => Ok(Self::GpuReadback),
            "gpu-shell" | "shell-gpu" => Ok(Self::GpuShell),
            "ui-linux" | "linux-ui" | "ui" => Ok(Self::UiLinux),
            "ui-mac" | "mac-ui" | "ui-macos" | "macos-ui" => Ok(Self::UiMac),
            "dogfood" => Ok(Self::Dogfood),
            "dogfood-runtime" | "runtime-dogfood" | "chess-runtime" => Ok(Self::DogfoodRuntime),
            "release" => Ok(Self::Release),
            "build-matrix" | "platform-builds" | "player-builds" => Ok(Self::BuildMatrix),
            "device-smoke" | "sim-smoke" | "simulator-smoke" => Ok(Self::DeviceSmoke),
            "mac" | "macos" => Ok(Self::Mac),
            "linux" => Ok(Self::Linux),
            "android" => Ok(Self::Android),
            "all" | "all-available" => Ok(Self::AllAvailable),
            "all-strict" => Ok(Self::AllStrict),
            other => Err(format!(
                "unknown verify tier '{other}' (expected fast, editor, replay, ui-doc, input, viewport, tilemap, coreclr, gpu, gpu-runtime, gpu-readback, gpu-shell, ui-linux, ui-mac, dogfood, dogfood-runtime, release, build-matrix, device-smoke, mac, linux, android, all-available, all-strict, or all)"
            )),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Editor => "editor",
            Self::Replay => "replay",
            Self::UiDoc => "ui-doc",
            Self::Input => "input",
            Self::Viewport => "viewport",
            Self::Tilemap => "tilemap",
            Self::CoreClr => "coreclr",
            Self::Gpu => "gpu",
            Self::GpuRuntime => "gpu-runtime",
            Self::GpuReadback => "gpu-readback",
            Self::GpuShell => "gpu-shell",
            Self::UiLinux => "ui-linux",
            Self::UiMac => "ui-mac",
            Self::Dogfood => "dogfood",
            Self::DogfoodRuntime => "dogfood-runtime",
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

    fn steps(self) -> Vec<Step> {
        match self {
            Self::Fast => fast_steps(),
            Self::Editor => editor_steps(),
            Self::Replay => replay_steps(),
            Self::UiDoc => ui_doc_steps(),
            Self::Input => input_steps(),
            Self::Viewport => viewport_steps(),
            Self::Tilemap => tilemap_steps(),
            Self::CoreClr => coreclr_steps(),
            Self::Gpu => gpu_steps(),
            Self::GpuRuntime => gpu_runtime_steps(),
            Self::GpuReadback => gpu_readback_steps(),
            Self::GpuShell => gpu_shell_steps(),
            Self::UiLinux => ui_linux_steps(),
            Self::UiMac => ui_mac_steps(),
            Self::Dogfood => dogfood_steps(),
            Self::DogfoodRuntime => dogfood_runtime_steps(),
            Self::Release => release_steps(),
            Self::BuildMatrix => build_matrix_steps(),
            Self::DeviceSmoke => device_smoke_steps(),
            Self::Mac => mac_steps(),
            Self::Linux => linux_steps(),
            Self::Android => android_steps(),
            Self::AllAvailable | Self::AllStrict => all_steps(),
        }
    }

    fn allows_unavailable(self) -> bool {
        matches!(self, Self::AllAvailable)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct VerifyOptions {
    tier: VerifyTier,
    list: bool,
    dry_run: bool,
    keep_going: bool,
    json: bool,
    actions: bool,
    help: bool,
    only: Vec<String>,
    skip: Vec<String>,
    timeout_override: Option<Duration>,
    log_dir: Option<PathBuf>,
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
    fn parse(args: Vec<String>) -> Result<Self, String> {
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

    fn effective_timeout(&self, step: &Step) -> Duration {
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

fn filter_steps(steps: Vec<Step>, only: &[String], skip: &[String]) -> Result<Vec<Step>, String> {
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

fn default_log_dir(root: &Path, tier: VerifyTier) -> PathBuf {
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

fn verify_plan_json(tier: VerifyTier, steps: &[Step], options: &VerifyOptions) -> Value {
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

struct VerifySummary {
    tier: VerifyTier,
    duration: Duration,
    log_dir: PathBuf,
    reports: Vec<StepReport>,
}

impl VerifySummary {
    fn passed(&self) -> bool {
        self.reports
            .iter()
            .all(|report| !report.outcome.blocks_success(self.tier))
    }

    fn failure_message(&self) -> String {
        let failures = self
            .reports
            .iter()
            .filter(|report| report.outcome.blocks_success(self.tier))
            .map(|report| format!("{} {}", report.name, report.outcome.label()))
            .collect::<Vec<_>>();
        format!(
            "verify-{} failed after {:.1?}: {}",
            self.tier.name(),
            self.duration,
            failures.join(", ")
        )
    }

    fn to_json(&self) -> Value {
        json!({
            "tier": self.tier.name(),
            "passed": self.passed(),
            "durationMs": self.duration.as_millis(),
            "logDir": self.log_dir.display().to_string(),
            "steps": self.reports.iter().map(StepReport::to_json).collect::<Vec<_>>(),
        })
    }
}

fn print_step_report(report: &StepReport) {
    match &report.outcome {
        StepOutcome::Passed => println!("passed in {:.1?}", report.duration),
        StepOutcome::Unavailable(message) => println!("unavailable: {message}"),
        StepOutcome::Failed(reason) => println!("failed: {reason}"),
        StepOutcome::TimedOut(timeout) => println!("timeout after {}s", timeout.as_secs()),
    }
    if let Some(path) = &report.stdout_log {
        println!("stdout log: {}", path.display());
    }
    if let Some(path) = &report.stderr_log {
        println!("stderr log: {}", path.display());
    }
}

fn print_summary(summary: &VerifySummary) {
    println!();
    println!("logs: {}", summary.log_dir.display());
    println!("summary:");
    for report in &summary.reports {
        println!(
            "  - {}: {} ({:.1?})",
            report.name,
            report.outcome.label(),
            report.duration
        );
    }
    if summary.passed() {
        println!(
            "verify-{} passed in {:.1?}",
            summary.tier.name(),
            summary.duration
        );
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum StepKind {
    Command,
    UiSessionRequired(UiPlatform),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum UiPlatform {
    LinuxKde,
    MacOs,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Step {
    name: &'static str,
    program: &'static str,
    args: Vec<&'static str>,
    env: Vec<(&'static str, &'static str)>,
    kind: StepKind,
    timeout: Duration,
}

impl Step {
    fn command(name: &'static str, program: &'static str, args: Vec<&'static str>) -> Self {
        Self {
            name,
            program,
            args,
            env: Vec::new(),
            kind: StepKind::Command,
            timeout: Duration::from_secs(120),
        }
    }

    fn ui(
        name: &'static str,
        platform: UiPlatform,
        program: &'static str,
        args: Vec<&'static str>,
    ) -> Self {
        Self {
            name,
            program,
            args,
            env: Vec::new(),
            kind: StepKind::UiSessionRequired(platform),
            timeout: Duration::from_secs(120),
        }
    }

    fn with_env(mut self, key: &'static str, value: &'static str) -> Self {
        self.env.push((key, value));
        self
    }

    fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    fn display(&self) -> String {
        self.display_with_timeout(self.timeout)
    }

    fn display_with_timeout(&self, timeout: Duration) -> String {
        let env = self
            .env
            .iter()
            .map(|(key, value)| format!("{key}={value} "))
            .collect::<String>();
        let marker = match self.kind {
            StepKind::Command => "",
            StepKind::UiSessionRequired(UiPlatform::LinuxKde) => "[requires-linux-kde-gui] ",
            StepKind::UiSessionRequired(UiPlatform::MacOs) => "[requires-macos-gui] ",
        };
        format!(
            "{marker}timeout={}s {}{} {}",
            timeout.as_secs(),
            env,
            self.program,
            self.args.join(" ")
        )
    }

    fn command_words(&self) -> Vec<String> {
        let mut words = Vec::new();
        for (key, value) in &self.env {
            words.push(format!("{key}={value}"));
        }
        words.push(self.program.to_string());
        words.extend(self.args.iter().map(|arg| (*arg).to_string()));
        words
    }

    fn required_environment(&self) -> &'static str {
        match self.kind {
            StepKind::Command => "headless",
            StepKind::UiSessionRequired(UiPlatform::LinuxKde) => "linux-kde-gui",
            StepKind::UiSessionRequired(UiPlatform::MacOs) => "macos-gui",
        }
    }

    fn run(&self, root: &Path, config: &StepRunConfig<'_>) -> Result<StepReport, String> {
        let started = Instant::now();
        if let StepKind::UiSessionRequired(platform) = self.kind {
            if let Some(message) = ui_session_unavailable(platform) {
                return Ok(StepReport {
                    name: self.name.to_string(),
                    command: self.command_words(),
                    duration: started.elapsed(),
                    outcome: StepOutcome::Unavailable(message),
                    stdout_log: None,
                    stderr_log: None,
                });
            }
        }
        let log_paths = config
            .log_dir
            .map(|log_dir| step_log_paths(log_dir, config.index, self.name));
        let mut command = Command::new(self.program);
        command.current_dir(root);
        command.args(self.args.iter().map(OsStr::new));
        for (key, value) in &self.env {
            command.env(key, value);
        }
        if let Some((stdout_log, stderr_log)) = &log_paths {
            let stdout = File::create(stdout_log)
                .map_err(|err| format!("create stdout log {}: {err}", stdout_log.display()))?;
            let stderr = File::create(stderr_log)
                .map_err(|err| format!("create stderr log {}: {err}", stderr_log.display()))?;
            command.stdout(Stdio::from(stdout));
            command.stderr(Stdio::from(stderr));
        }
        let mut child = command.spawn().map_err(|err| {
            format!(
                "failed to start '{}': {err} ({})",
                self.name,
                self.display_with_timeout(config.timeout)
            )
        })?;
        let status = match child
            .wait_timeout(config.timeout)
            .map_err(|err| format!("failed while waiting for '{}': {err}", self.name))?
        {
            Some(status) => status,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(StepReport {
                    name: self.name.to_string(),
                    command: self.command_words(),
                    duration: started.elapsed(),
                    outcome: StepOutcome::TimedOut(config.timeout),
                    stdout_log: log_paths.as_ref().map(|(stdout, _)| stdout.clone()),
                    stderr_log: log_paths.as_ref().map(|(_, stderr)| stderr.clone()),
                });
            }
        };
        let outcome = if status.success() {
            StepOutcome::Passed
        } else {
            StepOutcome::Failed(exit_status_label(status))
        };
        Ok(StepReport {
            name: self.name.to_string(),
            command: self.command_words(),
            duration: started.elapsed(),
            outcome,
            stdout_log: log_paths.as_ref().map(|(stdout, _)| stdout.clone()),
            stderr_log: log_paths.as_ref().map(|(_, stderr)| stderr.clone()),
        })
    }
}

struct StepRunConfig<'a> {
    index: usize,
    timeout: Duration,
    log_dir: Option<&'a Path>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct StepReport {
    name: String,
    command: Vec<String>,
    duration: Duration,
    outcome: StepOutcome,
    stdout_log: Option<PathBuf>,
    stderr_log: Option<PathBuf>,
}

impl StepReport {
    fn to_json(&self) -> Value {
        json!({
            "name": &self.name,
            "command": &self.command,
            "status": self.outcome.label(),
            "detail": self.outcome.detail(),
            "durationMs": self.duration.as_millis(),
            "stdoutLog": self.stdout_log.as_ref().map(|path| path.display().to_string()),
            "stderrLog": self.stderr_log.as_ref().map(|path| path.display().to_string()),
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum StepOutcome {
    Passed,
    Failed(String),
    TimedOut(Duration),
    Unavailable(String),
}

impl StepOutcome {
    fn label(&self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed(_) => "failed",
            Self::TimedOut(_) => "timed-out",
            Self::Unavailable(_) => "unavailable",
        }
    }

    fn detail(&self) -> Option<String> {
        match self {
            Self::Passed => None,
            Self::Failed(reason) | Self::Unavailable(reason) => Some(reason.clone()),
            Self::TimedOut(timeout) => Some(format!("timeout after {}s", timeout.as_secs())),
        }
    }

    fn blocks_success(&self, tier: VerifyTier) -> bool {
        match self {
            Self::Passed => false,
            Self::Unavailable(_) if tier.allows_unavailable() => false,
            Self::Unavailable(_) | Self::Failed(_) | Self::TimedOut(_) => true,
        }
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
