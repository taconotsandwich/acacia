#[path = "bench/capabilities.rs"]
mod capabilities;
use acacia_dev_support::DEFAULT_ENGINE_PROFILE;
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

pub(super) fn execute(action: &str, args: Vec<String>) -> Result<bool, String> {
    if action == "help" {
        print_help();
        return Ok(false);
    }
    if !["list", "check", "build", "run", "show", "functions", "compare"].contains(&action) {
        return Err(format!(
            "unknown benchmark command '{action}'; expected list, check, build, run, show, functions or compare"
        ));
    }
    let gate_value = match env::var("ACACIA_BENCH_GATE") {
        Ok(value) => Some(value),
        Err(env::VarError::NotPresent) => None,
        Err(env::VarError::NotUnicode(value)) => {
            return Err(format!("unknown ACACIA_BENCH_GATE value {value:?}"));
        }
    };
    let comparison_gate = storage::ComparisonGate::parse(gate_value.as_deref())?;
    let options = options::BenchOptions::parse(action, args)?;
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
    if matches!(action, "build" | "run") {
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
        "run" => return runner::run(&root, &selection, &options),
        "show" => {
            let home = storage::namespace::Namespace::open(&storage::home()?, &root, "show")?.directory;
            for line in storage::latest_run_lines(&home, &options.set)? {
                println!("{line}");
            }
        }
        "compare" => {
            let name = options.baseline.as_deref().ok_or("compare requires --baseline NAME")?;
            return storage::compare_run(
                &storage::namespace::Namespace::open(&storage::home()?, &root, "compare")?.directory,
                &options.set,
                &provenance::source(&root)?,
                name,
                if options.set_baseline {
                    options.reason.as_deref()
                } else {
                    None
                },
                comparison_gate,
            );
        }
        _ => unreachable!("validated action"),
    }
    Ok(false)
}

fn print_help() {
    println!("Usage: just bench COMMAND [SET|TARGET] [OPTIONS]");
    println!("Build, measure and compare workloads declared in benchmarks.toml.");
    println!("SET|TARGET defaults to all; use list to see cases and capabilities.");
    println!();
    println!("Commands:");
    println!("  list [SET|TARGET]     List case IDs, owning targets, runners and capabilities.");
    println!("  check                Validate the entire registry and source coverage; no set argument.");
    println!("  build [SET|TARGET]    Prepare/cache binaries, samples and fixtures without measuring.");
    println!("  run [SET|TARGET]      Prepare current inputs, measure repeats, save the latest run");
    println!("                       and print each case's median, extremes and repeat count.");
    println!("  show [SET|TARGET]     Print the saved values of this worktree's latest run again.");
    println!("  functions CASE        Print the functions the instructions of CASE's latest run are in,");
    println!("                       and those that moved when it ran beside a baseline.");
    println!("  compare [SET|TARGET]  Compare the latest current-source run with a named baseline;");
    println!("                       each verdict shows the baseline and current medians and the change.");
    println!("  help                 Show this help; COMMAND --help shows the same reference.");
    println!();
    println!("Build and run options:");
    println!("  --engine-profile SEL Scope host crates to a bundled profile, package list, or .toml file;");
    println!("                       defaults to {DEFAULT_ENGINE_PROFILE}; name the packages a target needs.");
    println!();
    println!("Run options:");
    println!("  --repeat N           Independent repeats, 1..30 (default 5).");
    println!("  --quiet              Attest a reserved host for relative timing comparisons.");
    println!("  --baseline NAME      Run retained baseline programs beside the candidate for pairing.");
    println!("                       Omit when collecting new cases for baseline promotion.");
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
