use std::{env, hint::black_box, path::PathBuf};

use acacia_benchmark_support::Instructions;
use criterion::Criterion;

#[allow(
    dead_code,
    reason = "the counter entrypoint and image checks share this oracle"
)]
#[path = "support/subsurface_quality.rs"]
mod oracle;

use oracle::reference::{DIVISIONS, Kernel, SIZE, TEXEL, compact_source, footprint_reference};

fn run(c: &mut Criterion<Instructions>) {
    let directory = PathBuf::from(
        env::var_os("ACACIA_BENCH_FIXTURE")
            .expect("the registry must prepare the subsurface oracle source"),
    );
    let fixture = oracle::load(&directory).expect("load prepared subsurface source");
    let mut group = c.benchmark_group("subsurface-reference");
    acacia_benchmark_support::criterion_case!(group, "shader.subsurface.source", |b| b
        .iter(|| black_box(compact_source())));
    acacia_benchmark_support::criterion_case!(group, "shader.subsurface.reference.compact", |b| {
        b.iter(|| {
            let coarse = Kernel::new(1.0, 1.0, DIVISIONS[0]);
            let fine = Kernel::new(1.0, 1.0, DIVISIONS[1]);
            black_box((
                coarse.apply(&fixture.source, SIZE),
                fine.apply(&fixture.source, SIZE),
            ))
        });
    });
    acacia_benchmark_support::criterion_case!(group, "shader.subsurface.reference.c0", |b| b
        .iter(|| black_box(footprint_reference(&fixture.source, 0))));
    acacia_benchmark_support::criterion_case!(group, "shader.subsurface.reference.c1", |b| b
        .iter(|| black_box(footprint_reference(&fixture.source, 1))));
    acacia_benchmark_support::criterion_case!(group, "shader.subsurface.reference.c2", |b| b
        .iter(|| black_box(footprint_reference(&fixture.source, 2))));
    acacia_benchmark_support::criterion_case!(group, "shader.subsurface.oracle.c0", |b| b
        .iter(|| black_box(oracle::check(&fixture.signals[0], 0, TEXEL, true, |_| {}))));
    acacia_benchmark_support::criterion_case!(group, "shader.subsurface.oracle.c1", |b| b
        .iter(|| black_box(oracle::check(&fixture.signals[1], 1, TEXEL, true, |_| {}))));
    acacia_benchmark_support::criterion_case!(group, "shader.subsurface.oracle.c2", |b| b
        .iter(|| black_box(oracle::check(&fixture.signals[2], 2, TEXEL, true, |_| {}))));
}

fn main() -> Result<(), String> {
    let mut arguments = env::args_os().skip(1);
    if arguments
        .next()
        .is_some_and(|argument| argument == "prepare")
    {
        let root = PathBuf::from(arguments.next().ok_or("missing engine root")?);
        let destination = PathBuf::from(arguments.next().ok_or("missing fixture directory")?);
        if !root.is_dir() || arguments.next().is_some() {
            return Err("prepare requires the engine root and fixture directory".into());
        }
        return oracle::prepare(&destination);
    }
    let mut criterion = Criterion::default()
        .with_measurement(Instructions)
        .configure_from_args();
    run(&mut criterion);
    criterion.final_summary();
    Ok(())
}
