use std::{
    env,
    ffi::OsStr,
    fs::File,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{json, Value};
#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;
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
        "actions" => {
            print_actions();
            Ok(())
        }
        "verify" => verify(args),
        "help" | "-h" | "--help" => {
            print_help();
            Ok(())
        }
        other => Err(format!("unknown command '{other}'")),
    }
}

fn verify(args: Vec<String>) -> Result<(), String> {
    let options = VerifyOptions::parse(args)?;
    if options.actions {
        print_actions();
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
        let stop = report.outcome.is_failure() && !options.keep_going;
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
    println!("  acacia-dev actions");
    println!("  acacia-dev verify [fast|editor|replay|ui-doc|input|viewport|tilemap|coreclr|gpu|gpu-runtime|gpu-readback|gpu-shell|ui-linux|ui-mac|dogfood|dogfood-runtime|release|all] [--list|--dry-run|--keep-going|--json|--only <text>|--skip <text>|--timeout <seconds>|--log-dir <path>|--actions]");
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
    All,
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
        Self::All,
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
            "all" => Ok(Self::All),
            other => Err(format!(
                "unknown verify tier '{other}' (expected fast, editor, replay, ui-doc, input, viewport, tilemap, coreclr, gpu, gpu-runtime, gpu-readback, gpu-shell, ui-linux, ui-mac, dogfood, dogfood-runtime, release, or all)"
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
            Self::All => "all",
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
            Self::All => {
                let mut steps = fast_steps();
                steps.extend(editor_steps());
                steps.extend(replay_steps());
                steps.extend(ui_doc_steps());
                steps.extend(input_steps());
                steps.extend(viewport_steps());
                steps.extend(tilemap_steps());
                steps.extend(coreclr_steps());
                steps.extend(gpu_steps());
                steps.extend(ui_linux_steps());
                steps.extend(ui_mac_steps());
                steps.extend(dogfood_steps());
                steps.extend(dogfood_runtime_steps());
                steps.extend(release_steps());
                dedup_steps(steps)
            }
        }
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
            .all(|report| !report.outcome.is_failure())
    }

    fn failure_message(&self) -> String {
        let failures = self
            .reports
            .iter()
            .filter(|report| report.outcome.is_failure())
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

        let log_paths = match config.log_dir {
            Some(log_dir) => Some(step_log_paths(log_dir, config.index, self.name)),
            None => None,
        };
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

    fn is_failure(&self) -> bool {
        !matches!(self, Self::Passed)
    }
}

fn step_log_paths(log_dir: &Path, index: usize, name: &str) -> (PathBuf, PathBuf) {
    let slug = step_slug(name);
    (
        log_dir.join(format!("{:02}-{slug}.stdout.log", index + 1)),
        log_dir.join(format!("{:02}-{slug}.stderr.log", index + 1)),
    )
}

fn step_slug(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_matches('-').to_string()
}

fn exit_status_label(status: std::process::ExitStatus) -> String {
    if let Some(code) = status.code() {
        return format!("exit status {code}");
    }
    #[cfg(unix)]
    if let Some(signal) = status.signal() {
        return format!("terminated by signal {signal}");
    }
    "process failed without an exit code".to_string()
}

fn ui_session_unavailable(platform: UiPlatform) -> Option<String> {
    match platform {
        UiPlatform::LinuxKde => linux_kde_session_unavailable(),
        UiPlatform::MacOs => macos_gui_session_unavailable(),
    }
}

fn linux_kde_session_unavailable() -> Option<String> {
    if !cfg!(target_os = "linux") {
        return Some(format!(
            "Linux UI validation is not implemented for {}",
            env::consts::OS
        ));
    }

    let display = os_env("DISPLAY");
    let wayland = os_env("WAYLAND_DISPLAY");
    let runtime = os_env("XDG_RUNTIME_DIR");
    let desktop = string_env("XDG_CURRENT_DESKTOP");
    let session_type = string_env("XDG_SESSION_TYPE");
    linux_kde_session_unavailable_from(
        display.as_deref(),
        wayland.as_deref(),
        runtime.as_deref(),
        desktop.as_deref(),
        session_type.as_deref(),
    )
}

fn linux_kde_session_unavailable_from(
    display: Option<&OsStr>,
    wayland: Option<&OsStr>,
    runtime: Option<&OsStr>,
    desktop: Option<&str>,
    session_type: Option<&str>,
) -> Option<String> {
    if display.is_none() && wayland.is_none() {
        return Some("no DISPLAY or WAYLAND_DISPLAY in this session".to_string());
    }
    if runtime.is_none() {
        return Some("no XDG_RUNTIME_DIR for the user session bus".to_string());
    }
    let desktop = desktop.unwrap_or_default();
    if !desktop.to_ascii_lowercase().contains("kde") {
        return Some(format!(
            "XDG_CURRENT_DESKTOP is {desktop:?}, expected KDE/Plasma for strict UI validation"
        ));
    }
    if wayland.is_some()
        && !matches!(session_type, Some(value) if value.eq_ignore_ascii_case("wayland"))
    {
        return Some(format!(
            "WAYLAND_DISPLAY is set but XDG_SESSION_TYPE is {:?}, expected wayland for KDE Wayland validation",
            session_type.unwrap_or("")
        ));
    }
    None
}

fn macos_gui_session_unavailable() -> Option<String> {
    if !cfg!(target_os = "macos") {
        return Some(format!(
            "macOS UI validation is not implemented for {}",
            env::consts::OS
        ));
    }

    let ssh_connection = string_env("SSH_CONNECTION");
    let home = os_env("HOME");
    let tmpdir = os_env("TMPDIR");
    let cf_user_text_encoding = os_env("__CF_USER_TEXT_ENCODING");
    macos_gui_session_unavailable_from(
        ssh_connection.as_deref(),
        home.as_deref(),
        tmpdir.as_deref(),
        cf_user_text_encoding.as_deref(),
    )
}

fn macos_gui_session_unavailable_from(
    ssh_connection: Option<&str>,
    home: Option<&OsStr>,
    tmpdir: Option<&OsStr>,
    cf_user_text_encoding: Option<&OsStr>,
) -> Option<String> {
    if home.is_none() {
        return Some("HOME is not set for the macOS GUI user".to_string());
    }
    if tmpdir.is_none() {
        return Some("TMPDIR is not set for the macOS GUI user".to_string());
    }
    if cf_user_text_encoding.is_none() {
        if ssh_connection.is_some() {
            return Some(
                "SSH_CONNECTION is set and __CF_USER_TEXT_ENCODING is missing; the logged-in macOS GUI session is not visible"
                    .to_string(),
            );
        }
        return Some(
            "__CF_USER_TEXT_ENCODING is missing; AppKit-style GUI session is not visible"
                .to_string(),
        );
    }
    None
}

fn os_env(key: &str) -> Option<std::ffi::OsString> {
    env::var_os(key).filter(|value| !value.is_empty())
}

fn string_env(key: &str) -> Option<String> {
    env::var(key).ok().filter(|value| !value.is_empty())
}

fn fast_steps() -> Vec<Step> {
    vec![
        Step::command(
            "dev runner unit tests",
            "cargo",
            vec!["test", "-p", "acacia-dev"],
        )
        .with_timeout(Duration::from_secs(90)),
        Step::command(
            "editor CLI session tests",
            "cargo",
            vec!["test", "-p", "acacia-cli", "editor::"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "MCP protocol tests",
            "cargo",
            vec!["test", "-p", "acacia-editor-mcp"],
        )
        .with_timeout(Duration::from_secs(180)),
    ]
}

fn editor_steps() -> Vec<Step> {
    vec![
        Step::command(
            "editor workflow tests",
            "cargo",
            vec!["test", "-p", "acacia-editor", "--test", "workflows"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor UX snapshot tests",
            "cargo",
            vec!["test", "-p", "acacia-editor", "--test", "ux_snapshots"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor CLI session tests",
            "cargo",
            vec!["test", "-p", "acacia-cli", "editor::"],
        )
        .with_timeout(Duration::from_secs(180)),
    ]
}

fn replay_steps() -> Vec<Step> {
    vec![
        Step::command(
            "editor protocol replay unit tests",
            "cargo",
            vec!["test", "-p", "acacia-editor", "protocol::tests::"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor route schema contract tests",
            "cargo",
            vec!["test", "-p", "acacia-editor", "route_descriptor_contract"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor route inventory and replay UX snapshot",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor",
                "--test",
                "ux_snapshots",
                "route_schema_and_session_replay",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor CLI replay tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-cli",
                "editor::session_log_records_replayable_requests_and_responses",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
    ]
}

fn ui_doc_steps() -> Vec<Step> {
    vec![Step::command(
        "UI document style and linked CSS UX snapshot",
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor",
            "--test",
            "ux_snapshots",
            "ui_document_style",
        ],
    )
    .with_timeout(Duration::from_secs(180))]
}

fn input_steps() -> Vec<Step> {
    vec![
        Step::command(
            "editor input route UX snapshot",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor",
                "--test",
                "ux_snapshots",
                "input_route",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        coreclr_no_run_step("CoreCLR input injection compile", "input_injection"),
    ]
}

fn viewport_steps() -> Vec<Step> {
    vec![
        Step::command(
            "UI canvas viewport pointer mapping",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-ui",
                "scaled_overlay_pointer_maps_viewport_position_to_canvas_layout",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor shell viewport reload model",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "reload_world_does_not_accumulate_entities",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor shell viewport command surface",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "execute_command_runs_builtins_on_preview_world",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
    ]
}

fn tilemap_steps() -> Vec<Step> {
    vec![
        Step::command(
            "tilemap visible range tests",
            "cargo",
            vec!["test", "-p", "acacia-tilemap", "visible_range"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "tilemap frame prep tests",
            "cargo",
            vec!["test", "-p", "acacia-tilemap", "frame_prep"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "tilemap isometric picking tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "isometric_cell_from_local_picks_the_containing_diamond",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "tilemap end-to-end viewport tests",
            "cargo",
            vec!["test", "-p", "acacia-tilemap", "--test", "end_to_end"],
        )
        .with_timeout(Duration::from_secs(240)),
        Step::command(
            "tilemap collision integration tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--test",
                "collision_integration",
            ],
        )
        .with_timeout(Duration::from_secs(240)),
        Step::command(
            "tilemap shader parse tests",
            "cargo",
            vec!["test", "-p", "acacia-tilemap", "--test", "shader_parse"],
        )
        .with_timeout(Duration::from_secs(180)),
    ]
}

fn coreclr_steps() -> Vec<Step> {
    let mut steps = coreclr_no_run_steps();
    steps.extend([
        isolated_coreclr_step(
            "CoreCLR scripted play",
            "scripted_play",
            "coreclr_script_executes_and_mutates_transform",
        ),
        isolated_coreclr_step(
            "CoreCLR input injection",
            "input_injection",
            "injected_keys_reach_a_script_via_the_keyboard_api",
        ),
        isolated_coreclr_step(
            "CoreCLR chess rules",
            "chess_play",
            "chess_full_rules_via_command_channel",
        ),
    ]);
    steps
}

fn coreclr_no_run_steps() -> Vec<Step> {
    vec![
        coreclr_no_run_step("CoreCLR scripted play compile", "scripted_play"),
        coreclr_no_run_step("CoreCLR input injection compile", "input_injection"),
        coreclr_no_run_step("CoreCLR chess rules compile", "chess_play"),
    ]
}

fn coreclr_no_run_step(name: &'static str, test_file: &'static str) -> Step {
    Step::command(
        name,
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor-runtime",
            "--test",
            test_file,
            "--no-run",
        ],
    )
    .with_timeout(Duration::from_secs(180))
}

fn isolated_coreclr_step(
    name: &'static str,
    test_file: &'static str,
    test_name: &'static str,
) -> Step {
    Step::command(
        name,
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor-runtime",
            "--test",
            test_file,
            test_name,
            "--",
            "--ignored",
            "--exact",
            "--test-threads=1",
        ],
    )
    .with_env("RUST_TEST_THREADS", "1")
    .with_timeout(Duration::from_secs(300))
}

fn gpu_steps() -> Vec<Step> {
    let mut steps = gpu_runtime_steps();
    steps.extend(gpu_readback_steps());
    steps.extend(gpu_shell_steps());
    steps
}

fn gpu_runtime_steps() -> Vec<Step> {
    vec![Step::command(
        "runtime offscreen render tests",
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor-runtime",
            "--test",
            "render_frame",
            "--",
            "--ignored",
        ],
    )
    .with_timeout(Duration::from_secs(240))]
}

fn gpu_readback_steps() -> Vec<Step> {
    vec![Step::command(
        "GPU readback tests",
        "cargo",
        vec!["test", "-p", "acacia-gpu", "--test", "texture_readback"],
    )
    .with_timeout(Duration::from_secs(180))]
}

fn gpu_shell_steps() -> Vec<Step> {
    vec![Step::command(
        "shell viewport model tests",
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor-shell",
            "--test",
            "viewport_render",
        ],
    )
    .with_timeout(Duration::from_secs(240))]
}

fn ui_linux_steps() -> Vec<Step> {
    vec![
        Step::ui(
            "Linux KDE GUI preflight",
            UiPlatform::LinuxKde,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-dev",
                "linux_ui_preflight",
                "--",
                "--ignored",
                "--exact",
            ],
        )
        .with_timeout(Duration::from_secs(60)),
        Step::ui(
            "Linux KDE viewport render readback",
            UiPlatform::LinuxKde,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "reload_world_preserves_editor_camera",
                "--",
                "--exact",
                "--test-threads=1",
            ],
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240)),
        Step::ui(
            "Linux KDE viewport resize readback",
            UiPlatform::LinuxKde,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "resize_changes_readback_dimensions",
                "--",
                "--exact",
                "--test-threads=1",
            ],
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240)),
    ]
}

fn ui_mac_steps() -> Vec<Step> {
    vec![
        Step::ui(
            "macOS GUI preflight",
            UiPlatform::MacOs,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-dev",
                "mac_ui_preflight",
                "--",
                "--ignored",
                "--exact",
            ],
        )
        .with_timeout(Duration::from_secs(60)),
        Step::ui(
            "macOS viewport render readback",
            UiPlatform::MacOs,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "reload_world_preserves_editor_camera",
                "--",
                "--exact",
                "--test-threads=1",
            ],
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240)),
        Step::ui(
            "macOS viewport resize readback",
            UiPlatform::MacOs,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "resize_changes_readback_dimensions",
                "--",
                "--exact",
                "--test-threads=1",
            ],
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240)),
    ]
}

fn dogfood_steps() -> Vec<Step> {
    vec![Step::command(
        "dogfood chess editor surface",
        "cargo",
        vec!["test", "-p", "acacia-editor", "--test", "dogfood_chess"],
    )
    .with_timeout(Duration::from_secs(180))]
}

fn dogfood_runtime_steps() -> Vec<Step> {
    vec![
        coreclr_no_run_step("CoreCLR chess rules compile", "chess_play"),
        isolated_coreclr_step(
            "CoreCLR chess rules",
            "chess_play",
            "chess_full_rules_via_command_channel",
        ),
    ]
}

fn release_steps() -> Vec<Step> {
    vec![
        Step::command(
            "release CLI build",
            "cargo",
            vec!["build", "-p", "acacia-cli", "--release"],
        )
        .with_timeout(Duration::from_secs(600)),
        Step::command(
            "release editor shell build",
            "cargo",
            vec!["build", "-p", "acacia-editor-shell", "--release"],
        )
        .with_timeout(Duration::from_secs(600)),
    ]
}

fn dedup_steps(steps: Vec<Step>) -> Vec<Step> {
    let mut unique = Vec::new();
    for step in steps {
        if !unique.iter().any(|seen| seen == &step) {
            unique.push(step);
        }
    }
    unique
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CaseKind {
    Success,
    Failure,
    UndoRedo,
    State,
    Replay,
    Artifact,
    Unavailable,
}

#[derive(Clone, Copy, Debug)]
struct ActionSpec {
    category: &'static str,
    action: &'static str,
    cases: &'static [CaseKind],
}

const ACTIONS: &[ActionSpec] = &[
    action(
        "project",
        "create project",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "project",
        "reject invalid project path/name",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "project",
        "open existing project",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "project",
        "open missing or invalid project",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "project",
        "register recent project",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "project",
        "remove recent project",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "project",
        "save all",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "project",
        "dirty state transitions",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action("world", "new world", &[CaseKind::Success, CaseKind::State]),
    action(
        "world",
        "open world",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "world",
        "save world",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "world",
        "save world as",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "world",
        "close world",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "world",
        "reject path traversal",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "world",
        "reload after save",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "hierarchy",
        "create 3D node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "create 2D node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "create general node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "reject mixed-dimension parenting",
        &[CaseKind::Failure, CaseKind::State],
    ),
    action(
        "hierarchy",
        "rename node",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "duplicate node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "delete node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "reparent node",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "reorder node",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "enable or disable node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "multi-select and clear selection",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "hierarchy",
        "find node by name",
        &[CaseKind::Success, CaseKind::Failure],
    ),
    action(
        "transform",
        "get transform",
        &[CaseKind::Success, CaseKind::Failure],
    ),
    action(
        "transform",
        "set 3D transform",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "transform",
        "set 2D transform through route",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "transform",
        "reject transform on general node",
        &[CaseKind::Failure, CaseKind::State],
    ),
    action(
        "transform",
        "reject malformed transform",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "inspector",
        "list attachable components",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "inspector",
        "attach component",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "remove component",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "reject unknown or dimension-mismatched component",
        &[CaseKind::Failure, CaseKind::State],
    ),
    action(
        "inspector",
        "set primitive field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "set enum field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "set bool field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "set vector color or reference field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "clear reference",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "edit array field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "reset and revert component properties",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "scripts",
        "create script",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "scripts",
        "build scripts",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "scripts",
        "attach or detach script",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "scripts",
        "set script field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "scripts",
        "reload scripts with lock and pending states",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "scripts",
        "contain script exceptions",
        &[CaseKind::Failure, CaseKind::Artifact, CaseKind::State],
    ),
    action(
        "assets",
        "refresh assets",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "assets",
        "create or delete folder",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "assets",
        "reject asset path traversal",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "assets",
        "import or reimport asset",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "assets",
        "create primitive mesh material data asset UI document animation clip",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "assets",
        "rename move or delete asset",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "assets",
        "search labels dependencies and preview metadata",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "ui-document",
        "prepare authoring IDs",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "ui-document",
        "insert panel label and button templates",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "ui-document",
        "reject duplicate missing IDs and malformed HTML",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "ui-document",
        "set element field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "ui-document",
        "set linked stylesheet selector or declaration field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "ui-document",
        "set element CSS property across inline embedded and linked sources",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "ui-document",
        "reject non-local non-CSS or missing stylesheet href",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "ui-document",
        "reject missing element unsupported field and invalid CSS property",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "ui-document",
        "undo and redo markup stylesheet and style-property edits",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "console-jobs",
        "get clear pause collapse and clear-on-play console",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "console-jobs",
        "execute known and unknown console commands",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "console-jobs",
        "enqueue and run jobs",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "enter pause step and exit play",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "read play state snapshot",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "send command keyboard and pointer input",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "reject keyboard input without a runtime backend",
        &[CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "reject malformed keyboard key lists",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "play",
        "reject pointer input without coordinates or with malformed buttons",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "play",
        "deliver pointer coordinates and buttons to a runtime backend",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "render frame",
        &[
            CaseKind::Success,
            CaseKind::Failure,
            CaseKind::Unavailable,
            CaseKind::Artifact,
        ],
    ),
    action(
        "play",
        "preserve authored render components in play overlay",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "viewport",
        "map scaled overlay pointer coordinates into canvas layout space",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "viewport",
        "reload preview world without accumulating stale entities",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "viewport",
        "run preview console commands against the viewport world",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "viewport",
        "verify GPU readback and resize in a real desktop session",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "tilemap",
        "compute orthogonal visible ranges for inside boundary and outside viewports",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "tilemap",
        "compute isometric visible ranges against brute-force intersection",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "tilemap",
        "pick the containing isometric diamond from local coordinates",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "tilemap",
        "prepare partial viewport draw data and cull off-viewport maps",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "tilemap",
        "generate and update collision geometry from tile definitions",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "tilemap",
        "parse tilemap shaders and reject shader contract drift",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "build",
        "build scripts",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "build",
        "build Linux player",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "build",
        "build macOS player",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "build",
        "reject invalid target or profile",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "session-replay",
        "list and describe routes",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "session-replay",
        "dispatch malformed JSON and bad route requests",
        &[CaseKind::Failure, CaseKind::Replay],
    ),
    action(
        "session-replay",
        "persist mutations across session lines",
        &[CaseKind::Success, CaseKind::Replay, CaseKind::State],
    ),
    action(
        "session-replay",
        "record and replay session logs",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Replay],
    ),
    action(
        "session-replay",
        "enforce max steps payload and project-root bounds",
        &[CaseKind::Failure, CaseKind::Replay, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "detect KDE graphical session",
        &[CaseKind::Success, CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "reject SSH-only session without DISPLAY or WAYLAND_DISPLAY",
        &[CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "reject missing XDG_RUNTIME_DIR session bus",
        &[CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "reject non-KDE desktop for strict KDE coverage",
        &[CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "reject inconsistent KDE Wayland session variables",
        &[CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "verify GPU adapter and viewport render readback",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "linux-ui",
        "verify viewport resize readback",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "linux-ui",
        "drive KDE window focus keyboard pointer canvas hit testing and text input",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "linux-ui",
        "inspect UI document style controls and linked CSS edits in KDE",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "linux-ui",
        "select tilemap cells and verify viewport overlays in KDE",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "linux-ui",
        "launch editor shell and detect window",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "dump accessibility tree",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "assert core panels and controls visible",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "drive project dialog node selection rename inspector panel switching and play controls",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "mac-ui",
        "detect logged-in macOS GUI session",
        &[CaseKind::Success, CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "mac-ui",
        "reject SSH-only session without logged-in GUI access",
        &[CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "mac-ui",
        "reject missing AppKit environment",
        &[CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "mac-ui",
        "verify Metal adapter and viewport render readback",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "mac-ui",
        "verify viewport resize readback",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "mac-ui",
        "drive native focus keyboard pointer canvas hit testing and text input",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "mac-ui",
        "inspect UI document style controls and linked CSS edits on macOS",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "mac-ui",
        "select tilemap cells and verify viewport overlays on macOS",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "mac-ui",
        "launch editor shell and detect native window",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "mac-ui",
        "assert menu event loop focus keyboard and pointer delivery",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "dogfood",
        "open dogfood project",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "dogfood",
        "build scripts and enter play",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "dogfood-runtime",
        "compile dogfood chess runtime tests in a separate process",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "dogfood-runtime",
        "drive legal chess moves through the command channel",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Replay],
    ),
    action(
        "dogfood-runtime",
        "reject illegal chess moves through the command channel",
        &[CaseKind::Failure, CaseKind::Replay, CaseKind::State],
    ),
    action(
        "dogfood-runtime",
        "exercise runtime asset server window keyboard and mouse APIs from scripts",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "dogfood",
        "send legal and illegal input",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "dogfood",
        "step read save load and build Linux and macOS artifacts",
        &[
            CaseKind::Success,
            CaseKind::Failure,
            CaseKind::Replay,
            CaseKind::Artifact,
        ],
    ),
    action(
        "dogfood",
        "reject missing startup node file missing asset and broken script variants",
        &[CaseKind::Failure, CaseKind::Replay, CaseKind::Artifact],
    ),
];

const fn action(
    category: &'static str,
    action: &'static str,
    cases: &'static [CaseKind],
) -> ActionSpec {
    ActionSpec {
        category,
        action,
        cases,
    }
}

fn print_actions() {
    let mut current = "";
    for spec in ACTIONS {
        if spec.category != current {
            current = spec.category;
            println!("{current}:");
        }
        let cases = spec
            .cases
            .iter()
            .map(|case| case.label())
            .collect::<Vec<_>>()
            .join(", ");
        println!("  - {} [{}]", spec.action, cases);
    }
}

impl CaseKind {
    fn label(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
            Self::UndoRedo => "undo-redo",
            Self::State => "state",
            Self::Replay => "replay",
            Self::Artifact => "artifact",
            Self::Unavailable => "unavailable",
        }
    }

    #[cfg(test)]
    fn is_non_happy_path(self) -> bool {
        !matches!(self, Self::Success)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_verify_tiers() {
        assert_eq!(VerifyTier::parse("fast").unwrap(), VerifyTier::Fast);
        assert_eq!(VerifyTier::parse("replay").unwrap(), VerifyTier::Replay);
        assert_eq!(
            VerifyTier::parse("route-schema").unwrap(),
            VerifyTier::Replay
        );
        assert_eq!(VerifyTier::parse("ui-doc").unwrap(), VerifyTier::UiDoc);
        assert_eq!(VerifyTier::parse("ui-document").unwrap(), VerifyTier::UiDoc);
        assert_eq!(VerifyTier::parse("input").unwrap(), VerifyTier::Input);
        assert_eq!(VerifyTier::parse("play-input").unwrap(), VerifyTier::Input);
        assert_eq!(VerifyTier::parse("viewport").unwrap(), VerifyTier::Viewport);
        assert_eq!(VerifyTier::parse("canvas").unwrap(), VerifyTier::Viewport);
        assert_eq!(VerifyTier::parse("tilemap").unwrap(), VerifyTier::Tilemap);
        assert_eq!(
            VerifyTier::parse("gpu-runtime").unwrap(),
            VerifyTier::GpuRuntime
        );
        assert_eq!(
            VerifyTier::parse("readback-gpu").unwrap(),
            VerifyTier::GpuReadback
        );
        assert_eq!(
            VerifyTier::parse("shell-gpu").unwrap(),
            VerifyTier::GpuShell
        );
        assert_eq!(
            VerifyTier::parse("verify-ui-linux").unwrap(),
            VerifyTier::UiLinux
        );
        assert_eq!(VerifyTier::parse("linux-ui").unwrap(), VerifyTier::UiLinux);
        assert_eq!(VerifyTier::parse("ui-mac").unwrap(), VerifyTier::UiMac);
        assert_eq!(VerifyTier::parse("macos-ui").unwrap(), VerifyTier::UiMac);
        assert_eq!(VerifyTier::parse("dogfood").unwrap(), VerifyTier::Dogfood);
        assert_eq!(
            VerifyTier::parse("dogfood-runtime").unwrap(),
            VerifyTier::DogfoodRuntime
        );
        assert_eq!(
            VerifyTier::parse("chess-runtime").unwrap(),
            VerifyTier::DogfoodRuntime
        );
        assert!(VerifyTier::parse("macos").is_err());
    }

    #[test]
    fn parses_verify_runner_options() {
        let options = VerifyOptions::parse(vec![
            "editor".into(),
            "--json".into(),
            "--keep-going".into(),
            "--only".into(),
            "snapshot".into(),
            "--skip=slow".into(),
            "--timeout=7".into(),
            "--log-dir".into(),
            "target/custom-logs".into(),
        ])
        .unwrap();

        assert_eq!(options.tier, VerifyTier::Editor);
        assert!(options.json);
        assert!(options.keep_going);
        assert_eq!(options.only, vec!["snapshot"]);
        assert_eq!(options.skip, vec!["slow"]);
        assert_eq!(options.timeout_override, Some(Duration::from_secs(7)));
        assert_eq!(options.log_dir, Some(PathBuf::from("target/custom-logs")));
    }

    #[test]
    fn rejects_bad_verify_runner_options() {
        assert!(VerifyOptions::parse(vec!["--timeout=0".into()]).is_err());
        assert!(VerifyOptions::parse(vec!["--timeout".into()]).is_err());
        assert!(VerifyOptions::parse(vec!["--only".into()]).is_err());
        assert!(VerifyOptions::parse(vec!["--log-dir".into()]).is_err());
    }

    #[test]
    fn filters_verify_steps_by_name_command_and_args() {
        let steps = vec![
            Step::command("alpha unit", "cargo", vec!["test", "alpha"]),
            Step::command("beta render", "cargo", vec!["test", "viewport_render"]),
            Step::command("gamma shell", "sh", vec!["-c", "true"]),
        ];

        let only = filter_steps(steps.clone(), &["viewport".into()], &[]).unwrap();
        assert_eq!(only.len(), 1);
        assert_eq!(only[0].name, "beta render");

        let skipped = filter_steps(steps.clone(), &[], &["cargo".into()]).unwrap();
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].name, "gamma shell");

        assert!(filter_steps(steps, &["missing".into()], &[]).is_err());
    }

    #[test]
    fn verify_plan_json_describes_selected_steps() {
        let options = VerifyOptions::parse(vec![
            "gpu".into(),
            "--dry-run".into(),
            "--json".into(),
            "--timeout=12".into(),
        ])
        .unwrap();
        let steps = filter_steps(options.tier.steps(), &["readback".into()], &[]).unwrap();
        let plan = verify_plan_json(options.tier, &steps, &options);

        assert_eq!(plan["tier"], "gpu");
        assert_eq!(plan["mode"], "dry-run");
        assert_eq!(plan["steps"].as_array().unwrap().len(), 1);
        assert_eq!(plan["steps"][0]["timeoutSeconds"], 12);
        assert_eq!(plan["steps"][0]["requires"], "headless");
    }

    #[test]
    fn step_run_writes_stdout_and_stderr_logs() {
        let temp = tempfile::tempdir().unwrap();
        let step = Step::command(
            "controlled output",
            "sh",
            vec!["-c", "printf stdout-line; printf stderr-line >&2"],
        );

        let report = step
            .run(
                temp.path(),
                &StepRunConfig {
                    index: 0,
                    timeout: Duration::from_secs(5),
                    log_dir: Some(temp.path()),
                },
            )
            .unwrap();

        assert_eq!(report.outcome, StepOutcome::Passed);
        let stdout = std::fs::read_to_string(report.stdout_log.unwrap()).unwrap();
        let stderr = std::fs::read_to_string(report.stderr_log.unwrap()).unwrap();
        assert_eq!(stdout, "stdout-line");
        assert_eq!(stderr, "stderr-line");
    }

    #[test]
    fn step_run_classifies_nonzero_exit() {
        let temp = tempfile::tempdir().unwrap();
        let step = Step::command("controlled failure", "sh", vec!["-c", "exit 7"]);

        let report = step
            .run(
                temp.path(),
                &StepRunConfig {
                    index: 1,
                    timeout: Duration::from_secs(5),
                    log_dir: Some(temp.path()),
                },
            )
            .unwrap();

        assert_eq!(
            report.outcome,
            StepOutcome::Failed("exit status 7".to_string())
        );
    }

    #[test]
    fn step_run_classifies_timeout() {
        let temp = tempfile::tempdir().unwrap();
        let step = Step::command("controlled timeout", "sh", vec!["-c", "sleep 2"]);

        let report = step
            .run(
                temp.path(),
                &StepRunConfig {
                    index: 2,
                    timeout: Duration::from_secs(1),
                    log_dir: Some(temp.path()),
                },
            )
            .unwrap();

        assert_eq!(
            report.outcome,
            StepOutcome::TimedOut(Duration::from_secs(1))
        );
    }

    #[test]
    fn coreclr_steps_are_process_isolated() {
        let steps = coreclr_steps();
        assert_eq!(steps.len(), 6);
        let no_run = coreclr_no_run_steps();
        assert_eq!(no_run.len(), 3);
        for step in no_run {
            assert_eq!(step.program, "cargo");
            assert!(step.args.contains(&"--no-run"), "{}", step.name);
            assert!(!step.args.contains(&"--ignored"), "{}", step.name);
        }
        for step in steps.into_iter().filter(|step| {
            step.name.ends_with("play")
                || step.name.ends_with("injection")
                || step.name.ends_with("rules")
        }) {
            assert_eq!(step.program, "cargo");
            assert!(step.args.contains(&"--ignored"), "{}", step.name);
            assert!(step.args.contains(&"--exact"), "{}", step.name);
            assert!(step.args.contains(&"--test-threads=1"), "{}", step.name);
            assert!(step.env.contains(&("RUST_TEST_THREADS", "1")));
            assert!(step.timeout >= Duration::from_secs(300));
        }
    }

    #[test]
    fn gpu_subtiers_match_combined_gpu_tier() {
        assert_eq!(gpu_runtime_steps().len(), 1);
        assert_eq!(gpu_readback_steps().len(), 1);
        assert_eq!(gpu_shell_steps().len(), 1);

        let combined = gpu_steps();
        assert_eq!(combined.len(), 3);
        assert_eq!(VerifyTier::GpuRuntime.steps(), gpu_runtime_steps());
        assert_eq!(VerifyTier::GpuReadback.steps(), gpu_readback_steps());
        assert_eq!(VerifyTier::GpuShell.steps(), gpu_shell_steps());
    }

    #[test]
    fn replay_tier_is_route_schema_and_session_focused() {
        let steps = replay_steps();
        assert_eq!(steps.len(), 4);
        assert!(steps
            .iter()
            .any(|step| step.args.contains(&"protocol::tests::")));
        assert!(steps
            .iter()
            .any(|step| step.args.contains(&"route_descriptor_contract")));
        assert!(steps
            .iter()
            .any(|step| step.args.contains(&"route_schema_and_session_replay")));
        assert!(steps.iter().any(|step| step
            .args
            .contains(&"editor::session_log_records_replayable_requests_and_responses")));
    }

    #[test]
    fn ui_doc_and_input_tiers_are_focused_on_route_snapshots() {
        let ui_doc = ui_doc_steps();
        assert_eq!(ui_doc.len(), 1);
        assert!(ui_doc[0].args.contains(&"ux_snapshots"));
        assert!(ui_doc[0].args.contains(&"ui_document_style"));

        let input = input_steps();
        assert_eq!(input.len(), 2);
        assert!(input.iter().any(|step| step.args.contains(&"input_route")));
        assert!(input
            .iter()
            .any(|step| step.args.contains(&"input_injection") && step.args.contains(&"--no-run")));
    }

    #[test]
    fn viewport_tier_stays_headless_and_model_focused() {
        let steps = viewport_steps();
        assert_eq!(steps.len(), 3);
        assert!(steps.iter().all(|step| step.kind == StepKind::Command));
        assert!(steps.iter().any(|step| step
            .args
            .contains(&"scaled_overlay_pointer_maps_viewport_position_to_canvas_layout")));
        assert!(steps.iter().any(|step| step
            .args
            .contains(&"reload_world_does_not_accumulate_entities")));
        assert!(steps.iter().any(|step| step
            .args
            .contains(&"execute_command_runs_builtins_on_preview_world")));
    }

    #[test]
    fn tilemap_tier_covers_viewport_prep_collision_and_shader_contracts() {
        let steps = tilemap_steps();
        assert_eq!(steps.len(), 6);
        assert!(steps
            .iter()
            .any(|step| step.args.contains(&"visible_range")));
        assert!(steps.iter().any(|step| step.args.contains(&"frame_prep")));
        assert!(steps.iter().any(|step| step
            .args
            .contains(&"isometric_cell_from_local_picks_the_containing_diamond")));
        assert!(steps.iter().any(|step| step.args.contains(&"end_to_end")));
        assert!(steps
            .iter()
            .any(|step| step.args.contains(&"collision_integration")));
        assert!(steps.iter().any(|step| step.args.contains(&"shader_parse")));
    }

    #[test]
    fn heavy_and_ui_steps_are_process_isolated_with_timeouts() {
        for step in gpu_steps()
            .into_iter()
            .chain(replay_steps())
            .chain(ui_doc_steps())
            .chain(input_steps())
            .chain(viewport_steps())
            .chain(tilemap_steps())
            .chain(ui_linux_steps())
            .chain(ui_mac_steps())
            .chain(dogfood_steps())
            .chain(dogfood_runtime_steps())
        {
            assert_eq!(step.program, "cargo");
            assert!(step.timeout >= Duration::from_secs(60), "{}", step.name);
        }
    }

    #[test]
    fn all_tier_deduplicates_shared_steps() {
        let steps = VerifyTier::All.steps();
        let session_tests = steps
            .iter()
            .filter(|step| step.name == "editor CLI session tests")
            .count();
        assert_eq!(session_tests, 1);
    }

    #[test]
    fn every_action_has_non_happy_path_coverage() {
        assert!(
            ACTIONS.len() >= 110,
            "action inventory should stay explicit"
        );
        for spec in ACTIONS {
            assert!(
                spec.cases.iter().any(|case| case.is_non_happy_path()),
                "{} / {} only covers the happy path",
                spec.category,
                spec.action
            );
        }
    }

    #[test]
    fn linux_ui_tier_is_graphical_session_gated() {
        let steps = ui_linux_steps();
        assert_eq!(steps.len(), 3);
        assert!(steps
            .iter()
            .all(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::LinuxKde)));
    }

    #[test]
    fn mac_ui_tier_is_graphical_session_gated() {
        let steps = ui_mac_steps();
        assert_eq!(steps.len(), 3);
        assert!(steps
            .iter()
            .all(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::MacOs)));
    }

    #[test]
    fn dogfood_tier_runs_committed_sample_checks() {
        let steps = dogfood_steps();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].name, "dogfood chess editor surface");
        assert!(steps[0].args.contains(&"dogfood_chess"));
    }

    #[test]
    fn dogfood_runtime_tier_is_process_isolated() {
        let steps = dogfood_runtime_steps();
        assert_eq!(steps.len(), 2);
        assert!(steps[0].args.contains(&"--no-run"));
        assert!(steps[1].args.contains(&"--ignored"));
        assert!(steps[1].args.contains(&"--exact"));
        assert!(steps[1].args.contains(&"--test-threads=1"));
        assert!(steps[1].env.contains(&("RUST_TEST_THREADS", "1")));
    }

    #[test]
    fn action_case_labels_are_stable() {
        assert_eq!(CaseKind::Failure.label(), "failure");
        assert_eq!(CaseKind::UndoRedo.label(), "undo-redo");
        assert_eq!(CaseKind::Unavailable.label(), "unavailable");
    }

    #[test]
    fn linux_kde_probe_reports_specific_unavailable_reasons() {
        assert_eq!(
            linux_kde_session_unavailable_from(
                None,
                None,
                Some(OsStr::new("/run/user/1000")),
                Some("KDE"),
                None
            )
            .unwrap(),
            "no DISPLAY or WAYLAND_DISPLAY in this session"
        );
        assert_eq!(
            linux_kde_session_unavailable_from(
                Some(OsStr::new(":0")),
                None,
                None,
                Some("KDE"),
                None
            )
            .unwrap(),
            "no XDG_RUNTIME_DIR for the user session bus"
        );
        assert!(linux_kde_session_unavailable_from(
            Some(OsStr::new(":0")),
            None,
            Some(OsStr::new("/run/user/1000")),
            Some("GNOME"),
            None
        )
        .unwrap()
        .contains("expected KDE"));
        assert!(linux_kde_session_unavailable_from(
            None,
            Some(OsStr::new("wayland-0")),
            Some(OsStr::new("/run/user/1000")),
            Some("KDE"),
            Some("x11")
        )
        .unwrap()
        .contains("expected wayland"));
        assert!(linux_kde_session_unavailable_from(
            None,
            Some(OsStr::new("wayland-0")),
            Some(OsStr::new("/run/user/1000")),
            Some("KDE"),
            Some("wayland")
        )
        .is_none());
        assert!(linux_kde_session_unavailable_from(
            Some(OsStr::new(":0")),
            None,
            Some(OsStr::new("/run/user/1000")),
            Some("KDE"),
            Some("x11")
        )
        .is_none());
    }

    #[test]
    fn macos_probe_reports_specific_unavailable_reasons() {
        assert!(macos_gui_session_unavailable_from(
            Some("127.0.0.1 1 127.0.0.1 2"),
            Some(OsStr::new("/Users/acacia")),
            Some(OsStr::new("/var/folders/t")),
            None
        )
        .unwrap()
        .contains("logged-in macOS GUI session is not visible"));
        assert_eq!(
            macos_gui_session_unavailable_from(
                None,
                None,
                Some(OsStr::new("/var/folders/t")),
                Some(OsStr::new("0x1F5:0x0:0x0"))
            )
            .unwrap(),
            "HOME is not set for the macOS GUI user"
        );
        assert_eq!(
            macos_gui_session_unavailable_from(
                None,
                Some(OsStr::new("/Users/acacia")),
                None,
                Some(OsStr::new("0x1F5:0x0:0x0"))
            )
            .unwrap(),
            "TMPDIR is not set for the macOS GUI user"
        );
        assert!(macos_gui_session_unavailable_from(
            None,
            Some(OsStr::new("/Users/acacia")),
            Some(OsStr::new("/var/folders/t")),
            None
        )
        .unwrap()
        .contains("AppKit"));
        assert!(macos_gui_session_unavailable_from(
            None,
            Some(OsStr::new("/Users/acacia")),
            Some(OsStr::new("/var/folders/t")),
            Some(OsStr::new("0x1F5:0x0:0x0"))
        )
        .is_none());
        assert!(macos_gui_session_unavailable_from(
            Some("127.0.0.1 1 127.0.0.1 2"),
            Some(OsStr::new("/Users/acacia")),
            Some(OsStr::new("/var/folders/t")),
            Some(OsStr::new("0x1F5:0x0:0x0"))
        )
        .is_none());
    }

    #[test]
    fn program_lookup_reports_missing_helpers() {
        let temp = tempfile::tempdir().unwrap();
        let helper = temp.path().join("helper");
        std::fs::write(&helper, "#!/bin/sh\n").unwrap();

        assert!(program_exists_in_path(
            "helper",
            &std::env::join_paths([temp.path()]).unwrap()
        ));
        assert!(!program_exists_in_path(
            "missing",
            &std::env::join_paths([temp.path()]).unwrap()
        ));
        assert_eq!(
            missing_programs_in_path(
                &["helper", "missing"],
                &std::env::join_paths([temp.path()]).unwrap()
            ),
            vec!["missing"]
        );
    }

    #[test]
    #[ignore = "requires a live Linux KDE graphical session"]
    fn linux_ui_preflight() {
        if let Some(message) = linux_kde_session_unavailable() {
            panic!("{message}");
        }
        for program in [
            "dbus-run-session",
            "gdbus",
            "busctl",
            "spectacle",
            "import",
            "xdotool",
        ] {
            assert!(
                program_exists(program),
                "missing Linux UI validation helper on PATH: {program}"
            );
        }
    }

    #[test]
    #[ignore = "requires a logged-in macOS GUI session"]
    fn mac_ui_preflight() {
        if let Some(message) = macos_gui_session_unavailable() {
            panic!("{message}");
        }
        for program in ["open", "osascript", "screencapture"] {
            assert!(
                program_exists(program),
                "missing macOS UI validation helper on PATH: {program}"
            );
        }
    }

    fn program_exists(program: &str) -> bool {
        let Some(path) = std::env::var_os("PATH") else {
            return false;
        };
        program_exists_in_path(program, &path)
    }

    fn missing_programs_in_path<'a>(programs: &'a [&'a str], path: &OsStr) -> Vec<&'a str> {
        programs
            .iter()
            .copied()
            .filter(|program| !program_exists_in_path(program, path))
            .collect()
    }

    fn program_exists_in_path(program: &str, path: &OsStr) -> bool {
        std::env::split_paths(path).any(|dir| dir.join(program).is_file())
    }
}
