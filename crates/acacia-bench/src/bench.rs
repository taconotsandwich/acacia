#[path = "bench/capabilities.rs"]
mod capabilities;
use acacia_dev_support::DEFAULT_ENGINE_PROFILE;
use acacia_engine_packages::REQUIRED_ENGINE_PACKAGE;
use std::env;
#[path = "bench/command_status.rs"]
pub(super) mod command_status;
#[path = "bench/execute.rs"]
mod execute;
#[path = "bench/fixtures.rs"]
mod fixtures;
#[path = "bench/functions.rs"]
mod functions;
#[path = "bench/metrics.rs"]
mod metrics;
#[path = "bench/options.rs"]
mod options;
#[path = "bench/prepare.rs"]
mod prepare;
#[path = "bench/provenance.rs"]
mod provenance;
#[path = "bench/quiet.rs"]
mod quiet;
mod registry;
#[path = "bench/runner.rs"]
mod runner;
#[path = "bench/storage.rs"]
mod storage;

/// The exit status of a gate on a machine without its baseline: what a
/// verifier step exits with when it cannot run here.
pub(super) const UNAVAILABLE_EXIT: u8 = 77;

/// Why a command did not complete.
#[derive(Debug)]
pub(super) struct Failure {
    pub(super) message: String,
    /// The command could not run on this machine; nothing is wrong with the source.
    pub(super) unavailable: bool,
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self {
            message,
            unavailable: false,
        }
    }
}

impl From<&str> for Failure {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

const COMMANDS: [&str; 10] = [
    "list",
    "check",
    "build",
    "smoke",
    "run",
    "show",
    "functions",
    "compare",
    "record",
    "gate",
];

pub(super) fn execute(action: &str, args: Vec<String>) -> Result<bool, Failure> {
    if action == "help" {
        print_help();
        return Ok(false);
    }
    if !COMMANDS.contains(&action) {
        return Err(format!(
            "unknown benchmark command '{action}'; expected one of {}",
            COMMANDS.join(", ")
        )
        .into());
    }
    let gate_value = match env::var("ACACIA_BENCH_GATE") {
        Ok(value) => Some(value),
        Err(env::VarError::NotPresent) => None,
        Err(env::VarError::NotUnicode(value)) => {
            return Err(format!("unknown ACACIA_BENCH_GATE value {value:?}").into());
        }
    };
    let comparison_gate = storage::ComparisonGate::parse(gate_value.as_deref())?;
    let mut options = options::BenchOptions::parse(action, args)?;
    if options.help {
        print_help();
        return Ok(false);
    }
    let root = acacia_dev_support::workspace_root().map_err(|error| error.to_string())?;
    let registry = registry::load(&root)?;
    if action == "check" {
        for set in registry.public_sets() {
            let selection = registry.select(set).map_err(|error| error.to_string())?;
            println!("{set}: {} cases", selection.case_count());
        }
        println!("benchmark registry is valid");
        return Ok(false);
    }
    if action == "functions" {
        let home = storage::namespace::Namespace::open(&storage::home()?, &root, action)?.directory;
        for line in functions::lines(&home, &options.set)? {
            println!("{line}");
        }
        return Ok(false);
    }
    let selection = registry.select(&options.set).map_err(|error| error.to_string())?;
    if matches!(action, "build" | "smoke" | "run" | "record" | "gate") {
        if options.engine_profile.is_none() {
            options.engine_profile = env::var("ACACIA_ENGINE_PROFILE")
                .ok()
                .and_then(|ids| checked_profile(&ids));
        }
        let home = storage::namespace::Namespace::open(&storage::home()?, &root, action)?.directory;
        let _reservation = storage::retention::reserve(&home)?;
        storage::retention::prune_current_targets(&home, &registry.targets.keys().cloned().collect())?;
    }
    match action {
        "list" => {
            for target in &selection.targets {
                for case in &target.cases {
                    println!(
                        "{}\t{}\t{}\t{}\tcapabilities={}",
                        options.set,
                        target.id,
                        case,
                        target.runner,
                        target.capabilities.join(",")
                    );
                }
            }
            println!("{} cases", selection.case_count());
        }
        "build" => {
            prepare::build(&root, &selection, &options.set, options.engine_profile.as_deref())?;
        }
        "smoke" => runner::smoke::run(&root, &selection, &options)?,
        "run" => return Ok(runner::run(&root, &selection, &options)?),
        "show" => {
            let home = storage::namespace::Namespace::open(&storage::home()?, &root, "show")?.directory;
            for line in storage::latest_run_lines(&home, &options.set)? {
                println!("{line}");
            }
        }
        "compare" | "record" | "gate" => {
            // Taken, so that a run of `record` or `gate` measures the candidate alone.
            let name = options.baseline.take().ok_or("a comparison requires --baseline NAME")?;
            let open = || storage::namespace::Namespace::open(&storage::home()?, &root, action);
            if action == "gate" {
                let targets = selection.targets.iter().map(|target| target.id.clone()).collect();
                storage::require_baseline(&open()?.directory, &options.set, &name, &targets).map_err(|message| {
                    Failure {
                        message,
                        unavailable: true,
                    }
                })?;
            }
            if action != "compare" {
                runner::run(&root, &selection, &options)?;
            }
            let judged = storage::judge_run(
                &open()?.directory,
                &options.set,
                &provenance::source(&root)?,
                &name,
                options.reason.as_deref(),
                comparison_gate,
            )?;
            return if action == "gate" {
                Ok(judged.gate().map(|()| false)?)
            } else {
                Ok(judged.inconclusive > 0)
            };
        }
        _ => unreachable!("validated action"),
    }
    Ok(false)
}

/// The selector of the packages a check runs at. A check names every enabled
/// package, the required one too, which a selector leaves out: alone it is the
/// default profile.
fn checked_profile(enabled: &str) -> Option<String> {
    let optional: Vec<_> = enabled
        .split(',')
        .map(str::trim)
        .filter(|id| !id.is_empty() && *id != REQUIRED_ENGINE_PACKAGE)
        .collect();
    (!optional.is_empty()).then(|| optional.join(","))
}

fn print_help() {
    println!("Usage: just bench COMMAND [SET|TARGET] [OPTIONS]");
    println!("Build, measure and compare workloads declared in benchmarks.toml.");
    println!("SET|TARGET defaults to all; use list to see cases and capabilities.");
    println!();
    println!("Commands:");
    println!("  list [SET|TARGET]     List case IDs, owning targets, runners and capabilities.");
    println!("  check                Validate the entire registry and source coverage; no set argument.");
    println!("  covering [BASE]      List targets covering changes since BASE (default main) or");
    println!("                       --path PATH..., counted first, with ready run commands.");
    println!("  build [SET|TARGET]    Prepare/cache binaries, samples and fixtures without measuring.");
    println!("  smoke [SET|TARGET]    Build, then start every case once outside Valgrind; fail when one");
    println!("                       does not build or run to its end. Measures and saves nothing.");
    println!("  run [SET|TARGET]      Prepare current inputs, measure repeats, save the latest run");
    println!("                       and print each case's median, extremes and repeat count.");
    println!("  show [SET|TARGET]     Print the saved values of this worktree's latest run again.");
    println!("  functions CASE        Print the functions the instructions of CASE's latest run are in,");
    println!("                       and those that moved when it ran beside a baseline.");
    println!("  compare [SET|TARGET]  Compare the latest current-source run with a named baseline;");
    println!("                       each verdict shows the baseline and current medians and the change.");
    println!("  record [SET|TARGET]   Run, then save the results as a named baseline.");
    println!("  gate [SET|TARGET]     Run, then fail on a regression against a named baseline and when");
    println!("                       no sample could be judged; exit {UNAVAILABLE_EXIT} without the baseline.");
    println!("  help                 Show this help; COMMAND --help shows the same reference.");
    println!();
    println!("Build, smoke, run, record and gate options:");
    println!("  --engine-profile SEL Scope host crates to a bundled profile, package list, or .toml file;");
    println!(
        "                       defaults to ACACIA_ENGINE_PROFILE, else {DEFAULT_ENGINE_PROFILE}; name the packages"
    );
    println!("                       a target needs.");
    println!();
    println!("Run, record and gate options:");
    println!("  --repeat N           Independent repeats, 1..30 (default 5).");
    println!("  --quiet              Attest a reserved host for relative timing comparisons.");
    println!("  --baseline NAME      With run: run retained baseline programs beside the candidate for");
    println!("                       pairing; omit when collecting new cases for baseline promotion.");
    println!("                       With record: the name to save. With gate: the reference.");
    println!("  --reason TEXT        Required nonempty explanation with record.");
    println!("  Available timed targets always execute; absolute bounds apply on every host.");
    println!("  --quiet qualifies relative timing only; missing/noisy qualification is INCONCLUSIVE.");
    println!();
    println!("Compare options:");
    println!("  --baseline NAME      Required named reference for this set/target.");
    println!("  --set-baseline       Save conclusive latest samples and absence reasons as NAME.");
    println!("  --reason TEXT        Required nonempty explanation with --set-baseline only.");
    println!("  Promotion requires current-source results; rebuild/run after a source change.");
    println!("  Conclusive relative regressions may be accepted with a recorded reason.");
    println!("  Failed or over-limit targets are saved as absent and still fail the command.");
    println!();
    println!("  -h, --help           Show this help without building or probing workloads.");
    println!("Baseline names start with an ASCII letter/digit; then letters, digits, -, _,");
    println!("or single dots (no '..'). Results persist outside target under ACACIA_BENCH_HOME");
    println!("or the platform state directory; runs are per worktree, baselines share the store.");
    println!("Local comparisons fail on every conclusive regression; noisy results are INCONCLUSIVE.");
    println!("ACACIA_BENCH_GATE=linux-instructions limits CI relative failures to Linux instructions.");
    println!("Candidate absolute breaches and workload failures always fail; inconclusive commands exit 3.");
    println!();
    println!("Example: just bench compare core --baseline local --set-baseline --reason 'reserved host'");
}

#[cfg(test)]
#[path = "tests/unit_support.rs"]
pub(crate) mod test_support;
