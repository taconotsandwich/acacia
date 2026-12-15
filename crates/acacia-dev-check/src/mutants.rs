use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
    time::Duration,
};

use acacia_dev_support::dev_tools::{INSTALL_HINT, PINS};
use acacia_dev_support::{
    cargo_subcommand_command, process_helpers::exit_status_label, require_tool_in_path, workspace_root,
};

mod features;
mod gate;
mod gpu;
mod host_files;
mod ledger;
mod locks;
mod memory;
mod outcomes;
mod probe;
mod profile;
#[cfg(target_os = "linux")]
pub(crate) mod runner;
mod samples;
mod scratch;
mod unlisted;

use scratch::Scratch;

/// The command cargo starts each test binary of a Linux run through, in its
/// capped scope: `acacia-dev-check mutants-runner <test> <args>`.
pub(crate) const RUNNER: &str = "mutants-runner";

/// The two files the `render` scope mutates.
const RENDER_FILES: [&str; 2] = [
    "crates/acacia-render/src/config/merge.rs",
    "crates/acacia-render/src/config/registry.rs",
];

pub(crate) fn mutants(args: Vec<String>) -> Result<(), String> {
    let args = acacia_dev_support::prepare_clap_args(
        &args,
        &[
            "--base",
            "--host-tiers",
            "--cross-tiers",
            "--test-package",
            "--shard",
            "--engine-profile",
        ],
    );
    let options: MutationOptions =
        acacia_dev_support::parse_clap("mutants", &args).map_err(|error| error.to_string())?;
    if options.help {
        println!("Usage: just prove mutants [diff|package|render|sweep] [OPTIONS]");
        println!();
        println!("Default: mutation-test changes against main, including uncommitted edits.");
        println!("  diff    Test changes since the merge base; --base defaults to main.");
        println!("  package Test one package; accepts --test-package <name> and --shard k/N.");
        println!("  render  Test render configuration; every counted mutant must be caught.");
        println!("  sweep   Run the full workspace sweep; manual/overnight only.");
        println!("  --engine-profile <selector>  Scope every just plan and just check of the run to this");
        println!("          engine profile; defaults to the profile derived from the files the scope mutates.");
        println!("  -h, --help  Show this help.");
        return Ok(());
    }
    if options.host_tiers.is_empty() || options.cross_tiers.is_empty() {
        return Err("--host-tiers and --cross-tiers are required by just prove mutants".to_string());
    }
    if options
        .engine_profile
        .as_deref()
        .is_some_and(|selector| selector.trim().is_empty())
    {
        return Err("--engine-profile must not be empty".to_string());
    }
    if options.base.is_some() && !matches!(options.scope, MutationScope::Diff) {
        return Err("--base is only valid for mutants diff".to_string());
    }
    if !options.test_package.is_empty() && !matches!(options.scope, MutationScope::Package) {
        return Err("--test-package is only valid for mutants package".to_string());
    }
    if options.shard.is_some() && !matches!(options.scope, MutationScope::Package) {
        return Err("--shard is only valid for mutants package".to_string());
    }
    if options.package.is_some() && !matches!(options.scope, MutationScope::Package) {
        return Err("a package name is only valid for mutants package".to_string());
    }
    let root = workspace_root().map_err(|error| error.to_string())?;
    let ledger = ledger::load(&root)?;
    let samples = samples::load(&root)?;
    match options.scope {
        MutationScope::Diff => run_diff(&root, options.base.as_deref().unwrap_or("main"), &options, &ledger),
        MutationScope::Package => run_package(&root, &options, &ledger, &samples),
        MutationScope::Render => run_render(&root, &options, &ledger),
        MutationScope::Sweep => run_sweep(&root, &options, &ledger),
    }
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum MutationScope {
    Diff,
    Package,
    Render,
    Sweep,
}

#[derive(clap::Parser)]
#[command(disable_help_flag = true, disable_version_flag = true, color = clap::ColorChoice::Never)]
struct MutationOptions {
    #[arg(value_enum, default_value = "diff")]
    scope: MutationScope,
    #[arg(long)]
    base: Option<String>,
    #[arg(long, hide = true, default_value = "")]
    host_tiers: String,
    #[arg(long, hide = true, default_value = "")]
    cross_tiers: String,
    package: Option<String>,
    #[arg(long)]
    test_package: Vec<String>,
    #[arg(long)]
    shard: Option<String>,
    /// The engine profile every `just plan` and `just check` of the run is
    /// scoped to; else the one derived from what the scope mutates.
    #[arg(long)]
    engine_profile: Option<String>,
    #[arg(long)]
    help: bool,
}

/// The run's one engine profile, given or derived from `scope`, announced
/// before the gate plans with it.
fn engine_profile(
    root: &Path,
    options: &MutationOptions,
    scope: profile::Scope<'_>,
) -> Result<profile::EngineProfile, String> {
    let profile = profile::resolve(root, options.engine_profile.as_deref(), scope)?;
    println!("{}", profile.announce());
    Ok(profile)
}

fn require_mutants() -> Result<(), String> {
    require_tool_in_path("cargo-mutants")
        .map_err(|_| format!("cargo-mutants {} is not installed; {INSTALL_HINT}", PINS.cargo_mutants))
}

fn run_diff(root: &Path, base: &str, options: &MutationOptions, ledger: &[ledger::Entry]) -> Result<(), String> {
    let merge_base = Command::new("git")
        .current_dir(root)
        .args(["merge-base", "--", "HEAD", base])
        .output()
        .map_err(|err| format!("run git merge-base: {err}"))?;
    if !merge_base.status.success() {
        return Err(format!(
            "git merge-base failed: {}",
            String::from_utf8_lossy(&merge_base.stderr).trim()
        ));
    }
    let revision = String::from_utf8(merge_base.stdout).map_err(|err| format!("read merge base: {err}"))?;
    let diff = tempfile::NamedTempFile::new().map_err(|err| format!("create mutation diff: {err}"))?;
    let output = diff.reopen().map_err(|err| format!("open mutation diff: {err}"))?;
    let status = Command::new("git")
        .current_dir(root)
        .args(["diff", revision.trim(), "--"])
        .stdout(output)
        .status()
        .map_err(|err| format!("run git diff: {err}"))?;
    if !status.success() {
        return Err(format!("git diff failed with {}", exit_status_label(status)));
    }
    if diff
        .as_file()
        .metadata()
        .map_err(|err| format!("read mutation diff: {err}"))?
        .len()
        == 0
    {
        println!("No changes to test.");
        return Ok(());
    }
    let changed = Command::new("git")
        .current_dir(root)
        .args(["diff", revision.trim(), "--name-only", "-z", "--", "*.rs"])
        .output()
        .map_err(|err| format!("list changed mutation sources: {err}"))?;
    if !changed.status.success() {
        return Err(format!("list changed mutation sources failed with {}", changed.status));
    }
    let changed = String::from_utf8(changed.stdout).map_err(|err| format!("read changed source paths: {err}"))?;
    let changed: Vec<PathBuf> = changed
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .collect();
    if changed.is_empty() {
        println!("No Rust source changes to test.");
        return Ok(());
    }
    let profile = engine_profile(root, options, profile::Scope::Diff { base })?;
    let gate = gate::Gate::load(root, &options.host_tiers, &options.cross_tiers, profile)?;
    let packages = scoped_packages(root, &gate, Some(&changed))?;
    if packages.is_empty() {
        println!("No host-runnable Rust source changes to test.");
        return Ok(());
    }
    run_each(
        root,
        &gate,
        ledger,
        &packages,
        &EachScope {
            args: &["--in-diff".as_ref(), diff.path().as_os_str()],
            output: root.join("target/mutants/diff"),
            none: "==> No mutants in the changed lines.",
            needs_one: false,
            gated_baseline: true,
        },
    )
}

fn run_sweep(root: &Path, options: &MutationOptions, ledger: &[ledger::Entry]) -> Result<(), String> {
    let profile = engine_profile(root, options, profile::Scope::Everything)?;
    let gate = gate::Gate::load(root, &options.host_tiers, &options.cross_tiers, profile)?;
    let packages = scoped_packages(root, &gate, None)?;
    if packages.is_empty() {
        println!("No host-runnable packages to test.");
        return Ok(());
    }
    run_each(
        root,
        &gate,
        ledger,
        &packages,
        &EachScope {
            args: &[],
            output: root.join("target/mutants/sweep"),
            none: "==> No mutants in this package.",
            needs_one: true,
            gated_baseline: false,
        },
    )
}

fn run_package(
    root: &Path,
    options: &MutationOptions,
    ledger: &[ledger::Entry],
    samples: &[samples::Sample],
) -> Result<(), String> {
    let package = options.package.as_deref().ok_or_else(package_usage)?;
    let shard = samples::shard(samples, &workspace_members(root)?, package, options.shard.as_deref())?;
    if options.shard.is_none()
        && let Some(shard) = &shard
    {
        println!("==> The sample of {package}: shard {shard}, from {}", samples::SAMPLES);
    }
    let output = gate::package_output(root, package, shard.as_deref())?;
    let profile = engine_profile(root, options, profile::Scope::Package(package))?;
    let gate = gate::Gate::load(root, &options.host_tiers, &options.cross_tiers, profile)?;
    gate.require_package(package)?;
    for test_package in &options.test_package {
        gate.require_package(test_package)?;
    }
    let packages = [package.to_string()];
    let uncounted = uncounted_mutants(root, ledger, &packages)?;
    // cargo-mutants runs the test packages' tests in place of the package's
    // own, so their cargo commands select only the test packages.
    let selected = if options.test_package.is_empty() {
        &packages[..]
    } else {
        &options.test_package[..]
    };
    let package_gpu = gate.package_gpu(selected, &uncounted);
    if let Some(line) = package_gpu.announce_for(package) {
        println!("{line}");
    }
    let memory = memory::arguments(root)?;
    let baseline = Baseline::run(root, &gate, package, &options.test_package, &output)?;
    let scratch = Scratch::prepare(root, &std::env::temp_dir())?;
    run_scope(
        &scratch,
        &gate,
        ScopeRun {
            scope: &[],
            package_names: &packages,
            selected,
            output: &output,
            test_packages: &options.test_package,
            shard: shard.as_deref(),
            baseline: Some(&baseline),
            memory: &memory,
            uncounted: &uncounted,
            package_gpu: &package_gpu,
            none: None,
        },
    )
    .map(|_| ())
}

fn run_render(root: &Path, options: &MutationOptions, ledger: &[ledger::Entry]) -> Result<(), String> {
    let profile = engine_profile(root, options, profile::Scope::Files(&RENDER_FILES))?;
    let gate = gate::Gate::load(root, &options.host_tiers, &options.cross_tiers, profile)?;
    gate.require_package("acacia-render")?;
    let render_packages = ["acacia-render".to_string()];
    let uncounted = uncounted_mutants(root, ledger, &render_packages)?;
    let package_gpu = gate.package_gpu(&render_packages, &uncounted);
    if let Some(line) = package_gpu.announce_for("acacia-render") {
        println!("{line}");
    }
    let output = root.join("target/mutants");
    require_mutants()?;
    let memory = memory::arguments(root)?;
    let scratch = Scratch::prepare(root, &std::env::temp_dir())?;
    let mut command = cargo_subcommand_command("mutants");
    configure_mutants(&mut command, &scratch, &output)?;
    command.envs(gate.gpu_environment(&render_packages)?);
    let metadata = host_files::metadata(&command)?;
    let render = host_files::named_packages(&metadata, &render_packages)?;
    let status = command
        .args(["--package", "acacia-render"])
        .args(RENDER_FILES.iter().flat_map(|file| ["--file", *file]))
        .arg("--no-shuffle")
        .args(&memory)
        .status()
        .map_err(|err| format!("failed to start cargo: {err}"))?;
    if !completed(status) {
        return Err(format!(
            "cargo-mutants render scope: cargo mutants failed with {}",
            exit_status_label(status)
        ));
    }
    memory::confirm(&memory)?;
    scratch.snapshot.require_lockfile()?;
    let build = probe::Build {
        template: &command,
        packages: &render,
        selected: &render,
        features: &[],
    };
    let (outcomes, missed_path) = outcomes::read_outcomes(&output)?;
    outcomes::judge(
        outcomes,
        &missed_path,
        &uncounted,
        &build,
        &gate.profile().describe(),
        &package_gpu,
    )
}

fn scoped_packages(root: &Path, gate: &gate::Gate, changed: Option<&[PathBuf]>) -> Result<Vec<String>, String> {
    let metadata = host_files::metadata_at(root)?;
    Ok(gate.admit(&host_files::package_names(&metadata, changed)))
}

fn workspace_members(root: &Path) -> Result<Vec<String>, String> {
    Ok(host_files::package_names(&host_files::metadata_at(root)?, None))
}

/// The ledger's entries for `packages`, checked against the mutants they have
/// before any long step runs.
fn uncounted_mutants<'a>(
    root: &Path,
    ledger: &'a [ledger::Entry],
    packages: &[String],
) -> Result<Vec<&'a ledger::Entry>, String> {
    ledger::applicable(ledger, &workspace_members(root)?, packages, |packages| {
        ledger::list(root, packages)
    })
}

/// The package scope's baseline, which `diff` runs for each package too:
/// the gate steps of a package and its test packages, with their producers,
/// through `just check`, timed. cargo-mutants runs with those steps'
/// environment and timeout, skipping its own baseline only when one of those
/// steps built the mutation build's exact feature set.
///
/// The baseline's build folders stay locked while the baseline is alive, so
/// run-steps leaves them to the mutated tests, which find the fixtures the
/// producers built; the locks go with the baseline, when the package's run
/// ends.
struct Baseline {
    /// The gate step ids the verifier baseline ran.
    steps: Vec<String>,
    elapsed: Duration,
    /// The steps' environment from the plan.
    environment: BTreeMap<String, String>,
    /// The build folders of the steps and their producers.
    folders: BTreeSet<PathBuf>,
    /// Where the steps' test executables may be, in the order to look.
    targets: Vec<PathBuf>,
    _locks: locks::FolderLocks,
}

impl Baseline {
    /// Runs the baseline of `package` and `test_packages`, logging each step
    /// to `<output>/baseline`.
    fn run(
        root: &Path,
        gate: &gate::Gate,
        package: &str,
        test_packages: &[String],
        output: &Path,
    ) -> Result<Self, String> {
        let step_ids = gate.package_steps(package, test_packages);
        let selected = gate.selected(root, &step_ids)?;
        let locks = locks::FolderLocks::take(&selected.folders)?;
        let elapsed = gate.baseline(root, &step_ids, &output.join("baseline"))?;
        Ok(Self {
            steps: step_ids,
            elapsed,
            environment: selected.environment,
            folders: selected.folders,
            targets: scratch::staging_targets(root, selected.targets, std::env::var_os("CARGO_TARGET_DIR")),
            _locks: locks,
        })
    }
}

/// A run of several packages, `diff` or `sweep`.
struct EachScope<'a> {
    args: &'a [&'a OsStr],
    /// Each package reports to its own folder in this one.
    output: PathBuf,
    /// Printed for a package whose scope holds no mutant.
    none: &'static str,
    /// Whether the run fails when no package's scope holds a mutant.
    needs_one: bool,
    /// Whether each package runs the package scope's baseline before
    /// cargo-mutants, rather than cargo-mutants' own.
    gated_baseline: bool,
}

/// Each of `packages` in a cargo-mutants run of its own, in one scratch copy
/// shared by all unless each has its gated baseline, in which case each gets a
/// copy of its own that links the baseline's held build folders:
/// cargo-mutants gives every cargo command it runs the same feature
/// arguments, and each package is built with its own breadth steps' features.
/// Every package runs; the run fails naming each that failed, and a red
/// baseline stops only its own package.
///
/// A package's baseline runs before its copy takes the checkout's snapshot
/// lock, as in the package scope: the steps' feature checks and tests take it
/// too. The baseline stays held until the package's run ends.
fn run_each(
    root: &Path,
    gate: &gate::Gate,
    ledger: &[ledger::Entry],
    packages: &[String],
    scope: &EachScope<'_>,
) -> Result<(), String> {
    let uncounted = uncounted_mutants(root, ledger, packages)?;
    let memory = memory::arguments(root)?;
    let mut failures = Vec::new();
    // Without a baseline per package, the packages share one copy and its
    // build. With one, each package gets its own copy once its baseline is
    // held, so the baseline's steps never wait for a copy's snapshot lock.
    let shared = if scope.gated_baseline {
        None
    } else {
        Some(Scratch::prepare(root, &std::env::temp_dir())?)
    };
    let mut tested = false;
    for package in packages {
        let names = std::slice::from_ref(package);
        let uncounted: Vec<_> = uncounted
            .iter()
            .copied()
            .filter(|entry| entry.package == *package)
            .collect();
        let package_gpu = gate.package_gpu(names, &uncounted);
        if let Some(line) = package_gpu.announce_for(package) {
            println!("{line}");
        }
        let baseline = if scope.gated_baseline {
            match Baseline::run(root, gate, package, &[], &scope.output.join(package)) {
                Ok(baseline) => Some(baseline),
                Err(error) => {
                    failures.push(format!("{package}: {error}"));
                    continue;
                }
            }
        } else {
            None
        };
        println!("==> Mutating {package}");
        let output = scope.output.join(package);
        let run = ScopeRun {
            scope: scope.args,
            package_names: names,
            selected: names,
            output: &output,
            test_packages: &[],
            shard: None,
            baseline: baseline.as_ref(),
            memory: &memory,
            uncounted: &uncounted,
            package_gpu: &package_gpu,
            none: Some(scope.none),
        };
        let result = match &shared {
            Some(scratch) => run_scope(scratch, gate, run),
            None => Scratch::prepare(root, &std::env::temp_dir()).and_then(|scratch| run_scope(&scratch, gate, run)),
        };
        match result {
            Ok(found) => tested |= found,
            Err(error) => failures.push(format!("{package}: {error}")),
        }
    }
    if !failures.is_empty() {
        return Err(failures.join("\n"));
    }
    if scope.needs_one && !tested {
        return Err(format!(
            "cargo mutants found no mutants to test in {}; an empty scope means the gate is inert",
            packages.join(", ")
        ));
    }
    Ok(())
}

struct ScopeRun<'a> {
    scope: &'a [&'a OsStr],
    package_names: &'a [String],
    /// The packages cargo-mutants' test commands select: the test packages,
    /// or else the mutated ones. They are built with their breadth steps'
    /// features.
    selected: &'a [String],
    output: &'a Path,
    test_packages: &'a [String],
    shard: Option<&'a str>,
    /// The package scope's baseline, when it ran; else cargo-mutants runs
    /// its own.
    baseline: Option<&'a Baseline>,
    /// The cargo-mutants arguments that bound the test processes' memory.
    memory: &'a [String],
    /// The ledger's entries for the mutated packages: they run, and their
    /// misses are not counted.
    uncounted: &'a [&'a ledger::Entry],
    /// Whether `gpu`-tier test steps cover this package's run, and on which
    /// host adapter.
    package_gpu: &'a gpu::PackageGpu,
    /// What a scope that holds no mutant prints, and then passes; with a
    /// baseline, so does a scope whose every mutant is unviable. Without it,
    /// a scope that finds none tests nothing, and fails.
    none: Option<&'static str>,
}

/// One cargo-mutants run in `scratch`; true when it found mutants to test.
fn run_scope(scratch: &Scratch, gate: &gate::Gate, run: ScopeRun<'_>) -> Result<bool, String> {
    require_mutants()?;
    let mut command = cargo_subcommand_command("mutants");
    configure_mutants(&mut command, scratch, run.output)?;
    let _fixtures = match run.baseline {
        Some(baseline) => {
            command.envs(&baseline.environment);
            Some((
                scratch.link_folders(&baseline.folders)?,
                scratch.link_staged(&baseline.targets)?,
            ))
        }
        None => {
            command.envs(gate.gpu_environment(run.selected)?);
            None
        }
    };
    let metadata = host_files::metadata(&command)?;
    let packages = host_files::named_packages(&metadata, run.package_names)?;
    let selected = host_files::named_packages(&metadata, run.selected)?;
    let declared: Vec<(&str, BTreeSet<&str>)> = selected
        .iter()
        .map(|package| {
            (
                package.name.as_str(),
                package.features.keys().map(String::as_str).collect(),
            )
        })
        .collect();
    let mut enabled = BTreeSet::new();
    for (name, package_declared) in &declared {
        enabled.extend(features::enabled(name, package_declared, &gate.step_features(name)));
    }
    let features = features::arguments(&enabled);
    let excluded = host_files::exclude(&command, &packages, &selected, &features)?;
    command.args(run.scope);
    for package in run.package_names {
        command.arg("--package").arg(package);
    }
    for package in run.test_packages {
        command.arg("--test-package").arg(package);
    }
    command.args(&features);
    if let Some(shard) = run.shard {
        // Shard k of N takes every Nth mutant, so any one shard samples the
        // whole package instead of one run of its files.
        command.arg("--shard").arg(shard).args(["--sharding", "round-robin"]);
    }
    if let Some(baseline) = run.baseline {
        if gate.baseline_matches_features(&baseline.steps, &declared, &features) {
            command.arg("--baseline").arg("skip");
        }
        command
            .arg("--timeout")
            .arg(gate::timeout(baseline.elapsed).to_string());
    }
    command.args(run.memory);
    for path in excluded {
        println!("==> Not compiled on this host, left out: {path}");
        command.arg("--exclude").arg(path);
    }
    let status = command
        .status()
        .map_err(|err| format!("failed to start cargo: {err}"))?;
    if !completed(status) {
        if status.code() == Some(4) {
            return Err(format!(
                "unmutated baseline failed with features `{}` ({})",
                features.join(" "),
                exit_status_label(status)
            ));
        }
        return Err(format!("cargo mutants failed with {}", exit_status_label(status)));
    }
    memory::confirm(run.memory)?;
    scratch.snapshot.require_lockfile()?;
    // cargo-mutants writes no report when it finds nothing to test.
    if status.success() && !run.output.join("mutants.out/outcomes.json").is_file() {
        if let Some(none) = run.none {
            println!("{none}");
            return Ok(false);
        }
        return Err(format!(
            "cargo mutants found no mutants to test in {}; an empty scope means the gate is inert",
            run.package_names.join(", ")
        ));
    }
    let (outcomes, missed_path) = outcomes::read_outcomes(run.output)?;
    // The gated baseline built and passed the unmutated code, so a scope
    // whose every mutant fails to build holds none a test could judge.
    if let (Some(none), Some(_)) = (run.none, run.baseline)
        && outcomes::all_unviable(&outcomes)
    {
        println!("==> Every mutant failed to build ({} unviable).", outcomes.unviable);
        println!("{none}");
        return Ok(false);
    }
    let build = probe::Build {
        template: &command,
        packages: &packages,
        selected: &selected,
        features: &features,
    };
    outcomes::judge(
        outcomes,
        &missed_path,
        run.uncounted,
        &build,
        &gate.profile().describe(),
        run.package_gpu,
    )
    .map(|()| true)
}

/// Whether cargo-mutants tested every mutant and wrote its report: it exits
/// 0 when every mutant was caught or unviable, 2 when one was missed, and 3
/// when one timed out, missed ones or not. Any other status is a failure of
/// the run itself, such as a red baseline (4). The report, not the status,
/// says whether the run passes.
fn completed(status: ExitStatus) -> bool {
    status.success() || matches!(status.code(), Some(2 | 3))
}

/// `command` runs cargo-mutants in `scratch` and reports to `output`.
fn configure_mutants(command: &mut Command, scratch: &Scratch, output: &Path) -> Result<(), String> {
    scratch.configure(command);
    command
        .args(["--in-place", "--config", "mutants.toml", "--output"])
        .arg(output);
    // cargo-mutants creates the last folder of `--output` and not its parents,
    // such as `target/mutants/diff` in a checkout no run has reported to.
    std::fs::create_dir_all(output).map_err(|err| format!("create {}: {err}", output.display()))?;
    retire_report(output)
}

/// Move the last run's report aside, as cargo-mutants does when it writes a
/// new one: a run that finds nothing to test writes none, and must not be
/// read as the last run's.
fn retire_report(output: &Path) -> Result<(), String> {
    let report = output.join("mutants.out");
    if !report.exists() {
        return Ok(());
    }
    let old = output.join("mutants.out.old");
    if old.exists() {
        std::fs::remove_dir_all(&old).map_err(|err| format!("remove {}: {err}", old.display()))?;
    }
    std::fs::rename(&report, &old).map_err(|err| format!("move {} aside: {err}", report.display()))
}

fn package_usage() -> String {
    "Usage: just prove mutants package <name> [--test-package <name>]... [--shard k/N] [--engine-profile <selector>]"
        .to_string()
}

#[cfg(test)]
#[path = "tests/mutants/mod.rs"]
mod tests;
