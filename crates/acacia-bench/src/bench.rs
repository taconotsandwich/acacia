use std::{env, path::Path, process::Command};
#[path = "bench/bundle_size.rs"]
mod bundle_size;
#[path = "bench/ci.rs"]
mod ci;
#[path = "bench/command_status.rs"]
pub(super) mod command_status;
#[path = "bench/execute.rs"]
mod execute;
#[path = "bench/fixtures.rs"]
mod fixtures;
#[path = "bench/metrics.rs"]
mod metrics;
#[path = "bench/native_fixtures.rs"]
mod native_fixtures;
#[path = "bench/options.rs"]
mod options;
#[path = "bench/prepare.rs"]
mod prepare;
#[path = "bench/provenance.rs"]
mod provenance;
#[path = "bench/quiet.rs"]
mod quiet;
#[path = "bench/registry.rs"]
mod registry;
#[path = "bench/runner.rs"]
mod runner;
#[path = "bench/storage.rs"]
mod storage;
#[path = "bench/test_harness.rs"]
mod test_harness;

pub(super) fn execute(action: &str, args: Vec<String>) -> Result<bool, String> {
    if action == "help" {
        print_help();
        return Ok(false);
    }
    if !["list", "check", "build", "run", "compare"].contains(&action) {
        return Err(format!(
            "unknown benchmark command '{action}'; expected list, check, build, run or compare"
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
    if action == "check" && options.set != "all" {
        return Err("unexpected argument to bench check".into());
    }
    let root = acacia_dev_support::workspace_root()?;
    let registry = registry::BenchmarkRegistry::load(&root)?;
    if action == "check" {
        if options.set != "all" {
            return Err("unexpected argument to bench check".into());
        }
        for set in registry.public_sets() {
            println!("{set}: {} cases", registry.select(set)?.case_count());
        }
        println!("benchmark registry is valid");
        return Ok(false);
    }
    let selection = registry.select(&options.set)?;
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
            for sample in &selection.samples {
                inspect_sample(&root, sample)?;
            }
            prepare::build(&root, &selection, &options.set)?;
        }
        "run" => return runner::run(&root, &selection, &options),
        "compare" => {
            let name = options
                .baseline
                .as_deref()
                .ok_or("compare requires --baseline NAME")?;
            return storage::compare_run(
                &storage::home()?,
                &format!("{}-{}", provenance::workspace_key(&root), options.set),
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
    println!("just bench list|check|build|run|compare [SET|TARGET]");
    println!("  build prepares every binary and fixture before a run can start");
    println!("  run [--repeat 5] [--quiet] [--allow-unavailable CAPABILITY]");
    println!("  compare --baseline NAME [--set-baseline --reason TEXT]");
    println!("Results, prepared binaries and reasoned baselines persist outside target.");
    println!(
        "Local comparisons fail on every conclusive regression; noisy results are INCONCLUSIVE."
    );
    println!(
        "ACACIA_BENCH_GATE=linux-instructions limits CI failures to Linux instruction regressions."
    );
}

fn inspect_sample(root: &Path, sample: &str) -> Result<(), String> {
    let status = Command::new("cargo")
        .current_dir(root)
        .args(["run", "--quiet", "-p", "acacia-dev-inspect", "--", sample])
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("sample {sample} inspection failed"))
    }
}
