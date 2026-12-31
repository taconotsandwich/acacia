//! A smoke run shows that every workload still builds and runs to its end:
//! it starts each case once, outside Valgrind, and measures and saves nothing.

use super::{
    super::{execute, options::BenchOptions, prepare, registry::BenchmarkSelection, storage},
    workspace::Workspace,
};
use std::path::Path;

pub(in crate::bench) fn run(root: &Path, selection: &BenchmarkSelection, options: &BenchOptions) -> Result<(), String> {
    let home = storage::namespace::Namespace::open(&storage::home()?, root, "smoke")?.directory;
    let _storage = storage::retention::reserve(&home)?;
    let artifact = prepare::build_at(root, selection, &options.set, options.engine_profile.as_deref(), &home)?;
    let working = Workspace::new(&home, &storage::identity())?;
    let programs = working.prepare(&home, &artifact, "candidate")?;
    let raw = working.raw();
    let (mut started, mut failed, mut unavailable) = (0_usize, 0_usize, 0_usize);
    for target in &selection.targets {
        let program = programs
            .iter()
            .find(|program| program.target == target.id)
            .ok_or_else(|| format!("{} is not prepared", target.id))?;
        if let Some(reason) = program.environment.get("ACACIA_BENCH_PREPARATION_FAILED") {
            println!("FAILED {} preparation: {reason}", target.id);
            failed += 1;
            continue;
        }
        if program.environment.contains_key("ACACIA_BENCH_UNAVAILABLE") {
            unavailable += 1;
            continue;
        }
        let cases = if target.grouped() {
            vec![None]
        } else {
            target.cases.iter().map(|case| Some(case.as_str())).collect()
        };
        for case in cases {
            let label = case.unwrap_or(&target.id);
            match execute::start(target, program, case, &raw.join(&target.id).join(label)) {
                Ok(()) => {
                    println!("STARTED {label}");
                    started += 1;
                }
                Err(error) => {
                    println!("FAILED {label}: {error}");
                    failed += 1;
                }
            }
        }
    }
    println!("SMOKE started={started} failed={failed} unavailable targets={unavailable}");
    if failed > 0 {
        Err("a benchmark workload did not build or did not run to its end".into())
    } else if started == 0 {
        Err("no benchmark workload can run on this host, so the smoke run shows nothing".into())
    } else {
        Ok(())
    }
}
