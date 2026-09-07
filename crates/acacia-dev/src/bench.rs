use std::collections::BTreeMap;

use acacia_project::manifest::GraphicsSoftwareAdapterPolicy;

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
    let root = super::workspace_root()?;
    let registry = BenchmarkRegistry::load(&root)?;
    let selection = registry.select(&options.set)?;
    let sample_paths = canonical_sample_paths(&selection.samples)?;
    let software_adapter_policy = if options.allowed_unavailable.contains("gpu") {
        GraphicsSoftwareAdapterPolicy::Require
    } else {
        GraphicsSoftwareAdapterPolicy::Forbid
    };
    let import_fixture_worker = if software_adapter_policy == GraphicsSoftwareAdapterPolicy::Require
    {
        Some(super::import_artifacts::build_import_fixture_worker(&root)?)
    } else {
        None
    };
    for sample in &selection.samples {
        super::inspect::inspect(
            vec![sample.clone()],
            software_adapter_policy,
            import_fixture_worker.as_deref(),
        )?;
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

pub(super) fn list(args: Vec<String>) -> Result<(), String> {
    let options = crate::SelectionOptions::parse("bench list", &args)?;
    if options.help {
        print_bench_list_help();
        return Ok(());
    }
    let set = options.selection;
    let root = super::workspace_root()?;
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
    let root = super::workspace_root()?;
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
