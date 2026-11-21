use std::{env, fs, path::PathBuf, time::Duration};

use acacia_benchmark_support::Instructions;
use acacia_editor_app::tearoff_workload::{
    TearoffEvent, TearoffPhase, TearoffWorkload, prepare_fixture,
};
use criterion::{Criterion, measurement::Measurement};

fn phase(b: &mut criterion::Bencher<'_, Instructions>, bytes: &[u8], selected: TearoffPhase) {
    let mut workload = TearoffWorkload::new(bytes);
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            workload.run(|event| match event {
                TearoffEvent::Begin(phase) if phase == selected => Instructions.start(),
                TearoffEvent::End(phase) if phase == selected => {
                    Instructions.end(());
                }
                _ => {}
            });
        }
        Duration::ZERO
    });
    workload.finish().expect("stop the tearoff workload");
}

fn run(c: &mut Criterion<Instructions>) {
    let directory = PathBuf::from(
        env::var_os("ACACIA_BENCH_FIXTURE")
            .expect("the registry must prepare the tearoff UI fixture first"),
    );
    let bytes = fs::read(directory.join("editor.acaciaui")).expect("read prepared tearoff UI");
    acacia_benchmark_support::record_context(
        "editor-tearoff-render-mode",
        "headless-ui-draw-lists",
    );
    let mut group = c.benchmark_group("editor-tearoff");
    acacia_benchmark_support::criterion_case!(group, "editor.tearoff.create-canvas", |b| phase(
        b,
        &bytes,
        TearoffPhase::CreateCanvas
    ),);
    acacia_benchmark_support::criterion_case!(group, "editor.tearoff.attach-scripts", |b| phase(
        b,
        &bytes,
        TearoffPhase::AttachScripts
    ),);
    acacia_benchmark_support::criterion_case!(group, "editor.tearoff.update", |b| phase(
        b,
        &bytes,
        TearoffPhase::Update
    ),);
    acacia_benchmark_support::criterion_case!(group, "editor.tearoff.render", |b| phase(
        b,
        &bytes,
        TearoffPhase::Render
    ),);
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
        return prepare_fixture(&destination);
    }
    let mut criterion = Criterion::default()
        .with_measurement(Instructions)
        .configure_from_args();
    run(&mut criterion);
    criterion.final_summary();
    Ok(())
}
