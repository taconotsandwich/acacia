use std::{collections::BTreeMap, path::Path, process::Command};

use acacia_dev_support::process_helpers::exit_status_label;

#[path = "bench/baseline.rs"]
mod baseline;
#[path = "bench/bundle_size.rs"]
mod bundle_size;
#[path = "bench/options.rs"]
mod options;
#[path = "bench/registry.rs"]
mod registry;
#[path = "bench/runner.rs"]
mod runner;

use options::BenchOptions;
use registry::BenchmarkRegistry;

pub(super) fn bench(args: Vec<String>) -> Result<(), String> {
    let options = BenchOptions::parse(args)?;
    if options.help {
        print_bench_help();
        return Ok(());
    }
    let root = acacia_dev_support::workspace_root()?;
    let registry = BenchmarkRegistry::load(&root)?;
    let selection = registry.select(&options.set)?;
    let sample_paths = canonical_sample_paths(&selection.samples)?;
    let inspect_task: &[&str] = if options.allowed_unavailable.contains("gpu") {
        &["_inspect-software-adapter"]
    } else {
        &[]
    };
    for sample in &selection.samples {
        inspect_sample(&root, inspect_task, sample)?;
    }
    let mut measurements = baseline::Measurements::default();
    for _ in 0..options.repeat {
        let report = runner::run_selection(
            &root,
            &selection,
            &sample_paths,
            &options.allowed_unavailable,
        )?;
        if options.baseline.is_some() {
            measurements.capture(&root, &report.cases)?;
        }
    }
    if let Some(mode) = options.baseline {
        baseline::apply(
            &root,
            &measurements,
            mode,
            options.regression_threshold,
            options.spread_bound,
        )?;
    }
    Ok(())
}

/// Inspects one sample as `just inspect` does, through its own build so the
/// benchmark runner does not link the editor.
fn inspect_sample(root: &Path, task: &[&str], sample: &str) -> Result<(), String> {
    let status = Command::new("cargo")
        .current_dir(root)
        .args(["run", "--quiet", "-p", "acacia-dev-inspect", "--"])
        .args(task)
        .arg(sample)
        .status()
        .map_err(|error| format!("start the inspection of {sample}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "the inspection of {sample} failed with {}",
            exit_status_label(status)
        ))
    }
}

pub(super) fn list(args: Vec<String>) -> Result<(), String> {
    let options = acacia_dev_support::SelectionOptions::parse("bench list", &args)?;
    if options.help {
        print_bench_list_help();
        return Ok(());
    }
    let set = options.selection;
    let root = acacia_dev_support::workspace_root()?;
    let registry = BenchmarkRegistry::load(&root)?;
    let selection = registry.select(&set)?;
    for target in &selection.targets {
        for case in &target.cases {
            println!(
                "{}\t{}\t{}\tsamples={}\tcapabilities={}",
                set,
                target.id,
                case,
                target.samples.join(","),
                target.capabilities.join(",")
            );
        }
    }
    println!("{} cases", selection.case_count());
    Ok(())
}

fn print_bench_help() {
    println!("just bench [set] [--allow-unavailable gpu] [--baseline record|compare]");
    println!("           [--repeat 1..10] [--regression-threshold percent]");
    println!("           [--spread-bound percent]");
    println!("just bench list [set]  List benchmark cases without running them.");
    println!("just bench check       Validate the benchmark registry.");
    println!();
    println!("Run one extendable benchmark set after inspecting its canonical samples.");
    println!("Record or compare Criterion medians with --baseline.");
    println!("--repeat defaults to 1 and is valid only with --baseline.");
    println!("--regression-threshold defaults to 5.0% and requires --baseline compare.");
    println!("--spread-bound defaults to 15.0% and requires --baseline compare.");
    println!("Sets: all, core, network, scripting-cs, scripting-rs, tilemap, terrain, build");
}

fn print_bench_list_help() {
    println!("just bench list [set]");
    println!();
    println!("List the cases in an extendable benchmark set without running them.");
    println!("Sets: all, core, network, scripting-cs, scripting-rs, tilemap, terrain, build");
}

pub(super) fn check(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just bench check".to_string());
    }
    let root = acacia_dev_support::workspace_root()?;
    let registry = BenchmarkRegistry::load(&root)?;
    for set in registry.public_sets() {
        let selection = registry.select(set)?;
        println!("{set}: {} cases", selection.case_count());
    }
    println!("benchmark registry is valid");
    Ok(())
}

fn canonical_sample_paths(samples: &[String]) -> Result<BTreeMap<String, String>, String> {
    let mut paths = BTreeMap::new();
    for id in samples {
        let path =
            acacia_project::scaffold::sample_project_path(id).map_err(|err| err.to_string())?;
        let canonical = std::fs::canonicalize(&path)
            .map_err(|err| format!("canonicalize sample {}: {err}", path.display()))?;
        if !canonical.is_absolute() {
            return Err(format!(
                "sample path is not absolute: {}",
                canonical.display()
            ));
        }
        paths.insert(id.clone(), canonical.to_string_lossy().into_owned());
    }
    Ok(paths)
}
